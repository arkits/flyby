//! glTF 2.0 aircraft import: a `.glb` (or a `.gltf` whose buffers are
//! embedded or beside it) becomes one of the port's own SRF models, so it
//! flies in every mode and draws in both renderers (`mdl_load`, drag and
//! drop on the web page).
//!
//! The meshes of the default scene are flattened with their node
//! transforms into triangles, coloured from each material's base colour
//! (times any vertex colours; an emissive material's faces are drawn
//! bright, like the original's `BRI` nozzles), welded by position (and by normal where
//! the file has normals, so its sharp edges stay sharp), mirrored into Blue
//! Impulse's left-handed axes (glTF: +X is the model's left, +Z its nose),
//! scaled and centred onto the bounding box of the model they replace, and
//! written out as SRF text that the port's loader reads like any other
//! model (normals, smooth-vertex flags, winding).

use crate::impulse::srf::Srf;

/// The port's loader averages vertex normals in O(vertices × faces);
/// beyond this a model should be decimated first.
pub const MAX_TRIANGLES: usize = 12000;

/// A loaded model and a line describing it.
pub struct Imported {
    pub srf: Srf,
    pub summary: String,
}

fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let bytes: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut acc = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            acc |= val(c)? << (18 - 6 * i);
        }
        let n = chunk.len() * 6 / 8;
        out.extend_from_slice(&acc.to_be_bytes()[1..1 + n]);
    }
    Some(out)
}

fn mul(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut m = [[0.0; 4]; 4];
    for (c, col) in m.iter_mut().enumerate() {
        for (r, v) in col.iter_mut().enumerate() {
            *v = (0..4).map(|k| a[k][r] * b[c][k]).sum();
        }
    }
    m
}

fn apply(m: &[[f32; 4]; 4], p: [f32; 3]) -> [f64; 3] {
    let v = |r: usize| (m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r]) as f64;
    [v(0), v(1), v(2)]
}

/// sRGB 0..255 from a linear component.
fn srgb(c: f32) -> u32 {
    let c = c.clamp(0.0, 1.0) as f64;
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * libm::pow(c, 1.0 / 2.4) - 0.055
    };
    libm::round(s * 255.0) as u32
}

/// Corner positions, an sRGB colour and the corners' normals.
/// (corners, sRGB colour, corner normals, emissive: drawn bright)
type Tri = ([[f64; 3]; 3], [u32; 3], [[f32; 3]; 3], bool);

