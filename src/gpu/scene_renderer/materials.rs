//! Simulator-only surface scans and a periodic scalar field for cloud sampling.
use wgpu::util::{DeviceExt, TextureDataOrder};

pub(super) struct Materials {
    pub surfaces: wgpu::TextureView,
    /// Aerial photographs of the terrain: layer 0 near (±8 km), 1 far (±40 km), 2 close (±2.56 km).
    pub aerial: wgpu::TextureView,
    pub noise: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub aerial_sampler: wgpu::Sampler,
}

const PHOTOS: [&[u8]; 3] = [
    include_bytes!("../../../assets/materials/aerial_grass_rock.jpg"),
    include_bytes!("../../../assets/materials/asphalt_02.jpg"),
    include_bytes!("../../../assets/materials/hangar_concrete_floor.jpg"),
];

/// The aerial photographs (`assets/terrain/jackson_*.jpg`, 4096 px square)
/// are not embedded: the page fetches them after start-up and the
/// native build reads them from disk.  Until they arrive each layer is its
/// photograph's mean colour.
const AERIAL_MEAN: [[u8; 4]; AERIAL_LAYERS] = [[105, 105, 90, 255], [86, 91, 77, 255], [110, 108, 94, 255]];
/// Layers: 0 near (±8 km), 1 far (±40 km), 2 close (±2.56 km).
pub const AERIAL_LAYERS: usize = 3;
/// The photographs' files, by layer.
pub const AERIAL_FILES: [&str; AERIAL_LAYERS] = ["jackson_near.jpg", "jackson_far.jpg", "jackson_close.jpg"];

fn decode_rgba(jpeg: &[u8], side: usize) -> Vec<u8> {
    let mut decoder = jpeg_decoder::Decoder::new(jpeg);
    let rgb = decoder.decode().expect("embedded surface scan");
    let info = decoder.info().unwrap();
    assert_eq!(
        (info.width, info.height, info.pixel_format),
        (side as u16, side as u16, jpeg_decoder::PixelFormat::RGB24)
    );
    let mut out = Vec::with_capacity(side * side * 16 / 3);
    for p in rgb.chunks_exact(3) {
        out.extend([p[0], p[1], p[2], 255]);
    }
    out
}

// The shader uses display-space albedo multipliers. Average in that space,
// appending the mip chain of the `side`-square RGBA image at `start`.
fn pyramid(out: &mut Vec<u8>, mut start: usize, mut side: usize) {
    while side > 1 {
        let next = out.len();
        for y in (0..side).step_by(2) {
            for x in (0..side).step_by(2) {
                let i = start + 4 * (y * side + x);
                for c in 0..3 {
                    let j = i + c;
                    let sum =
                        out[j] as u16 + out[j + 4] as u16 + out[j + 4 * side] as u16 + out[j + 4 * side + 4] as u16;
                    out.push(((sum + 2) / 4) as u8);
                }
                out.push(255);
            }
        }
        start = next;
        side /= 2;
    }
}

/// Read and decode the aerial photographs (native): from `$FLYBY_ASSETS`,
/// `assets/` beside the executable or two levels up (`target/release`), the
/// working directory, or the source tree.
#[cfg(not(target_arch = "wasm32"))]
pub fn aerial_from_disk() -> Option<[(u32, Vec<u8>); AERIAL_LAYERS]> {
    use std::path::PathBuf;
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(d) = std::env::var_os("FLYBY_ASSETS") {
        roots.push(d.into());
    }
    if let Some(exe) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()))
    {
        roots.push(exe.join("assets"));
        roots.push(exe.join("../../assets"));
    }
    roots.push("assets".into());
    roots.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets"));
    let dir = roots
        .into_iter()
        .map(|r| r.join("terrain"))
        .find(|d| d.join("jackson_far.jpg").is_file())?;
    let load = |name: &str| -> Option<(u32, Vec<u8>)> {
        let bytes = std::fs::read(dir.join(name)).ok()?;
        let mut decoder = jpeg_decoder::Decoder::new(bytes.as_slice());
        let rgb = decoder.decode().ok()?;
        let info = decoder.info()?;
        if info.width != info.height || info.pixel_format != jpeg_decoder::PixelFormat::RGB24 {
            return None;
        }
        let mut out = Vec::with_capacity(rgb.len() / 3 * 4);
        for p in rgb.chunks_exact(3) {
            out.extend([p[0], p[1], p[2], 255]);
        }
        Some((info.width as u32, out))
    };
    let mut out = Vec::new();
    for f in AERIAL_FILES {
        out.push(load(f)?);
    }
    out.try_into().ok()
}

