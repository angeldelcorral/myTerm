//! GPU text renderer: a winit window drawn with wgpu and glyphon.
//!
//! The renderer is deliberately kept separate from terminal emulation: it only
//! receives [`Grid`] snapshots, each at a cell offset, plus loose text runs for
//! the tab bar and dividers, and paints them. It does not touch the VT core.

use std::sync::Arc;

use crate::quads::{Quads, Rect as QuadRect};
use glyphon::cosmic_text::{FeatureTag, FontFeatures};
use glyphon::{
    Attrs, Buffer, Cache, Color as GpuColor, Family, FontSystem, Metrics, Resolution, Shaping,
    SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Weight, Wrap,
};
use myterm_core::config::{CursorShape, FontConfig, ThemeConfig};
use myterm_core::{Attrs as CellAttrs, Color as CellColor, Grid};
use wgpu::CompositeAlphaMode;
use wgpu::{
    CommandEncoderDescriptor, CurrentSurfaceTexture, DeviceDescriptor, Instance, LoadOp,
    MultisampleState, Operations, PresentMode, RenderPassColorAttachment, RenderPassDescriptor,
    RequestAdapterOptions, StoreOp, Surface, SurfaceConfiguration, TextureViewDescriptor,
};
use winit::dpi::PhysicalSize;
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

type Rgb = (u8, u8, u8);

/// Resolved theme colors used by the renderer.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub selection_background: Rgb,
    /// `None` picks black or white for contrast with the background.
    pub selection_foreground: Option<Rgb>,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            foreground: (0xd8, 0xde, 0xe9),
            background: (0x1e, 0x1e, 0x2e),
            cursor: (0xf5, 0xe0, 0xdc),
            selection_background: FOCUS_BORDER,
            selection_foreground: None,
        }
    }
}

impl Theme {
    /// Build a theme from the user's configuration, falling back to defaults
    /// for any value that is not a valid `#rrggbb` color.
    pub fn from_config(config: &ThemeConfig) -> Self {
        let default = Theme::default();
        Self {
            foreground: parse_hex(&config.foreground).unwrap_or(default.foreground),
            background: parse_hex(&config.background).unwrap_or(default.background),
            cursor: parse_hex(&config.cursor).unwrap_or(default.cursor),
            selection_background: parse_hex(&config.selection_background)
                .unwrap_or(default.selection_background),
            selection_foreground: parse_hex(&config.selection_foreground),
        }
    }

    /// The color of an indexed or true color; `dim` fades it toward the
    /// background of an inactive pane.
    fn tone(&self, color: CellColor, default: Rgb, dim: bool) -> Rgb {
        let rgb = match color {
            CellColor::Default => default,
            CellColor::Indexed(index) => xterm_256(index),
            CellColor::Rgb(r, g, b) => (r, g, b),
        };
        if dim {
            mix(rgb, self.background, INACTIVE_FADE)
        } else {
            rgb
        }
    }

    /// The text color of a cell.
    pub(crate) fn pane_rgb(&self, attrs: CellAttrs, dim: bool) -> Rgb {
        self.tone(attrs.fg, self.foreground, dim)
    }

    pub(crate) fn pane_color(&self, attrs: CellAttrs, dim: bool) -> GpuColor {
        let (r, g, b) = self.pane_rgb(attrs, dim);
        GpuColor::rgb(r, g, b)
    }

    /// Fill (if any) and text color of a cell. Selected cells always use the
    /// selection colors, whatever their own colors are. Otherwise a cell with a
    /// background color is filled with it; reversed cells swap the two, taking
    /// the pane's ground for a missing background.
    pub(crate) fn cell_paint(
        &self,
        attrs: CellAttrs,
        dim: bool,
        ground: Rgb,
    ) -> (Option<Rgb>, GpuColor) {
        if attrs.selected {
            let fill = self.selection_background;
            let text = self
                .selection_foreground
                .unwrap_or_else(|| contrast_text(fill));
            return (Some(fill), to_gpu_color(text));
        }
        let background = match attrs.bg {
            CellColor::Default => None,
            color => Some(self.tone(color, self.background, dim)),
        };
        if attrs.reverse {
            let text = background.unwrap_or(ground);
            (Some(self.pane_rgb(attrs, dim)), to_gpu_color(text))
        } else {
            (background, self.pane_color(attrs, dim))
        }
    }
}

fn parse_hex(value: &str) -> Option<Rgb> {
    let hex = value.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

const ANSI: [Rgb; 16] = [
    (0x00, 0x00, 0x00),
    (0xcc, 0x00, 0x00),
    (0x4e, 0x9a, 0x06),
    (0xc4, 0xa0, 0x00),
    (0x34, 0x65, 0xa4),
    (0x75, 0x50, 0x7b),
    (0x06, 0x98, 0x9a),
    (0xd3, 0xd7, 0xcf),
    (0x55, 0x57, 0x53),
    (0xef, 0x29, 0x29),
    (0x8a, 0xe2, 0x34),
    (0xfc, 0xe9, 0x4f),
    (0x72, 0x9f, 0xcf),
    (0xad, 0x7f, 0xa8),
    (0x34, 0xe2, 0xe2),
    (0xee, 0xee, 0xec),
];

fn xterm_256(index: u8) -> Rgb {
    if (index as usize) < ANSI.len() {
        return ANSI[index as usize];
    }
    if index < 232 {
        let i = index - 16;
        let scale = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
        return (scale(i / 36), scale((i / 6) % 6), scale(i % 6));
    }
    let v = 8 + (index - 232) * 10;
    (v, v, v)
}

/// One terminal screen placed at a cell offset inside the window.
pub struct PaneView<'a> {
    pub grid: &'a Grid,
    /// Cursor `(row, col)` inside the grid, or `None` to hide it.
    pub cursor: Option<(usize, usize)>,
    /// Top-left corner, in window cells.
    pub col: usize,
    pub row: usize,
    pub focus: Focus,
    /// Whether the grid sits inside a margin within its cells, as the terminal
    /// of a pane does; a full-window screen does not.
    pub inset: bool,
    /// History position, or `None` while there is nothing to scroll.
    pub scroll: Option<ScrollBar>,
}

/// Where a pane's view sits in its history, for the scroll bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollBar {
    /// Lines of history above the live screen.
    pub history: usize,
    /// Lines scrolled back; 0 is the live screen.
    pub offset: usize,
}

/// Thickness of the scroll bar and its smallest length, in pixels.
const BAR_WIDTH: f32 = 4.0;
const BAR_MIN: f32 = 16.0;

