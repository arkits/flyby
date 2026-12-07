//! Draws a [`Scene`] with wgpu: sky gradient, textured ground plane, ground
//! pictures and grid, ground shadow, depth-tested meshes (smooth shading,
//! specular, fog), translucent smoke; multisampled, resolved, then
//! post-processed into the target.

use std::rc::Rc;

use super::scene::{FieldMesh, Scene, SmokeVertex, Vertex};
use super::PostUniform;

pub(crate) const SCENE_WGSL: &str = r#"
struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    light: vec4<f32>,
    sky: vec4<f32>,
    horizon: vec4<f32>,
    ground: vec4<f32>,
    // fog distance, time, tone mapping on, exposure
    params: vec4<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};
struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

@vertex
fn vs_mesh(v: VIn) -> VOut {
    var o: VOut;
    o.clip = g.view_proj * vec4(v.pos, 1.0);
    o.world = v.pos;
    o.normal = v.normal;
    o.color = v.color;
    return o;
}

// Log distance for the post pass's depth of field (alpha channel).
fn depth_code(world: vec3<f32>) -> f32 {
    let d = max(distance(world, g.eye.xyz), 2.5);
    return clamp(log(d / 2.5) / 10.0858, 0.0, 1.0);
}

fn fog(c: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let d = distance(world, g.eye.xyz) / g.params.x;
    let f = 1.0 - exp(-d * d);
    return mix(c, horizon(), clamp(f, 0.0, 1.0));
}

// ---- tone mapping ---------------------------------------------------------
// With tone mapping on, lighting is computed in linear HDR (sun brighter than
// 1.0, specular and the sun disk far above it) and mapped to the display with
// the ACES filmic curve; off, everything stays in the original LDR model.

fn hdr() -> bool { return g.params.z > 0.5; }
fn lin(c: vec3<f32>) -> vec3<f32> { return pow(max(c, vec3(0.0)), vec3(2.2)); }
fn horizon() -> vec3<f32> {
    if (hdr()) { return lin(g.horizon.rgb) * 3.0; }
    return g.horizon.rgb;
}
fn aces(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3(0.0), vec3(1.0));
}
// The colour written to the (display-referred) target.
fn finish(c: vec3<f32>) -> vec3<f32> {
    if (!hdr()) { return c; }
    // 0.25: a sunlit mid-grey (about 3.5x its albedo) maps where the LDR
    // model puts it
    let x = c * g.params.w * 0.25;
    // ACES on luminance keeps hues (a plain per-channel curve turns bright
    // blue sky cyan); highlights blend to the per-channel curve so the sun
    // and specular glints still roll off to white.
    let l = max(dot(x, vec3(0.2126, 0.7152, 0.0722)), 1e-5);
    let tl = aces(vec3(l)).x;
    let by_lum = x * (tl / l);
    let mapped = mix(by_lum, aces(x), smoothstep(0.55, 1.0, tl));
    return pow(clamp(mapped, vec3(0.0), vec3(1.0)), vec3(1.0 / 2.2));
}

// ---- procedural detail ----------------------------------------------------

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}
fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2(1.0, 0.0));
    let c = hash(i + vec2(0.0, 1.0));
    let d = hash(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}
// fine detail fades out with distance (no shimmer)
fn detail(world: vec3<f32>, range: f32) -> f32 {
    return clamp(1.0 - distance(world, g.eye.xyz) / range, 0.0, 1.0);
}
// world coordinates on the plane facing the normal (triplanar pick)
fn plane_uv(world: vec3<f32>, n: vec3<f32>) -> vec2<f32> {
    let a = abs(n);
    if (a.y >= a.x && a.y >= a.z) { return world.xz; }
    if (a.x >= a.z) { return world.zy; }
    return world.xy;
}

// Runway and ground markings: asphalt grain and streaks; paint wears.
fn asphalt(base: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let p = world.xz;
    let fine = vnoise(p * 1.7) * 0.6 + vnoise(p * 0.31) * 0.4;
    let blotch = vnoise(p / 37.0);
    let k = detail(world, 1500.0);
    let lum = dot(base, vec3(0.299, 0.587, 0.114));
    if (lum > 0.6) {
        // paint: worn where the noise is high
        let wear = smoothstep(0.55, 0.85, vnoise(p * 0.9)) * 0.22 * k;
        return base * (1.0 - wear) + vec3(0.04) * wear;
    }
    return base * (1.0 + ((fine - 0.5) * 0.30 + (blotch - 0.5) * 0.18) * (0.3 + 0.7 * k));
}

