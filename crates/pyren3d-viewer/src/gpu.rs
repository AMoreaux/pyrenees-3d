//! Terrain mesh and the two WebGL2 pipelines (sky, then the heightfield).

use glam::Vec3;
use pyren3d_dem::{HeightGrid, LocalFrame};
use wgpu::util::DeviceExt;

const SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    sun: vec4<f32>,
    selected: vec4<f32>,
    camera: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    return vec4<f32>(pos[i], 0.999, 1.0);
}

@fragment
fn fs_sky(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let t = clamp(frag.y / u.camera.w, 0.0, 1.0);
    let zenith = vec3<f32>(0.227, 0.353, 0.549);
    let horizon = vec3<f32>(0.914, 0.827, 0.722);
    let sky = mix(horizon, zenith, smoothstep(0.0, 1.0, t));
    return vec4<f32>(sky, 1.0);
}

@vertex
fn vs_terrain(
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
) -> VsOut {
    var out: VsOut;
    out.clip = u.view_proj * vec4<f32>(pos, 1.0);
    out.world = pos;
    out.normal = normal;
    return out;
}

fn lit(color: vec3<f32>, shade: vec3<f32>, ndotl: f32) -> vec3<f32> {
    return mix(shade, color, 0.38 + 0.62 * ndotl);
}

@fragment
fn fs_terrain(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let h = in.world.y;
    let slope = acos(clamp(n.y, 0.0, 1.0)) * 57.2958;
    let ndotl = clamp(dot(n, normalize(u.sun.xyz)), 0.0, 1.0);

    let forest = vec3<f32>(0.184, 0.290, 0.227);
    let meadow = vec3<f32>(0.490, 0.541, 0.353);
    let scree = vec3<f32>(0.549, 0.529, 0.490);
    let rock = vec3<f32>(0.639, 0.620, 0.580);
    let rock_shade = vec3<f32>(0.369, 0.373, 0.400);
    let snow = vec3<f32>(0.957, 0.969, 0.980);
    let snow_shade = vec3<f32>(0.725, 0.796, 0.878);

    var col = lit(rock, rock_shade, ndotl);
    let meadow_w = smoothstep(1700.0, 1900.0, h)
        * (1.0 - smoothstep(2450.0, 2650.0, h))
        * (1.0 - smoothstep(32.0, 45.0, slope));
    let forest_w = (1.0 - smoothstep(2000.0, 2250.0, h))
        * (1.0 - smoothstep(30.0, 42.0, slope));
    let scree_w = smoothstep(2500.0, 2800.0, h) * smoothstep(26.0, 40.0, slope);
    col = mix(col, lit(meadow, rock_shade, ndotl), clamp(meadow_w, 0.0, 1.0));
    col = mix(col, lit(forest, rock_shade, ndotl), clamp(forest_w, 0.0, 1.0));
    col = mix(col, lit(scree, rock_shade, ndotl), clamp(scree_w * 0.9, 0.0, 1.0));

    // Snow sits lower on north faces (normal.z points north).
    let snow_line = 2850.0 - max(n.z, 0.0) * 250.0;
    let snow_w = smoothstep(snow_line - 120.0, snow_line + 80.0, h)
        * (1.0 - smoothstep(38.0, 58.0, slope));
    col = mix(col, lit(snow, snow_shade, ndotl), clamp(snow_w, 0.0, 1.0));

    let dx = in.world.x - u.selected.x;
    let dz = in.world.z - u.selected.y;
    let ring = (1.0 - smoothstep(6.0, 16.0, abs(sqrt(dx * dx + dz * dz) - u.selected.z)))
        * u.selected.w;
    col = mix(col, vec3<f32>(1.0, 0.478, 0.239), clamp(ring, 0.0, 1.0));

    let dist = distance(in.world, u.camera.xyz);
    let fog = 1.0 - exp(-dist * 0.000045);
    let haze = vec3<f32>(0.914, 0.827, 0.722);
    col = mix(col, haze, clamp(fog, 0.0, 0.82));
    return vec4<f32>(col, 1.0);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 3],
    normal: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    pub view_proj: [[f32; 4]; 4],
    pub sun: [f32; 4],
    pub selected: [f32; 4],
    pub camera: [f32; 4],
}

struct Chunk {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    count: u32,
}

pub struct Gpu {
    pub surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    depth: wgpu::TextureView,
    uniform_buf: wgpu::Buffer,
    bind: wgpu::BindGroup,
    sky: wgpu::RenderPipeline,
    terrain: wgpu::RenderPipeline,
    chunks: Vec<Chunk>,
}