/// The thumb as `(distance from the track's top, length)` for a track
/// `track` pixels high showing `rows` of `rows + history` lines.
pub fn thumb(bar: ScrollBar, rows: usize, track: f32) -> Option<(f32, f32)> {
    if bar.history == 0 || rows == 0 || track <= 0.0 {
        return None;
    }
    let total = (rows + bar.history) as f32;
    let length = (track * rows as f32 / total).max(BAR_MIN).min(track);
    let from_top = (bar.history - bar.offset.min(bar.history)) as f32 / bar.history as f32;
    Some(((track - length) * from_top, length))
}

/// Width of the strip at a pane's right edge that grabs the scroll bar, in
/// pixels. Wider than the thumb, which is too thin to hit.
pub const BAR_GRAB: f32 = 12.0;

/// The scroll offset whose thumb top sits `top` pixels below the track's top:
/// the inverse of [`thumb`].
pub fn offset_for(history: usize, rows: usize, track: f32, top: f32) -> usize {
    let bar = ScrollBar { history, offset: 0 };
    let Some((_, length)) = thumb(bar, rows, track) else {
        return 0;
    };
    let range = track - length;
    if range <= 0.0 {
        return 0;
    }
    let from_top = (top / range).clamp(0.0, 1.0);
    history - (from_top * history as f32).round() as usize
}

/// How a pane stands out from the others in its tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// The only pane: drawn plainly.
    Only,
    /// The pane that gets the keyboard: outlined, on a darker background.
    Active,
    /// Another pane: dimmer text on the window's own, lighter background.
    Inactive,
}

/// Outline of the active pane when there are several.
const FOCUS_BORDER: Rgb = (0x89, 0xb4, 0xfa);
/// How far the active pane's background moves toward black.
const ACTIVE_DARKEN: f32 = 0.6;
/// How far an inactive pane's text moves toward its background.
const INACTIVE_FADE: f32 = 0.55;

/// `a` moved `t` (0 to 1) of the way toward `b`, channel by channel.
pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let channel = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    (channel(a.0, b.0), channel(a.1, b.1), channel(a.2, b.2))
}

/// Text drawn at a cell position of the window, for the tab bar and dividers.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub col: usize,
    pub row: usize,
    pub text: String,
    pub color: Rgb,
    pub bold: bool,
    /// A solid background behind the run's cells.
    pub fill: Option<Rgb>,
    /// Height of the run in rows; the text is centered in it.
    pub rows: usize,
    /// Size of the text relative to the rest, centered in the run's rows.
    pub scale: f32,
}

/// A thin solid line along a column or a row of cells, such as the divider
/// between two panes. It is a rectangle, not text, so it has no gaps between
/// rows whatever the font's line spacing is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rule {
    pub col: usize,
    pub row: usize,
    /// Extent in cells: one column wide when `vertical`, one row high otherwise.
    pub cols: usize,
    pub rows: usize,
    pub vertical: bool,
    pub color: Rgb,
}

/// How thick a [`Rule`] is for cells `cell_width` wide, in pixels.
/// The line height ratios the renderer accepts; a hand-written value outside
/// them would make the cells vanish or fill the window.
/// The names of the monospace faces, each once, in alphabetical order.
fn sorted_families<'a>(faces: impl Iterator<Item = (bool, &'a str)>) -> Vec<String> {
    let mut names: Vec<String> = faces
        .filter(|(monospaced, name)| *monospaced && !name.trim().is_empty())
        .map(|(_, name)| name.to_string())
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// Window opacity limits: below this a window is too faint to find.
pub const MIN_OPACITY: f32 = 0.3;

fn clamp_opacity(opacity: f32) -> f32 {
    if opacity.is_finite() {
        opacity.clamp(MIN_OPACITY, 1.0)
    } else {
        1.0
    }
}

/// The alpha mode to ask the compositor for: one that respects the alpha
/// channel when there is one, otherwise `Opaque` (no transparency).
fn choose_alpha_mode(supported: &[CompositeAlphaMode]) -> CompositeAlphaMode {
    [
        CompositeAlphaMode::PreMultiplied,
        CompositeAlphaMode::PostMultiplied,
    ]
    .into_iter()
    .find(|mode| supported.contains(mode))
    .unwrap_or(CompositeAlphaMode::Opaque)
}

/// The present mode to ask for. `Fifo` makes the swap wait for the
/// compositor's frame callback, which never comes while the window sits on
/// another workspace: the event loop then stops answering the compositor's
/// pings and the desktop reports the app as not responding. Prefer a mode
/// that never waits.
pub(crate) fn choose_present_mode(supported: &[PresentMode]) -> PresentMode {
    [PresentMode::Mailbox, PresentMode::Immediate]
        .into_iter()
        .find(|mode| supported.contains(mode))
        .unwrap_or(PresentMode::Fifo)
}

/// The linear color to write for `rgb` drawn at `alpha`.
///
/// A premultiplied surface wants each channel already multiplied by the alpha,
/// and the multiplication belongs in the encoded (sRGB) values the compositor
/// reads, not in the linear ones the hardware encodes on write.
fn surface_color(rgb: Rgb, alpha: f32, srgb: bool, mode: CompositeAlphaMode) -> [f32; 3] {
    let premultiply = mode == CompositeAlphaMode::PreMultiplied;
    let channel = |v: u8| {
        let encoded = v as f64 / 255.0 * if premultiply { alpha as f64 } else { 1.0 };
        if srgb {
            srgb_decode(encoded) as f32
        } else {
            encoded as f32
        }
    };
    [channel(rgb.0), channel(rgb.1), channel(rgb.2)]
}

fn clamp_line_height(ratio: f32) -> f32 {
    if ratio.is_finite() {
        ratio.clamp(1.0, 2.0)
    } else {
        1.3
    }
}

/// Text attributes for terminal output: the pane's family and color, bold when
/// asked, and the font's ligatures turned off when they are not wanted.
fn text_attrs<'a>(family: Family<'a>, color: GpuColor, bold: bool, ligatures: bool) -> Attrs<'a> {
    let mut attrs = Attrs::new().family(family).color(color);
    if bold {
        attrs = attrs.weight(Weight::BOLD);
    }
    if !ligatures {
        let mut features = FontFeatures::new();
        features
            .disable(FeatureTag::STANDARD_LIGATURES)
            .disable(FeatureTag::CONTEXTUAL_LIGATURES)
            .disable(FeatureTag::CONTEXTUAL_ALTERNATES);
        attrs = attrs.font_features(features);
    }
    attrs
}

