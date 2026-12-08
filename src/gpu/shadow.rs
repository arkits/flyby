//! Cascaded shadow maps for the sun.
//!
//! Three orthographic depth maps from the light cover successive slices of
//! the view (near the camera finely, far coarsely); aircraft and the
//! airfield's solid geometry cast into them, and every lit surface looks
//! them up (`shadow()` in `scene.wgsl`).  Beyond the last slice the
//! renderer falls back to the flattened ground shadow.  Each slice's box is
//! a sphere around that part of the view, snapped to whole texels in light
//! space so the shadows do not shimmer as the camera moves.

pub const CASCADES: usize = 3;
/// Slice boundaries: distance from the eye in metres.
pub const SPLITS: [f32; CASCADES + 1] = [0.0, 90.0, 600.0, 3000.0];
pub const SIZE: u32 = 2048;
/// How far towards the sun each box reaches past its slice, so casters
/// high above (aircraft over a low camera) still land in the map.
const REACH: f32 = 8000.0;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

const WGSL: &str = "
@group(0) @binding(0) var<uniform> m: mat4x4<f32>;
@vertex
fn vs(@location(0) pos: vec3<f32>) -> @builtin(position) vec4<f32> {
    return m * vec4(pos, 1.0);
}
";

/// The sun's light space: right, up and the direction towards the sun.
fn basis(l: [f32; 3]) -> [[f32; 3]; 3] {
    let r = norm(cross([0.0, 1.0, 0.0], l));
    let u = cross(l, r);
    [r, u, l]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

fn unproject(m: &[[f32; 4]; 4], x: f32, y: f32, z: f32) -> [f32; 3] {
    let p: Vec<f32> = (0..4)
        .map(|r| m[0][r] * x + m[1][r] * y + m[2][r] * z + m[3][r])
        .collect();
    [p[0] / p[3], p[1] / p[3], p[2] / p[3]]
}

/// Clip-from-world matrices of the cascades (column-major) for a camera at
/// `eye` with the given world-from-clip matrix, and each map's texel size
/// in metres.
pub fn fit(
    inv_view_proj: &[[f32; 4]; 4],
    eye: [f32; 3],
    light: [f32; 3],
) -> ([[[f32; 4]; 4]; CASCADES], [f32; CASCADES]) {
    let [r, u, l] = basis(light);
    // view rays through the four frustum corners
    let rays: Vec<[f32; 3]> = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
        .iter()
        .map(|&(x, y)| {
            let f = unproject(inv_view_proj, x, y, 1.0);
            norm([f[0] - eye[0], f[1] - eye[1], f[2] - eye[2]])
        })
        .collect();
    let mut mats = [[[0.0; 4]; 4]; CASCADES];
    let mut texel = [0.0; CASCADES];
    for k in 0..CASCADES {
        let pts: Vec<[f32; 3]> = [SPLITS[k], SPLITS[k + 1]]
            .iter()
            .flat_map(|&d| {
                rays.iter()
                    .map(move |v| [eye[0] + v[0] * d, eye[1] + v[1] * d, eye[2] + v[2] * d])
            })
            .collect();
        let mut c = [0.0f32; 3];
        for p in &pts {
            for i in 0..3 {
                c[i] += p[i] / pts.len() as f32;
            }
        }
        let rad = pts
            .iter()
            .map(|p| {
                dot(
                    [p[0] - c[0], p[1] - c[1], p[2] - c[2]],
                    [p[0] - c[0], p[1] - c[1], p[2] - c[2]],
                )
            })
            .fold(0.0f32, f32::max)
            .sqrt();
        // a radius in whole metres (steady while the view turns), centre
        // snapped to texels in light space
        let rad = (rad * 1.05).ceil().max(1.0);
        let t = 2.0 * rad / SIZE as f32;
        let cx = (dot(c, r) / t).round() * t;
        let cy = (dot(c, u) / t).round() * t;
        let cz = dot(c, l);
        let (z0, z1) = (cz - rad, cz + rad + REACH);
        let dz = z1 - z0;
        // rows: x = (p.r - cx) / rad, y = (p.u - cy) / rad,
        // depth = (z1 - p.l) / dz (0 next to the sun)
        let rows = [
            [r[0] / rad, r[1] / rad, r[2] / rad, -cx / rad],
            [u[0] / rad, u[1] / rad, u[2] / rad, -cy / rad],
            [-l[0] / dz, -l[1] / dz, -l[2] / dz, z1 / dz],
            [0.0, 0.0, 0.0, 1.0],
        ];
        for (row, vals) in rows.iter().enumerate() {
            for col in 0..4 {
                mats[k][col][row] = vals[col];
            }
        }
        texel[k] = t;
    }
    (mats, texel)
}

pub struct Shadows {
    pub size: u32,
    pipeline: wgpu::RenderPipeline,
    uniforms: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    layers: Vec<wgpu::TextureView>,
    /// All cascades, for sampling.
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
}

impl Shadows {
    /// Maps of `size` squared texels (1 when shadows are off: the scene
    /// shader still needs something bound).
    pub fn new(device: &wgpu::Device, size: u32, vertex_stride: u64) -> Self {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow map"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: CASCADES as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2Array),
        });
        let layers = (0..CASCADES as u32)
            .map(|k| {
                tex.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("shadow cascade"),
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: k,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let view = tex.create_view(&wgpu::TextureViewDescriptor {
            label: Some("shadow maps"),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow caster"),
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
        let uniforms = (0..CASCADES)
            .map(|_| {
                let buf = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("shadow cascade"),
                    size: 64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("shadow cascade"),
                    layout: &layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buf.as_entire_binding(),
                    }],
                });
                (buf, bind)
            })
            .collect();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow"),
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let attrs = wgpu::vertex_attr_array![0 => Float32x3];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: vertex_stride,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attrs,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: Default::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        Shadows {
            size,
            pipeline,
            uniforms,
            layers,
            view,
            sampler,
        }
    }

    /// Render the casters into every cascade: `draws` are vertex buffers
    /// with the vertex ranges to draw from each.
    pub fn render(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        mats: &[[[f32; 4]; 4]; CASCADES],
        draws: &[(&wgpu::Buffer, std::ops::Range<u32>)],
    ) {
        for k in 0..CASCADES {
            queue.write_buffer(&self.uniforms[k].0, 0, bytemuck::cast_slice(&mats[k]));
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow cascade"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.layers[k],
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.uniforms[k].1, &[]);
            for (buf, range) in draws {
                if !range.is_empty() {
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(range.clone(), 0..1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(m: &[[f32; 4]; 4], p: [f32; 3]) -> [f32; 3] {
        let c: Vec<f32> = (0..4)
            .map(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r])
            .collect();
        [c[0] / c[3], c[1] / c[3], c[2] / c[3]]
    }

    #[test]
    fn cascades_cover_the_view_and_stay_on_texels() {
        use crate::gpu::scene::{camera, f32m, invert};
        use crate::impulse::types::{Point, PosAtt};
        let pa = PosAtt {
            p: Point::new(10.0, 100.0, 20.0),
            ..Default::default()
        };
        let (vp, e) = camera(&pa, 1280.0, 720.0, None);
        let inv = f32m(&invert(&vp));
        let eye = [e[0] as f32, e[1] as f32, e[2] as f32];
        let ahead = unproject(&inv, 0.0, 0.0, 1.0);
        let fwd = norm([ahead[0] - eye[0], ahead[1] - eye[1], ahead[2] - eye[2]]);
        let l = norm([0.32, 0.88, 0.36]);
        let (mats, texel) = fit(&inv, eye, l);
        for k in 0..CASCADES {
            // points along the view axis in this slice land inside the map
            let d = 0.5 * (SPLITS[k] + SPLITS[k + 1]);
            let at = |up: f32| [eye[0] + fwd[0] * d, eye[1] + fwd[1] * d + up, eye[2] + fwd[2] * d];
            let p = apply(&mats[k], at(0.0));
            assert!(p[0].abs() < 1.0 && p[1].abs() < 1.0, "cascade {k}: {p:?}");
            assert!((0.0..=1.0).contains(&p[2]), "cascade {k} depth {p:?}");
            // casters high above sort nearer the sun than the ground below
            let hi = apply(&mats[k], at(500.0));
            assert!(hi[2] < p[2]);
            assert!(texel[k] > 0.0);
        }
        assert!(texel[0] < 0.15, "near cascade is fine: {}", texel[0]);
        // the same view gives the same maps
        assert_eq!(mats, fit(&inv, eye, l).0);
    }
}
