//! WebGL2 device, terrain pipeline, and one draw of the selected tiles, then
//! the OSM trails (US-19, `trails_gpu`) and the imported tracks as
//! screen-space ribbons.

use std::borrow::Cow;
use std::cell::Cell;

use glam::Mat4;
use pyren3d_terrain::{
    classify_renderer, light_for, GpuClass, Lighting, RibbonVertex, SunPreset, TerrainMesh, TileId,
    TrailSegment,
};
use wgpu::util::DeviceExt;

use crate::ortho_gpu::{self, OrthoFrame, OrthoGpu};
use crate::others_gpu::{Impostor, ImpostorGpu};
use crate::precip_gpu::PrecipGpu;
use crate::runner_gpu::{RunnerGpu, RunnerUniform, RunnerVertex};
use crate::shadow::{self, ShadowMap, ShadowQuality};
use crate::trails_gpu::TrailsGpu;
use crate::vegetation_gpu::{DrawCall, VegInstance, VegetationGpu};

const SHADER: &str = include_str!("shader.wgsl");

/// The terrain shader with the understory constants of US-21 in front.
fn terrain_source() -> String {
    use pyren3d_terrain::vegetation::photo::PNOA_THRESHOLDS as T;
    use pyren3d_terrain::vegetation::spec::{UNDERSTORY_DARKEN, UNDERSTORY_SATURATION};
    format!(
        "const UNDERSTORY_DARKEN: f32 = {UNDERSTORY_DARKEN:.4};\n\
         const UNDERSTORY_SATURATION: f32 = {UNDERSTORY_SATURATION:.4};\n\
         const CANOPY_MIN_EXCESS_GREEN: f32 = {:.4};\n\
         const CANOPY_MAX_LUMA: f32 = {:.4};\n\
         const CANOPY_MIN_LUMA: f32 = {:.4};\n\
         {SHADER}",
        T.veg_min_excess_green, T.canopy_max_luma, T.shadow_max_luma,
    )
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniforms {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    sun_dir: [f32; 4],
    /// x time in seconds (the selected track's halo pulses), y and z
    /// drawing-buffer size in pixels, w device pixel ratio.
    params: [f32; 4],
    /// x east, z north, radius metres, 1 when a summit is selected.
    selected: [f32; 4],
    /// x orthophoto share, y procedural detail on, z wide shadow filter,
    /// w wet ground H (US-35).
    pad1: [f32; 4],
    /// Sky gradient and haze colours of the time of day (US-18).
    zenith: [f32; 4],
    horizon: [f32; 4],
    fog: [f32; 4],
    /// Sun disc colour, w its visibility.
    disc: [f32; 4],
    sun_light: [f32; 4],
    ambient: [f32; 4],
    bounce: [f32; 4],
    photo_gain: [f32; 4],
    /// x shadow map in use, y texel size (m), z 1 / map size, w depth per metre.
    shadow: [f32; 4],
    light_view_proj: [[f32; 4]; 4],
    /// Understory under the 3D trees (US-21): x strength (tree opacity),
    /// y tree range (m), z its fade width, w unused.
    veg: [f32; 4],
    /// Weather (US-30): x added to 1 in the fog density, y particle kind
    /// (0 none, 1 rain, 2 snow), z particle count, w particle fade.
    weather: [f32; 4],
    /// x, y wind toward east and north (m/s), z fall speed (m/s), w the
    /// visibility's extinction σ (Koschmieder, m⁻¹, US-35).
    wind: [f32; 4],
}

pub struct GpuMesh {
    pub vertex: wgpu::Buffer,
    pub index: wgpu::Buffer,
    pub index_count: u32,
    /// Indices of the surface only, without the skirts (shadow casters).
    pub surface_count: u32,
    /// Bounds of the vertices, local metres.
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    /// Unique per upload: a rebuilt mesh invalidates the shadow map.
    pub serial: u64,
}

pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    view_format: wgpu::TextureFormat,
    depth: wgpu::TextureView,
    uniform: wgpu::Buffer,
    bind_layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    sky: wgpu::RenderPipeline,
    terrain: wgpu::RenderPipeline,
    track: wgpu::RenderPipeline,
    ribbons: Option<wgpu::Buffer>,
    ribbon_count: u32,
    /// Seconds, wrapped; drives the pulse of the selected track.
    pub time_s: f32,
    /// PNOA orthophotos draped on the terrain (US-17).
    pub ortho: OrthoGpu,
    /// Sun, sky and light of the time of day (US-18).
    pub lighting: Lighting,
    /// Sun shadow map (US-18).
    pub shadow: ShadowMap,
    pub gpu_class: GpuClass,
    mesh_serial: Cell<u64>,
    /// OpenStreetMap trails (US-19).
    pub trails: TrailsGpu,
    /// Trees, blocks, scree and névés (US-21).
    pub vegetation: VegetationGpu,
    /// `veg` of the frame uniforms, set by the vegetation layer.
    pub understory: [f32; 4],
    /// The Trail runner (US-22), and the meshes of other players (US-24).
    pub runner: RunnerGpu,
    /// Other players far away: impostors (US-24).
    pub others: ImpostorGpu,
    /// Rain or snow around the camera (US-30).
    pub precip: PrecipGpu,
    /// `weather` and `wind` of the frame uniforms (US-30), neutral zeros.
    pub weather: [f32; 4],
    pub wind: [f32; 4],
    /// US-35: wet ground H (0 … 1), `pad1.w`.
    pub wet: f32,
}