// Buildings: concrete grain and panel seams every 3 units.
fn concrete(base: vec3<f32>, world: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let uv = plane_uv(world, n);
    let grain = vnoise(uv * 2.3) * 0.6 + vnoise(uv * 0.4) * 0.4;
    let f = abs(fract(uv / 3.0) - 0.5);
    let seam = 1.0 - smoothstep(0.47, 0.495, max(f.x, f.y)) * 0.16;
    let k = detail(world, 2500.0);
    let stain = vnoise(vec2(uv.x / 9.0, uv.y / 2.0));
    return base * mix(1.0, (1.0 + (grain - 0.5) * 0.18 - (stain - 0.5) * 0.10) * seam, k);
}

// Terrain: the ground's noise, so hills blend with the plain.
fn terrain(base: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let p = world.xz;
    let n = vnoise(p / 23.0) * 0.5 + vnoise(p / 97.0) * 0.3 + vnoise(p / 611.0) * 0.2;
    return base * (1.0 + (n - 0.5) * 0.22 * (0.35 + 0.65 * detail(world, 4000.0)));
}

// ---- shading --------------------------------------------------------------
// Materials (Vertex::color.a): 0 unlit, 1 matte, 2 metal (aircraft),
// 3 ground marking (asphalt / paint), 4 building (concrete), 5 terrain.

fn shade(base_in: vec3<f32>, mat: f32, n_in: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    var base = base_in;
    let m = u32(mat + 0.5);
    var n = normalize(n_in);
    if (m == 3u) { base = asphalt(base, world); n = vec3(0.0, 1.0, 0.0); }
    else if (m == 4u) { base = concrete(base, world, n); }
    else if (m == 5u) { base = terrain(base, world); }
    let v = normalize(g.eye.xyz - world);
    if (dot(n, v) < 0.0) { n = -n; }
    let l = g.light.xyz;
    let diff = max(dot(n, l), 0.0);
    if (!hdr()) {
        // the original LDR model; markings stay unlit as in the original
        if (m == 0u || m == 3u) { return base; }
        let amb = mix(0.32, 0.50, n.y * 0.5 + 0.5);
        var c = base * (amb + 0.68 * diff);
        if (m == 2u) {
            let h = normalize(l + v);
            let spec = pow(max(dot(n, h), 0.0), 56.0);
            let fres = pow(1.0 - max(dot(n, v), 0.0), 4.0);
            c = c + vec3(0.6) * spec + g.horizon.rgb * 0.18 * fres;
        }
        return c;
    }
    let b = lin(base);
    if (m == 0u) { return b * 3.0; }
    // sun + sky dome + ground bounce, in linear light
    let sky_amb = lin(g.sky.rgb) * 0.55 + vec3(0.18);
    let gnd_amb = lin(g.ground.rgb) * 0.35;
    let amb = mix(gnd_amb, sky_amb, n.y * 0.5 + 0.5);
    let sun = vec3(1.0, 0.96, 0.88) * 3.2;
    var c = b * (amb + sun * diff);
    if (m == 2u) {
        let h = normalize(l + v);
        let spec = pow(max(dot(n, h), 0.0), 80.0);
        let fres = 0.04 + 0.96 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
        c = c + sun * spec * 1.6 + lin(g.horizon.rgb) * fres * 0.9;
    }
    return c;
}

@fragment
fn fs_mesh(i: VOut) -> @location(0) vec4<f32> {
    let c = shade(i.color.rgb, i.color.a, i.normal, i.world);
    return vec4(finish(fog(c, i.world)), depth_code(i.world));
}

@fragment
fn fs_ground(i: VOut) -> @location(0) vec4<f32> {
    if (hdr()) {
        let c = shade(g.ground.rgb, 5.0, vec3(0.0, 1.0, 0.0), i.world);
        return vec4(finish(fog(c, i.world)), depth_code(i.world));
    }
    let c = terrain(g.ground.rgb, i.world) * (0.32 + 0.68 * max(g.light.y, 0.0) * 0.5 + 0.34);
    return vec4(fog(c, i.world), depth_code(i.world));
}

@fragment
fn fs_depth(i: VOut) -> @location(0) vec4<f32> {
    return vec4(depth_code(i.world), 0.0, 0.0, 1.0);
}

@fragment
fn fs_shadow(i: VOut) -> @location(0) vec4<f32> {
    return vec4(0.0, 0.0, 0.0, i.color.a);
}