impl Gpu {
    pub fn new(
        surface: wgpu::Surface<'static>,
        adapter: wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        width: u32,
        height: u32,
        grid: &HeightGrid,
        frame: &LocalFrame,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("terrain"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame"),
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
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let depth = depth_view(&device, config.width, config.height);
        let sky = pipeline(
            &device,
            &layout,
            &shader,
            "vs_sky",
            "fs_sky",
            format,
            false,
            &[],
        );
        let terrain = pipeline(
            &device,
            &layout,
            &shader,
            "vs_terrain",
            "fs_terrain",
            format,
            true,
            &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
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
                ],
            }],
        );
        let chunks = build_chunks(&device, grid, frame);
        Self {
            surface,
            device,
            queue,
            config,
            depth,
            uniform_buf,
            bind,
            sky,
            terrain,
            chunks,
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.device, &self.config);
        self.depth = depth_view(&self.device, self.config.width, self.config.height);
    }

    pub fn draw(&mut self, uniforms: &Uniforms) {
        self.queue
            .write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(uniforms));
        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost) | Err(wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            Err(_) => return,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sky"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.914,
                            g: 0.827,
                            b: 0.722,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.sky);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("terrain"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.terrain);
            pass.set_bind_group(0, &self.bind, &[]);
            for chunk in &self.chunks {
                pass.set_vertex_buffer(0, chunk.vertex.slice(..));
                pass.set_index_buffer(chunk.index.slice(..), wgpu::IndexFormat::Uint16);
                pass.draw_indexed(0..chunk.count, 0, 0..1);
            }
        }
        self.queue.submit(Some(encoder.finish()));
        frame.present();
    }
}

fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    vs: &str,
    fs: &str,
    format: wgpu::TextureFormat,
    depth: bool,
    buffers: &[wgpu::VertexBufferLayout],
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fs),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vs),
            buffers,
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: depth.then_some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth24Plus,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth24Plus,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// Every source post becomes a vertex. Chunks stay under the u16 index limit.
fn build_chunks(device: &wgpu::Device, grid: &HeightGrid, frame: &LocalFrame) -> Vec<Chunk> {
    let cell = 64u32;
    let mut chunks = Vec::new();
    let mut row0 = 0u32;
    while row0 + 1 < grid.height {
        let rows = (grid.height - 1 - row0).min(cell);
        let mut col0 = 0u32;
        while col0 + 1 < grid.width {
            let cols = (grid.width - 1 - col0).min(cell);
            let mut vertices = Vec::with_capacity(((rows + 1) * (cols + 1)) as usize);
            for r in 0..=rows {
                for c in 0..=cols {
                    vertices.push(vertex_at(grid, frame, col0 + c, row0 + r));
                }
            }
            let mut indices = Vec::with_capacity((rows * cols * 6) as usize);
            let stride = cols + 1;
            for r in 0..rows {
                for c in 0..cols {
                    let v00 = (r * stride + c) as u16;
                    let v10 = v00 + 1;
                    let v01 = v00 + stride as u16;
                    let v11 = v01 + 1;
                    indices.extend_from_slice(&[v00, v10, v01, v10, v11, v01]);
                }
            }
            let count = indices.len() as u32;
            let vertex = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vertices"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let index = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("indices"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            });
            chunks.push(Chunk {
                vertex,
                index,
                count,
            });
            col0 += cols;
        }
        row0 += rows;
    }
    chunks
}

fn vertex_at(grid: &HeightGrid, frame: &LocalFrame, col: u32, row: u32) -> Vertex {
    let lon = grid.lon0 + f64::from(col) * grid.dlon;
    let lat = grid.lat0 - f64::from(row) * grid.dlat;
    let h = grid.at(row as i32, col as i32);
    let p = frame.enu(lon, lat, f64::from(h));
    let east = enu_at(grid, frame, col as i32 + 1, row as i32)
        - enu_at(grid, frame, col as i32 - 1, row as i32);
    let north = enu_at(grid, frame, col as i32, row as i32 - 1)
        - enu_at(grid, frame, col as i32, row as i32 + 1);
    let normal = north.cross(east).normalize_or_zero();
    let normal = if normal.length_squared() < 1e-8 {
        Vec3::Y
    } else {
        normal
    };
    Vertex {
        pos: [p.x as f32, p.y as f32, p.z as f32],
        normal: normal.to_array(),
    }
}

fn enu_at(grid: &HeightGrid, frame: &LocalFrame, col: i32, row: i32) -> Vec3 {
    let col = col.clamp(0, grid.width as i32 - 1);
    let row = row.clamp(0, grid.height as i32 - 1);
    let lon = grid.lon0 + f64::from(col) * grid.dlon;
    let lat = grid.lat0 - f64::from(row) * grid.dlat;
    let p = frame.enu(lon, lat, f64::from(grid.at(row, col)));
    Vec3::new(p.x as f32, p.y as f32, p.z as f32)
}
