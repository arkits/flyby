//! Draws a [`Scene`] with wgpu: sky gradient, textured ground plane, ground
//! pictures and grid, ground shadow, depth-tested meshes (smooth shading,
//! specular, fog), translucent smoke; multisampled, resolved, then
//! post-processed into the target.

use std::rc::Rc;

use super::scene::{FieldMesh, Scene, SmokeVertex, Vertex};
use super::shadow::{self, Shadows};
use super::PostUniform;

pub(crate) const SCENE_WGSL: &str = include_str!("shaders/scene.wgsl");

/// Post-processing of the resolved scene.  Depth of field and bloom are
/// gathers over a wide neighbourhood, so they run on reduced-resolution
/// copies of the frame (fewer pixels, and every tap reads one small
/// texture): `fs_prep` downsamples colour + depth code to half resolution;
/// `fs_tile` and `fs_dilate` find the largest blur near each 16x16 tile so
/// `fs_fx` (the bokeh, half resolution) gathers no further than any sample
/// can reach; `fs_bloom` runs at quarter resolution; `fs_final` composites
/// them over the full-resolution frame, keeping in-focus pixels sharp.
pub(crate) const POST_WGSL: &str = include_str!("shaders/post.wgsl");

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
    /// cloud cover, unused x3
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

struct Targets {
    size: (u32, u32),
    msaa: Option<wgpu::TextureView>,
    depth: wgpu::TextureView,
    resolve: wgpu::TextureView,
    dcode: wgpu::TextureView,
    dcode_depth: wgpu::TextureView,
    /// Half resolution: colour + depth code, bokeh; per-tile blur maxima
    /// (raw, dilated); quarter-resolution bloom.
    half: wgpu::TextureView,
    half_dof: wgpu::TextureView,
    tiles: wgpu::TextureView,
    tiles_dilated: wgpu::TextureView,
    bloom: wgpu::TextureView,
    prep_bind: wgpu::BindGroup,
    tile_bind: wgpu::BindGroup,
    dilate_bind: wgpu::BindGroup,
    fx_bind: wgpu::BindGroup,
    bloom_bind: wgpu::BindGroup,
    post_bind: wgpu::BindGroup,
}

/// A vertex buffer that grows as needed.
struct Dyn {
    buf: wgpu::Buffer,
    cap: u64,
    usage_label: &'static str,
}

impl Dyn {
    fn new(device: &wgpu::Device, label: &'static str) -> Self {
        let cap = 64 * 1024;
        Dyn {
            buf: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            cap,
            usage_label: label,
        }
    }

    fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8]) {
        let need = (data.len() as u64).max(4).next_multiple_of(4);
        if need > self.cap {
            self.cap = need.next_power_of_two();
            self.buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.usage_label),
                size: self.cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !data.is_empty() {
            if !data.len().is_multiple_of(4) {
                let mut padded = data.to_vec();
                padded.resize(need as usize, 0);
                queue.write_buffer(&self.buf, 0, &padded);
            } else {
                queue.write_buffer(&self.buf, 0, data);
            }
        }
    }
}

