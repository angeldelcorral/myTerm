//! Solid rectangles drawn under the text: the fill behind the active tab.
//!
//! The text pipeline only draws glyphs, so a background needs its own small
//! pipeline. Rectangles are rebuilt every frame into one vertex buffer.

use wgpu::{
    BlendState, Buffer, BufferDescriptor, BufferUsages, ColorTargetState, ColorWrites, Device,
    FragmentState, MultisampleState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    PrimitiveState, Queue, RenderPass, RenderPipeline, RenderPipelineDescriptor,
    ShaderModuleDescriptor, ShaderSource, TextureFormat, VertexAttribute, VertexBufferLayout,
    VertexFormat, VertexState, VertexStepMode,
};

/// Most rectangles drawn in one frame; any further ones are dropped.
/// Rectangles one frame can hold: a busy full-screen program fills hundreds.
const MAX_RECTS: usize = 4096;
const VERTICES_PER_RECT: usize = 6;
/// Two position floats and four color floats.
const FLOATS_PER_VERTEX: usize = 6;
const VERTEX_BYTES: usize = FLOATS_PER_VERTEX * 4;

const SHADER: &str = "
struct In {
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
};
struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};
@vertex
fn vs_main(v: In) -> Out {
    var o: Out;
    o.pos = vec4<f32>(v.pos, 0.0, 1.0);
    o.color = v.color;
    return o;
}
@fragment
fn fs_main(i: Out) -> @location(0) vec4<f32> {
    return i.color;
}
";

/// A rectangle in window pixels with a linear-light color.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub color: [f32; 3],
    /// Written as is to the surface: with a premultiplied alpha mode the
    /// color must already be multiplied by it.
    pub alpha: f32,
}

/// The six vertices (two triangles) of `rect` in clip space, for a window
/// `window` pixels wide and high. Pixel `(0, 0)` is the top-left corner.
fn vertices(rect: Rect, window: (f32, f32)) -> [[f32; FLOATS_PER_VERTEX]; VERTICES_PER_RECT] {
    let x = |px: f32| px / window.0 * 2.0 - 1.0;
    let y = |px: f32| 1.0 - px / window.1 * 2.0;
    let (l, r) = (x(rect.left), x(rect.left + rect.width));
    let (t, b) = (y(rect.top), y(rect.top + rect.height));
    let [cr, cg, cb] = rect.color;
    let a = rect.alpha;
    let v = |px: f32, py: f32| [px, py, cr, cg, cb, a];
    [v(l, t), v(r, t), v(l, b), v(l, b), v(r, t), v(r, b)]
}

/// The pipeline and its vertex buffer.
pub struct Quads {
    pipeline: RenderPipeline,
    buffer: Buffer,
    /// Vertices written for the current frame.
    count: u32,
}

impl Quads {
    pub fn new(device: &Device, format: TextureFormat) -> Self {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("myterm quads"),
            source: ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor::default());
        let attributes = [
            VertexAttribute {
                format: VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            },
            VertexAttribute {
                format: VertexFormat::Float32x4,
                offset: 8,
                shader_location: 1,
            },
        ];
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("myterm quads"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: VERTEX_BYTES as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::REPLACE),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            cache: None,
            multiview_mask: None,
        });
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("myterm quad vertices"),
            size: (MAX_RECTS * VERTICES_PER_RECT * VERTEX_BYTES) as u64,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            buffer,
            count: 0,
        }
    }

    /// Upload the rectangles for this frame.
    pub fn prepare(&mut self, queue: &Queue, rects: &[Rect], window: (f32, f32)) {
        let mut bytes = Vec::with_capacity(rects.len().min(MAX_RECTS) * 6 * VERTEX_BYTES);
        for rect in rects.iter().take(MAX_RECTS) {
            for vertex in vertices(*rect, window) {
                for value in vertex {
                    bytes.extend_from_slice(&value.to_ne_bytes());
                }
            }
        }
        self.count = (bytes.len() / VERTEX_BYTES) as u32;
        if !bytes.is_empty() {
            queue.write_buffer(&self.buffer, 0, &bytes);
        }
    }

    /// Draw the rectangles uploaded by [`Quads::prepare`].
    pub fn draw(&self, pass: &mut RenderPass<'_>) {
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..self.count, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [f32; 3] = [1.0, 0.0, 0.0];

    fn rect(left: f32, top: f32, width: f32, height: f32) -> Rect {
        Rect {
            left,
            top,
            width,
            height,
            color: RED,
            alpha: 1.0,
        }
    }

    #[test]
    fn every_vertex_carries_the_rectangles_alpha() {
        let mut r = rect(0.0, 0.0, 10.0, 10.0);
        r.alpha = 0.25;
        assert!(vertices(r, (10.0, 10.0)).iter().all(|v| v[5] == 0.25));
        assert!(vertices(rect(0.0, 0.0, 10.0, 10.0), (10.0, 10.0))
            .iter()
            .all(|v| v[5] == 1.0));
    }

    #[test]
    fn the_whole_window_covers_clip_space() {
        let v = vertices(rect(0.0, 0.0, 100.0, 50.0), (100.0, 50.0));
        let xs: Vec<f32> = v.iter().map(|p| p[0]).collect();
        let ys: Vec<f32> = v.iter().map(|p| p[1]).collect();
        assert_eq!(xs.iter().cloned().fold(f32::MAX, f32::min), -1.0);
        assert_eq!(xs.iter().cloned().fold(f32::MIN, f32::max), 1.0);
        assert_eq!(ys.iter().cloned().fold(f32::MAX, f32::min), -1.0);
        assert_eq!(ys.iter().cloned().fold(f32::MIN, f32::max), 1.0);
    }

    #[test]
    fn pixel_rows_count_downward_and_clip_rows_count_upward() {
        // The top-left pixel of the window is the top-left of clip space.
        let v = vertices(rect(0.0, 0.0, 10.0, 10.0), (100.0, 100.0));
        assert_eq!((v[0][0], v[0][1]), (-1.0, 1.0));
        // A rectangle half way down starts at clip y = 0.
        let v = vertices(rect(0.0, 50.0, 10.0, 10.0), (100.0, 100.0));
        assert_eq!(v[0][1], 0.0);
        assert!(v[2][1] < v[0][1], "its bottom edge is lower on screen");
    }

    #[test]
    fn two_triangles_share_the_diagonal_and_carry_the_color() {
        let v = vertices(rect(10.0, 10.0, 20.0, 20.0), (100.0, 100.0));
        assert_eq!(v.len(), 6);
        assert_eq!(&v[2][..2], &v[3][..2], "both triangles use the bottom-left");
        assert_eq!(&v[1][..2], &v[4][..2], "and the top-right");
        assert!(v.iter().all(|p| p[2..] == [1.0, 0.0, 0.0, 1.0]));
    }
}
