//! Rain or snow particles around the camera (US-30): one instanced draw of
//! at most [`MAX_RAIN`] / [`MAX_SNOW`] quads (`precip.wgsl`), no buffer of
//! its own, nothing allocated per frame. Kind, count, fade and wind travel
//! in the frame uniforms (`weather`, `wind`).

use std::borrow::Cow;

const PRECIP_WGSL: &str = include_str!("precip.wgsl");
/// Budget of streaks at full rain, and of flakes at full snow.
pub const MAX_RAIN: u32 = 6_000;
pub const MAX_SNOW: u32 = 4_000;

pub struct PrecipGpu {
    pipeline: wgpu::RenderPipeline,
    /// Instances drawn this frame (0: no draw).
    pub count: u32,
}

impl PrecipGpu {
    pub fn new(
        device: &wgpu::Device,
        frame_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        terrain_wgsl: &str,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("precip"),
            source: wgpu::ShaderSource::Wgsl(Cow::Owned(format!("{terrain_wgsl}\n{PRECIP_WGSL}"))),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("precip"),
            bind_group_layouts: &[Some(frame_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("precip"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_precip"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_precip"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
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
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, count: 0 }
    }

    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.draw(0..6, 0..self.count);
    }
}
