//! The GPU back end (wgpu: WebGPU or WebGL2 in the browser, Metal / Vulkan /
//! DX12 natively).
//!
//! It presents frames in two ways:
//!
//! * **software**: the engine's CPU frame (the ported renderer plus UI) is
//!   uploaded as a texture and drawn to the window;
//! * **scene**: the 3D scene is rendered on the GPU from a [`scene::Scene`]
//!   (depth buffer, MSAA, smooth shading, fog, translucent smoke, shadows)
//!   and the UI is composited on top from a transparent overlay.
//!
//! The ported software renderer stays the parity reference and the
//! fallback when no GPU adapter is available.

pub mod scene;
mod scene_renderer;
pub mod timer;

use wgpu::util::DeviceExt;

pub use scene_renderer::SceneRenderer;

/// Post-processing applied when compositing (GPU path).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PostUniform {
    pub brightness: f32,
    pub contrast: f32,
    pub color_mode: u32,
    pub vignette: bool,
    pub scanlines: bool,
    /// Bloom strength (0 = off); GPU renderer only.
    pub bloom: f32,
    /// Depth of field: focus distance in world units (0 = off) and the
    /// blur radius in pixels (at 720 lines) far from the focus plane.
    pub dof_focus: f32,
    pub dof_radius: f32,
    /// Chromatic aberration strength (0 = off).
    pub chroma: f32,
    /// Show the depth-of-field depth buffer instead of the image.
    pub dof_debug: bool,
    /// Scene rendering: linear HDR lighting with ACES filmic tone mapping,
    /// at this exposure.
    pub tonemap: bool,
    pub exposure: f32,
}

