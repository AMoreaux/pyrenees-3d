//! Other players far away (US-24): tinted impostors and their contact
//! blobs, all in one instanced draw (`others.wgsl`). The full meshes of the
//! 2 nearest players are drawn by `runner_gpu` with the runner's meshes.

use std::borrow::Cow;

const OTHERS_WGSL: &str = include_str!("others.wgsl");
/// Impostors at most (8 broadcasters, with room for the leaving ones).
pub const MAX_IMPOSTORS: usize = 16;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Impostor {
    /// Feet (east, up, north) and the figure's height, m.
    pub feet: [f32; 4],
    /// Linear outfit colour and opacity.
    pub colour: [f32; 4],
    /// Heading (rad), desaturation, pose (0 or 1), unused.
    pub extra: [f32; 4],
}

pub struct ImpostorGpu {
    pipeline: wgpu::RenderPipeline,
    instances: wgpu::Buffer,
    count: u32,
}

impl ImpostorGpu {
    pub fn new(
        device: &wgpu::Device,
        frame_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        terrain_wgsl: &str,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("others"),
            source: wgpu::ShaderSource::Wgsl(Cow::Owned(format!("{terrain_wgsl}\n{OTHERS_WGSL}"))),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("others"),
            bind_group_layouts: &[Some(frame_layout)],
            immediate_size: 0,
        });
        let attributes = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 16,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 32,
                shader_location: 2,
            },
        ];
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Impostor>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &attributes,
        })];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("others"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_other"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_other"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("others-instances"),
            size: (MAX_IMPOSTORS * std::mem::size_of::<Impostor>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            instances,
            count: 0,
        }
    }

    /// This frame's impostors (at most [`MAX_IMPOSTORS`]).
    pub fn set(&mut self, queue: &wgpu::Queue, impostors: &[Impostor]) {
        let n = impostors.len().min(MAX_IMPOSTORS);
        if n > 0 {
            queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&impostors[..n]));
        }
        self.count = n as u32;
    }

    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        pass.draw(0..12, 0..self.count);
    }
}