struct SkyOut { @builtin(position) pos: vec4<f32>, @location(0) ndc: vec2<f32> };

@vertex
fn vs_sky(@builtin(vertex_index) k: u32) -> SkyOut {
    var p = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    var o: SkyOut;
    o.pos = vec4(p[k], 0.0, 1.0);
    o.ndc = p[k];
    return o;
}

@fragment
fn fs_sky(i: SkyOut) -> @location(0) vec4<f32> {
    let a = g.inv_view_proj * vec4(i.ndc, 0.0, 1.0);
    let b = g.inv_view_proj * vec4(i.ndc, 1.0, 1.0);
    let dir = normalize(b.xyz / b.w - a.xyz / a.w);
    let up = clamp(dir.y, 0.0, 1.0);
    let sun = max(dot(dir, g.light.xyz), 0.0);
    if (hdr()) {
        var c = mix(horizon(), lin(g.sky.rgb) * 2.6, pow(smoothstep(0.0, 0.5, up), 0.55));
        c = c + vec3(1.0, 0.95, 0.85) * (pow(sun, 20000.0) * 120.0 + pow(sun, 600.0) * 1.2 + pow(sun, 16.0) * 0.18);
        return vec4(finish(c), 1.0);
    }
    var c = mix(g.horizon.rgb, g.sky.rgb * 0.92, pow(smoothstep(0.0, 0.5, up), 0.55));
    c = c + vec3(1.0, 0.96, 0.85) * (pow(sun, 900.0) * 0.9 + pow(sun, 24.0) * 0.12);
    return vec4(c, 1.0);
}

struct SIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
};
struct SOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
};

@vertex
fn vs_smoke(v: SIn) -> SOut {
    var o: SOut;
    o.clip = g.view_proj * vec4(v.pos, 1.0);
    o.world = v.pos;
    o.color = v.color;
    o.uv = v.uv;
    return o;
}

@fragment
fn fs_smoke(i: SOut) -> @location(0) vec4<f32> {
    let edge = 1.0 - i.uv.x * i.uv.x;
    let a = i.color.a * smoothstep(0.0, 0.85, edge);
    // lit from above, slightly
    if (hdr()) {
        let c = lin(i.color.rgb) * (1.8 + 1.8 * max(g.light.y, 0.0));
        return vec4(finish(fog(c, i.world)), a);
    }
    let c = i.color.rgb * (0.82 + 0.18 * max(g.light.y, 0.0));
    return vec4(fog(c, i.world), a);
}
"#;

/// Post-processing of the resolved scene.  Depth of field and bloom are
/// gathers over a wide neighbourhood, so they run on reduced-resolution
/// copies of the frame (fewer pixels, and every tap reads one small
/// texture): `fs_prep` downsamples colour + depth code to half resolution;
/// `fs_tile` and `fs_dilate` find the largest blur near each 16x16 tile so
/// `fs_fx` (the bokeh, half resolution) gathers no further than any sample
/// can reach; `fs_bloom` runs at quarter resolution; `fs_final` composites
/// them over the full-resolution frame, keeping in-focus pixels sharp.
pub(crate) const POST_WGSL: &str = r#"
struct U { flags: vec4<f32>, post: vec4<f32>, post2: vec4<f32>, lens: vec4<f32> };
// Bindings per pass (unused slots hold any texture the pass does not write):
//   prep:   tex = resolved scene, dtex = depth code
//   tile:   tex = half-res copy
//   dilate: tex = tile maxima, dtex = half-res copy (for its size)
//   fx:     tex = half-res copy, aux0 = dilated tile maxima
//   bloom:  tex = half-res copy
//   final:  tex = resolved scene, dtex = depth code, aux0 = bokeh,
//           aux1 = half-res copy (its depth), aux2 = bloom
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@group(0) @binding(2) var<uniform> u: U;
@group(0) @binding(3) var dtex: texture_2d<f32>;
@group(0) @binding(4) var aux0: texture_2d<f32>;
@group(0) @binding(5) var aux1: texture_2d<f32>;
@group(0) @binding(6) var aux2: texture_2d<f32>;

const TILE: i32 = 16;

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

// Scene depth code: log(d/NEAR)/log(FAR/NEAR) (1 = sky).
const NEAR: f32 = 2.5;
const LOG_RANGE: f32 = 10.0858; // ln(60000 / 2.5)

fn depth_of(a: f32) -> f32 {
    return NEAR * exp(a * LOG_RANGE);
}

