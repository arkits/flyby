//! Simulator-only surface scans and a periodic scalar field for cloud sampling.
use wgpu::util::{DeviceExt, TextureDataOrder};

pub(super) struct Materials {
    pub surfaces: wgpu::TextureView,
    /// Aerial photographs of the terrain: layer 0 near (±8 km), 1 far (±40 km).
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

const AERIAL: [&[u8]; 2] = [
    include_bytes!("../../../assets/terrain/jackson_near.jpg"),
    include_bytes!("../../../assets/terrain/jackson_far.jpg"),
];
const AERIAL_SIDE: u32 = 4096;

// The shader uses display-space albedo multipliers. Average in that space,
// packing each layer's full pyramid contiguously for a single wgpu upload.
fn pyramid(jpeg: &[u8], side: usize, out: &mut Vec<u8>) {
    let mut decoder = jpeg_decoder::Decoder::new(jpeg);
    let rgb = decoder.decode().expect("embedded surface scan");
    let info = decoder.info().unwrap();
    assert_eq!(
        (info.width, info.height, info.pixel_format),
        (side as u16, side as u16, jpeg_decoder::PixelFormat::RGB24)
    );
    let mut start = out.len();
    for p in rgb.chunks_exact(3) {
        out.extend([p[0], p[1], p[2], 255]);
    }
    let mut side = side;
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
        let mut aerial = Vec::new();
        let aerial_side = if queue.is_some() {
            // Devices that cannot hold the full size (some WebGL2) get the
            // pyramid from the first level that fits.
            let max = device.limits().max_texture_dimension_2d.max(1);
            let mut side = AERIAL_SIDE;
            while side > max {
                side /= 2;
            }
            let bytes = |s: u32| (s as usize * s as usize * 4 * 4 - 4) / 3; // whole pyramid
            let skip = bytes(AERIAL_SIDE) - bytes(side);
            let mut full = Vec::with_capacity(bytes(AERIAL_SIDE));
            for photo in AERIAL {
                full.clear();
                pyramid(photo, AERIAL_SIDE as usize, &mut full);
                aerial.extend_from_slice(&full[skip..]);
            }
            side
        } else {
            1
        };
        let (side, levels, n) = if queue.is_some() {
            scans.reserve(3 * 4 * 1024 * 1024 * 4 / 3);
            for photo in PHOTOS {
                pyramid(photo, 1024, &mut scans);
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
                aerial_side,
                2,
                aerial_side.ilog2() + 1,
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