/// The cursor shapes drawn as a thin rectangle.
trait LineCursor {
    /// `(left, top, width, height)` of the cursor in the cell at `left, top`,
    /// or `None` for the block, which is drawn as a glyph over the cell.
    fn line_rect(
        self,
        left: f32,
        top: f32,
        cell_width: f32,
        line_height: f32,
    ) -> Option<(f32, f32, f32, f32)>;
}

impl LineCursor for CursorShape {
    fn line_rect(
        self,
        left: f32,
        top: f32,
        cell_width: f32,
        line_height: f32,
    ) -> Option<(f32, f32, f32, f32)> {
        let thick = (cell_width * 0.14).round().max(2.0);
        match self {
            CursorShape::Block => None,
            CursorShape::Bar => Some((left, top, thick, line_height)),
            CursorShape::Underline => Some((left, top + line_height - thick, cell_width, thick)),
        }
    }
}

fn rule_thickness(cell_width: f32) -> f32 {
    (cell_width / 6.0).round().max(1.0)
}

/// Width of the margin on each side of the window's cells, in cell widths. The
/// margin lives inside each pane instead (`pointer::INSET_COLS`).
const PAD_COLS: f32 = 0.0;

/// Owns the wgpu surface, device and glyphon text pipeline for one window.
pub struct Renderer {
    surface: Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: SurfaceConfiguration,
    size: PhysicalSize<u32>,
    /// Frames in a row that could not be acquired; see [`MAX_FRAME_RETRIES`].
    failed_frames: u8,
    font_system: FontSystem,
    /// Resolved font family; `None` means the generic monospace family.
    font_family: Option<String>,
    /// Draw all text in bold weight (`font.bold`).
    bold: bool,
    swash_cache: SwashCache,
    atlas: TextAtlas,
    viewport: Viewport,
    text_renderer: TextRenderer,
    quads: Quads,
    metrics: Metrics,
    /// Font size in logical pixels and the line height as a ratio of it: what
    /// the physical `metrics` are derived from for the window's current scale.
    font_size: f32,
    line_ratio: f32,
    cursor_shape: CursorShape,
    ligatures: bool,
    /// How the compositor reads the surface's alpha; `Opaque` means a
    /// transparent window is not available.
    alpha_mode: CompositeAlphaMode,
    /// How solid the window background is, `0.3..=1.0`.
    opacity: f32,
    cell_width: f32,
    cell_height: f32,
    theme: Theme,
}

impl Renderer {
    /// Create a renderer for `window`. `font_size` is in logical pixels.
    pub fn new(
        window: Arc<Window>,
        display: OwnedDisplayHandle,
        font: &FontConfig,
        cursor_shape: CursorShape,
        opacity: f32,
        theme: Theme,
    ) -> Result<Self, String> {
        let font_size = font.size;
        // The display handle lets the GL backend (EGL) bind to the Wayland/X11
        // connection, which is the fallback path on GPUs without usable Vulkan.
        let instance = Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(Box::new(
            display,
        )));
        let surface = instance
            .create_surface(window.clone())
            .map_err(|err| format!("failed to create surface: {err}"))?;