// Circle of confusion in pixels for a point at depth code a: a thin lens
// focused at `lens.x` gives a blur diameter proportional to |1 - f/d|;
// `scale` is the texture's height / 720.
fn coc(a: f32, scale: f32) -> f32 {
    let d = depth_of(a);
    return clamp(u.lens.y * scale * abs(1.0 - u.lens.x / d), 0.0, 22.0 * scale);
}

// ---- half resolution -------------------------------------------------------

@fragment
fn fs_prep(in: VsOut) -> @location(0) vec4<f32> {
    // bilinear at a half-res texel centre = the 2x2 box average
    let c = textureSampleLevel(tex, smp, in.uv, 0.0).rgb;
    // depth: the nearest of the four, so texels on a silhouette count as
    // the (sharp) foreground and do not smear into the background bokeh
    let lim = vec2<i32>(textureDimensions(dtex)) - 1;
    let p = vec2<i32>(in.pos.xy) * 2;
    let a = min(
        min(textureLoad(dtex, min(p, lim), 0).r, textureLoad(dtex, min(p + vec2(1, 0), lim), 0).r),
        min(textureLoad(dtex, min(p + vec2(0, 1), lim), 0).r, textureLoad(dtex, min(p + vec2(1, 1), lim), 0).r),
    );
    return vec4(c, a);
}

// Largest circle of confusion in each TILE x TILE block of the half-res
// copy, as a fraction of the maximum.
@fragment
fn fs_tile(in: VsOut) -> @location(0) vec4<f32> {
    let dim = vec2<i32>(textureDimensions(tex));
    let scale = f32(dim.y) / 720.0;
    let base = vec2<i32>(in.pos.xy) * TILE;
    var m = 0.0;
    for (var y = 0; y < TILE; y = y + 1) {
        for (var x = 0; x < TILE; x = x + 1) {
            let a = textureLoad(tex, min(base + vec2(x, y), dim - 1), 0).a;
            m = max(m, coc(a, scale));
        }
    }
    return vec4(m / (22.0 * scale) + 1.0 / 255.0, 0.0, 0.0, 1.0);
}

// The tile maxima spread over every tile a gather from this one can reach.
@fragment
fn fs_dilate(in: VsOut) -> @location(0) vec4<f32> {
    let dim = vec2<i32>(textureDimensions(tex));
    let scale = f32(textureDimensions(dtex).y) / 720.0;
    let k = min(i32(ceil(22.0 * scale / f32(TILE))), 6);
    let p = vec2<i32>(in.pos.xy);
    var m = 0.0;
    for (var y = -k; y <= k; y = y + 1) {
        for (var x = -k; x <= k; x = x + 1) {
            m = max(m, textureLoad(tex, clamp(p + vec2(x, y), vec2(0), dim - 1), 0).r);
        }
    }
    return vec4(m, 0.0, 0.0, 1.0);
}

// Bright-pass bloom: two rings of taps around the pixel, weighted by how
// far each tap is above the threshold (offsets in 720-line pixels).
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

// Single-pass gather bokeh: samples on a golden-angle spiral; each sample
// counts only if its own blur reaches this pixel, and background samples
// cannot spread over a sharper foreground.  Bright samples weigh more, so
// highlights bloom into discs like a real lens.  Alpha: how much blur from
// in front spreads over this pixel (the composite keeps a pixel sharp
// unless it is out of focus itself or covered by such blur).
fn depth_of_field(uv: vec2<f32>, center: vec4<f32>) -> vec4<f32> {
    let dim = vec2<f32>(textureDimensions(tex));
    let px = vec2(1.0 / dim.x, 1.0 / dim.y);
    let scale = dim.y / 720.0;
    let a0 = center.a;
    let c0 = coc(a0, scale);
    let max_r = 22.0 * scale;
    // no sample nearby blurs further than this: stop the spiral there
    let tile = vec2<i32>(in_pos(uv, dim)) / TILE;
    let reach = textureLoad(aux0, min(tile, vec2<i32>(textureDimensions(aux0)) - 1), 0).r * max_r + 0.5;
    let limit = min(max_r, reach);
    var acc = center.rgb;
    var tot = 1.0;
    var front = 0.0;
    var radius = 1.0;
    var ang = 0.0;
    for (var i = 0; i < 90; i = i + 1) {
        if (radius > limit) { break; }
        let tc = uv + vec2(cos(ang), sin(ang)) * radius * px;
        let s = textureSampleLevel(tex, smp, tc, 0.0);
        let sa = s.a;
        var sc = coc(sa, scale);
        if (sa > a0) { sc = min(sc, c0 * 2.0); }
        let m = smoothstep(radius - 0.5, radius + 0.5, sc);
        let l = dot(s.rgb, vec3(0.299, 0.587, 0.114));
        let w = 1.0 + 3.0 * max(l - 0.7, 0.0);
        acc = acc + mix(acc / tot, s.rgb, m) * w;
        tot = tot + w;
        if (sa < a0 - 0.004) { front = front + m * w; }
        ang = ang + 2.39996323;
        radius = radius + 1.6 * scale / radius;
    }
    return vec4(acc / tot, clamp(front / tot * 4.0, 0.0, 1.0));
}