/// Read a glTF / GLB file.  `load_uri` fetches an external buffer named
/// by a relative URI (None: only embedded data).  The result is fitted to
/// `fit_to`'s bounding box when given.
pub fn import(
    bytes: &[u8],
    load_uri: &dyn Fn(&str) -> Option<Vec<u8>>,
    fit_to: Option<&Srf>,
) -> Result<Imported, String> {
    let gltf = gltf::Gltf::from_slice(bytes).map_err(|e| format!("not a glTF 2.0 file: {e}"))?;
    let mut buffers: Vec<Vec<u8>> = Vec::new();
    for b in gltf.buffers() {
        let data = match b.source() {
            gltf::buffer::Source::Bin => gltf.blob.clone().ok_or("missing GLB binary chunk")?,
            gltf::buffer::Source::Uri(uri) => {
                if let Some(rest) = uri.strip_prefix("data:") {
                    let b64 = rest.split_once(";base64,").map(|x| x.1).ok_or("unsupported data URI")?;
                    decode_base64(b64).ok_or("bad base64 data")?
                } else {
                    load_uri(uri).ok_or_else(|| format!("cannot read buffer {uri}"))?
                }
            }
        };
        if data.len() < b.length() {
            return Err(format!("buffer {} is short", b.index()));
        }
        buffers.push(data);
    }
    let scene = gltf
        .default_scene()
        .or_else(|| gltf.scenes().next())
        .ok_or("the file has no scene")?;

    // triangles: three positions, a colour and the corners' normals (zero
    // when the file has none)
    let mut tris: Vec<Tri> = Vec::new();
    let ident = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let mut stack: Vec<(gltf::Node, [[f32; 4]; 4])> = scene.nodes().map(|n| (n, ident)).collect();
    while let Some((node, parent)) = stack.pop() {
        let m = mul(&parent, &node.transform().matrix());
        for c in node.children() {
            stack.push((c, m));
        }
        let Some(mesh) = node.mesh() else { continue };
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let reader = prim.reader(|b| buffers.get(b.index()).map(|d| &d[..]));
            let Some(pos) = reader.read_positions() else { continue };
            let pos: Vec<[f64; 3]> = pos.map(|p| apply(&m, p)).collect();
            // (directions: the node's linear part, renormalised)
            let nrm: Option<Vec<[f32; 3]>> = reader.read_normals().map(|it| {
                it.map(|n| {
                    let v = [0, 1, 2].map(|r| m[0][r] * n[0] + m[1][r] * n[1] + m[2][r] * n[2]);
                    let l = libm::sqrtf(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).max(1e-12);
                    v.map(|c| c / l)
                })
                .collect()
            });
            let cols: Option<Vec<[f32; 4]>> = reader.read_colors(0).map(|c| c.into_rgba_f32().collect());
            let base = prim.material().pbr_metallic_roughness().base_color_factor();
            let bright = prim.material().emissive_factor().iter().any(|&e| e > 0.0);
            let idx: Vec<u32> = match reader.read_indices() {
                Some(i) => i.into_u32().collect(),
                None => (0..pos.len() as u32).collect(),
            };
            for t in idx.as_chunks::<3>().0 {
                let k = [t[0] as usize, t[1] as usize, t[2] as usize];
                if k.iter().any(|&i| i >= pos.len()) {
                    return Err("index out of range".into());
                }
                let mut c = [base[0], base[1], base[2]];
                if let Some(cols) = &cols {
                    for (ch, v) in c.iter_mut().enumerate() {
                        *v *= k.iter().map(|&i| cols.get(i).map_or(1.0, |x| x[ch])).sum::<f32>() / 3.0;
                    }
                }
                let n = k.map(|i| nrm.as_ref().and_then(|n| n.get(i).copied()).unwrap_or([0.0; 3]));
                tris.push(([pos[k[0]], pos[k[1]], pos[k[2]]], c.map(srgb), n, bright));
            }
        }
        if tris.len() > MAX_TRIANGLES {
            return Err(format!("more than {MAX_TRIANGLES} triangles: decimate the model first"));
        }
    }
    if tris.is_empty() {
        return Err("no triangle meshes in the default scene".into());
    }

    // into Blue Impulse axes, then onto the replaced model's box
    for t in tris.iter_mut() {
        for p in t.0.iter_mut() {
            p[0] = -p[0];
        }
    }
    let bounds = |pts: &mut dyn Iterator<Item = [f64; 3]>| {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for p in pts {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        (lo, hi)
    };
    let (lo, hi) = bounds(&mut tris.iter().flat_map(|t| t.0));
    let ext = (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f64::max);
    if !(ext > 0.0 && ext.is_finite()) {
        return Err("the model has no size".into());
    }
    if let Some(orig) = fit_to {
        let (olo, ohi) = bounds(&mut orig.v.iter().map(|v| [v.p.x, v.p.y, v.p.z]));
        let oext = (0..3).map(|i| ohi[i] - olo[i]).fold(0.0, f64::max);
        let s = oext / ext;
        for t in tris.iter_mut() {
            for p in t.0.iter_mut() {
                for i in 0..3 {
                    p[i] = (p[i] - 0.5 * (lo[i] + hi[i])) * s + 0.5 * (olo[i] + ohi[i]);
                }
            }
        }
    }

    // weld by position, write SRF text
    let mut verts: Vec<[f64; 3]> = Vec::new();
    let mut ids: std::collections::HashMap<[i64; 6], usize> = std::collections::HashMap::new();
    let mut id = |p: [f64; 3], n: [f32; 3]| -> usize {
        let q = p.map(|v| libm::round(v * 1e4) as i64);
        let r = n.map(|v| libm::round(v as f64 * 20.0) as i64);
        *ids.entry([q[0], q[1], q[2], r[0], r[1], r[2]]).or_insert_with(|| {
            verts.push(p);
            verts.len() - 1
        })
    };
    let mut faces = Vec::new();
    for (p, c, n, bright) in &tris {
        let k = [id(p[0], n[0]), id(p[1], n[1]), id(p[2], n[2])];
        if k[0] == k[1] || k[1] == k[2] || k[0] == k[2] {
            continue;
        }
        let (a, b) = (
            [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]],
            [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]],
        );
        let n = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let l = libm::sqrt(n[0] * n[0] + n[1] * n[1] + n[2] * n[2]);
        if l < 1e-12 {
            continue;
        }
        let cen = [0, 1, 2].map(|i| (p[0][i] + p[1][i] + p[2][i]) / 3.0);
        // the mirror turned the winding around: the outward normal is -n
        faces.push((k, [-n[0] / l, -n[1] / l, -n[2] / l], cen, *c, *bright));
    }
    let mut text = vec!["SURF".to_string()];
    for v in &verts {
        text.push(format!("VER {:.5} {:.5} {:.5} R", v[0], v[1], v[2]));
    }
    for (k, n, cen, c, bright) in &faces {
        let c15 = ((c[1] * 31 / 255) << 10) | ((c[0] * 31 / 255) << 5) | (c[2] * 31 / 255);
        text.push("FAC".into());
        text.push(format!("COL {c15}"));
        text.push(format!(
            "NOR {:.5} {:.5} {:.5} {:.6} {:.6} {:.6}",
            cen[0], cen[1], cen[2], n[0], n[1], n[2]
        ));
        text.push(format!("VER {} {} {}", k[0], k[1], k[2]));
        if *bright {
            text.push("BRI".into());
        }
        text.push("END".into());
    }
    text.push("END".into());
    let srf = Srf::load_from_lines(&text).ok_or("the converted model did not load")?;
    Ok(Imported {
        summary: format!("{} triangles, {} vertices", faces.len(), verts.len()),
        srf,
    })
}