pub async fn init(canvas: web_sys::HtmlCanvasElement) -> Result<Gpu, String> {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    // The MVP renders through WebGL2. Leaving the WebGPU backend out of the
    // instance keeps a browser that advertises `navigator.gpu` on the same path.
    descriptor.backends = wgpu::Backends::GL;
    let instance = wgpu::Instance::new(descriptor);

    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
        .map_err(|err| format!("WebGL2 surface: {err}"))?;
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })
        .await
        .map_err(|err| {
            format!("WebGL2 is unavailable ({err}). Update the browser or enable hardware acceleration.")
        })?;

    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("pyren3d"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                .using_resolution(adapter.limits()),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            trace: wgpu::Trace::Off,
        })
        .await
        .map_err(|err| format!("WebGL2 device: {err}"))?;

    let caps = surface.get_capabilities(&adapter);
    let surface_format = caps
        .formats
        .first()
        .copied()
        .ok_or_else(|| "WebGL2 surface has no texture format".to_string())?;
    let view_format = surface_format.add_srgb_suffix();
    let (width, height) = canvas_size_fallback();
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: surface_format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        view_formats: vec![view_format],
        alpha_mode: wgpu::CompositeAlphaMode::Auto,
        width,
        height,
        desired_maximum_frame_latency: 2,
        present_mode: wgpu::PresentMode::AutoVsync,
    };
    surface.configure(&device, &config);
    let depth = depth_view(&device, width, height);

    let terrain_wgsl = terrain_source();
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("terrain"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(&terrain_wgsl)),
    });
    let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("frame"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                count: None,
            },
        ],
    });
    let uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("frame-uniforms"),
        size: std::mem::size_of::<FrameUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    // Software renderers get no shadow map (US-18), integrated GPUs a smaller one.
    let gpu_class = classify_renderer(&crate::relief::probe_renderer());
    let shadow = ShadowMap::new(&device, ShadowQuality::for_class(gpu_class));
    let bind_group = frame_bind_group(&device, &bind_layout, &uniform, &shadow);
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("frame"),
        bind_group_layouts: &[Some(&bind_layout)],
        immediate_size: 0,
    });
    // The terrain also binds its orthophoto grid (group 1).
    let ortho_layout = ortho_gpu::bind_group_layout(&device);
    let terrain_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("terrain"),
        bind_group_layouts: &[Some(&bind_layout), Some(&ortho_layout)],
        immediate_size: 0,
    });
    let vertex_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<pyren3d_terrain::TerrainVertex>() as u64,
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
    };
    let sky = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sky"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_sky"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_sky"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: view_format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth24Plus,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });
    let terrain = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("terrain"),
        layout: Some(&terrain_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_terrain"),
            compilation_options: Default::default(),
            buffers: &[Some(vertex_layout)],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_terrain"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: view_format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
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
    let ribbon_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<RibbonVertex>() as u64,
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
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 24,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 28,
                shader_location: 3,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 32,
                shader_location: 4,
            },
        ],
    };
    // Tracks: alpha-blended, depth-tested against the terrain, no depth
    // write so the layers of one track (halo, edge, line) stack in order.
    let track = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("track"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_track"),
            compilation_options: Default::default(),
            buffers: &[Some(ribbon_layout)],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_track"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: view_format,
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
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });

    let ortho = OrthoGpu::new(&device, ortho_layout);
    let trails = TrailsGpu::new(&device, &pipeline_layout, view_format, &terrain_wgsl);
    let vegetation = VegetationGpu::new(&device, &bind_layout, view_format, &terrain_wgsl);
    let runner = RunnerGpu::new(&device, &bind_layout, view_format, &terrain_wgsl);
    let others = ImpostorGpu::new(&device, &bind_layout, view_format, &terrain_wgsl);
    let precip = PrecipGpu::new(&device, &bind_layout, view_format, &terrain_wgsl);
    let (azimuth, elevation) = SunPreset::ApresMidi.sun();
    let lighting = light_for(azimuth, elevation, SunPreset::ApresMidi.palette());
    Ok(Gpu {
        device,
        queue,
        surface,
        config,
        view_format,
        depth,
        uniform,
        bind_layout,
        bind_group,
        sky,
        terrain,
        track,
        ribbons: None,
        ribbon_count: 0,
        time_s: 0.0,
        ortho,
        lighting,
        shadow,
        gpu_class,
        mesh_serial: Cell::new(0),
        trails,
        vegetation,
        understory: [0.0; 4],
        runner,
        others,
        precip,
        weather: [0.0; 4],
        wet: 0.0,
        wind: [0.0; 4],
    })
}

