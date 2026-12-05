//! The Trail runner on the GPU (US-22): a skinned mesh drawn in the main
//! pass (LOD0) and its sun shadow (LOD1) flattened onto the ground under
//! it. Joint matrices live in one uniform buffer (2 KB for 32 joints, well
//! under WebGL2's 16 KB `max_uniform_buffer_binding_size`).

use std::borrow::Cow;

use pyren3d_terrain::trail_mode::glb::GlbMesh;
use pyren3d_terrain::trail_mode::skeleton::Zone;
use wgpu::util::DeviceExt;

const RUNNER_WGSL: &str = include_str!("runner.wgsl");
/// Joint slots in the uniform (the asset has 25).
pub const MAX_JOINTS: usize = 32;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RunnerVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub joints: [u8; 4],
    pub weights: [f32; 4],
    pub zone: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RunnerUniform {
    pub model: [f32; 16],
    pub tee: [f32; 4],
    pub params: [f32; 4],
    pub plane: [f32; 4],
    pub joints: [[f32; 16]; MAX_JOINTS],
}

struct MeshBuffers {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    count: u32,
}

pub struct RunnerGpu {
    pipeline: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    empty: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    lod0: Option<MeshBuffers>,
    lod1: Option<MeshBuffers>,
    /// Draw this frame.
    pub visible: bool,
    /// Draw the shadow this frame.
    pub shadow_on: bool,
}

pub fn vertices(mesh: &GlbMesh, zones: &[Zone]) -> Vec<RunnerVertex> {
    (0..mesh.positions.len())
        .map(|i| RunnerVertex {
            position: mesh.positions[i],
            normal: mesh.normals[i],
            joints: mesh.joints[i],
            weights: mesh.weights[i],
            zone: zones.get(i).map_or(0.0, |z| *z as u8 as f32),
        })
        .collect()
}

impl RunnerGpu {
    pub fn new(
        device: &wgpu::Device,
        frame_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        terrain_wgsl: &str,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("runner"),
            source: wgpu::ShaderSource::Wgsl(Cow::Owned(format!("{terrain_wgsl}\n{RUNNER_WGSL}"))),
        });
        let empty_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("runner-empty"),
            entries: &[],
        });
        let empty = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("runner-empty"),
            layout: &empty_layout,
            entries: &[],
        });
        let layout_entry = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("runner"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("runner-uniform"),
            size: std::mem::size_of::<RunnerUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("runner"),
            layout: &layout_entry,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("runner"),
            bind_group_layouts: &[Some(frame_layout), Some(&empty_layout), Some(&layout_entry)],
            immediate_size: 0,
        });
        let attributes = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 12,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint8x4,
                offset: 24,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 28,
                shader_location: 3,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 44,
                shader_location: 4,
            },
        ];
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<RunnerVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        })];
        let make = |label: &str, vs: &str, fs: &str, blend: Option<wgpu::BlendState>, bias: i32| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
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
                    bias: wgpu::DepthBiasState {
                        constant: bias,
                        slope_scale: if bias != 0 { -1.0 } else { 0.0 },
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make("runner", "vs_runner", "fs_runner", None, 0);
        let shadow = make(
            "runner-shadow",
            "vs_runner_shadow",
            "fs_runner_shadow",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            -4,
        );
        Self {
            pipeline,
            shadow,
            empty,
            uniform,
            bind,
            lod0: None,
            lod1: None,
            visible: false,
            shadow_on: false,
        }
    }

    pub fn loaded(&self) -> bool {
        self.lod0.is_some()
    }

    /// Uploads the two meshes once the asset is parsed.
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        lod0: (&[RunnerVertex], &[u32]),
        lod1: (&[RunnerVertex], &[u32]),
    ) {
        let make = |(v, i): (&[RunnerVertex], &[u32])| MeshBuffers {
            vertex: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("runner-vertices"),
                contents: bytemuck::cast_slice(v),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            index: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("runner-indices"),
                contents: bytemuck::cast_slice(i),
                usage: wgpu::BufferUsages::INDEX,
            }),
            count: i.len() as u32,
        };
        self.lod0 = Some(make(lod0));
        self.lod1 = Some(make(lod1));
    }

    pub fn write(&self, queue: &wgpu::Queue, uniform: &RunnerUniform) {
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(uniform));
    }

    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if !self.visible {
            return;
        }
        let Some(lod0) = &self.lod0 else {
            return;
        };
        pass.set_bind_group(1, &self.empty, &[]);
        pass.set_bind_group(2, &self.bind, &[]);
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, lod0.vertex.slice(..));
        pass.set_index_buffer(lod0.index.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..lod0.count, 0, 0..1);
        if let (true, Some(lod1)) = (self.shadow_on, &self.lod1) {
            pass.set_pipeline(&self.shadow);
            pass.set_vertex_buffer(0, lod1.vertex.slice(..));
            pass.set_index_buffer(lod1.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..lod1.count, 0, 0..1);
        }
    }
}