/// Upload the photographs (RGBA, same power-of-two side) with their mip
/// chains.  Devices that cannot hold the full size (some WebGL2) get the
/// pyramid from the first level that fits.
pub(super) fn aerial_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    photos: [(u32, Vec<u8>); AERIAL_LAYERS],
) -> Option<wgpu::TextureView> {
    let full = photos[0].0;
    if !full.is_power_of_two()
        || photos
            .iter()
            .any(|(s, px)| *s != full || px.len() != (full * full * 4) as usize)
    {
        return None;
    }
    let max = device.limits().max_texture_dimension_2d.max(1);
    let mut side = full;
    while side > max {
        side /= 2;
    }
    let levels = side.ilog2() + 1;
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("aerial photographs"),
        texture_binding_view_dimension: None,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        mip_level_count: levels,
        size: wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: AERIAL_LAYERS as u32,
        },
        sample_count: 1,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (layer, (_, mut px)) in photos.into_iter().enumerate() {
        pyramid(&mut px, 0, full as usize);
        let (mut offset, mut s) = (0usize, full);
        let mut level = 0;
        while s >= 1 {
            let n = (s * s * 4) as usize;
            if s <= side {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &tex,
                        mip_level: level,
                        origin: wgpu::Origin3d {
                            x: 0,
                            y: 0,
                            z: layer as u32,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &px[offset..offset + n],
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(s * 4),
                        rows_per_image: Some(s),
                    },
                    wgpu::Extent3d {
                        width: s,
                        height: s,
                        depth_or_array_layers: 1,
                    },
                );
                level += 1;
            }
            offset += n;
            if s == 1 {
                break;
            }
            s /= 2;
        }
    }
    Some(tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    }))
}

impl Materials {
    // Tiny bindings keep Classic from paying for JPEG decoding or the volume.
    pub fn new(device: &wgpu::Device, queue: Option<&wgpu::Queue>) -> Self {
        let make = |label, dimension, side, layers, mip_level_count, format, bytes: &[u8]| {
            let desc = wgpu::TextureDescriptor {
                label: Some(label),
                texture_binding_view_dimension: None,
                dimension,
                format,
                mip_level_count,
                size: wgpu::Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: layers,
                },
                sample_count: 1,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            };
            let tex = if let Some(q) = queue {
                device.create_texture_with_data(q, &desc, TextureDataOrder::LayerMajor, bytes)
            } else {
                device.create_texture(&desc)
            };
            tex.create_view(&Default::default())
        };
        let mut scans = Vec::new();
        let mut noise = Vec::new();
        let aerial: Vec<u8> = if queue.is_some() {
            AERIAL_MEAN.concat()
        } else {
            Vec::new()
        };
        let (side, levels, n) = if queue.is_some() {
            scans.reserve(3 * 4 * 1024 * 1024 * 4 / 3);
            for photo in PHOTOS {
                let start = scans.len();
                scans.extend(decode_rgba(photo, 1024));
                pyramid(&mut scans, start, 1024);
            }
            let mut seed = 42u32;
            for _ in 0..64 * 64 * 64 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                noise.push((seed >> 24) as u8);
            }
            (1024, 11, 64)
        } else {
            (1, 1, 1)
        };
        Self {
            surfaces: make(
                "surface scans",
                wgpu::TextureDimension::D2,
                side,
                3,
                levels,
                wgpu::TextureFormat::Rgba8Unorm,
                &scans,
            ),
            aerial: make(
                "aerial photographs",
                wgpu::TextureDimension::D2,
                1,
                AERIAL_LAYERS as u32,
                1,
                wgpu::TextureFormat::Rgba8Unorm,
                &aerial,
            ),
            noise: make(
                "cloud volume",
                wgpu::TextureDimension::D3,
                n,
                n,
                1,
                wgpu::TextureFormat::R8Unorm,
                &noise,
            ),
            aerial_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("aerial photographs"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp: 16,
                ..Default::default()
            }),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("repeat materials"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                address_mode_w: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
        }
    }
}
