//! A pixel canvas for a window that is not a terminal: filled rectangles and
//! free-placed text, for the settings window.
//!
//! The terminal renderer thinks in cells. This one thinks in logical pixels
//! (scaled by the window's scale factor on the way out), so a page can lay out
//! a sidebar, labels and controls anywhere. It owns its own device and surface,
//! the same way the terminal window does.

use std::sync::Arc;

use crate::quads::{Quads, Rect as QuadRect};
use crate::renderer::{choose_present_mode, recovery, should_retry, srgb_to_linear, Recovery};
use glyphon::{
    Attrs, Buffer, Cache, Color as GpuColor, Family, FontSystem, Metrics, Resolution, Shaping,
    SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Weight, Wrap,
};
use wgpu::{
    CommandEncoderDescriptor, CurrentSurfaceTexture, DeviceDescriptor, Instance, LoadOp,
    MultisampleState, Operations, RenderPassColorAttachment, RenderPassDescriptor,
    RequestAdapterOptions, StoreOp, Surface, SurfaceConfiguration, TextureViewDescriptor,
};
use winit::dpi::PhysicalSize;
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

pub type Rgb = (u8, u8, u8);

/// A filled rectangle, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fill {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub color: Rgb,
    /// Drawn inside the scrolling area only: clipped to it.
    pub scrolls: bool,
}

/// The vertical band, in logical pixels, that scrolling items are clipped to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clip {
    pub top: f32,
    pub bottom: f32,
}

/// One line of text, in logical pixels. `top` is the top of the line box.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub text: String,
    pub left: f32,
    pub top: f32,
    /// Font size in logical pixels.
    pub size: f32,
    pub color: Rgb,
    pub bold: bool,
    /// Monospace, for text that shows terminal output.
    pub mono: bool,
    /// Drawn inside the scrolling area only: clipped to it.
    pub scrolls: bool,
}

/// Line box height as a multiple of the font size.
pub const LINE: f32 = 1.35;

pub struct Canvas {
    surface: Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: SurfaceConfiguration,
    scale: f32,
    font_system: FontSystem,
    swash_cache: SwashCache,
    atlas: TextAtlas,
    viewport: Viewport,
    text_renderer: TextRenderer,
    quads: Quads,
    /// The same, for what the scrolling area clips.
    clipped_quads: Quads,
    failed_frames: u8,
}

