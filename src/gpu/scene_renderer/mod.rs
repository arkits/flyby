//! Draws a [`Scene`] with wgpu: sky gradient, textured ground plane, ground
//! pictures and grid, ground shadow, depth-tested meshes (smooth shading,
//! specular, fog), translucent smoke; multisampled, resolved, then
//! post-processed into the target.

mod dynbuf;
mod materials;
mod post;
mod targets;

use std::rc::Rc;

use super::scene::{FieldMesh, Scene, SmokeVertex, Vertex};
use super::shadow::{self, Shadows};
use super::PostUniform;

use dynbuf::Dyn;
use targets::{globals_bind_group, post_bind_layout, Targets};
pub(crate) const SCENE_WGSL: &str = include_str!("../shaders/scene.wgsl");

/// Post-processing of the resolved scene.  Depth of field and bloom are
/// gathers over a wide neighbourhood, so they run on reduced-resolution
/// copies of the frame (fewer pixels, and every tap reads one small
/// texture): `fs_prep` downsamples colour + depth code to half resolution;
/// `fs_tile` and `fs_dilate` find the largest blur near each 16x16 tile so
/// `fs_fx` (the bokeh, half resolution) gathers no further than any sample
/// can reach; `fs_bloom` runs at quarter resolution; `fs_final` composites
/// them over the full-resolution frame, keeping in-focus pixels sharp.
pub(crate) const POST_WGSL: &str = include_str!("../shaders/post.wgsl");

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    light: [f32; 4],
    sky: [f32; 4],
    horizon: [f32; 4],
    ground: [f32; 4],
    params: [f32; 4],
    /// cloud cover, simulator, daylight, rainfall
    extra: [f32; 4],
    /// Light clip-from-world of each shadow cascade.
    shadow_vp: [[[f32; 4]; 4]; shadow::CASCADES],
    /// x: shadow maps on, y: map texel (uv), zw unused
    shadow: [f32; 4],
    /// Cascade boundaries (distance from the eye) 1..=3, unused.
    shadow_split: [f32; 4],
    /// World size of a texel in each cascade, unused.
    shadow_texel: [f32; 4],
}

type TerrainKey = (i64, i64, [u32; 3]);

const OFFSCREEN: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

pub struct SceneRenderer {
    samples: u32,
    globals: wgpu::Buffer,
    globals_layout: wgpu::BindGroupLayout,
    globals_bind: wgpu::BindGroup,
    materials: materials::Materials,
    materials_loaded: bool,
    /// Aerial photographs handed over by the host (RGBA, side), uploaded
    /// once both have arrived and the simulator's materials are loaded.
    aerial_pending: [Option<(u32, Vec<u8>)>; materials::AERIAL_LAYERS],
    /// The photographs are uploaded, or there are none to wait for.
    aerial_done: bool,
    shadows: Shadows,
    sky: wgpu::RenderPipeline,
    ground: wgpu::RenderPipeline,
    decal: wgpu::RenderPipeline,
    decal_lines: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    opaque: wgpu::RenderPipeline,
    smoke: wgpu::RenderPipeline,
    glow: wgpu::RenderPipeline,
    tree: wgpu::RenderPipeline,
    /// The forests (once the photographs are in) and their instances.
    forest: Option<crate::gpu::trees::Forest>,
    tree_buf: Dyn,
    tree_count: u32,
    depth_code: wgpu::RenderPipeline,
    post: wgpu::RenderPipeline,
    post_prep: wgpu::RenderPipeline,
    post_fx: wgpu::RenderPipeline,
    post_tile: wgpu::RenderPipeline,
    post_dilate: wgpu::RenderPipeline,
    post_bloom: wgpu::RenderPipeline,
    post_layout: wgpu::BindGroupLayout,
    post_uniform: wgpu::Buffer,
    sampler: wgpu::Sampler,
    frozen: Option<(std::rc::Rc<()>, PostUniform)>,
    targets: Option<Targets>,
    field: Option<(u64, wgpu::Buffer, u32, u32, u32)>,
    terrain: wgpu::RenderPipeline,
    /// The mountain mesh and what it was built for.
    terrain_mesh: Option<(TerrainKey, wgpu::Buffer, u32)>,
    dynamic: Dyn,
    smoke_buf: Dyn,
    glow_buf: Dyn,
    srgb: bool,
    /// The previous frame's clip-from-world and eye (motion blur).
    prev_camera: Option<([[f32; 4]; 4], [f32; 3])>,
}

