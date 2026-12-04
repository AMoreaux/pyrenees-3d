//! Sun shadow map on the GPU (US-18): one depth texture seen from the sun,
//! drawn from the surface of the drawn terrain tiles (no skirts), and only
//! again when the sun direction or the drawn tiles change.
//!
//! `Depth24Plus` is renderable and, with a comparison sampler, sampleable
//! with hardware 2×2 filtering on WebGL2. The terrain shader adds a
//! slope-scaled bias and a normal offset, and filters with 9 (or 4) taps.

use glam::Vec3;
use pyren3d_terrain::{GpuClass, TileId};

use crate::gpu::GpuMesh;
use crate::shadow_fit::{fit_light, LightFit};

const SHADER: &str = include_str!("shadow.wgsl");
pub const SHADOW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

/// What the GPU can afford.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShadowQuality {
    /// No shadow map, no procedural detail (software renderers, or after the
    /// frame-time guard gave up).
    Off,
    /// 1024², 4 taps.
    Reduced,
    /// 2048², 9 taps.
    Full,
}

impl ShadowQuality {
    pub fn for_class(class: GpuClass) -> Self {
        match class {
            GpuClass::Software => ShadowQuality::Off,
            GpuClass::Integrated => ShadowQuality::Reduced,
            GpuClass::Unknown | GpuClass::Discrete => ShadowQuality::Full,
        }
    }

    pub fn size(self) -> u32 {
        match self {
            ShadowQuality::Off => 0,
            ShadowQuality::Reduced => 1024,
            ShadowQuality::Full => 2048,
        }
    }

    /// One step cheaper, for the frame-time guard.
    pub fn lower(self) -> Self {
        match self {
            ShadowQuality::Full => ShadowQuality::Reduced,
            _ => ShadowQuality::Off,
        }
    }
}

#[derive(Clone, PartialEq)]
struct Signature {
    sun: [u32; 3],
    tiles: Vec<(TileId, u64)>,
}

pub struct ShadowMap {
    pub quality: ShadowQuality,
    view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    signature: Option<Signature>,
    pub fit: Option<LightFit>,
    /// Shadow maps drawn since start, for `pyren3dSunInfo`.
    pub recomputes: u32,
}

impl ShadowMap {
    pub fn new(device: &wgpu::Device, quality: ShadowQuality) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(SHADER)),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow-light"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shadow-light"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow-light"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<pyren3d_terrain::TerrainVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 0,
                        shader_location: 0,
                    }],
                })],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: SHADOW_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        Self {
            quality,
            view: depth_texture(device, quality.size()),
            sampler,
            pipeline,
            uniform,
            bind_group,
            signature: None,
            fit: None,
            recomputes: 0,
        }
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Changes the map size. The caller rebuilds the bind group that samples
    /// the map.
    pub fn set_quality(&mut self, device: &wgpu::Device, quality: ShadowQuality) {
        if quality == self.quality {
            return;
        }
        self.quality = quality;
        self.view = depth_texture(device, quality.size());
        self.signature = None;
        self.fit = None;
    }

    /// Whether the map in the texture matches this frame's light.
    pub fn ready(&self) -> bool {
        self.quality != ShadowQuality::Off && self.fit.is_some()
    }

    /// Draws the map into `encoder` when the sun or the drawn tiles changed.
    /// `casts` is false when the sun is under the horizon: nothing is drawn
    /// and the shader skips the map.
    pub fn update(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        sun: [f32; 3],
        casts: bool,
        meshes: &[(TileId, &GpuMesh)],
    ) {
        if self.quality == ShadowQuality::Off || !casts {
            self.signature = None;
            self.fit = None;
            return;
        }
        let signature = Signature {
            sun: sun.map(f32::to_bits),
            tiles: meshes.iter().map(|(id, mesh)| (*id, mesh.serial)).collect(),
        };
        if self.signature.as_ref() == Some(&signature) {
            return;
        }
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        for (_, mesh) in meshes {
            if mesh.surface_count == 0 {
                continue;
            }
            lo = lo.min(Vec3::from(mesh.lo));
            hi = hi.max(Vec3::from(mesh.hi));
        }
        if !lo.is_finite() || !hi.is_finite() {
            return;
        }
        let fit = fit_light(Vec3::from(sun), lo, hi, self.quality.size());
        queue.write_buffer(
            &self.uniform,
            0,
            bytemuck::cast_slice(&fit.view_proj.to_cols_array()),
        );
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            for (_, mesh) in meshes {
                if mesh.surface_count == 0 {
                    continue;
                }
                pass.set_vertex_buffer(0, mesh.vertex.slice(..));
                pass.set_index_buffer(mesh.index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.surface_count, 0, 0..1);
            }
        }
        self.signature = Some(signature);
        self.fit = Some(fit);
        self.recomputes += 1;
    }
}

/// The map, or a 1×1 placeholder when shadows are off (the bind group still
/// needs a depth texture; the shader does not read it).
fn depth_texture(device: &wgpu::Device, size: u32) -> wgpu::TextureView {
    let size = size.max(1);
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow-map"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SHADOW_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// Surface triangles of a terrain mesh come first; the skirts follow. The
/// grid has `s²` vertices and the four skirts add `4s`, so `s + 2 =
/// √(vertices + 4)`. Returns the index count of the surface only.
pub fn surface_index_count(vertex_count: usize, indices: &[u32]) -> u32 {
    let root = ((vertex_count + 4) as f64).sqrt().round() as usize;
    if root < 3 || root * root != vertex_count + 4 {
        return indices.len() as u32;
    }
    let grid = ((root - 2) * (root - 2)) as u32;
    let first_skirt = indices
        .chunks(3)
        .position(|tri| tri.iter().any(|&i| i >= grid))
        .map_or(indices.len(), |tri| tri * 3);
    first_skirt as u32
}
