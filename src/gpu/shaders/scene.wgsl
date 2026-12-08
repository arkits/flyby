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
    // cloud cover, unused x3
    extra: vec4<f32>,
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

// ---- clouds -----------------------------------------------------------------
// A layer of fair-weather cumulus at CLOUD_BASE: fractal noise drifting with
// the wind, thinned by `extra.x` (cover), lit from above with a bright rim
// towards the sun, fading into the haze with distance.

const CLOUD_BASE: f32 = 2400.0;

fn fbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var s = 0.0;
    var a = 0.5;
    for (var k = 0; k < 5; k = k + 1) {
        s = s + vnoise(p) * a;
        p = mat2x2<f32>(1.6, 1.2, -1.2, 1.6) * p;
        a = a * 0.5;
    }
    return s;
}

// (density 0..1, light 0..1) of the cloud layer along `dir`
fn clouds(dir: vec3<f32>) -> vec2<f32> {
    let cover = g.extra.x;
    let eye = g.eye.xyz;
    if (cover <= 0.0 || dir.y <= 0.004 || eye.y >= CLOUD_BASE) { return vec2(0.0); }
    let t = (CLOUD_BASE - eye.y) / dir.y;
    let p = (eye.xz + dir.xz * t) / 1500.0 + vec2(g.params.y * 0.004, g.params.y * 0.0017);
    let n = fbm(p);
    let thr = 0.78 - 0.4 * cover;
    let dens = smoothstep(thr, thr + 0.22, n);
    // thicker cores are darker underneath
    let light = 1.0 - 0.45 * smoothstep(thr + 0.1, thr + 0.45, fbm(p * 1.9 + 7.3));
    let fade = exp(-t / 26000.0) * smoothstep(0.004, 0.06, dir.y);
    return vec2(dens * fade, light);
}

@fragment
fn fs_sky(i: SkyOut) -> @location(0) vec4<f32> {
    let a = g.inv_view_proj * vec4(i.ndc, 0.0, 1.0);
    let b = g.inv_view_proj * vec4(i.ndc, 1.0, 1.0);
    let dir = normalize(b.xyz / b.w - a.xyz / a.w);
    let up = clamp(dir.y, 0.0, 1.0);
    let sun = max(dot(dir, g.light.xyz), 0.0);
    let cl = clouds(dir);
    if (hdr()) {
        var c = mix(horizon(), lin(g.sky.rgb) * 2.6, pow(smoothstep(0.0, 0.5, up), 0.55));
        // forward scattering: the haze brightens and warms towards the sun
        c = c + vec3(1.0, 0.85, 0.65) * pow(sun, 6.0) * 0.5 * (1.0 - up);
        let rim = 1.0 + pow(sun, 8.0) * 2.0;
        let cloud = vec3(1.0, 0.98, 0.95) * 3.4 * (0.55 + 0.45 * cl.y) * rim;
        c = mix(c, mix(cloud, horizon(), 0.25), cl.x);
        c = c + vec3(1.0, 0.95, 0.85) * (pow(sun, 20000.0) * 120.0 * (1.0 - cl.x) + pow(sun, 600.0) * 1.2 + pow(sun, 16.0) * 0.18);
        return vec4(finish(c), 1.0);
    }
    var c = mix(g.horizon.rgb, g.sky.rgb * 0.92, pow(smoothstep(0.0, 0.5, up), 0.55));
    let cloud = vec3(0.97, 0.97, 0.98) * (0.72 + 0.28 * cl.y);
    c = mix(c, mix(cloud, g.horizon.rgb, 0.2), cl.x);
    c = c + vec3(1.0, 0.96, 0.85) * (pow(sun, 900.0) * 0.9 * (1.0 - cl.x) + pow(sun, 24.0) * 0.12);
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