fn in_pos(uv: vec2<f32>, dim: vec2<f32>) -> vec2<f32> {
    return uv * dim;
}

@fragment
fn fs_fx(in: VsOut) -> @location(0) vec4<f32> {
    let center = textureSampleLevel(tex, smp, in.uv, 0.0);
    return depth_of_field(in.uv, center);
}

@fragment
fn fs_bloom(in: VsOut) -> @location(0) vec4<f32> {
    return vec4(bloom(in.uv), 1.0);
}

// ---- full resolution -------------------------------------------------------

// Depth-aware upsampling of the half-res bokeh: the four nearest texels,
// weighted bilinearly and by how close their depth is to this pixel's, so a
// sharp silhouette does not pick up the blurred colours around it.
fn dof_upsample(pos: vec2<f32>, a: f32) -> vec4<f32> {
    let lim = vec2<i32>(textureDimensions(aux0)) - 1;
    let h = pos * 0.5 - 0.5;
    let b = floor(h);
    let f = h - b;
    let p = vec2<i32>(b);
    var acc = vec4(0.0);
    var tot = 0.0;
    for (var j = 0; j < 4; j = j + 1) {
        let o = vec2(j & 1, j >> 1u);
        let q = clamp(p + o, vec2(0), lim);
        let bw = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        let da = abs(textureLoad(aux1, q, 0).a - a);
        let w = bw / (0.002 + da);
        acc = acc + textureLoad(aux0, q, 0) * w;
        tot = tot + w;
    }
    return acc / max(tot, 1e-6);
}

@fragment
fn fs_final(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(tex, smp, in.uv, 0.0);
    var rgb = c.rgb;
    if (u.lens.x > 0.0) {
        let a = textureSampleLevel(dtex, smp, in.uv, 0.0).r;
        let scale = f32(textureDimensions(tex).y) / 720.0;
        let d = dof_upsample(in.pos.xy, a);
        // out of focus by more than a pixel or two: the half-res bokeh
        let k = max(smoothstep(1.0, 3.0, coc(a, scale)), d.a);
        rgb = mix(rgb, d.rgb, k);
    }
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
    if (u.post2.z > 0.0) {
        rgb = rgb + textureSampleLevel(aux2, smp, in.uv, 0.0).rgb * u.post2.z * 2.2;
    }
    if (u.flags.z > 0.5) { rgb = grade(rgb, in.uv, in.pos.y); }
    if (u.flags.x > 0.5) { rgb = to_linear(rgb); }
    return vec4(rgb, 1.0);
}
"#;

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
}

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
    globals_bind: wgpu::BindGroup,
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
    dynamic: Dyn,
    smoke_buf: Dyn,
    srgb: bool,
}

impl SceneRenderer {
    pub fn new(device: &wgpu::Device, adapter_msaa4: bool, format: wgpu::TextureFormat, srgb: bool) -> Self {
        let samples = if adapter_msaa4 { 4 } else { 1 };
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let glayout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let globals_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &glayout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene"),
            source: wgpu::ShaderSource::Wgsl(SCENE_WGSL.into()),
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
            source: wgpu::ShaderSource::Wgsl(POST_WGSL.into()),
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
            globals_bind,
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
            dynamic: Dyn::new(device, "dynamic"),
            smoke_buf: Dyn::new(device, "smoke"),
            srgb,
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
        // globals
        let l = [0.32f32, 0.88, 0.36];
        let ln = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        let horizon = [
            scene.sky[0] + (1.0 - scene.sky[0]) * 0.42,
            scene.sky[1] + (1.0 - scene.sky[1]) * 0.40,
            scene.sky[2] + (1.0 - scene.sky[2]) * 0.30,
        ];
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
        }

        // post-process into the target
        let u = super::BlitUniform::new(self.srgb, true, Some(post), size.1, false);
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