impl Default for PostUniform {
    fn default() -> Self {
        PostUniform {
            brightness: 1.0,
            contrast: 1.0,
            color_mode: 0,
            vignette: false,
            scanlines: false,
            bloom: 0.0,
            dof_focus: 0.0,
            dof_radius: 0.0,
            chroma: 0.0,
            dof_debug: false,
            tonemap: false,
            exposure: 1.0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct BlitUniform {
    /// x: decode sRGB-encoded texels to linear (sRGB surface), y: opaque
    /// (ignore texture alpha), z: post-processing on, w: the texture holds
    /// CPU `0xAARRGGBB` words (bytes B,G,R,A) and needs a swizzle.
    flags: [f32; 4],
    /// brightness, contrast, colour mode, vignette
    post: [f32; 4],
    /// scanlines, screen height, bloom strength, unused
    post2: [f32; 4],
    /// depth-of-field focus distance, blur radius, chromatic aberration,
    /// unused (scene only: the texture's alpha holds log depth)
    lens: [f32; 4],
}

impl BlitUniform {
    pub(crate) fn new(srgb: bool, opaque: bool, post: Option<&PostUniform>, height: u32, bgra: bool) -> Self {
        let p = post.copied().unwrap_or_default();
        let f = |b: bool| if b { 1.0 } else { 0.0 };
        BlitUniform {
            flags: [f(srgb), f(opaque), f(post.is_some()), f(bgra)],
            post: [p.brightness, p.contrast, p.color_mode as f32, f(p.vignette)],
            post2: [f(p.scanlines), height as f32, p.bloom, 0.0],
            lens: [p.dof_focus, p.dof_radius, p.chroma, f(p.dof_debug)],
        }
    }
}

/// Bind group layout of the blit/post shader: texture, sampler, uniform.
pub(crate) fn blit_bind_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("blit"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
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
            // scene depth code for the depth of field (unused by uploads)
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

/// A fullscreen-triangle pipeline drawing a texture with the blit shader.
pub(crate) fn blit_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("blit"),
        source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("blit"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("blit"),
        layout: Some(&pl),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

pub(crate) const BLIT_WGSL: &str = r#"
struct U { flags: vec4<f32>, post: vec4<f32>, post2: vec4<f32>, lens: vec4<f32> };
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@group(0) @binding(2) var<uniform> u: U;
@group(0) @binding(3) var dtex: texture_2d<f32>;

struct VsOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    var p = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    var o: VsOut;
    o.pos = vec4(p[i], 0.0, 1.0);
    o.uv = vec2((p[i].x + 1.0) * 0.5, (1.0 - p[i].y) * 0.5);
    return o;
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3(2.4));
    return select(hi, lo, c <= vec3(0.04045));
}

fn grade(c_in: vec3<f32>, uv: vec2<f32>, frag_y: f32) -> vec3<f32> {
    var c = c_in;
    let mode = u32(u.post.z + 0.5);
    if (mode != 0u) {
        let l = dot(c, vec3(0.299, 0.587, 0.114));
        if (mode == 1u) { c = vec3(l); }
        else if (mode == 2u) { c = l * vec3(1.09, 0.90, 0.66); }
        else if (mode == 3u) { c = vec3(l * 0.23, l * 1.29 + 0.05, l * 0.35); }
        else { c = l * vec3(1.17, 0.74, 0.16); }
    }
    c = pow(clamp(c, vec3(0.0), vec3(1.0)), vec3(1.0 / u.post.x));
    c = (c - 0.5) * u.post.y + 0.5;
    if (u.post.w > 0.5) {
        let d = length((uv - 0.5) * vec2(1.0, 1.0)) * 1.414;
        let t = clamp((d - 0.45) / 0.6, 0.0, 1.0);
        c = c * (1.0 - 0.6 * t * t * (3.0 - 2.0 * t));
    }
    if (u.post2.x > 0.5) {
        let period = select(2.0, 3.0, u.post2.y > 1100.0);
        if (floor(frag_y) % period == period - 1.0) { c = c * 0.7; }
    }
    return clamp(c, vec3(0.0), vec3(1.0));
}

// Bright-pass bloom: two rings of taps around the pixel, weighted by how
// far each tap is above the threshold.
fn bloom(uv: vec2<f32>) -> vec3<f32> {
    let dim = vec2<f32>(textureDimensions(tex));
    let px = vec2(1.0 / dim.x, 1.0 / dim.y) * (dim.y / 720.0);
    var acc = vec3(0.0);
    for (var i = 0; i < 12; i = i + 1) {
        let a = f32(i) * 0.5236;
        let d = vec2(cos(a), sin(a));
        for (var k = 1; k <= 3; k = k + 1) {
            let r = f32(k) * 5.0;
            let s = textureSampleLevel(tex, smp, uv + d * r * px, 0.0).rgb;
            let l = dot(s, vec3(0.299, 0.587, 0.114));
            acc = acc + s * max(l - 0.72, 0.0) * (1.0 / f32(k));
        }
    }
    return acc / 12.0;
}

// Scene depth is stored in alpha as log(d/NEAR)/log(FAR/NEAR) (1 = sky).
const NEAR: f32 = 2.5;
const LOG_RANGE: f32 = 10.0858; // ln(60000 / 2.5)

fn depth_of(a: f32) -> f32 {
    return NEAR * exp(a * LOG_RANGE);
}

// Circle of confusion in pixels for a point at distance d: a thin lens
// focused at `lens.x` gives a blur diameter proportional to |1 - f/d|.
fn coc(a: f32, scale: f32) -> f32 {
    let d = depth_of(a);
    return clamp(u.lens.y * scale * abs(1.0 - u.lens.x / d), 0.0, 22.0 * scale);
}

// Single-pass gather bokeh: samples on a golden-angle spiral; each sample
// counts only if its own blur reaches this pixel, and background samples
// cannot spread over a sharper foreground.  Bright samples weigh more, so
// highlights bloom into discs like a real lens.
fn depth_of_field(uv: vec2<f32>, center: vec4<f32>) -> vec3<f32> {
    let dim = vec2<f32>(textureDimensions(tex));
    let px = vec2(1.0 / dim.x, 1.0 / dim.y);
    let scale = dim.y / 720.0;
    let c0 = coc(textureSampleLevel(dtex, smp, uv, 0.0).r, scale);
    let a0 = textureSampleLevel(dtex, smp, uv, 0.0).r;
    let max_r = 22.0 * scale;
    var acc = center.rgb;
    var tot = 1.0;
    var radius = 1.0;
    var ang = 0.0;
    for (var i = 0; i < 90; i = i + 1) {
        if (radius > max_r) { break; }
        let tc = uv + vec2(cos(ang), sin(ang)) * radius * px;
        let s = textureSampleLevel(tex, smp, tc, 0.0);
        let sa = textureSampleLevel(dtex, smp, tc, 0.0).r;
        var sc = coc(sa, scale);
        if (sa > a0) { sc = min(sc, c0 * 2.0); }
        let m = smoothstep(radius - 0.5, radius + 0.5, sc);
        let l = dot(s.rgb, vec3(0.299, 0.587, 0.114));
        let w = 1.0 + 3.0 * max(l - 0.7, 0.0);
        acc = acc + mix(acc / tot, s.rgb, m) * w;
        tot = tot + w;
        ang = ang + 2.39996323;
        radius = radius + 1.6 * scale / radius;
    }
    return acc / tot;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    var c = textureSample(tex, smp, in.uv);
    if (u.flags.w > 0.5) { c = c.bgra; }
    let depth_code = c.a;
    if (u.flags.y > 0.5) { c.a = 1.0; }
    var rgb = c.rgb;
    if (u.lens.x > 0.0) { rgb = depth_of_field(in.uv, vec4(rgb, depth_code)); }
    if (u.lens.w > 0.5) {
        let a = textureSampleLevel(dtex, smp, in.uv, 0.0).r;
        let f = log(max(u.lens.x, 2.5) / 2.5) / 10.0858;
        // grey = depth, red = in front of the focus plane, blue = behind
        rgb = vec3(a) * 0.6 + select(vec3(0.0, 0.0, 0.4), vec3(0.4, 0.0, 0.0), a < f);
    }
    if (u.lens.z > 0.0) {
        // lateral chromatic aberration: red and blue land at slightly
        // different magnifications towards the frame edges
        let d = in.uv - 0.5;
        let k = u.lens.z * 0.0025 * dot(d, d) * 4.0;
        let r = textureSampleLevel(tex, smp, 0.5 + d * (1.0 + k), 0.0).r;
        let b = textureSampleLevel(tex, smp, 0.5 + d * (1.0 - k), 0.0).b;
        rgb = rgb + vec3(r - c.r, 0.0, b - c.b);
    }
    if (u.post2.z > 0.0) { rgb = rgb + bloom(in.uv) * u.post2.z * 2.2; }
    if (u.flags.z > 0.5) { rgb = grade(rgb, in.uv, in.pos.y); }
    if (u.flags.x > 0.5) { rgb = to_linear(rgb); }
    // texels are premultiplied (the overlay) or opaque
    return vec4(rgb, c.a);
}
"#;

/// A texture the CPU writes every frame (software frame or UI overlay).
struct Upload {
    tex: wgpu::Texture,
    bind: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    size: (u32, u32),
}

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// `None` for headless capture.
    surface: Option<wgpu::Surface<'static>>,
    config: wgpu::SurfaceConfiguration,
    /// The surface stores sRGB; shaders must output linear colour.
    pub srgb: bool,
    pub adapter_name: String,
    pub backend: String,
    blit_layout: wgpu::BindGroupLayout,
    blit_opaque: wgpu::RenderPipeline,
    blit_over: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    frame: Option<Upload>,
    overlay: Option<Upload>,
    pub scene: Option<SceneRenderer>,
    /// GPU pass timing (native, `FLYBY_GPU_TIMING=1`).
    pub timer: Option<timer::GpuTimer>,
}

impl Gpu {
    /// Set up the device for `surface` (already created from `instance`).
    pub async fn new(
        instance: &wgpu::Instance,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<Gpu, String> {
        Self::create(instance, Some(surface), width, height).await
    }

    /// A device without a window, rendering into an offscreen texture that
    /// [`Gpu::capture_scene`] reads back (headless shots and tests).
    pub async fn new_headless(width: u32, height: u32) -> Result<Gpu, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        Self::create(&instance, None, width, height).await
    }

    async fn create(
        instance: &wgpu::Instance,
        surface: Option<wgpu::Surface<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Gpu, String> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: surface.as_ref(),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|e| format!("no GPU adapter: {e}"))?;
        let info = adapter.get_info();
        #[cfg(not(target_arch = "wasm32"))]
        let timing = std::env::var_os("FLYBY_GPU_TIMING").is_some()
            && adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        #[cfg(target_arch = "wasm32")]
        let timing = false;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("flyby2"),
                required_features: if timing {
                    wgpu::Features::TIMESTAMP_QUERY
                } else {
                    wgpu::Features::empty()
                },
                required_limits: wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no GPU device: {e}"))?;
        let config = match &surface {
            Some(surface) => {
                let mut config = surface
                    .get_default_config(&adapter, width.max(1), height.max(1))
                    .ok_or("surface not supported by the adapter")?;
                let caps = surface.get_capabilities(&adapter);
                // Prefer a non-sRGB format so CPU colours pass through unchanged.
                if let Some(f) = caps.formats.iter().find(|f| !f.has_srgb_suffix()) {
                    config.format = *f;
                }
                config.present_mode = wgpu::PresentMode::AutoVsync;
                if let Some(m) = caps
                    .alpha_modes
                    .iter()
                    .find(|m| **m == wgpu::CompositeAlphaMode::Opaque)
                {
                    config.alpha_mode = *m;
                }
                surface.configure(&device, &config);
                config
            }
            None => wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                format: wgpu::TextureFormat::Rgba8Unorm,
                width: width.max(1),
                height: height.max(1),
                present_mode: wgpu::PresentMode::AutoVsync,
                desired_maximum_frame_latency: 2,
                alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                view_formats: vec![],
                color_space: Default::default(),
            },
        };
        let srgb = config.format.has_srgb_suffix();

        let blit_layout = blit_bind_layout(&device);
        let blit_opaque = blit_pipeline(&device, &blit_layout, config.format, None);
        let blit_over = blit_pipeline(
            &device,
            &blit_layout,
            config.format,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("blit"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let msaa4 = [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Depth32Float]
            .iter()
            .all(|f| adapter.get_texture_format_features(*f).flags.sample_count_supported(4));
        let scene = SceneRenderer::new(&device, msaa4, config.format, srgb);
        let timer = timing.then(|| timer::GpuTimer::new(&device, &queue));
        Ok(Gpu {
            timer,
            device,
            queue,
            surface,
            config,
            srgb,
            adapter_name: info.name.clone(),
            backend: format!("{:?}", info.backend),
            blit_layout,
            blit_opaque,
            blit_over,
            sampler,
            frame: None,
            overlay: None,
            scene: Some(scene),
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        if (self.config.width, self.config.height) != (width, height) {
            self.config.width = width;
            self.config.height = height;
            if let Some(s) = &self.surface {
                s.configure(&self.device, &self.config);
            }
        }
    }

    /// Wait for the display (default) or present as fast as possible.
    pub fn set_vsync(&mut self, on: bool) {
        self.config.present_mode = if on {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        if let Some(s) = &self.surface {
            s.configure(&self.device, &self.config);
        }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Upload `px` (`w`x`h`) into the frame or overlay texture; with
    /// `dirty` (x0, y0, x1, y1) only that box changed since the last upload.
    fn upload(&mut self, which: bool, px: &[u32], w: u32, h: u32, dirty: Option<[u32; 4]>) {
        let slot = if which { &mut self.overlay } else { &mut self.frame };
        let mut dirty = dirty;
        if slot.as_ref().map(|u| u.size) != Some((w, h)) {
            dirty = None;
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("upload"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                // RGBA8 everywhere (WebGL2 has no BGRA textures); the shader
                // swizzles the CPU's B,G,R,A bytes.
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("blit"),
                contents: bytemuck::bytes_of(&BlitUniform {
                    flags: [0.0; 4],
                    post: [1.0, 1.0, 0.0, 0.0],
                    post2: [0.0; 4],
                    lens: [0.0; 4],
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let view = tex.create_view(&Default::default());
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("blit"),
                layout: &self.blit_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                ],
            });
            *slot = Some(Upload {
                tex,
                bind,
                uniform,
                size: (w, h),
            });
        }
        let up = slot.as_ref().unwrap();
        let [x0, y0, x1, y1] = dirty
            .map(|[x0, y0, x1, y1]| [x0, y0, x1.min(w), y1.min(h)])
            .unwrap_or([0, 0, w, h]);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        // 0xAARRGGBB little-endian is B,G,R,A.  The box is read straight
        // out of the frame, rows `w` pixels apart.
        let start = (y0 * w + x0) as usize;
        let end = ((y1 - 1) * w + x1) as usize;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &up.tex,
                mip_level: 0,
                origin: wgpu::Origin3d { x: x0, y: y0, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&px[start..end]),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * w),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: x1 - x0,
                height: y1 - y0,
                depth_or_array_layers: 1,
            },
        );
    }

    fn set_blit_uniform(&self, overlay: bool, opaque: bool, post: Option<&PostUniform>) {
        let up = if overlay { &self.overlay } else { &self.frame };
        let Some(up) = up else { return };
        let u = BlitUniform::new(self.srgb, opaque, post, self.config.height, true);
        self.queue.write_buffer(&up.uniform, 0, bytemuck::bytes_of(&u));
    }

    fn acquire(&mut self) -> Option<wgpu::SurfaceTexture> {
        let surface = self.surface.as_ref()?;
        match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => Some(t),
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                surface.configure(&self.device, &self.config);
                Some(t)
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(&self.device, &self.config);
                None
            }
            _ => None,
        }
    }

    /// Present a CPU frame (`0x00RRGGBB`, `w`x`h`), stretched to the window.
    pub fn present_software(&mut self, px: &[u32], w: u32, h: u32) {
        if px.len() < (w * h) as usize || w == 0 || h == 0 {
            return;
        }
        self.upload(false, px, w, h, None);
        self.set_blit_uniform(false, true, None);
        let Some(target) = self.acquire() else { return };
        let view = target.texture.create_view(&Default::default());
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("present"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.blit_opaque);
            pass.set_bind_group(0, &self.frame.as_ref().unwrap().bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([enc.finish()]);
        self.queue.present(target);
    }

    /// Encode the scene, post-processing and UI overlay into `view`.
    #[allow(clippy::too_many_arguments)]
    fn encode_scene(
        &mut self,
        enc: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        scene: &scene::Scene,
        overlay: &[u32],
        ow: u32,
        oh: u32,
        dirty: Option<[u32; 4]>,
        post: &PostUniform,
    ) {
        let (w, h) = self.size();
        let has_overlay = overlay.len() >= (ow * oh) as usize && ow > 0 && oh > 0;
        if has_overlay {
            self.upload(true, overlay, ow, oh, dirty);
            self.set_blit_uniform(true, false, None);
        }
        if let Some(t) = &mut self.timer {
            t.collect(&self.device);
        }
        if let Some(sr) = &mut self.scene {
            sr.render(
                &self.device,
                &self.queue,
                enc,
                view,
                (w, h),
                scene,
                post,
                &mut self.timer,
            );
        }
        if has_overlay {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlay"),
                timestamp_writes: self.timer.as_mut().and_then(|t| t.pass("overlay")),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.blit_over);
            pass.set_bind_group(0, &self.overlay.as_ref().unwrap().bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Render `scene` on the GPU, post-process it, and composite the UI
    /// `overlay` (premultiplied `0xAARRGGBB`, `ow`x`oh`) on top; `dirty`
    /// is the box of the overlay that changed since the last call (None:
    /// all of it, see [`crate::engine::Engine::overlay_dirty`]).
    pub fn present_scene(
        &mut self,
        scene: &scene::Scene,
        overlay: &[u32],
        ow: u32,
        oh: u32,
        dirty: Option<[u32; 4]>,
        post: &PostUniform,
    ) {
        let Some(target) = self.acquire() else { return };
        let view = target.texture.create_view(&Default::default());
        let mut enc = self.device.create_command_encoder(&Default::default());
        self.encode_scene(&mut enc, &view, scene, overlay, ow, oh, dirty, post);
        if let Some(t) = &mut self.timer {
            t.finish(&mut enc);
        }
        self.queue.submit([enc.finish()]);
        if let Some(t) = &mut self.timer {
            t.after_submit();
        }
        self.queue.present(target);
    }

    /// Headless: render like [`Gpu::present_scene`] into an offscreen
    /// texture and read it back as `0x00RRGGBB` pixels.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn capture_scene(
        &mut self,
        scene: &scene::Scene,
        overlay: &[u32],
        ow: u32,
        oh: u32,
        post: &PostUniform,
    ) -> Result<Vec<u32>, String> {
        let (w, h) = self.size();
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("capture"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&Default::default());
        let mut enc = self.device.create_command_encoder(&Default::default());
        self.encode_scene(&mut enc, &view, scene, overlay, ow, oh, None, post);
        let row = (4 * w).next_multiple_of(256);
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("capture"),
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([enc.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buf.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .map_err(|e| e.to_string())?;
        rx.recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        let data = buf.get_mapped_range(..).map_err(|e| format!("{e:?}"))?;
        let bgra = self.config.format == wgpu::TextureFormat::Bgra8Unorm;
        let mut out = Vec::with_capacity((w * h) as usize);
        for y in 0..h as usize {
            for px in data[y * row as usize..][..4 * w as usize].as_chunks::<4>().0 {
                let (r, g, b) = if bgra {
                    (px[2], px[1], px[0])
                } else {
                    (px[0], px[1], px[2])
                };
                out.push(((r as u32) << 16) | ((g as u32) << 8) | b as u32);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    /// Parse and validate every shader, so WGSL errors show up in
    /// `cargo test` with a readable message instead of a GPU panic.
    #[test]
    fn shaders_validate() {
        for (name, src) in [
            ("blit", super::BLIT_WGSL),
            ("scene", super::scene_renderer::SCENE_WGSL),
            ("post", super::scene_renderer::POST_WGSL),
        ] {
            let module =
                naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(src)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
                .validate(&module)
                .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
    }
}
