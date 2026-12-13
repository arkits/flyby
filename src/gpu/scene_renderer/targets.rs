//! Render targets of the scene and post passes, and the bind groups
//! over them.

use super::*;

pub(super) struct Targets {
    pub(super) size: (u32, u32),
    pub(super) msaa: Option<wgpu::TextureView>,
    pub(super) depth: wgpu::TextureView,
    pub(super) resolve: wgpu::TextureView,
    pub(super) dcode: wgpu::TextureView,
    pub(super) dcode_depth: wgpu::TextureView,
    /// Half resolution: colour + depth code, bokeh; per-tile blur maxima
    /// (raw, dilated); quarter-resolution bloom.
    pub(super) half: wgpu::TextureView,
    pub(super) half_dof: wgpu::TextureView,
    pub(super) tiles: wgpu::TextureView,
    pub(super) tiles_dilated: wgpu::TextureView,
    pub(super) bloom: wgpu::TextureView,
    pub(super) prep_bind: wgpu::BindGroup,
    pub(super) tile_bind: wgpu::BindGroup,
    pub(super) dilate_bind: wgpu::BindGroup,
    pub(super) fx_bind: wgpu::BindGroup,
    pub(super) bloom_bind: wgpu::BindGroup,
    pub(super) post_bind: wgpu::BindGroup,
}

impl SceneRenderer {
    pub(super) fn targets(&mut self, device: &wgpu::Device, size: (u32, u32)) {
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
}

pub(super) fn globals_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    globals: &wgpu::Buffer,
    shadows: &Shadows,
    materials: &materials::Materials,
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
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&materials.surfaces),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&materials.noise),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(&materials.sampler),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::TextureView(&materials.aerial),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::Sampler(&materials.aerial_sampler),
            },
        ],
    })
}

/// Bind group layout of the post shader: scene, sampler, uniform, depth
/// code and three auxiliary textures (see `POST_WGSL`).
pub(super) fn post_bind_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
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