impl Canvas {
    pub fn new(window: Arc<Window>, display: OwnedDisplayHandle) -> Result<Self, String> {
        let instance = Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(Box::new(
            display,
        )));
        let surface = instance
            .create_surface(window.clone())
            .map_err(|err| format!("failed to create surface: {err}"))?;
        let request = |force_fallback_adapter: bool| {
            pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter,
                apply_limit_buckets: false,
            }))
        };
        let adapter = request(false)
            .or_else(|_| request(true))
            .map_err(|err| format!("no compatible GPU adapter found: {err}"))?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&DeviceDescriptor::default()))
                .map_err(|err| format!("failed to request device: {err}"))?;

        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| "surface is not supported by the selected adapter".to_string())?;
        config.present_mode =
            choose_present_mode(&surface.get_capabilities(&adapter).present_modes);
        surface.configure(&device, &config);

        let cache = Cache::new(&device);
        let mut atlas = TextAtlas::new(&device, &queue, &cache, config.format);
        let viewport = Viewport::new(&device, &cache);
        let text_renderer =
            TextRenderer::new(&mut atlas, &device, MultisampleState::default(), None);
        let quads = Quads::new(&device, config.format);
        let clipped_quads = Quads::new(&device, config.format);

        Ok(Self {
            surface,
            device,
            queue,
            config,
            scale: window.scale_factor() as f32,
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
            atlas,
            viewport,
            text_renderer,
            quads,
            clipped_quads,
            failed_frames: 0,
        })
    }

    pub fn set_scale(&mut self, scale: f64) {
        self.scale = scale as f32;
    }

    /// Window size in logical pixels.
    pub fn logical_size(&self) -> (f32, f32) {
        (
            self.config.width as f32 / self.scale,
            self.config.height as f32 / self.scale,
        )
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
    }

    /// Width of `text` at `size`, in logical pixels, for right-aligning and
    /// centering.
    pub fn text_width(&mut self, text: &str, size: f32, bold: bool, mono: bool) -> f32 {
        let mut buffer = self.buffer(text, size, bold, mono, None);
        buffer.shape_until_scroll(&mut self.font_system, false);
        buffer
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0, f32::max)
            / self.scale
    }

    fn buffer(
        &mut self,
        text: &str,
        size: f32,
        bold: bool,
        mono: bool,
        width: Option<f32>,
    ) -> Buffer {
        let px = (size * self.scale).max(1.0);
        let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(px, px * LINE));
        buffer.set_wrap(Wrap::None);
        buffer.set_size(width, Some(px * LINE));
        let family = if mono {
            Family::Monospace
        } else {
            Family::SansSerif
        };
        let mut attrs = Attrs::new().family(family);
        if bold {
            attrs = attrs.weight(Weight::BOLD);
        }
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer
    }

    /// Paint one frame. Returns `true` when another redraw is needed because
    /// the surface had to be recreated.
    pub fn render(
        &mut self,
        background: Rgb,
        fills: &[Fill],
        labels: &[Label],
        clip: Clip,
    ) -> bool {
        let status = self.surface.get_current_texture();
        let action = recovery(&status);
        let frame = match status {
            CurrentSurfaceTexture::Success(frame) | CurrentSurfaceTexture::Suboptimal(frame) => {
                frame
            }
            _ => {
                if action == Recovery::ReconfigureAndRetry {
                    self.surface.configure(&self.device, &self.config);
                    self.failed_frames = self.failed_frames.saturating_add(1);
                    return should_retry(self.failed_frames);
                }
                return false;
            }
        };
        self.failed_frames = 0;
        if action == Recovery::DrawThenReconfigure {
            self.surface.configure(&self.device, &self.config);
        }

        let view = frame.texture.create_view(&TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("myterm canvas encoder"),
            });
        let (width, height) = (self.config.width as f32, self.config.height as f32);
        let scale = self.scale;

        let buffers: Vec<Buffer> = labels
            .iter()
            .map(|label| {
                let mut buffer = self.buffer(&label.text, label.size, label.bold, label.mono, None);
                buffer.shape_until_scroll(&mut self.font_system, false);
                buffer
            })
            .collect();
        let bounds = TextBounds {
            left: 0,
            top: 0,
            right: self.config.width as i32,
            bottom: self.config.height as i32,
        };
        let clipped_bounds = TextBounds {
            top: (clip.top * scale) as i32,
            bottom: (clip.bottom * scale) as i32,
            ..bounds
        };
        let areas: Vec<TextArea<'_>> = buffers
            .iter()
            .zip(labels)
            .map(|(buffer, label)| TextArea {
                buffer,
                left: label.left * scale,
                top: label.top * scale,
                scale: 1.0,
                bounds: if label.scrolls {
                    clipped_bounds
                } else {
                    bounds
                },
                default_color: GpuColor::rgb(label.color.0, label.color.1, label.color.2),
                custom_glyphs: &[],
            })
            .collect();
        self.viewport.update(
            &self.queue,
            Resolution {
                width: self.config.width,
                height: self.config.height,
            },
        );
        if let Err(err) = self.text_renderer.prepare(
            &self.device,
            &self.queue,
            &mut self.font_system,
            &mut self.atlas,
            &self.viewport,
            areas,
            &mut self.swash_cache,
        ) {
            eprintln!("myterm: text prepare failed: {err}");
        }

        let linear = if self.config.format.is_srgb() {
            srgb_to_linear
        } else {
            |v: u8| v as f64 / 255.0
        };
        let to_rect = |fill: &Fill| QuadRect {
            left: fill.left * scale,
            top: fill.top * scale,
            width: fill.width * scale,
            height: fill.height * scale,
            color: [
                linear(fill.color.0) as f32,
                linear(fill.color.1) as f32,
                linear(fill.color.2) as f32,
            ],
            alpha: 1.0,
        };
        let fixed: Vec<QuadRect> = fills.iter().filter(|f| !f.scrolls).map(to_rect).collect();
        let scrolled: Vec<QuadRect> = fills.iter().filter(|f| f.scrolls).map(to_rect).collect();
        self.quads.prepare(&self.queue, &fixed, (width, height));
        self.clipped_quads
            .prepare(&self.queue, &scrolled, (width, height));
        let scissor_top = ((clip.top * scale).round().max(0.0) as u32).min(self.config.height);
        let scissor_height = (((clip.bottom - clip.top) * scale).round().max(0.0) as u32)
            .min(self.config.height - scissor_top);

        let clear = wgpu::Color {
            r: linear(background.0),
            g: linear(background.1),
            b: linear(background.2),
            a: 1.0,
        };
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("myterm canvas pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(clear),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.quads.draw(&mut pass);
            if scissor_height > 0 {
                pass.set_scissor_rect(0, scissor_top, self.config.width, scissor_height);
                self.clipped_quads.draw(&mut pass);
                pass.set_scissor_rect(0, 0, self.config.width, self.config.height);
            }
            if let Err(err) = self
                .text_renderer
                .render(&self.atlas, &self.viewport, &mut pass)
            {
                eprintln!("myterm: text render failed: {err}");
            }
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        self.atlas.trim();
        false
    }
}