        // Prefer a real GPU; fall back to a software adapter if none is usable.
        let request = |force_fallback_adapter: bool| {
            pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter,
                apply_limit_buckets: false,
            }))
        };
        let adapter = request(false).or_else(|_| request(true)).map_err(|err| {
            format!(
                "no compatible GPU adapter found: {err}\n\
                 hint: install a Vulkan driver for your GPU (Arch: `sudo pacman -S vulkan-intel`, \
                 `vulkan-radeon` or `vulkan-nouveau`), or a software one \
                 (`sudo pacman -S vulkan-swrast`), and retry"
            )
        })?;
        if std::env::var_os("MYTERM_DEBUG_GPU").is_some() {
            eprintln!("myterm: using graphics adapter: {:?}", adapter.get_info());
        }

        let (device, queue) =
            pollster::block_on(adapter.request_device(&DeviceDescriptor::default()))
                .map_err(|err| format!("failed to request device: {err}"))?;

        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);
        let mut config = surface
            .get_default_config(&adapter, width, height)
            .ok_or_else(|| "surface is not supported by the selected adapter".to_string())?;
        config.present_mode =
            choose_present_mode(&surface.get_capabilities(&adapter).present_modes);
        let alpha_mode = choose_alpha_mode(&surface.get_capabilities(&adapter).alpha_modes);
        config.alpha_mode = alpha_mode;
        surface.configure(&device, &config);

        let mut font_system = FontSystem::new();
        let font_family = resolve_font_family(&font.family, |name| {
            font_system.db().faces().any(|face| {
                face.families
                    .iter()
                    .any(|(family, _)| family.eq_ignore_ascii_case(name))
            })
        });
        if font_family.is_none() || font_family.as_deref() != Some(font.family.trim()) {
            eprintln!(
                "myterm: font \"{}\" not found, using {}",
                font.family,
                font_family
                    .as_deref()
                    .unwrap_or("the system monospace font")
            );
        }
        let scale = window.scale_factor() as f32;
        let metrics = metrics_for(font_size, scale, font.line_height);
        let cell_width = measure_cell_width(&mut font_system, metrics, family_of(&font_family));

        let cache = Cache::new(&device);
        let mut atlas = TextAtlas::new(&device, &queue, &cache, config.format);
        let viewport = Viewport::new(&device, &cache);
        let text_renderer =
            TextRenderer::new(&mut atlas, &device, MultisampleState::default(), None);

        let quads = Quads::new(&device, config.format);

        Ok(Self {
            failed_frames: 0,
            surface,
            device,
            queue,
            config,
            size,
            font_system,
            font_family,
            bold: font.bold,
            swash_cache: SwashCache::new(),
            atlas,
            viewport,
            text_renderer,
            quads,
            metrics,
            font_size,
            line_ratio: font.line_height,
            cursor_shape,
            ligatures: font.ligatures,
            alpha_mode,
            opacity: clamp_opacity(opacity),
            cell_width,
            cell_height: metrics.line_height,
            theme,
        })
    }

    /// Empty space left and right of the cells, in physical pixels.
    pub fn padding(&self) -> f32 {
        self.cell_width * PAD_COLS
    }

    /// Cell size in physical pixels as `(width, height)`.
    pub fn cell_size(&self) -> (f32, f32) {
        (self.cell_width, self.cell_height)
    }

    /// Reconfigure the surface after a resize.
    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.size = size;
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
    }

    /// Recreate the swap chain after a lost or outdated surface.
    pub fn set_cursor_shape(&mut self, shape: CursorShape) {
        self.cursor_shape = shape;
    }

    /// Whether the window can be made see-through on this system.
    pub fn supports_opacity(&self) -> bool {
        self.alpha_mode != CompositeAlphaMode::Opaque
    }

    pub fn set_opacity(&mut self, opacity: f32) {
        self.opacity = clamp_opacity(opacity);
    }

    /// The alpha the window background is drawn with.
    fn background_alpha(&self) -> f32 {
        if self.supports_opacity() {
            self.opacity
        } else {
            1.0
        }
    }

    /// The monospace font families installed on the system, sorted.
    pub fn monospace_families(&self) -> Vec<String> {
        sorted_families(self.font_system.db().faces().filter_map(|face| {
            let (name, _) = face.families.first()?;
            Some((face.monospaced, name.as_str()))
        }))
    }

    pub fn set_ligatures(&mut self, on: bool) {
        self.ligatures = on;
    }

    /// Change the line height; the caller must lay the panes out again, since
    /// the cell height (and so the number of rows) changes.
    pub fn set_line_height(&mut self, ratio: f32) {
        let height = (self.metrics.font_size * clamp_line_height(ratio)).max(1.0);
        self.metrics = Metrics::new(self.metrics.font_size, height);
        self.cell_height = height;
        self.line_ratio = ratio;
    }

    /// The window moved to a screen with another scale factor: the font is
    /// sized in logical pixels, so the cell size in physical pixels changes
    /// with it. The caller must lay the panes out again.
    pub fn set_scale(&mut self, scale: f64) {
        self.metrics = metrics_for(self.font_size, scale as f32, self.line_ratio);
        self.cell_width = measure_cell_width(
            &mut self.font_system,
            self.metrics,
            family_of(&self.font_family),
        );
        self.cell_height = self.metrics.line_height;
    }

    /// Use new colors from the next frame on.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    pub fn reconfigure(&mut self) {
        self.surface.configure(&self.device, &self.config);
    }

    /// Paint one frame: every pane with its block cursor, then `runs` on top.
    ///
    /// Returns `true` when the surface had to be recreated and the caller
    /// should request another redraw, because nothing was painted.
    pub fn render(&mut self, panes: &[PaneView<'_>], runs: &[Run], rules: &[Rule]) -> bool {
        let status = self.surface.get_current_texture();
        let action = recovery(&status);
        let frame = match status {
            CurrentSurfaceTexture::Success(frame) | CurrentSurfaceTexture::Suboptimal(frame) => {
                frame
            }
            _ => {
                if action == Recovery::ReconfigureAndRetry {
                    self.reconfigure();
                    self.failed_frames = self.failed_frames.saturating_add(1);
                    return should_retry(self.failed_frames);
                }
                return false;
            }
        };
        self.failed_frames = 0;
        if action == Recovery::DrawThenReconfigure {
            self.reconfigure();
        }

        let view = frame.texture.create_view(&TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("myterm encoder"),
            });

        let (window_w, window_h) = (self.config.width as i32, self.config.height as i32);
        let window_bounds = TextBounds {
            left: 0,
            top: 0,
            right: window_w,
            bottom: window_h,
        };
        let default_color = to_gpu_color(self.theme.foreground);

        let family = family_of(&self.font_family);
        let mut buffers: Vec<Buffer> = Vec::new();
        // (buffer index, left, top, clip rectangle)
        let mut placements: Vec<(usize, f32, f32, TextBounds)> = Vec::new();
        let cell_width = self.cell_width;
        let line_height = self.cell_height;
        let pad = self.padding();
        // Rectangles under the text: (left, top, width, height, color).
        let mut boxes: Vec<(f32, f32, f32, f32, Rgb)> = Vec::new();
        // The active pane's background: drawn first, and see-through like the
        // window behind it.
        let mut grounds: Vec<(f32, f32, f32, f32, Rgb)> = Vec::new();

        for view in panes {
            let grid = view.grid;
            // The cells the pane owns, then the text inside its margin.
            let (inset_x, inset_y) = if view.inset {
                (
                    f32::from(crate::pointer::INSET_COLS) * cell_width,
                    crate::pointer::INSET_ROWS * line_height,
                )
            } else {
                (0.0, 0.0)
            };
            let frame_left = pad + view.col as f32 * cell_width;
            let frame_top = view.row as f32 * line_height;
            let pane_left = frame_left + inset_x;
            let pane_top = frame_top + inset_y;
            let pane_width = grid.cols() as f32 * cell_width;
            let pane_height = grid.rows() as f32 * line_height;
            let dim = view.focus == Focus::Inactive;
            let ground = if view.focus == Focus::Active {
                mix(self.theme.background, (0, 0, 0), ACTIVE_DARKEN)
            } else {
                self.theme.background
            };
            match view.focus {
                Focus::Only => {}
                Focus::Inactive => {}
                Focus::Active => {
                    // The frame reaches the window edge on the sides where
                    // the pane ends there: the padding and the pixels left
                    // over by whole cells belong to the pane.
                    let left = if view.col == 0 { 0.0 } else { frame_left };
                    let top = frame_top;
                    let mut right = pane_left + pane_width + inset_x;
                    if window_w as f32 - right < cell_width + pad {
                        right = window_w as f32;
                    }
                    let mut bottom = pane_top + pane_height + inset_y;
                    if window_h as f32 - bottom < line_height {
                        bottom = window_h as f32;
                    }
                    let (width, height) = (right - left, bottom - top);

                    grounds.push((left, top, width, height, ground));
                    // As thick as the lines between panes.
                    let t = rule_thickness(cell_width);
                    for (l, tp, bw, bh) in [
                        (left, top, width, t),
                        (left, bottom - t, width, t),
                        (left, top, t, height),
                        (right - t, top, t, height),
                    ] {
                        boxes.push((l, tp, bw, bh, FOCUS_BORDER));
                    }
                }
            }
            let pane_default = self.theme.pane_color(CellAttrs::default(), dim);
            // Text never spills outside its own pane.
            let bounds = TextBounds {
                left: pane_left.floor() as i32,
                top: pane_top.floor() as i32,
                right: ((pane_left + pane_width).ceil() as i32).min(window_w),
                bottom: ((pane_top + grid.rows() as f32 * line_height).ceil() as i32).min(window_h),
            };

            for row in 0..grid.rows() {
                let cells = &grid.screen()[row];
                let mut col = 0usize;
                while col < cells.len() {
                    let start = col;
                    let (fill, color) = self.theme.cell_paint(cells[col].attrs, dim, ground);
                    let mut text = String::new();
                    while col < cells.len()
                        && self.theme.cell_paint(cells[col].attrs, dim, ground) == (fill, color)
                    {
                        let cell = cells[col];
                        text.push(if cell.attrs.hidden { ' ' } else { cell.ch });
                        col += 1;
                    }
                    // One rectangle for the whole run, not one per cell.
                    if let Some(fill) = fill {
                        boxes.push((
                            pane_left + start as f32 * cell_width,
                            pane_top + row as f32 * line_height,
                            (col - start) as f32 * cell_width,
                            line_height,
                            fill,
                        ));
                    }

                    // Skip runs that are visually empty in the default color.
                    if color == pane_default && text.chars().all(|ch| ch == ' ') {
                        continue;
                    }

                    let left = pane_left + start as f32 * cell_width;
                    let top = pane_top + row as f32 * line_height;
                    let run_width = (pane_width - start as f32 * cell_width).max(1.0);

                    let mut buffer = Buffer::new(&mut self.font_system, self.metrics);
                    buffer.set_wrap(Wrap::None);
                    buffer.set_size(Some(run_width), Some(line_height));
                    let attrs = text_attrs(family, color, self.bold, self.ligatures);
                    buffer.set_text(&text, &attrs, Shaping::Advanced, None);
                    buffer.shape_until_scroll(&mut self.font_system, false);

                    placements.push((buffers.len(), left, top, bounds));
                    buffers.push(buffer);
                }
            }

            if let Some((offset, length)) = view
                .scroll
                .and_then(|bar| thumb(bar, grid.rows(), pane_height))
            {
                let x = pane_left + pane_width - BAR_WIDTH;
                let color = mix(ground, self.theme.foreground, 0.35);
                boxes.push((x, pane_top + offset, BAR_WIDTH, length, color));
            }

            // The cursor, in the shape asked for.
            if let Some((cursor_row, cursor_col)) = view.cursor {
                let (cursor_left, cursor_top) = (
                    pane_left + cursor_col as f32 * cell_width,
                    pane_top + cursor_row as f32 * line_height,
                );
                if let Some((x, y, w, h)) =
                    self.cursor_shape
                        .line_rect(cursor_left, cursor_top, cell_width, line_height)
                {
                    // A bar or an underline sits under the text, so the
                    // character stays readable.
                    if cursor_row < grid.rows() {
                        boxes.push((x, y, w, h, self.theme.cursor));
                    }
                } else if cursor_row < grid.rows() {
                    let mut buffer = Buffer::new(&mut self.font_system, self.metrics);
                    buffer.set_size(Some(cell_width.max(1.0)), Some(line_height));
                    let attrs = Attrs::new()
                        .family(family)
                        .color(to_gpu_color(self.theme.cursor));
                    buffer.set_text("\u{2588}", &attrs, Shaping::Advanced, None);
                    buffer.shape_until_scroll(&mut self.font_system, false);
                    placements.push((buffers.len(), cursor_left, cursor_top, bounds));
                    buffers.push(buffer);
                }
            }
        }

        // Chrome (tab bar, dividers) goes last so it is painted over the panes.
        for run in runs {
            let width = (run.text.chars().count() as f32 * cell_width * run.scale).max(1.0);
            let metrics = Metrics::new(
                self.metrics.font_size * run.scale,
                self.metrics.line_height * run.scale,
            );
            let mut buffer = Buffer::new(&mut self.font_system, metrics);
            // A line of box-drawing glyphs can measure a hair wider than its
            // cells; wrapping would drop its last glyph on the row below.
            buffer.set_wrap(Wrap::None);
            buffer.set_size(Some(width), Some(line_height * run.scale));
            let mut attrs = Attrs::new().family(family).color(to_gpu_color(run.color));
            if run.bold || self.bold {
                attrs = attrs.weight(Weight::BOLD);
            }
            buffer.set_text(&run.text, &attrs, Shaping::Advanced, None);
            buffer.shape_until_scroll(&mut self.font_system, false);
            placements.push((
                buffers.len(),
                pad + run.col as f32 * cell_width,
                run.row as f32 * line_height
                    + (run.rows.max(1) as f32 - run.scale) * line_height / 2.0
                    // Enlarged glyphs sit low in their line box; lift them.
                    - (run.scale - 1.0).max(0.0) * 0.09 * line_height,
                window_bounds,
            ));
            buffers.push(buffer);
        }

        let areas: Vec<TextArea<'_>> = placements
            .iter()
            .map(|(index, left, top, bounds)| TextArea {
                buffer: &buffers[*index],
                left: *left,
                top: *top,
                scale: 1.0,
                bounds: *bounds,
                default_color,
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

        // Fills go under the text. Their colors are linear on an sRGB surface,
        // which encodes them on write, just like the clear color below.
        let linear = if self.config.format.is_srgb() {
            srgb_to_linear
        } else {
            |v: u8| v as f64 / 255.0
        };
        let run_boxes = runs.iter().filter_map(|run| {
            Some((
                pad + run.col as f32 * cell_width,
                run.row as f32 * line_height,
                run.text.chars().count() as f32 * cell_width,
                run.rows.max(1) as f32 * line_height,
                run.fill?,
            ))
        });
        let alpha = self.background_alpha();
        let srgb = self.config.format.is_srgb();
        let mode = self.alpha_mode;
        let ground_fills = grounds
            .iter()
            .map(|&(left, top, width, height, rgb)| QuadRect {
                left,
                top,
                width,
                height,
                color: surface_color(rgb, alpha, srgb, mode),
                alpha,
            });
        let fills: Vec<QuadRect> = boxes
            .iter()
            .copied()
            .chain(run_boxes)
            .chain(rules.iter().map(|rule| {
                let thick = rule_thickness(cell_width);
                let (left, top) = (
                    pad + rule.col as f32 * cell_width,
                    rule.row as f32 * line_height,
                );
                let (width, height) = (
                    rule.cols as f32 * cell_width,
                    rule.rows as f32 * line_height,
                );
                // Centered in its cell(s), across the line's direction.
                if rule.vertical {
                    (left + (width - thick) / 2.0, top, thick, height, rule.color)
                } else {
                    (left, top + (height - thick) / 2.0, width, thick, rule.color)
                }
            }))
            .map(|(left, top, width, height, (r, g, b))| QuadRect {
                left,
                top,
                width,
                height,
                color: [linear(r) as f32, linear(g) as f32, linear(b) as f32],
                alpha: 1.0,
            })
            .collect();
        let fills: Vec<QuadRect> = ground_fills.chain(fills).collect();
        self.quads
            .prepare(&self.queue, &fills, (window_w as f32, window_h as f32));

        let (r, g, b) = self.theme.background;
        // Clear values are linear; an sRGB surface encodes them on write.
        let [cr, cg, cb] = surface_color((r, g, b), alpha, srgb, mode);
        let clear = wgpu::Color {
            r: cr as f64,
            g: cg as f64,
            b: cb as f64,
            a: alpha as f64,
        };

        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("myterm pass"),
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

/// Convert an 8-bit sRGB channel to linear light in `0.0..=1.0`.
pub(crate) fn srgb_to_linear(value: u8) -> f64 {
    srgb_decode(value as f64 / 255.0)
}

/// An encoded sRGB channel in `0.0..=1.0` as linear light.
fn srgb_decode(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Black or white, whichever reads better on `fill`.
pub(crate) fn contrast_text((r, g, b): Rgb) -> Rgb {
    let luminance =
        0.2126 * srgb_to_linear(r) + 0.7152 * srgb_to_linear(g) + 0.0722 * srgb_to_linear(b);
    if luminance > 0.179 {
        (0, 0, 0)
    } else {
        (0xff, 0xff, 0xff)
    }
}

fn to_gpu_color((r, g, b): Rgb) -> GpuColor {
    GpuColor::rgb(r, g, b)
}

/// Nerd Font families tried, in order, when the configured font is missing.
///
/// Nerd Fonts ship the same TTF files on Linux, macOS and Windows; only the
/// installed family name differs (for example `JetBrainsMono NFM` on Windows).
const NERD_FONT_FALLBACKS: &[&str] = &[
    "JetBrainsMono Nerd Font",
    "JetBrainsMono Nerd Font Mono",
    "JetBrainsMono NFM",
    "JetBrainsMono NF",
    "FiraCode Nerd Font",
    "Hack Nerd Font",
    "CaskaydiaCove Nerd Font",
    "MesloLGS NF",
];

/// Pick the font family to use, or `None` for the generic monospace family.
///
/// The configured family wins when `installed` reports it; otherwise the first
/// installed Nerd Font fallback is used. The generic names `monospace` and the
/// empty string skip straight to the fallbacks.
fn resolve_font_family(requested: &str, installed: impl Fn(&str) -> bool) -> Option<String> {
    let requested = requested.trim();
    let generic = requested.is_empty() || requested.eq_ignore_ascii_case("monospace");
    let first = (!generic).then_some(requested);
    first
        .into_iter()
        .chain(NERD_FONT_FALLBACKS.iter().copied())
        .find(|name| installed(name))
        .map(str::to_string)
}

fn family_of(name: &Option<String>) -> Family<'_> {
    match name {
        Some(name) => Family::Name(name),
        None => Family::Monospace,
    }
}

/// The physical-pixel font metrics for a logical `font_size` on a screen
/// with the given `scale` factor.
fn metrics_for(font_size: f32, scale: f32, line_ratio: f32) -> Metrics {
    Metrics::new(
        (font_size * scale).max(1.0),
        (font_size * scale * clamp_line_height(line_ratio)).max(1.0),
    )
}

/// Measure the advance of a monospace glyph to derive the cell width.
fn measure_cell_width(font_system: &mut FontSystem, metrics: Metrics, family: Family<'_>) -> f32 {
    let mut probe = Buffer::new(font_system, metrics);
    probe.set_size(Some(f32::MAX), Some(metrics.line_height));
    let attrs = Attrs::new().family(family);
    probe.set_text("M", &attrs, Shaping::Advanced, None);
    probe.shape_until_scroll(font_system, false);
    probe
        .layout_runs()
        .next()
        .map(|run| run.line_w)
        .filter(|width| *width > 0.0)
        .unwrap_or(metrics.font_size * 0.6)
}

/// Convert a logical window size into a terminal grid size.
pub fn grid_size(size: PhysicalSize<u32>, cell: (f32, f32), pad: f32) -> (u16, u16) {
    let width = (size.width as f32 - 2.0 * pad).max(0.0);
    let cols = ((width / cell.0.max(1.0)).floor() as u32).clamp(1, u16::MAX as u32);
    let rows = ((size.height as f32 / cell.1.max(1.0)).floor() as u32).clamp(1, u16::MAX as u32);
    (cols as u16, rows as u16)
}

/// What to do with the result of acquiring the next frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Recovery {
    /// Draw into the acquired frame.
    Draw,
    /// Draw, then reconfigure the surface for the next frame.
    DrawThenReconfigure,
    /// No frame: reconfigure the surface and ask for another redraw.
    ReconfigureAndRetry,
    /// No frame, nothing to fix (the window is hidden or the GPU is busy).
    Skip,
}

/// Consecutive failed frames after which we stop asking for a redraw, so a
/// surface that never recovers cannot spin the event loop.
const MAX_FRAME_RETRIES: u8 = 3;

pub(crate) fn recovery(status: &CurrentSurfaceTexture) -> Recovery {
    match status {
        CurrentSurfaceTexture::Success(_) => Recovery::Draw,
        CurrentSurfaceTexture::Suboptimal(_) => Recovery::DrawThenReconfigure,
        CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost => {
            Recovery::ReconfigureAndRetry
        }
        CurrentSurfaceTexture::Timeout
        | CurrentSurfaceTexture::Occluded
        | CurrentSurfaceTexture::Validation => Recovery::Skip,
    }
}

pub(crate) fn should_retry(failed_frames: u8) -> bool {
    (1..=MAX_FRAME_RETRIES).contains(&failed_frames)
}

#[cfg(test)]
mod tests {
    use super::{offset_for, thumb, ScrollBar, BAR_MIN};

    #[test]
    fn dragging_the_thumb_maps_back_to_the_offset() {
        for offset in [0, 1, 37, 99, 100] {
            let bar = ScrollBar {
                history: 100,
                offset,
            };
            let (top, _) = thumb(bar, 24, 480.0).unwrap();
            assert_eq!(offset_for(100, 24, 480.0, top), offset);
        }
        assert_eq!(offset_for(100, 24, 480.0, -50.0), 100, "above the track");
        assert_eq!(offset_for(100, 24, 480.0, 9999.0), 0, "below the track");
        assert_eq!(offset_for(0, 24, 480.0, 10.0), 0);
    }
    #[test]
    fn thumb_is_absent_without_history() {
        let bar = ScrollBar {
            history: 0,
            offset: 0,
        };
        assert_eq!(thumb(bar, 24, 480.0), None);
    }

    #[test]
    fn thumb_rests_at_the_bottom_on_the_live_screen_and_the_top_at_the_oldest() {
        let live = thumb(
            ScrollBar {
                history: 24,
                offset: 0,
            },
            24,
            480.0,
        )
        .unwrap();
        assert_eq!(live, (240.0, 240.0));
        let oldest = thumb(
            ScrollBar {
                history: 24,
                offset: 24,
            },
            24,
            480.0,
        )
        .unwrap();
        assert_eq!(oldest, (0.0, 240.0));
    }

    #[test]
    fn thumb_never_shrinks_below_the_minimum() {
        let (_, length) = thumb(
            ScrollBar {
                history: 100_000,
                offset: 0,
            },
            24,
            480.0,
        )
        .unwrap();
        assert_eq!(length, BAR_MIN);
    }

    use super::{rule_thickness, to_gpu_color, xterm_256, CellAttrs, CellColor, Theme};

    #[test]
    fn a_cell_with_a_background_color_is_filled_with_it() {
        let theme = Theme::default();
        let ground = (1, 2, 3);
        let rgb = CellAttrs {
            bg: CellColor::Rgb(10, 20, 30),
            ..Default::default()
        };
        assert_eq!(theme.cell_paint(rgb, false, ground).0, Some((10, 20, 30)));
        let indexed = CellAttrs {
            bg: CellColor::Indexed(1),
            ..Default::default()
        };
        assert_eq!(
            theme.cell_paint(indexed, false, ground).0,
            Some(xterm_256(1))
        );
        // The default background is the pane's own: nothing to fill.
        assert_eq!(
            theme.cell_paint(CellAttrs::default(), false, ground).0,
            None
        );
    }

    #[test]
    fn reverse_video_swaps_the_two_colors_and_selection_still_wins() {
        let theme = Theme::default();
        let ground = (1, 2, 3);
        let both = CellAttrs {
            fg: CellColor::Rgb(200, 0, 0),
            bg: CellColor::Rgb(0, 0, 200),
            reverse: true,
            ..Default::default()
        };
        let (fill, text) = theme.cell_paint(both, false, ground);
        assert_eq!(fill, Some((200, 0, 0)));
        assert_eq!(text, to_gpu_color((0, 0, 200)));
        // Without a background the text takes the pane's ground, as before.
        let only_fg = CellAttrs {
            reverse: true,
            ..Default::default()
        };
        assert_eq!(
            theme.cell_paint(only_fg, false, ground),
            (Some(theme.foreground), to_gpu_color(ground))
        );
        let selected = CellAttrs {
            bg: CellColor::Rgb(0, 0, 200),
            selected: true,
            ..both
        };
        assert_eq!(
            theme.cell_paint(selected, false, ground).0,
            Some(theme.selection_background)
        );
    }

    #[test]
    fn an_inactive_pane_fades_a_background_toward_the_window_background() {
        let theme = Theme::default();
        let attrs = CellAttrs {
            bg: CellColor::Rgb(255, 0, 0),
            ..Default::default()
        };
        let lit = theme.cell_paint(attrs, false, theme.background).0.unwrap();
        let dimmed = theme.cell_paint(attrs, true, theme.background).0.unwrap();
        assert_ne!(lit, dimmed);
        assert!(dimmed.0 < lit.0);
    }

    #[test]
    fn the_font_list_has_each_monospace_family_once_in_alphabetical_order() {
        let faces = [
            (true, "Fira Code"),
            (false, "Noto Sans"),
            (true, "DejaVu Sans Mono"),
            (true, "Fira Code"),
            (true, "  "),
            (true, "hack"),
        ];
        assert_eq!(
            super::sorted_families(faces.into_iter()),
            ["DejaVu Sans Mono", "Fira Code", "hack"]
        );
        assert!(super::sorted_families(std::iter::empty()).is_empty());
    }

    #[test]
    fn transparency_is_asked_for_only_when_the_compositor_can_do_it() {
        use super::{choose_alpha_mode, CompositeAlphaMode as M};
        assert_eq!(choose_alpha_mode(&[M::Opaque]), M::Opaque);
        assert_eq!(choose_alpha_mode(&[]), M::Opaque);
        assert_eq!(
            choose_alpha_mode(&[M::Opaque, M::PostMultiplied]),
            M::PostMultiplied
        );
        assert_eq!(
            choose_alpha_mode(&[M::Opaque, M::PostMultiplied, M::PreMultiplied]),
            M::PreMultiplied,
            "premultiplied is preferred"
        );
        assert_eq!(choose_alpha_mode(&[M::Inherit]), M::Opaque);
    }

    #[test]
    fn a_premultiplied_color_is_scaled_in_encoded_space_and_a_post_multiplied_one_is_not() {
        use super::{surface_color, CompositeAlphaMode as M};
        let white = (255, 255, 255);
        // Full alpha changes nothing, in either mode.
        assert_eq!(surface_color(white, 1.0, true, M::PreMultiplied), [1.0; 3]);
        // Half alpha on a non-sRGB surface is half of the encoded value.
        let half = surface_color(white, 0.5, false, M::PreMultiplied);
        assert!(half.iter().all(|c| (c - 0.5).abs() < 1e-6), "{half:?}");
        // On an sRGB surface the encoded half is darker in linear light.
        let linear_half = surface_color(white, 0.5, true, M::PreMultiplied);
        assert!(
            linear_half[0] > 0.21 && linear_half[0] < 0.22,
            "{linear_half:?}"
        );
        // Post-multiplied: the compositor multiplies, so the color is as is.
        assert_eq!(surface_color(white, 0.5, true, M::PostMultiplied), [1.0; 3]);
        assert_eq!(
            surface_color((0, 0, 0), 0.4, true, M::PreMultiplied),
            [0.0; 3]
        );
    }

    #[test]
    fn opacity_stays_between_the_faintest_window_and_solid() {
        use super::{clamp_opacity, MIN_OPACITY};
        assert_eq!(clamp_opacity(0.8), 0.8);
        assert_eq!(clamp_opacity(0.0), MIN_OPACITY);
        assert_eq!(clamp_opacity(7.0), 1.0);
        assert_eq!(clamp_opacity(f32::NAN), 1.0);
    }

    #[test]
    fn a_bar_and_an_underline_are_thin_lines_inside_the_cell_and_a_block_is_a_glyph() {
        use super::{CursorShape, LineCursor};
        assert_eq!(CursorShape::Block.line_rect(10.0, 20.0, 9.0, 18.0), None);
        let (x, y, w, h) = CursorShape::Bar.line_rect(10.0, 20.0, 9.0, 18.0).unwrap();
        assert_eq!((x, y, h), (10.0, 20.0, 18.0));
        assert!((2.0..9.0).contains(&w), "thin: {w}");
        let (x, y, w, h) = CursorShape::Underline
            .line_rect(10.0, 20.0, 9.0, 18.0)
            .unwrap();
        assert_eq!((x, w), (10.0, 9.0));
        assert!(h >= 2.0 && y + h == 38.0, "sits on the bottom of the cell");
        // A tiny cell still gets a visible line.
        let (_, _, w, _) = CursorShape::Bar.line_rect(0.0, 0.0, 3.0, 6.0).unwrap();
        assert_eq!(w, 2.0);
    }

    #[test]
    fn the_cell_height_follows_the_scale_of_the_screen() {
        use super::metrics_for;
        let retina = metrics_for(14.0, 2.0, 1.3);
        let hd = metrics_for(14.0, 1.0, 1.3);
        assert_eq!(retina.font_size, 28.0);
        assert_eq!(hd.font_size, 14.0);
        assert!((retina.line_height - 2.0 * hd.line_height).abs() < 1e-4);
    }

    #[test]
    fn a_hand_written_line_height_cannot_break_the_layout() {
        use super::clamp_line_height;
        assert_eq!(clamp_line_height(1.3), 1.3);
        assert_eq!(clamp_line_height(0.0), 1.0);
        assert_eq!(clamp_line_height(-3.0), 1.0);
        assert_eq!(clamp_line_height(40.0), 2.0);
        assert_eq!(clamp_line_height(f32::NAN), 1.3);
        assert_eq!(clamp_line_height(f32::INFINITY), 1.3);
    }

    #[test]
    fn a_rule_is_at_least_one_pixel_and_grows_with_the_cell() {
        assert_eq!(rule_thickness(4.0), 1.0);
        assert_eq!(rule_thickness(12.0), 2.0);
        assert_eq!(rule_thickness(24.0), 4.0);
    }

    use super::srgb_to_linear;

    #[test]
    fn srgb_endpoints_are_preserved() {
        assert_eq!(srgb_to_linear(0), 0.0);
        assert!((srgb_to_linear(255) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn dark_theme_background_stays_dark_in_linear_space() {
        // #1e1e2e must not be sent as 0.118 to an sRGB surface (shows ~#61).
        assert!(srgb_to_linear(0x1e) < 0.02);
    }
}

#[cfg(test)]
mod font_tests {
    use super::resolve_font_family;

    fn only(names: &'static [&'static str]) -> impl Fn(&str) -> bool {
        move |name| names.contains(&name)
    }

    #[test]
    fn configured_family_wins_when_installed() {
        let got = resolve_font_family("Iosevka", only(&["Iosevka", "JetBrainsMono Nerd Font"]));
        assert_eq!(got.as_deref(), Some("Iosevka"));
    }

    #[test]
    fn missing_family_falls_back_to_a_nerd_font() {
        let got = resolve_font_family("Nope", only(&["JetBrainsMono NFM"]));
        assert_eq!(got.as_deref(), Some("JetBrainsMono NFM"));
    }

    #[test]
    fn generic_monospace_prefers_a_nerd_font() {
        let got = resolve_font_family("monospace", only(&["Hack Nerd Font"]));
        assert_eq!(got.as_deref(), Some("Hack Nerd Font"));
    }

    #[test]
    fn no_installed_candidate_means_generic_monospace() {
        assert_eq!(resolve_font_family("Nope", only(&[])), None);
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;

    #[test]
    fn presenting_never_waits_for_the_compositor_when_it_can_be_avoided() {
        use super::{choose_present_mode, PresentMode as P};
        assert_eq!(choose_present_mode(&[P::Fifo, P::Mailbox]), P::Mailbox);
        assert_eq!(choose_present_mode(&[P::Fifo, P::Immediate]), P::Immediate);
        assert_eq!(
            choose_present_mode(&[P::Fifo, P::Immediate, P::Mailbox]),
            P::Mailbox
        );
        assert_eq!(choose_present_mode(&[P::Fifo]), P::Fifo);
        assert_eq!(choose_present_mode(&[]), P::Fifo);
    }

    #[test]
    fn lost_and_outdated_surfaces_are_reconfigured_and_retried() {
        assert_eq!(
            recovery(&CurrentSurfaceTexture::Lost),
            Recovery::ReconfigureAndRetry
        );
        assert_eq!(
            recovery(&CurrentSurfaceTexture::Outdated),
            Recovery::ReconfigureAndRetry
        );
    }

    #[test]
    fn hidden_or_busy_surfaces_are_skipped_without_retry() {
        for status in [
            CurrentSurfaceTexture::Timeout,
            CurrentSurfaceTexture::Occluded,
            CurrentSurfaceTexture::Validation,
        ] {
            assert_eq!(recovery(&status), Recovery::Skip);
        }
    }

    #[test]
    fn retries_are_bounded() {
        assert!(should_retry(1));
        assert!(should_retry(MAX_FRAME_RETRIES));
        assert!(!should_retry(MAX_FRAME_RETRIES + 1));
        assert!(!should_retry(0));
    }

    #[test]
    fn the_margin_takes_columns_from_both_sides() {
        let size = PhysicalSize::new(800, 400);
        assert_eq!(grid_size(size, (10.0, 20.0), 0.0), (80, 20));
        assert_eq!(grid_size(size, (10.0, 20.0), 20.0), (76, 20));
        assert_eq!(
            grid_size(PhysicalSize::new(10, 10), (10.0, 20.0), 30.0).0,
            1
        );
    }

    #[test]
    fn selection_text_contrasts_with_any_fill() {
        assert_eq!(contrast_text((0x89, 0xb4, 0xfa)), (0, 0, 0));
        assert_eq!(contrast_text((0x20, 0x20, 0x40)), (0xff, 0xff, 0xff));
    }

    #[test]
    fn mixing_moves_each_channel_toward_the_target() {
        assert_eq!(mix((100, 200, 50), (0, 0, 0), 0.0), (100, 200, 50));
        assert_eq!(mix((100, 200, 50), (0, 0, 0), 1.0), (0, 0, 0));
        assert_eq!(mix((100, 200, 50), (0, 0, 0), 0.5), (50, 100, 25));
        assert_eq!(mix((0, 0, 0), (255, 255, 255), 0.5), (128, 128, 128));
    }

    #[test]
    fn an_active_background_is_darker_than_the_window_in_every_channel() {
        let bg = (0x1e, 0x1e, 0x2e);
        let dark = mix(bg, (0, 0, 0), ACTIVE_DARKEN);
        assert!(dark.0 < bg.0 && dark.1 < bg.1 && dark.2 < bg.2);
    }
}
