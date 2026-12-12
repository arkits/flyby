//! Simulator-only surface scans and a periodic scalar field for cloud sampling.
use wgpu::util::{DeviceExt, TextureDataOrder};

pub(super) struct Materials {
    pub surfaces: wgpu::TextureView,
    pub noise: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
}

const PHOTOS: [&[u8]; 3] = [
    include_bytes!("../../../assets/materials/aerial_grass_rock.jpg"),
    include_bytes!("../../../assets/materials/asphalt_02.jpg"),
    include_bytes!("../../../assets/materials/hangar_concrete_floor.jpg"),
];

// The shader uses display-space albedo multipliers. Average in that space,
// packing each layer's full pyramid contiguously for a single wgpu upload.
fn pyramid(jpeg: &[u8], out: &mut Vec<u8>) {
    let mut decoder = jpeg_decoder::Decoder::new(jpeg);
    let rgb = decoder.decode().expect("embedded surface scan");
    let info = decoder.info().unwrap();
    assert_eq!(
        (info.width, info.height, info.pixel_format),
        (1024, 1024, jpeg_decoder::PixelFormat::RGB24)
    );
    let mut start = out.len();
    for p in rgb.chunks_exact(3) {
        out.extend([p[0], p[1], p[2], 255]);
    }
    let mut side = 1024;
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
        let (side, levels, n) = if queue.is_some() {
            scans.reserve(3 * 4 * 1024 * 1024 * 4 / 3);
            for photo in PHOTOS {
                pyramid(photo, &mut scans);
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
            noise: make(
                "cloud volume",
                wgpu::TextureDimension::D3,
                n,
                n,
                1,
                wgpu::TextureFormat::R8Unorm,
                &noise,
            ),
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