pub struct SceneRenderer {
    samples: u32,
    globals: wgpu::Buffer,
    globals_layout: wgpu::BindGroupLayout,
    globals_bind: wgpu::BindGroup,
    shadows: Shadows,
    sky: wgpu::RenderPipeline,
    ground: wgpu::RenderPipeline,
    decal: wgpu::RenderPipeline,
    decal_lines: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    opaque: wgpu::RenderPipeline,
    smoke: wgpu::RenderPipeline,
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
    targets: Option<Targets>,
    field: Option<(u64, wgpu::Buffer, u32, u32, u32)>,
    terrain: wgpu::RenderPipeline,
    /// The mountain mesh and what it was built for.
    terrain_mesh: Option<(TerrainKey, wgpu::Buffer, u32)>,
    dynamic: Dyn,
    smoke_buf: Dyn,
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
            ],
        });
        let shadows = Shadows::new(device, 1, std::mem::size_of::<Vertex>() as u64);
        let globals_bind = globals_bind_group(device, &glayout, &globals, &shadows);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene"),
            source: wgpu::ShaderSource::Wgsl(scene_wgsl.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[Some(&glayout)],
            immediate_size: 0,
        });
        let mesh_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4];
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
            &[Some(smoke_buf_layout)],
            T::TriangleList,
            false,
            C::Less,
            alpha,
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
            shadows,
            sky,
            ground,
            decal,
            decal_lines,
            shadow,
            opaque,
            smoke,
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
            targets: None,
            field: None,
            terrain,
            terrain_mesh: None,
            dynamic: Dyn::new(device, "dynamic"),
            smoke_buf: Dyn::new(device, "smoke"),
            srgb,
            prev_camera: None,
        }
    }

    pub fn samples(&self) -> u32 {
        self.samples
    }

    fn targets(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.targets.as_ref().map(|t| t.size) == Some(size) {
            return;
        }
        let tex = |label: &str, format, samples, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        let att = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let msaa = (self.samples > 1).then(|| tex("msaa", OFFSCREEN, self.samples, att));
        let depth = tex("depth", DEPTH, self.samples, att);
        let resolve = tex("resolve", OFFSCREEN, 1, att | wgpu::TextureUsages::TEXTURE_BINDING);
        let dcode = tex("depth code", OFFSCREEN, 1, att | wgpu::TextureUsages::TEXTURE_BINDING);
        let dcode_depth = tex("depth code z", DEPTH, 1, att);
        let half_size = (size.0.div_ceil(2), size.1.div_ceil(2));
        let small_tex = |label: &str, half_size: (u32, u32)| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: half_size.0,
                        height: half_size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: OFFSCREEN,
                    usage: att | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        let half = small_tex("half", half_size);
        let half_dof = small_tex("half dof", half_size);
        let tile_size = (half_size.0.div_ceil(16), half_size.1.div_ceil(16));
        let tiles = small_tex("dof tiles", tile_size);
        let tiles_dilated = small_tex("dof tiles dilated", tile_size);
        let bloom = small_tex("bloom", (size.0.div_ceil(4), size.1.div_ceil(4)));
        // a pass may not sample what it renders to: unused slots get a
        // texture the pass does not write
        let bind = |label: &str, views: [&wgpu::TextureView; 5]| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.post_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(views[0]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.post_uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(views[1]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(views[2]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(views[3]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(views[4]),
                    },
                ],
            })
        };
        let prep_bind = bind("post prep", [&resolve, &dcode, &dcode, &dcode, &dcode]);
        let tile_bind = bind("post tile", [&half, &half, &half, &half, &half]);
        let dilate_bind = bind("post dilate", [&tiles, &half, &half, &half, &half]);
        let fx_bind = bind("post fx", [&half, &half, &tiles_dilated, &half, &half]);
        let bloom_bind = bind("post bloom", [&half, &half, &half, &half, &half]);
        let post_bind = bind("post", [&resolve, &dcode, &half_dof, &half, &bloom]);
        self.targets = Some(Targets {
            size,
            msaa,
            depth,
            resolve,
            dcode,
            dcode_depth,
            half,
            half_dof,
            tiles,
            tiles_dilated,
            bloom,
            prep_bind,
            tile_bind,
            dilate_bind,
            fx_bind,
            bloom_bind,
            post_bind,
        });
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
        if self.shadows.size != want {
            self.shadows = Shadows::new(device, want, std::mem::size_of::<Vertex>() as u64);
            self.globals_bind = globals_bind_group(device, &self.globals_layout, &self.globals, &self.shadows);
        }
        // globals
        let l = [0.32f32, 0.88, 0.36];
        let ln = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        let horizon = [
            scene.sky[0] + (1.0 - scene.sky[0]) * 0.42,
            scene.sky[1] + (1.0 - scene.sky[1]) * 0.40,
            scene.sky[2] + (1.0 - scene.sky[2]) * 0.30,
        ];
        let light = [l[0] / ln, l[1] / ln, l[2] / ln];
        let (shadow_vp, texel) = shadow::fit(&scene.inv_view_proj, scene.eye, light);
        let gl = Globals {
            view_proj: scene.view_proj,
            inv_view_proj: scene.inv_view_proj,
            eye: [scene.eye[0], scene.eye[1], scene.eye[2], 1.0],
            light: [l[0] / ln, l[1] / ln, l[2] / ln, 0.0],
            sky: [scene.sky[0], scene.sky[1], scene.sky[2], 1.0],
            horizon: if scene.draw_sky {
                [horizon[0], horizon[1], horizon[2], 1.0]
            } else {
                [0.0, 0.0, 0.0, 1.0]
            },
            ground: [scene.ground[0], scene.ground[1], scene.ground[2], 1.0],
            params: [
                scene.fog_dist.max(1.0),
                scene.time,
                if post.tonemap { 1.0 } else { 0.0 },
                post.exposure,
            ],
            extra: [post.clouds, 0.0, 0.0, 0.0],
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
            if !scene.smoke.is_empty() {
                pass.set_pipeline(&self.smoke);
                pass.set_vertex_buffer(0, self.smoke_buf.buf.slice(..));
                pass.draw(0..scene.smoke.len() as u32, 0..1);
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

        // post-process into the target
        let mut u = super::BlitUniform::new(self.srgb, true, Some(post), size.1, false);
        // motion blur reprojects through the previous frame's camera; a cut
        // (or the first frame) has none
        let eye = scene.eye;
        let prev = match self.prev_camera {
            Some((vp, pe)) if (0..3).map(|i| (eye[i] - pe[i]).powi(2)).sum::<f32>() < 400.0 * 400.0 => vp,
            _ => scene.view_proj,
        };
        u.eye = [eye[0], eye[1], eye[2], 1.0];
        u.inv_view_proj = scene.inv_view_proj;
        u.prev_view_proj = prev;
        self.prev_camera = Some((scene.view_proj, eye));
        queue.write_buffer(&self.post_uniform, 0, bytemuck::bytes_of(&u));
        if post.dof_focus > 0.0 || post.bloom > 0.0 {
            let fullscreen = |enc: &mut wgpu::CommandEncoder,
                              timestamp_writes: Option<wgpu::RenderPassTimestampWrites>,
                              label: &str,
                              targets: &[&wgpu::TextureView],
                              pipe: &wgpu::RenderPipeline,
                              bind: &wgpu::BindGroup| {
                let atts: Vec<Option<wgpu::RenderPassColorAttachment>> = targets
                    .iter()
                    .map(|v| {
                        Some(wgpu::RenderPassColorAttachment {
                            view: v,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })
                    })
                    .collect();
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(label),
                    color_attachments: &atts,
                    timestamp_writes,
                    ..Default::default()
                });
                pass.set_pipeline(pipe);
                pass.set_bind_group(0, bind, &[]);
                pass.draw(0..3, 0..1);
            };
            fullscreen(
                enc,
                timer.as_mut().and_then(|t| t.pass("prep")),
                "post prep",
                &[&t.half],
                &self.post_prep,
                &t.prep_bind,
            );
            if post.dof_focus > 0.0 {
                fullscreen(
                    enc,
                    timer.as_mut().and_then(|t| t.pass("tile")),
                    "post tile",
                    &[&t.tiles],
                    &self.post_tile,
                    &t.tile_bind,
                );
                fullscreen(
                    enc,
                    timer.as_mut().and_then(|t| t.pass("dilate")),
                    "post dilate",
                    &[&t.tiles_dilated],
                    &self.post_dilate,
                    &t.dilate_bind,
                );
                fullscreen(
                    enc,
                    timer.as_mut().and_then(|t| t.pass("dof")),
                    "post dof",
                    &[&t.half_dof],
                    &self.post_fx,
                    &t.fx_bind,
                );
            }
            if post.bloom > 0.0 {
                fullscreen(
                    enc,
                    timer.as_mut().and_then(|t| t.pass("bloom")),
                    "post bloom",
                    &[&t.bloom],
                    &self.post_bloom,
                    &t.bloom_bind,
                );
            }
        }
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("post"),
            timestamp_writes: timer.as_mut().and_then(|t| t.pass("final")),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.post);
        pass.set_bind_group(0, &t.post_bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn globals_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    globals: &wgpu::Buffer,
    shadows: &Shadows,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("globals"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&shadows.view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&shadows.sampler),
            },
        ],
    })
}

/// Bind group layout of the post shader: scene, sampler, uniform, depth
/// code and three auxiliary textures (see `POST_WGSL`).
fn post_bind_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let tex = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("post"),
        entries: &[
            tex(0),
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            tex(3),
            tex(4),
            tex(5),
            tex(6),
        ],
    })
}