fn frame_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    shadow: &ShadowMap,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("frame"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(shadow.view()),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&shadow.sampler),
            },
        ],
    })
}

fn canvas_size_fallback() -> (u32, u32) {
    (1280, 720)
}

fn depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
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

impl Gpu {
    pub fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.device, &self.config);
        self.depth = depth_view(&self.device, self.config.width, self.config.height);
    }

    pub fn upload_mesh(&self, mesh: &TerrainMesh) -> GpuMesh {
        let vertex = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("tile-vertices"),
                contents: bytemuck::cast_slice(&mesh.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        let index = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("tile-indices"),
                contents: bytemuck::cast_slice(&mesh.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for v in &mesh.vertices {
            for axis in 0..3 {
                lo[axis] = lo[axis].min(v.position[axis]);
                hi[axis] = hi[axis].max(v.position[axis]);
            }
        }
        let serial = self.mesh_serial.get() + 1;
        self.mesh_serial.set(serial);
        GpuMesh {
            vertex,
            index,
            index_count: mesh.indices.len() as u32,
            surface_count: shadow::surface_index_count(mesh.vertices.len(), &mesh.indices),
            lo,
            hi,
            serial,
        }
    }

    /// Shadow map size (and with it the procedural detail): the GPU class
    /// default, or lower after the frame-time guard (US-18).
    pub fn set_shadow_quality(&mut self, quality: ShadowQuality) {
        if quality == self.shadow.quality {
            return;
        }
        self.shadow.set_quality(&self.device, quality);
        self.bind_group =
            frame_bind_group(&self.device, &self.bind_layout, &self.uniform, &self.shadow);
    }

    /// Drawing-buffer height, pixels.
    pub fn height_px(&self) -> u32 {
        self.config.height
    }

    /// Orthophoto fetches, uploads and per-tile grids, once per frame.
    pub fn update_ortho(&mut self, frame: OrthoFrame<'_>) {
        self.ortho.update(&self.device, &self.queue, frame);
    }

    /// Replaces the track ribbons drawn after the terrain.
    pub fn set_ribbons(&mut self, vertices: &[RibbonVertex]) {
        self.ribbon_count = vertices.len() as u32;
        self.ribbons = (!vertices.is_empty()).then(|| {
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("track-ribbons"),
                    contents: bytemuck::cast_slice(vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                })
        });
    }

    /// Replaces every trail segment (US-19).
    pub fn set_trails(&mut self, segments: &[TrailSegment]) {
        self.trails.set_all(&self.device, segments);
    }

    /// Rewrites the trail segments from instance `first` on (US-23).
    pub fn update_trails(&self, first: usize, segments: &[TrailSegment]) {
        self.trails.write_all(&self.queue, first, segments);
    }

    /// Replaces the vegetation instance lists (US-21).
    pub fn set_vegetation_instances(&mut self, instances: &[VegInstance]) {
        self.vegetation
            .set_instances(&self.device, &self.queue, instances);
    }

    /// This frame's vegetation draws.
    pub fn set_vegetation_draws(&mut self, draws: Vec<DrawCall>) {
        self.vegetation.set_draws(&self.queue, draws);
    }

    /// Uploads the runner's LOD0 and LOD1 (US-22).
    pub fn upload_runner(
        &mut self,
        lod0: (&[RunnerVertex], &[u32]),
        lod1: (&[RunnerVertex], &[u32]),
    ) {
        self.runner.upload(&self.device, lod0, lod1);
    }

    /// This frame's runner pose, tint and shadow plane.
    pub fn write_runner(&self, uniform: &RunnerUniform) {
        self.runner.write(&self.queue, uniform);
    }

    /// Another player's pose in mesh slot `slot` (US-24).
    pub fn write_other_runner(&self, slot: usize, uniform: &RunnerUniform) {
        self.runner.write_other(&self.queue, slot, uniform);
    }

    /// This frame's impostors of other players (US-24).
    pub fn set_impostors(&mut self, impostors: &[Impostor]) {
        self.others.set(&self.queue, impostors);
    }

    /// Replaces the open trail's segments, drawn on top.
    pub fn set_selected_trail(&mut self, segments: &[TrailSegment]) {
        self.trails.set_selected(&self.device, segments);
    }

    /// The discovery's routes and the one in focus (US-27).
    /// US-37: the destination's route ribbon.
    pub fn set_destination_route(&mut self, segments: &[TrailSegment]) {
        self.trails.set_destination(&self.device, segments);
    }

    pub fn set_discover_routes(&mut self, all: &[TrailSegment], focus: &[TrailSegment]) {
        self.trails.set_discover(&self.device, all);
        self.trails.set_discover_focus(&self.device, focus);
    }

    pub fn render(
        &mut self,
        view_proj: Mat4,
        inv_view_proj: Mat4,
        camera: glam::Vec3,
        meshes: &[(TileId, &GpuMesh)],
        selected: [f32; 4],
        device_pixel_ratio: f32,
    ) -> bool {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Occluded | wgpu::CurrentSurfaceTexture::Timeout => {
                return false
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return false;
            }
            wgpu::CurrentSurfaceTexture::Validation => return false,
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.view_format),
            ..Default::default()
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        let light = self.lighting;
        self.shadow.update(
            &self.queue,
            &mut encoder,
            light.direction,
            light.casts_shadows,
            meshes,
        );
        let sun = [
            light.direction[0],
            light.direction[1],
            light.direction[2],
            0.0,
        ];
        let rgb = |c: [f32; 3], w: f32| [c[0], c[1], c[2], w];
        let quality = self.shadow.quality;
        let (shadow, light_view_proj) = match self.shadow.fit {
            Some(fit) if self.shadow.ready() => (
                [
                    1.0,
                    fit.texel_m,
                    1.0 / quality.size() as f32,
                    fit.depth_per_m,
                ],
                fit.view_proj.to_cols_array_2d(),
            ),
            _ => ([0.0; 4], Mat4::IDENTITY.to_cols_array_2d()),
        };
        let uniforms = FrameUniforms {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            camera_pos: [camera.x, camera.y, camera.z, 1.0],
            sun_dir: sun,
            params: [
                self.time_s,
                self.config.width as f32,
                self.config.height as f32,
                device_pixel_ratio,
            ],
            selected,
            pad1: [
                self.ortho.factor(),
                if quality == ShadowQuality::Off {
                    0.0
                } else {
                    1.0
                },
                if quality == ShadowQuality::Full {
                    1.0
                } else {
                    0.0
                },
                self.wet,
            ],
            zenith: rgb(light.palette.zenith, 0.0),
            horizon: rgb(light.palette.horizon, 0.0),
            fog: rgb(light.palette.fog, 0.0),
            disc: rgb(light.palette.disc, light.disc_strength),
            sun_light: rgb(light.sun_light, 0.0),
            ambient: rgb(light.ambient, 0.0),
            bounce: rgb(light.bounce, 0.0),
            photo_gain: rgb(light.photo_gain, 0.0),
            shadow,
            light_view_proj,
            veg: self.understory,
            weather: self.weather,
            wind: self.wind,
        };
        self.queue
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniforms));
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("terrain"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.227,
                            g: 0.353,
                            b: 0.549,
                            a: 1.0,
                        }),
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
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.sky);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&self.terrain);
            for (id, mesh) in meshes {
                if mesh.index_count == 0 {
                    continue;
                }
                pass.set_bind_group(1, self.ortho.bind_group(*id), &[]);
                pass.set_vertex_buffer(0, mesh.vertex.slice(..));
                pass.set_index_buffer(mesh.index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.index_count, 0, 0..1);
            }
            self.vegetation.draw(&mut pass);
            self.runner.draw(&mut pass);
            self.others.draw(&mut pass);
            self.trails.draw(&mut pass);
            if let Some(ribbons) = &self.ribbons {
                pass.set_pipeline(&self.track);
                pass.set_vertex_buffer(0, ribbons.slice(..));
                pass.draw(0..self.ribbon_count, 0..1);
            }
            // Transparent, last: rain or snow (US-30).
            self.precip.draw(&mut pass);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.queue.present(frame);
        true
    }
}