/// The detailed aircraft in `assets/models/`: every aircraft but the
/// hangar (`tools/models/jets.py` and `tools/models/fleet.py`).
pub const DETAIL: [&str; 24] = [
    "A6", "ANGELS", "AV8B", "EA6B", "F1", "F117A", "F14SPRD", "F14SWBK", "F15", "F16", "F18", "F86BLUE", "MIG21",
    "MIG23SPD", "MIG23WBK", "MRG2000", "SU27", "T2BLUE", "T400", "T4BLUE", "THUNDER", "TU160SPD", "TU160WBK", "VIGGEN",
];

/// Read the detailed models from `assets/models/` beside the executable,
/// two levels up from it, in the working directory, `$FLYBY_ASSETS` or
/// the source tree.
#[cfg(not(target_arch = "wasm32"))]
pub fn detail_from_disk() -> Vec<(String, Vec<u8>)> {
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
    let Some(dir) = roots.into_iter().map(|r| r.join("models")).find(|d| d.is_dir()) else {
        return Vec::new();
    };
    DETAIL
        .iter()
        .filter_map(|n| Some((n.to_string(), std::fs::read(dir.join(format!("{n}.glb"))).ok()?)))
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A GLB holding one coloured, pointed box (nose at +Z, glTF axes)
    /// under a node scaled by 10.
    pub(crate) fn sample_glb() -> Vec<u8> {
        let p: [[f32; 3]; 5] = [
            [-0.5, -0.2, -1.0],
            [0.5, -0.2, -1.0],
            [0.5, 0.2, -1.0],
            [-0.5, 0.2, -1.0],
            [0.0, 0.0, 1.0],
        ];
        // base (facing -Z) and four sides to the nose, counter-clockwise
        // seen from outside (glTF front faces)
        let idx: [u16; 18] = [0, 2, 1, 0, 3, 2, 0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4];
        let mut bin: Vec<u8> = p.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        let pos_len = bin.len();
        bin.extend(idx.iter().flat_map(|v| v.to_le_bytes()));
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
            "nodes":[{{"mesh":0,"scale":[10,10,10]}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1,"material":0}}]}}],
            "materials":[{{"pbrMetallicRoughness":{{"baseColorFactor":[1,0,0,1]}}}}],
            "buffers":[{{"byteLength":{}}}],
            "bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":{pos_len}}},{{"buffer":0,"byteOffset":{pos_len},"byteLength":36}}],
            "accessors":[{{"bufferView":0,"componentType":5126,"count":5,"type":"VEC3","min":[-0.5,-0.2,-1],"max":[0.5,0.2,1]}},
                         {{"bufferView":1,"componentType":5123,"count":18,"type":"SCALAR"}}]}}"#,
            bin.len()
        );
        let mut json = json.into_bytes();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let total = 12 + 8 + json.len() + 8 + bin.len();
        let mut glb = Vec::new();
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total as u32).to_le_bytes());
        glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"JSON");
        glb.extend_from_slice(&json);
        glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"BIN\0");
        glb.extend_from_slice(&bin);
        glb
    }

    #[test]
    fn glb_becomes_an_srf_model() {
        let m = import(&sample_glb(), &|_| None, None).expect("imports");
        assert_eq!(m.srf.v.len(), 5);
        assert_eq!(m.srf.p.len(), 6);
        // node scale applied, nose stays at +Z
        let nose = m.srf.v.iter().map(|v| v.p.z).fold(f64::MIN, f64::max);
        assert!((nose - 10.0).abs() < 1e-3);
        // red (the 15-bit colour round-trips to full red)
        assert!(m.srf.p.iter().all(|p| p.col.r == 255 && p.col.g == 0 && p.col.b == 0));
        // every face normal points away from the model's centre
        for p in &m.srf.p {
            let c = p.center;
            let d = p.normal.x * c.x + p.normal.y * c.y + p.normal.z * c.z;
            assert!(d > 0.0, "inward normal {:?} at {:?}", p.normal, c);
        }
    }

    #[test]
    fn fits_onto_the_model_it_replaces_and_rejects_junk() {
        let f16 = Srf::load_from_lines(&crate::assets::lines(crate::assets::AIRCRAFT[9].1)).unwrap();
        let m = import(&sample_glb(), &|_| None, Some(&f16)).unwrap();
        let ext = |s: &Srf, f: fn(&crate::impulse::types::Point) -> f64| {
            let it = s.v.iter().map(|v| f(&v.p));
            it.clone().fold(f64::MIN, f64::max) - it.fold(f64::MAX, f64::min)
        };
        assert!((ext(&m.srf, |p| p.z) - ext(&f16, |p| p.z)).abs() < 1e-3);
        assert!(import(b"not a model", &|_| None, None).is_err());
        assert_eq!(decode_base64("aGVsbG8=").unwrap(), b"hello");
    }
}
