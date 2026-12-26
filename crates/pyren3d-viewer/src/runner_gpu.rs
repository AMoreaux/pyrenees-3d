//! The Trail runner on the GPU (US-22): a skinned mesh drawn in the main
//! pass (LOD0) and its sun shadow (LOD1) flattened onto the ground under
//! it. Joint matrices live in one uniform buffer (4 KiB for 64 joints).
//!
//! US-24: the same meshes also draw up to [`OTHER_SLOTS`] other players
//! (each with its own uniform: pose, outfit colour, fade), LOD0 with its
//! LOD1 shadow under 25 m, LOD1 alone beyond.

use std::borrow::Cow;

use pyren3d_terrain::trail_mode::glb::GlbMesh;
use wgpu::util::DeviceExt;

const RUNNER_WGSL: &str = include_str!("runner.wgsl");
/// Joint slots in the uniform (the asset has 25).
pub const MAX_JOINTS: usize = crate::outfit::JOINTS;
/// Full meshes of other players (US-24: 2 at most).
pub const OTHER_SLOTS: usize = 2;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RunnerVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub joints: [u8; 4],
    pub weights: [f32; 4],
    /// Linear colour. Positive alpha selects the jersey, negative the scalp.
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RunnerUniform {
    pub model: [f32; 16],
    pub tee: [f32; 4],
    pub params: [f32; 4],
    pub plane: [f32; 4],
    pub snow: [f32; 4],
    pub garment: [[f32; 4]; 3],
    pub joints: [[f32; 16]; MAX_JOINTS],
}

struct MeshBuffers {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    count: u32,
}

/// One other player drawn with the runner meshes (US-24).
pub struct OtherSlot {
    look: crate::outfit::Outfit,
    dressed: Option<MeshBuffers>,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    pub visible: bool,
    /// LOD0 (with the LOD1 shadow when `shadow_on`), else LOD1.
    pub lod0: bool,
    pub shadow_on: bool,
}

pub struct RunnerGpu {
    pipeline: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    empty: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    local: Option<MeshBuffers>,
    lod0: Option<MeshBuffers>,
    lod1: Option<MeshBuffers>,
    /// Draw this frame.
    pub visible: bool,
    /// Draw the shadow this frame.
    pub shadow_on: bool,
    /// Other players (US-24).
    pub others: Vec<OtherSlot>,
}

pub fn vertices(mesh: &GlbMesh) -> Vec<RunnerVertex> {
    (0..mesh.positions.len())
        .map(|i| RunnerVertex {
            position: mesh.positions[i],
            normal: mesh.normals[i],
            joints: mesh.joints[i],
            weights: mesh.weights[i],
            color: mesh.colors[i],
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
        let others = (0..OTHER_SLOTS)
            .map(|_| {
                let uniform = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("other-runner-uniform"),
                    size: std::mem::size_of::<RunnerUniform>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("other-runner"),
                    layout: &layout_entry,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform.as_entire_binding(),
                    }],
                });
                OtherSlot {
                    look: crate::outfit::Outfit::default(),
                    dressed: None,
                    uniform,
                    bind,
                    visible: false,
                    lod0: false,
                    shadow_on: false,
                }
            })
            .collect();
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
                format: wgpu::VertexFormat::Float32x4,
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
            local: None,
            lod0: None,
            lod1: None,
            visible: false,
            shadow_on: false,
            others,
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
        self.local = None;
        self.lod0 = Some(Self::buffers(device, lod0));
        self.lod1 = Some(Self::buffers(device, lod1));
    }

    pub fn dress(&mut self, device: &wgpu::Device, mesh: &GlbMesh) {
        self.local = Some(Self::buffers(device, (&vertices(mesh), &mesh.indices)));
    }

    pub fn dress_other(
        &mut self,
        device: &wgpu::Device,
        slot: usize,
        wardrobe: &mut crate::outfit::Wardrobe,
        look: Option<crate::outfit::Outfit>,
        joints: &mut [[f32; 16]; MAX_JOINTS],
    ) {
        let other = &mut self.others[slot];
        if let Some(look) = look {
            if let Some(mesh) = wardrobe.for_slot(&mut other.look, look, joints) {
                other.dressed = Some(Self::buffers(device, (&vertices(&mesh), &mesh.indices)));
            }
        } else {
            other.dressed = None;
            other.look = crate::outfit::Outfit::default();
        }
    }

    fn buffers(device: &wgpu::Device, (v, i): (&[RunnerVertex], &[u32])) -> MeshBuffers {
        MeshBuffers {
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
        }
    }

    pub fn write(&self, queue: &wgpu::Queue, uniform: &RunnerUniform) {
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(uniform));
    }

    /// This frame's pose of another player in slot `slot` (US-24).
    pub fn write_other(&self, queue: &wgpu::Queue, slot: usize, uniform: &RunnerUniform) {
        if let Some(other) = self.others.get(slot) {
            queue.write_buffer(&other.uniform, 0, bytemuck::bytes_of(uniform));
        }
    }

    fn draw_mesh<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        bind: &'a wgpu::BindGroup,
        mesh: &'a MeshBuffers,
        shadow: bool,
    ) {
        pass.set_bind_group(2, bind, &[]);
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, mesh.vertex.slice(..));
        pass.set_index_buffer(mesh.index.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..mesh.count, 0, 0..1);
        if let (true, Some(lod1)) = (shadow, &self.lod1) {
            pass.set_pipeline(&self.shadow);
            pass.set_vertex_buffer(0, lod1.vertex.slice(..));
            pass.set_index_buffer(lod1.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..lod1.count, 0, 0..1);
        }
    }

    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let (Some(lod0), Some(lod1)) = (&self.lod0, &self.lod1) else {
            return;
        };
        if !self.visible && !self.others.iter().any(|o| o.visible) {
            return;
        }
        pass.set_bind_group(1, &self.empty, &[]);
        if self.visible {
            self.draw_mesh(
                pass,
                &self.bind,
                self.local.as_ref().unwrap_or(lod0),
                self.shadow_on,
            );
        }
        for other in self.others.iter().filter(|o| o.visible) {
            let mesh = other
                .dressed
                .as_ref()
                .unwrap_or(if other.lod0 { lod0 } else { lod1 });
            self.draw_mesh(pass, &other.bind, mesh, other.lod0 && other.shadow_on);
        }
    }
}