impl SceneRenderer {
    pub fn new(device: &wgpu::Device, adapter_msaa4: bool, format: wgpu::TextureFormat, srgb: bool) -> Self {
        Self::with_shaders(device, adapter_msaa4, format, srgb, SCENE_WGSL, POST_WGSL)
    }

    /// [`SceneRenderer::new`] from given scene and post-processing WGSL
    /// (`r_reload_shaders`).
    pub fn with_shaders(
        device: &wgpu::Device,
        adapter_msaa4: bool,
        format: wgpu::TextureFormat,
        srgb: bool,
        scene_wgsl: &str,
        post_wgsl: &str,
    ) -> Self {
        let samples = if adapter_msaa4 { 4 } else { 1 };
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let surface = |binding, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
        let glayout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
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
                        view_dimension: wgpu::TextureViewDimension::D2Array,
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
                surface(3, wgpu::TextureViewDimension::D2Array),
                surface(4, wgpu::TextureViewDimension::D3),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // (the trees read the photographs in their vertex stage)
                wgpu::BindGroupLayoutEntry {
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ..surface(6, wgpu::TextureViewDimension::D2Array)
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let materials = materials::Materials::new(device, None);
        let shadows = Shadows::new(device, 1, std::mem::size_of::<Vertex>() as u64);
        let globals_bind = globals_bind_group(device, &glayout, &globals, &shadows, &materials);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene"),
            source: wgpu::ShaderSource::Wgsl(scene_wgsl.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[Some(&glayout)],
            immediate_size: 0,
        });
        let mesh_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x4];
        let smoke_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4, 2 => Float32x2];
        let mesh_buf = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &mesh_attrs,
        };
        let smoke_buf_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SmokeVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &smoke_attrs,
        };
        let pipe = |label: &str,
                    vs: &str,
                    fs: &str,
                    buffers: &[Option<wgpu::VertexBufferLayout>],
                    topo: wgpu::PrimitiveTopology,
                    depth_write: bool,
                    compare: wgpu::CompareFunction,
                    blend: Option<wgpu::BlendState>,
                    n: u32| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: topo,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: n,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: OFFSCREEN,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        use wgpu::CompareFunction as C;
        use wgpu::PrimitiveTopology as T;
        // Blend colour over; keep the destination alpha, which holds the
        // depth for the depth of field.
        let alpha = Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        });
        let mb = [Some(mesh_buf.clone())];
        let sky = pipe(
            "sky",
            "vs_sky",
            "fs_sky",
            &[],
            T::TriangleList,
            false,
            C::Always,
            None,
            samples,
        );
        let ground = pipe(
            "ground",
            "vs_mesh",
            "fs_ground",
            &mb,
            T::TriangleList,
            false,
            C::Always,
            None,
            samples,
        );
        let decal = pipe(
            "decal",
            "vs_mesh",
            "fs_mesh",
            &mb,
            T::TriangleList,
            false,
            C::Always,
            None,
            samples,
        );
        let decal_lines = pipe(
            "decal lines",
            "vs_mesh",
            "fs_mesh",
            &mb,
            T::LineList,
            false,
            C::Always,
            None,
            samples,
        );
        let shadow = pipe(
            "shadow",
            "vs_mesh",
            "fs_shadow",
            &mb,
            T::TriangleList,
            true,
            C::Less,
            alpha,
            samples,
        );
        let opaque = pipe(
            "opaque",
            "vs_mesh",
            "fs_mesh",
            &mb,
            T::TriangleList,
            true,
            C::Less,
            None,
            samples,
        );
        let terrain = pipe(
            "terrain",
            "vs_mesh",
            "fs_terrain",
            &mb,
            T::TriangleList,
            true,
            C::Less,
            None,
            samples,
        );
        let smoke = pipe(
            "smoke",
            "vs_smoke",
            "fs_smoke",
            &[Some(smoke_buf_layout.clone())],
            T::TriangleList,
            false,
            C::Less,
            alpha,
            samples,
        );

        // Flames and lights add light; the destination alpha (depth for the
        // depth of field) stays.
        let additive = Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        });
        let glow = pipe(
            "glow",
            "vs_smoke",
            "fs_glow",
            &[Some(smoke_buf_layout)],
            T::TriangleList,
            false,
            C::Less,
            additive,
            samples,
        );

        let tree_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32, 2 => Float32];
        let tree = pipe(
            "trees",
            "vs_tree",
            "fs_tree",
            &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<crate::gpu::trees::Tree>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &tree_attrs,
            })],
            T::TriangleList,
            true,
            C::Less,
            None,
            samples,
        );

        // Depth for the depth of field: a non-multisampled pass so thin
        // geometry keeps its own depth instead of an MSAA-averaged one.
        let depth_code = pipe(
            "depth code",
            "vs_mesh",
            "fs_depth",
            &mb,
            T::TriangleList,
            true,
            C::Less,
            None,
            1,
        );

        let post_layout = post_bind_layout(device);
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post"),
            source: wgpu::ShaderSource::Wgsl(post_wgsl.into()),
        });
        let post_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post"),
            bind_group_layouts: &[Some(&post_layout)],
            immediate_size: 0,
        });
        let post_pipe = |label: &str, fs: &str, formats: &[wgpu::TextureFormat]| {
            let targets: Vec<Option<wgpu::ColorTargetState>> = formats
                .iter()
                .map(|f| {
                    Some(wgpu::ColorTargetState {
                        format: *f,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })
                })
                .collect();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&post_pl),
                vertex: wgpu::VertexState {
                    module: &post_shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &post_shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let post = post_pipe("post", "fs_final", &[format]);
        let post_prep = post_pipe("post prep", "fs_prep", &[OFFSCREEN]);
        let post_fx = post_pipe("post fx", "fs_fx", &[OFFSCREEN]);
        let post_tile = post_pipe("post tile", "fs_tile", &[OFFSCREEN]);
        let post_dilate = post_pipe("post dilate", "fs_dilate", &[OFFSCREEN]);
        let post_bloom = post_pipe("post bloom", "fs_bloom", &[OFFSCREEN]);
        let post_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post"),
            size: std::mem::size_of::<super::BlitUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Linear: the main tap lands on texel centres (same size), the
        // bloom taps in between.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        SceneRenderer {
            samples,
            globals,
            globals_layout: glayout,
            globals_bind,
            materials,
            materials_loaded: false,
            aerial_pending: Default::default(),
            aerial_done: false,
            shadows,
            sky,
            ground,
            decal,
            decal_lines,
            shadow,
            opaque,
            smoke,
            glow,
            tree,
            forest: None,
            tree_buf: Dyn::new(device, "trees"),
            tree_count: 0,
            depth_code,
            post,
            post_prep,
            post_fx,
            post_tile,
            post_dilate,
            post_bloom,
            post_layout,
            post_uniform,
            sampler,
            frozen: None,
            targets: None,
            field: None,
            terrain,
            terrain_mesh: None,
            dynamic: Dyn::new(device, "dynamic"),
            smoke_buf: Dyn::new(device, "smoke"),
            glow_buf: Dyn::new(device, "glow"),
            srgb,
            prev_camera: None,
        }
    }

    /// Hand over aerial photograph `layer` (0 near, 1 far, 2 close) as `side`-square
    /// RGBA; it is uploaded with the next simulator frame.
    pub fn set_aerial_photo(&mut self, layer: usize, side: u32, rgba: Vec<u8>) {
        if layer < materials::AERIAL_LAYERS {
            self.aerial_pending[layer] = Some((side, rgba));
            self.aerial_done = false;
        }
    }

    pub fn samples(&self) -> u32 {
        self.samples
    }

    fn upload_field(&mut self, device: &wgpu::Device, f: &Rc<FieldMesh>) {
        if self.field.as_ref().map(|x| x.0) == Some(f.id) {
            return;
        }
        let mut all: Vec<Vertex> = Vec::with_capacity(f.opaque.len() + f.decals.len() + f.decal_lines.len());
        all.extend_from_slice(&f.opaque);
        all.extend_from_slice(&f.decals);
        all.extend_from_slice(&f.decal_lines);
        if all.is_empty() {
            all.push(Vertex::default());
        }
        use wgpu::util::DeviceExt;
        let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("field"),
            contents: bytemuck::cast_slice(&all),
            usage: wgpu::BufferUsages::VERTEX,
        });
        self.field = Some((
            f.id,
            buf,
            f.opaque.len() as u32,
            f.decals.len() as u32,
            f.decal_lines.len() as u32,
        ));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        scene: &Scene,
        post: &PostUniform,
        timer: &mut Option<super::timer::GpuTimer>,
    ) {
        if let (Some(key), Some((previous, settings))) = (&scene.frozen, &self.frozen) {
            if std::rc::Rc::ptr_eq(key, previous)
                && settings == post
                && self.targets.as_ref().is_some_and(|t| t.size == size)
            {
                self.composite(enc, target, timer);
                return;
            }
        }
        self.frozen = scene.frozen.clone().map(|key| (key, *post));
        self.targets(device, size);
        if let Some(f) = &scene.field {
            self.upload_field(device, f);
        }
        let terrain_n = if scene.terrain && scene.draw_sky {
            let key = super::terrain::key(scene.eye, scene.ground);
            if self.terrain_mesh.as_ref().map(|m| m.0) != Some(key) {
                let mut v = super::terrain::build(scene.eye, scene.ground);
                let n = v.len() as u32;
                if v.is_empty() {
                    v.push(Vertex::default());
                }
                use wgpu::util::DeviceExt;
                let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("terrain"),
                    contents: bytemuck::cast_slice(&v),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                self.terrain_mesh = Some((key, buf, n));
            }
            self.terrain_mesh.as_ref().map_or(0, |m| m.2)
        } else {
            0
        };
        let want = if post.shadows { shadow::SIZE } else { 1 };
        let load = scene.simulator && !self.materials_loaded;
        if load {
            self.materials = materials::Materials::new(device, Some(queue));
            self.materials_loaded = true;
            #[cfg(not(target_arch = "wasm32"))]
            if self.aerial_pending.iter().all(Option::is_none) {
                self.aerial_pending = materials::aerial_from_disk().map_or(Default::default(), |p| p.map(Some));
            }
        }
        let mut photos = false;
        if self.materials_loaded && !self.aerial_done && self.aerial_pending.iter().all(Option::is_some) {
            let photos_in = std::mem::take(&mut self.aerial_pending).map(Option::unwrap);
            // forest bitmaps: the close photograph first, then the near one
            self.forest = Some(crate::gpu::trees::Forest::new(&[
                (&photos_in[2].1, photos_in[2].0 as usize, 2560.0),
                (&photos_in[0].1, photos_in[0].0 as usize, 8000.0),
            ]));
            if let Some(view) = materials::aerial_texture(device, queue, photos_in) {
                self.materials.aerial = view;
                photos = true;
            }
            self.aerial_done = true;
        }
        let resize = self.shadows.size != want;
        if resize {
            self.shadows = Shadows::new(device, want, std::mem::size_of::<Vertex>() as u64);
        }
        if resize || load || photos {
            self.globals_bind = globals_bind_group(
                device,
                &self.globals_layout,
                &self.globals,
                &self.shadows,
                &self.materials,
            );
        }
        // globals
        let weather = scene.weather;
        let l = weather.light;
        let ln = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        let blend =
            |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) };
        let sky = blend(
            [0.025, 0.048, 0.11],
            blend(scene.sky, [0.48, 0.54, 0.61], weather.mist),
            weather.day,
        );
        let horizon = blend(
            blend([0.095, 0.14, 0.22], [0.80, 0.85, 0.90], weather.day),
            [0.97, 0.49, 0.235],
            weather.dusk * (1.0 - weather.mist),
        );
        let light = [l[0] / ln, l[1] / ln, l[2] / ln];
        let (shadow_vp, texel) = shadow::fit(&scene.inv_view_proj, scene.eye, light);
        let gl = Globals {
            view_proj: scene.view_proj,
            inv_view_proj: scene.inv_view_proj,
            eye: [scene.eye[0], scene.eye[1], scene.eye[2], 1.0],
            light: [light[0], light[1], light[2], weather.dusk],
            sky: [sky[0], sky[1], sky[2], weather.mist],
            horizon: if scene.draw_sky {
                [horizon[0], horizon[1], horizon[2], 1.0]
            } else {
                [0.0, 0.0, 0.0, 1.0]
            },
            ground: [scene.ground[0], scene.ground[1], scene.ground[2], 1.0],
            params: [
                scene.fog_dist.max(1.0) / (1.0 + 23.0 * weather.mist * weather.mist),
                weather.seconds,
                if post.tonemap { 1.0 } else { 0.0 },
                post.exposure,
            ],
            extra: [
                (post.clouds * weather.cover).min(1.0),
                scene.simulator as u8 as f32,
                weather.day,
                weather.rain,
            ],
            shadow_vp,
            shadow: [
                if post.shadows { 1.0 } else { 0.0 },
                1.0 / self.shadows.size as f32,
                0.0,
                0.0,
            ],
            shadow_split: [shadow::SPLITS[1], shadow::SPLITS[2], shadow::SPLITS[3], 0.0],
            shadow_texel: [texel[0], texel[1], texel[2], 0.0],
        };
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&gl));

        // per-frame geometry: ground quad, shadow, aircraft, grid
        let mut dynv: Vec<Vertex> = Vec::new();
        let ground_n = if scene.draw_sky {
            let (ex, ez) = (scene.eye[0], scene.eye[2]);
            let r = 40000.0;
            let c = [scene.ground[0], scene.ground[1], scene.ground[2], 0.0];
            let v = |x: f32, z: f32| Vertex {
                local: [0.0; 4],
                pos: [ex + x, 0.0, ez + z],
                normal: [0.0, 1.0, 0.0],
                color: c,
            };
            dynv.extend_from_slice(&[v(-r, -r), v(r, -r), v(r, r), v(-r, -r), v(r, r), v(-r, r)]);
            6
        } else {
            0
        };
        let shadow_at = dynv.len() as u32;
        dynv.extend_from_slice(&scene.shadow);
        let air_at = dynv.len() as u32;
        dynv.extend_from_slice(&scene.aircraft);
        let grid_at = dynv.len() as u32;
        dynv.extend_from_slice(&scene.grid);
        let end = dynv.len() as u32;
        self.dynamic.write(device, queue, bytemuck::cast_slice(&dynv));
        self.smoke_buf.write(device, queue, bytemuck::cast_slice(&scene.smoke));
        self.glow_buf.write(device, queue, bytemuck::cast_slice(&scene.glow));
        let trees = match &mut self.forest {
            Some(f) if scene.trees && scene.simulator => {
                if f.update(scene.eye, 12) {
                    self.tree_buf.write(device, queue, bytemuck::cast_slice(&f.trees));
                    self.tree_count = f.trees.len() as u32;
                }
                self.tree_count
            }
            _ => 0,
        };

        if post.shadows {
            let mut draws = vec![(&self.dynamic.buf, air_at..grid_at)];
            if let (Some(_), Some((_, buf, n_op, ..))) = (&scene.field, &self.field) {
                draws.push((buf, 0..*n_op));
            }
            self.shadows.render(queue, enc, &shadow_vp, &draws);
        }

        let t = self.targets.as_ref().unwrap();
        {
            let (view, resolve) = match &t.msaa {
                Some(m) => (m, Some(&t.resolve)),
                None => (&t.resolve, None),
            };
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: resolve,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: timer.as_mut().and_then(|t| t.pass("scene")),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.globals_bind, &[]);
            if scene.draw_sky {
                pass.set_pipeline(&self.sky);
                pass.draw(0..3, 0..1);
            }
            pass.set_vertex_buffer(0, self.dynamic.buf.slice(..));
            if ground_n > 0 {
                pass.set_pipeline(&self.ground);
                pass.draw(0..ground_n, 0..1);
            }
            let field = scene.field.as_ref().and(self.field.as_ref());
            if let Some((_, buf, n_op, n_dec, n_lines)) = field {
                pass.set_vertex_buffer(0, buf.slice(..));
                if *n_dec > 0 {
                    pass.set_pipeline(&self.decal);
                    pass.draw(*n_op..n_op + n_dec, 0..1);
                }
                if *n_lines > 0 {
                    pass.set_pipeline(&self.decal_lines);
                    pass.draw(n_op + n_dec..n_op + n_dec + n_lines, 0..1);
                }
                pass.set_vertex_buffer(0, self.dynamic.buf.slice(..));
            }
            if end > grid_at {
                pass.set_pipeline(&self.decal_lines);
                pass.draw(grid_at..end, 0..1);
            }
            if let (true, Some((_, buf, _))) = (terrain_n > 0, &self.terrain_mesh) {
                pass.set_pipeline(&self.terrain);
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..terrain_n, 0..1);
                pass.set_vertex_buffer(0, self.dynamic.buf.slice(..));
            }
            if air_at > shadow_at {
                pass.set_pipeline(&self.shadow);
                pass.draw(shadow_at..air_at, 0..1);
            }
            pass.set_pipeline(&self.opaque);
            if let Some((_, buf, n_op, ..)) = field {
                if *n_op > 0 {
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..*n_op, 0..1);
                    pass.set_vertex_buffer(0, self.dynamic.buf.slice(..));
                }
            }
            if grid_at > air_at {
                pass.draw(air_at..grid_at, 0..1);
            }
            if trees > 0 {
                pass.set_pipeline(&self.tree);
                pass.set_vertex_buffer(0, self.tree_buf.buf.slice(..));
                pass.draw(0..6, 0..trees);
            }
            if !scene.smoke.is_empty() {
                pass.set_pipeline(&self.smoke);
                pass.set_vertex_buffer(0, self.smoke_buf.buf.slice(..));
                pass.draw(0..scene.smoke.len() as u32, 0..1);
            }
            if !scene.glow.is_empty() {
                pass.set_pipeline(&self.glow);
                pass.set_vertex_buffer(0, self.glow_buf.buf.slice(..));
                pass.draw(0..scene.glow.len() as u32, 0..1);
            }
        }

        // depth for the depth of field (only when it is on)
        if post.dof_focus > 0.0 {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("depth code"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.dcode,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.dcode_depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: timer.as_mut().and_then(|t| t.pass("dcode")),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.globals_bind, &[]);
            pass.set_pipeline(&self.depth_code);
            pass.set_vertex_buffer(0, self.dynamic.buf.slice(..));
            if ground_n > 0 {
                pass.draw(0..ground_n, 0..1);
            }
            if grid_at > air_at {
                pass.draw(air_at..grid_at, 0..1);
            }
            let field = scene.field.as_ref().and(self.field.as_ref());
            if let Some((_, buf, n_op, ..)) = field {
                if *n_op > 0 {
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..*n_op, 0..1);
                }
            }
            if let (true, Some((_, buf, _))) = (terrain_n > 0, &self.terrain_mesh) {
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..terrain_n, 0..1);
            }
        }

        self.post_process(queue, enc, target, size, scene, post, timer);
    }
}
