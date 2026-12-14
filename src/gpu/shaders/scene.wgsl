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
    // cloud cover, simulator, daylight, rainfall
    extra: vec4<f32>,
    // light clip-from-world of each shadow cascade
    shadow_vp: array<mat4x4<f32>, 3>,
    // shadow maps on, texel (uv), unused x2
    shadow: vec4<f32>,
    // cascade far boundaries (distance from the eye), unused
    shadow_split: vec4<f32>,
    // world size of a texel per cascade, unused
    shadow_texel: vec4<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var shadow_map: texture_depth_2d_array;
@group(0) @binding(2) var shadow_cmp: sampler_comparison;

@group(0) @binding(3) var scans: texture_2d_array<f32>;
@group(0) @binding(4) var volume: texture_3d<f32>;
@group(0) @binding(5) var repeat_sampler: sampler;
// Aerial photographs of the real terrain (layer 0 near, 1 far, 2 close), sampled
// anisotropically with gradients taken where control flow is uniform.
@group(0) @binding(6) var aerial: texture_2d_array<f32>;
@group(0) @binding(7) var aerial_sampler: sampler;
var<private> ground_grad: vec4<f32>;
// Aircraft skin detail for shade(): x albedo, y gloss (1 = clean paint).
var<private> skin_mod: vec2<f32> = vec2(1.0, 1.0);

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) local: vec4<f32>,
};
struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) local: vec4<f32>,
};

@vertex
fn vs_mesh(v: VIn) -> VOut {
    var o: VOut;
    o.clip = g.view_proj * vec4(v.pos, 1.0);
    o.world = v.pos;
    o.normal = v.normal;
    o.color = v.color;
    o.local = v.local;
    return o;
}

// Log distance for the post pass's depth of field (alpha channel).
fn depth_code(world: vec3<f32>) -> f32 {
    let d = max(distance(world, g.eye.xyz), 2.5);
    return clamp(log(d / 2.5) / 10.0858, 0.0, 1.0);
}

const CLOUD_BASE: f32 = 2400.0;
fn simulator() -> bool { return g.extra.y > 0.5; }

// Soft repeating 3D noise with a 64-cell period. Wind moves all octaves together.
const CLOUD_TOP: f32 = 3340.0;
fn volume_noise(p: vec3<f32>) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    return textureSampleLevel(volume, repeat_sampler, (cell + f*f*(3.0-2.0*f) + 0.5) / 64.0, 0.0).r;
}

fn density(world: vec3<f32>) -> f32 {
    let h = clamp((world.y - CLOUD_BASE) / (CLOUD_TOP - CLOUD_BASE), 0.0, 1.0);
    let profile = smoothstep(0.0, 0.12, h) * (1.0 - smoothstep(0.48, 1.0, h));
    let p = (world + vec3(7.0,0.0,2.4)*g.params.y) / vec3(1530.0,890.0,1530.0);
    let shape = volume_noise(p)*0.57 + volume_noise(p*2.9)*0.26 +
                volume_noise(p*7.1)*0.12 + volume_noise(p*17.3)*0.05;
    return smoothstep(0.0,0.15,g.extra.x) *
           smoothstep(0.0,0.19,shape - (0.76 - 0.47*g.extra.x) - 0.32*(1.0-profile)) * profile;
}

fn illumination() -> vec3<f32> {
    let night = select(vec3(0.13,0.20,0.34),vec3(0.052,0.089,0.17),hdr());
    let warm = vec3(1.0,0.58,0.34)*g.light.w;
    return mix(night,vec3(1.0),g.extra.z)*(1.0-0.52*g.sky.w) + warm*0.25;
}

// Integrate extinction and single scattering only along the segment visible
// between the eye and a surface. The same slab is visible from above and below.
fn cloud_layer(background: vec3<f32>, dir: vec3<f32>, distance_limit: f32) -> vec3<f32> {
    if (g.extra.x <= 0.0) { return background; }
    let dy = select(dir.y, 0.00001, abs(dir.y) < 0.00001);
    let slab = (vec2(CLOUD_BASE,CLOUD_TOP) - g.eye.y) / dy;
    let near = max(0.0,min(slab.x,slab.y));
    let far = min(min(distance_limit,31000.0), max(slab.x,slab.y));
    if (far <= near) { return background; }
    let step_count = select(16, 24, far-near > 4400.0);
    let step_len = (far-near) / f32(step_count);
    let rim = pow(max(dot(dir,g.light.xyz),0.0), 12.0);
    // Decorrelate sampling across neighbouring rays to break up horizontal bands.
    let jitter = volume_noise(dir * 1800.0);
    var transmission = 1.0;
    var scatter = vec3(0.0);
    for (var i = 0; i < step_count; i++) {
        let t = near + (f32(i)+0.34+0.32*jitter)*step_len;
        let pos = g.eye.xyz + t*dir;
        let d = density(pos);
        if (d > 0.001) {
            let shadow_depth = density(pos + g.light.xyz*190.0) + density(pos + g.light.xyz*460.0);
            let light = exp(-1.4*shadow_depth);
            let alpha = 1.0 - exp(-d*step_len*0.0055);
            let ambient = mix(vec3(0.49,0.62,0.86),vec3(1.33,1.51,1.69),smoothstep(CLOUD_BASE,CLOUD_TOP,pos.y));
            let lit = ambient + vec3(2.55,2.41,2.23)*light*(1.0+rim*1.8);
            let radiance = select(vec3(0.59,0.66,0.75) + 0.32*light,lit,hdr());
            let fade = smoothstep(3000.0,26000.0,t);
            scatter += transmission * alpha * mix(radiance*illumination(),horizon(),fade);
            transmission *= 1.0-alpha;
            if (transmission < 0.015) { break; }
        }
    }
    return scatter + transmission*background;
}

fn fog(c: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let d = distance(world, g.eye.xyz) / g.params.x;
    if (simulator()) {
        // A denser boundary layer near the valley floor.
        let low = exp(-max(0.0, world.y + g.eye.y) / 3600.0);
        let haze = mix(c*illumination(), horizon(), 1.0 - exp(-d * (0.23 + 0.47 * low + d * 0.84)));
        if (max(g.eye.y,world.y) <= CLOUD_BASE) { return haze; }
        return cloud_layer(haze, normalize(world-g.eye.xyz),distance(world,g.eye.xyz));
    }
    let f = 1.0 - exp(-d * d);
    return mix(c, horizon(), clamp(f, 0.0, 1.0));
}

// ---- shadows ----------------------------------------------------------------
// Cascaded sun shadow maps (see gpu/shadow.rs): pick the cascade by distance,
// offset the lookup along the normal by a texel or two (no acne on surfaces
// grazing the light), filter with a 3x3 bilinear compare.  1 = lit.

fn shadows_on() -> bool { return g.shadow.x > 0.5; }

fn shadow(world: vec3<f32>, n: vec3<f32>) -> f32 {
    if (!shadows_on()) { return 1.0; }
    let d = distance(world, g.eye.xyz);
    if (d >= g.shadow_split.z) { return 1.0; }
    var k = 2;
    if (d < g.shadow_split.x) { k = 0; } else if (d < g.shadow_split.y) { k = 1; }
    let nl = select(-n, n, dot(n, g.light.xyz) >= 0.0);
    let p = world + nl * g.shadow_texel[k] * 1.5;
    let c = g.shadow_vp[k] * vec4(p, 1.0);
    let uv = vec2(c.x * 0.5 + 0.5, 0.5 - c.y * 0.5);
    if (any(uv < vec2(0.0)) || any(uv > vec2(1.0)) || c.z > 1.0) { return 1.0; }
    let t = g.shadow.y;
    var s = 0.0;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            s = s + textureSampleCompareLevel(shadow_map, shadow_cmp, uv + vec2(f32(x), f32(y)) * t, k, c.z);
        }
    }
    s = s / 9.0;
    // the last cascade fades out where the flattened shadow takes over
    let fade = smoothstep(0.8 * g.shadow_split.z, g.shadow_split.z, d);
    return mix(s, 1.0, fade);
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

// Explicit distance LOD keeps material sampling legal in divergent branches.
fn scan(uv: vec2<f32>, metres: f32, world: vec3<f32>, layer: i32) -> vec3<f32> {
    let lod = log2(max(1.0,distance(g.eye.xyz,world)/metres));
    return textureSampleLevel(scans,repeat_sampler,uv/metres,layer,lod).rgb;
}

// Runway and ground markings: asphalt grain and streaks; paint wears.
fn asphalt(base: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let p = world.xz;
    let fine = vnoise(p * 1.7) * 0.6 + vnoise(p * 0.31) * 0.4;
    let blotch = vnoise(p / 37.0);
    let k = detail(world, 1500.0);
    let lum = dot(base, vec3(0.299, 0.587, 0.114));
    if (lum > 0.6) {
        if (simulator()) {
            let roughness = scan(p,6.0,world,1).r - 0.35;
            let scuff = smoothstep(0.52,0.92,fine) * 0.15;
            return base * (0.79 + (roughness * 0.6 - scuff) * k);
        }
        // paint: worn where the noise is high
        let wear = smoothstep(0.55, 0.85, vnoise(p * 0.9)) * 0.22 * k;
        return base * (1.0 - wear) + vec3(0.04) * wear;
    }
    if (simulator()) {
        let rubber = smoothstep(0.48, 0.78, vnoise(p * vec2(1.2, 0.019)));
        let aggregate = scan(p, 6.0, world, 1) * 2.85 - 1.0;
        return base * (0.94 + 0.28 * (blotch - 0.5) + k * (0.32 * (fine - 0.5) - 0.18 * rubber + 0.86 * aggregate));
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
    if (simulator()) {
        let finish_color = scan(uv, 9.0, world, 2) * vec3(4.95,5.32,5.68);
        return base * mix(vec3(1.0), finish_color * seam, k * 0.68);
    }
    return base * mix(1.0, (1.0 + (grain - 0.5) * 0.18 - (stain - 0.5) * 0.10) * seam, k);
}

// The aerial photographs: ±8 km at 3.9 m and ±40 km at 19.5 m a texel,
// north up (world +z north, +x east).  Past the far photograph the ground
// fades to its average colour.
const NEAR_HALF: f32 = 8000.0;
// and ±2.56 km around the airfield at 1.25 m (layer 2)
const CLOSE_HALF: f32 = 2560.0;
const FAR_HALF: f32 = 40000.0;
fn photo(p: vec2<f32>, half: f32, layer: i32) -> vec3<f32> {
    let k = 0.5 / half;
    let uv = vec2(0.5 + p.x * k, 0.5 - p.y * k);
    let gx = vec2(ground_grad.x, -ground_grad.y) * k;
    let gy = vec2(ground_grad.z, -ground_grad.w) * k;
    return textureSampleGrad(aerial, aerial_sampler, uv, layer, gx, gy).rgb;
}
fn aerial_photo(p: vec2<f32>) -> vec3<f32> {
    let edge = max(abs(p.x), abs(p.y));
    let far = photo(p, FAR_HALF, 1);
    let mean = textureSampleLevel(aerial, aerial_sampler, vec2(0.5), 1, 12.0).rgb;
    var c = mix(far, mean, smoothstep(0.86 * FAR_HALF, FAR_HALF, edge));
    if (edge < NEAR_HALF) {
        c = mix(photo(p, NEAR_HALF, 0), c, smoothstep(0.8 * NEAR_HALF, 0.97 * NEAR_HALF, edge));
    }
    if (edge < CLOSE_HALF) {
        c = mix(photo(p, CLOSE_HALF, 2), c, smoothstep(0.82 * CLOSE_HALF, 0.98 * CLOSE_HALF, edge));
    }
    return c;
}

// Relief from the photograph: dark patches (trees, brush and their
// shadows) stand up from the ground, so the sun lights one side of them.
fn relief(n: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let k = detail(world, 2200.0);
    if (k <= 0.0) { return n; }
    let p = world.xz;
    let e = 1.6;
    let w = vec3(0.30, 0.59, 0.11);
    let h0 = dot(aerial_photo(p), w);
    let hx = dot(aerial_photo(p + vec2(e, 0.0)), w);
    let hz = dot(aerial_photo(p + vec2(0.0, e)), w);
    // ~1.5 m of height per unit of darkness
    let s = 1.5 * k / e;
    return normalize(n + vec3(hx - h0, 0.0, hz - h0) * s);
}

// Terrain: the ground's noise, so hills blend with the plain.
fn terrain(base: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let p = world.xz;
    let n = vnoise(p / 23.0) * 0.5 + vnoise(p / 97.0) * 0.3 + vnoise(p / 611.0) * 0.2;
    if (simulator()) {
        // The real valley, photographed from the air.  Around the airfield
        // the photograph gives way to mown grass (the airfield's own).
        var c = aerial_photo(p) * 1.18;
        let field = vec2(abs(p.x + 60.0) - 420.0, abs(p.y) - 1650.0);
        let inside = 1.0 - smoothstep(-160.0, 220.0, max(field.x, field.y));
        let mown = vec3(0.40, 0.42, 0.25) * (0.82 + 0.36 * vnoise(p / 31.0)) * (0.9 + 0.2 * vnoise(p / 7.0));
        c = mix(c, mown, inside * 0.92);
        // close up, the photograph's texels get the grain of a grass scan
        let close = scan(p, 12.0, world, 0);
        let grain = dot(close, vec3(0.8, 1.5, 0.48));
        let k = detail(world, 450.0);
        return c * mix(1.0, 0.55 + 0.9 * grain, k * 0.6);
    }
    return base * (1.0 + (n - 0.5) * 0.22 * (0.35 + 0.65 * detail(world, 4000.0)));
}

// Aircraft skin in the model's own frame (metres; w = model length):
// panel seams on a staggered grid of plates, slightly uneven plate tints,
// grime streaking aft and exhaust soot at the tail. Returns (albedo, gloss).
fn skin(l: vec4<f32>) -> vec2<f32> {
    let p = l.xyz;
    let scale = clamp(l.w / 15.0, 0.6, 1.6);
    let size = vec3(1.15, 0.85, 1.55) * scale;
    var q = p / size;
    // plates of uneven length, offset row by row
    let row = floor(q.xy);
    q.z = q.z * (0.75 + 0.5 * hash(row + vec2(3.7, 1.3))) + hash(row);
    let cell = floor(q);
    let edge = (0.5 - abs(fract(q) - 0.5)) * size;
    // a seam only where the skin crosses the plane steeply (no contour rings)
    let nl = normalize(cross(dpdx(p), dpdy(p)));
    let fw = max(length(fwidth(p)), 1e-4);
    let w = 0.012 * scale;
    var seam = 0.0;
    for (var k = 0; k < 3; k++) {
        let steep = 1.0 - smoothstep(0.45, 0.8, abs(nl[k]));
        seam = max(seam, steep * (1.0 - smoothstep(w, w + fw, edge[k])));
    }
    seam *= 1.0 - smoothstep(0.02, 0.09, fw);
    let tint = 0.95 + 0.09 * hash(cell.xz + vec2(cell.y * 7.1, cell.y * 3.3));
    let streak = vnoise(vec2((p.x + p.y) * 5.0, p.z * 0.35)) * vnoise(vec2((p.x - p.y) * 2.3, p.z * 0.2 + 4.0));
    let aft = clamp(-p.z / max(l.w, 1.0) * 2.0, 0.0, 1.0);
    let soot = smoothstep(0.55, 0.95, aft);
    let grime = streak * (0.1 + 0.12 * aft) + soot * 0.18;
    return vec2((1.0 - 0.36 * seam) * tint * (1.0 - grime), (1.0 - 0.5 * seam) * (1.0 - 1.6 * grime));
}

// ---- shading --------------------------------------------------------------
// Materials (Vertex::color.a): 0 unlit, 1 matte, 2 metal (aircraft),
// 3 ground marking (asphalt / paint), 4 building (concrete), 5 terrain.

fn shade(base_in: vec3<f32>, mat: f32, n_in: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    var base = base_in;
    let m = u32(mat + 0.5);
    var n = normalize(n_in);
    if (m == 3u) { base = asphalt(base, world)*(1.0-g.extra.w*0.42); n = vec3(0.0, 1.0, 0.0); }
    else if (m == 4u) { base = concrete(base, world, n); }
    else if (m == 5u) {
        base = terrain(base, world);
        if (simulator()) { n = relief(n, world); }
    }
    let v = normalize(g.eye.xyz - world);
    if (dot(n, v) < 0.0) { n = -n; }
    let l = g.light.xyz;
    var sh = 1.0;
    if (m != 0u) { sh = shadow(world, n); }
    if (simulator() && g.extra.x > 0.0 && world.y < CLOUD_BASE) {
        let cover = density(world + l * ((CLOUD_BASE + 335.0 - world.y) / l.y));
        sh *= 1.0 - 0.52 * cover * smoothstep(0.0, 160.0, CLOUD_BASE - world.y);
    }
    let diff = max(dot(n, l), 0.0) * sh;
    if (!hdr()) {
        // the original LDR model; markings stay unlit as in the original
        // (but darken in shadow like the ground around them)
        if (m == 0u) { return base; }
        if (m == 3u) { return base * mix(0.55, 1.0, sh); }
        let amb = mix(0.32, 0.50, n.y * 0.5 + 0.5);
        var c = base * (amb + 0.68 * diff);
        if (m == 2u) {
            let h = normalize(l + v);
            let spec = pow(max(dot(n, h), 0.0), 56.0) * sh;
            let fres = pow(1.0 - max(dot(n, v), 0.0), 4.0);
            c = c + vec3(0.6) * spec + g.horizon.rgb * 0.18 * fres;
        }
        return c;
    }
    let b = lin(base);
    if (m == 0u) { return b * 3.0; }
    if (simulator()) {
        let sun = vec3(1.0, 0.86, 0.68) * 4.1;
        let ambient = mix(vec3(0.29,0.26,0.20), vec3(0.48,0.63,0.87), n.y * 0.5 + 0.5);
        if (m == 2u) {
            // Reflect the horizon across curved paint and blue canopy glazing.
            let r = reflect(-v, n);
            let dome = mix(horizon(), lin(g.sky.rgb) * 2.6, sqrt(max(r.y, 0.0)));
            let env = mix(lin(g.ground.rgb) * 1.8, dome, smoothstep(-0.13, 0.07, r.y));
            let glass = base.b > 0.7 && max(base.r, base.g) < 0.12;
            // painted aircraft read as muted, slightly uneven colours
            let k = select(skin_mod, vec2(1.0), glass);
            // (vivid cool hues toward military greys, display-team reds and
            // yellows less so; paint that is already muted stays as it is)
            let sat = (max(base.r, max(base.g, base.b)) - min(base.r, min(base.g, base.b))) / max(max(base.r, max(base.g, base.b)), 0.01);
            let mute = select(0.3, 0.6, base.b > base.r) * smoothstep(0.3, 0.6, sat);
            let paint = select(mix(b, vec3(dot(b, vec3(0.21,0.72,0.07))), mute) * 0.9 * k.x, vec3(0.012,0.035,0.05), glass);
            let fres = 0.04 + 0.96 * pow(1.0 - clamp(dot(n,v),0.0,1.0), 5.0);
            let glint = pow(max(dot(r,l),0.0), select(60.0, 350.0, glass)) * sh;
            return paint * (ambient + sun * diff) + env * (fres * mix(0.45, 1.0, k.y) + select(0.0,0.18,glass)) + sun * glint * 2.0 * max(k.y, 0.2);
        }
        return b * (ambient + sun * diff);
    }
    // sun + sky dome + ground bounce, in linear light
    let sky_amb = lin(g.sky.rgb) * 0.55 + vec3(0.18);
    let gnd_amb = lin(g.ground.rgb) * 0.35;
    let amb = mix(gnd_amb, sky_amb, n.y * 0.5 + 0.5);
    let sun = vec3(1.0, 0.96, 0.88) * 3.2;
    var c = b * (amb + sun * diff);
    if (m == 2u) {
        let h = normalize(l + v);
        let spec = pow(max(dot(n, h), 0.0), 80.0) * sh;
        let fres = 0.04 + 0.96 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
        c = c * skin_mod.x + (sun * spec * 1.6 + lin(g.horizon.rgb) * fres * 0.9) * max(skin_mod.y, 0.3);
    }
    return c;
}

// Short slanted rain streaks close to the camera, below the cloud base.
fn rain(c: vec3<f32>, px: vec2<f32>) -> vec3<f32> {
    if (g.extra.w<=0.0 || g.eye.y>CLOUD_BASE) {return c;}
    let column=(px.x+0.19*px.y)/9.0;
    let phase=hash(vec2(floor(column),13.0));
    let uv = vec2(column,px.y/58.0-g.params.y*(10.0+phase*4.0)+phase);
    let seed=hash(floor(uv));
    let f=fract(uv);
    let line=(1.0-smoothstep(0.0,0.11,abs(f.x-seed))) * max(0.0,1.0-abs(f.y-0.5)*4.5);
    return c+vec3(0.09,0.11,0.13)*line*g.extra.w*(0.2+0.8*g.extra.z)*smoothstep(0.25,0.4,seed);
}

@fragment
fn fs_mesh(i: VOut) -> @location(0) vec4<f32> {
    ground_grad = vec4(dpdx(i.world.xz), dpdy(i.world.xz));
    // Derivatives must be taken before any branch on varyings: Chrome's (Tint)
    // uniformity analysis rejects them after the early return below.
    let sk = skin(i.local);
    if (i.color.a == 6.0) {
        // Emissive runway and tower fixtures are attenuated by air, independent of sunlight.
        let d = distance(i.world,g.eye.xyz)/g.params.x;
        let lamp = select(i.color.rgb,lin(i.color.rgb)*(4.0+8.0*(1.0-g.extra.z)),hdr());
        return vec4(finish(mix(horizon(),lamp,exp(-d*(1.0+d)))),depth_code(i.world));
    }
    if (i.local.w > 0.0 && hdr()) { skin_mod = sk; }
    let c = shade(i.color.rgb, i.color.a, i.normal, i.world);
    return vec4(rain(finish(fog(c, i.world)),i.clip.xy), depth_code(i.world));
}

@fragment
fn fs_ground(i: VOut) -> @location(0) vec4<f32> {
    ground_grad = vec4(dpdx(i.world.xz), dpdy(i.world.xz));
    if (hdr()) {
        let c = shade(g.ground.rgb, 5.0, vec3(0.0, 1.0, 0.0), i.world);
        return vec4(rain(finish(fog(c, i.world)),i.clip.xy), depth_code(i.world));
    }
    let sh = mix(0.55, 1.0, shadow(i.world, vec3(0.0, 1.0, 0.0)));
    let c = terrain(g.ground.rgb, i.world) * (0.32 + 0.68 * max(g.light.y, 0.0) * 0.5 + 0.34) * sh;
    return vec4(rain(fog(c, i.world),i.clip.xy), depth_code(i.world));
}

// The mountains: lit like the ground plane they rise from (identical where
// they are flat, so the two meet without a seam), with their own normals.
@fragment
fn fs_terrain(i: VOut) -> @location(0) vec4<f32> {
    ground_grad = vec4(dpdx(i.world.xz), dpdy(i.world.xz));
    let n = normalize(i.normal);
    if (hdr()) {
        let c = shade(i.color.rgb, 5.0, n, i.world);
        return vec4(rain(finish(fog(c, i.world)),i.clip.xy), depth_code(i.world));
    }
    let sh = mix(0.55, 1.0, shadow(i.world, n));
    let lit = 0.32 + 0.34 + 0.68 * 0.5 * max(dot(n, g.light.xyz), 0.0);
    let c = terrain(i.color.rgb, i.world) * lit * sh;
    return vec4(rain(fog(c, i.world),i.clip.xy), depth_code(i.world));
}

@fragment
fn fs_depth(i: VOut) -> @location(0) vec4<f32> {
    return vec4(depth_code(i.world), 0.0, 0.0, 1.0);
}

@fragment
fn fs_shadow(i: VOut) -> @location(0) vec4<f32> {
    // the flattened shadow only where the shadow maps do not reach
    var a = i.color.a;
    if (shadows_on()) {
        a = a * smoothstep(0.8 * g.shadow_split.z, g.shadow_split.z, distance(i.world, g.eye.xyz));
    }
    return vec4(0.0, 0.0, 0.0, a);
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

// A fixed celestial sphere, occluded by the cloud integration below.
fn atmosphere(c: vec3<f32>, dir: vec3<f32>, sun:f32) -> vec3<f32> {
    let cell = dir.xz / (dir.y+1.2) * 510.0;
    let star = smoothstep(0.996,1.0,hash(floor(cell))) * (1.0-smoothstep(0.0,0.35,length(fract(cell)-0.5)));
    let moon = smoothstep(0.99994,0.99997,sun) + 0.09*pow(sun,1800.0);
    let night = (1.0-g.extra.z)*(1.0-g.sky.w)*smoothstep(0.0,0.18,dir.y);
    return c + vec3(0.78,0.87,1.0)*night*(star+moon);
}

@fragment
fn fs_sky(i: SkyOut) -> @location(0) vec4<f32> {
    let a = g.inv_view_proj * vec4(i.ndc, 0.0, 1.0);
    let b = g.inv_view_proj * vec4(i.ndc, 1.0, 1.0);
    let dir = normalize(b.xyz / b.w - a.xyz / a.w);
    let up = clamp(dir.y, 0.0, 1.0);
    let sun = max(dot(dir, g.light.xyz), 0.0);
    var cl = vec2(0.0);
    if (!simulator()) { cl = clouds(dir); }
    if (hdr()) {
        var c = mix(horizon(), lin(g.sky.rgb) * 2.6, pow(smoothstep(0.0, 0.5, up), 0.55));
        if (simulator()) {
            c = mix(horizon(), lin(g.sky.rgb) * 2.35, 1.0 - exp(-up * 5.5));
        }
        // forward scattering: the haze brightens and warms towards the sun
        c = c + g.extra.z*(1.0-g.sky.w)*vec3(1.0, 0.85, 0.65) * pow(sun, 6.0) * 0.5 * (1.0 - up);
        let rim = 1.0 + pow(sun, 8.0) * 2.0;
        let cloud = vec3(1.0, 0.98, 0.95) * 3.4 * (0.55 + 0.45 * cl.y) * rim;
        if (!simulator()) { c = mix(c, mix(cloud, horizon(), 0.25), cl.x); }
        c = c + g.extra.z*(1.0-g.sky.w)*vec3(1.0, 0.95, 0.85) * (pow(sun, 20000.0) * 120.0 * (1.0 - cl.x) + pow(sun, 600.0) * 1.2 + pow(sun, 16.0) * 0.18);
        if (simulator()) { c = cloud_layer(atmosphere(c,dir,sun),dir,31000.0); }
        return vec4(rain(finish(c),i.pos.xy), 1.0);
    }
    var c = mix(g.horizon.rgb, g.sky.rgb * 0.92, pow(smoothstep(0.0, 0.5, up), 0.55));
    let cloud = vec3(0.97, 0.97, 0.98) * (0.72 + 0.28 * cl.y);
    c = mix(c, mix(cloud, g.horizon.rgb, 0.2), cl.x);
    c = c + g.extra.z*(1.0-g.sky.w)*vec3(1.0, 0.96, 0.85) * (pow(sun, 900.0) * 0.9 * (1.0 - cl.x) + pow(sun, 24.0) * 0.12);
    if (simulator()) { c = cloud_layer(atmosphere(c,dir,sun),dir,31000.0); }
    return vec4(rain(c,i.pos.xy), 1.0);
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
    // ribbons have uv.y = 0 (soft side edges); crash smoke puffs use both
    // (round, `explosion.rs`)
    let edge = 1.0 - min(dot(i.uv, i.uv), 1.0);
    let a = i.color.a * smoothstep(0.0, 0.85, edge);
    // lit from above, slightly
    if (hdr()) {
        let c = lin(i.color.rgb) * (1.8 + 1.8 * max(g.light.y, 0.0));
        return vec4(finish(fog(c, i.world)), a);
    }
    let c = i.color.rgb * (0.82 + 0.18 * max(g.light.y, 0.0));
    return vec4(fog(c, i.world), a);
}

// Additive glows (`glow.rs`): colour.a 0 = a round light, 1 = an engine
// flame (colour.r strength, .g afterburner 0..1, .b a per-aircraft seed;
// uv.x across the flame, uv.y from the nozzle to its tip).
@fragment
fn fs_glow(i: SOut) -> @location(0) vec4<f32> {
    let d = distance(i.world, g.eye.xyz);
    let keep = exp(-d / (g.params.x * 1.6));
    if (i.color.a < 0.5) {
        let r2 = dot(i.uv, i.uv);
        if (r2 >= 1.0) { discard; }
        let f = exp(-r2 * 6.0) * (1.0 - r2) + 1.4 * exp(-r2 * 70.0);
        return vec4(i.color.rgb * f * keep, 0.0);
    }
    let t = clamp(i.uv.y, 0.0, 1.0);
    let ab = i.color.g;
    let seed = i.color.b;
    let time = g.params.y;
    // the plume narrows to a point and shivers
    let wobble = 0.07 * t * sin(t * 17.0 - time * 55.0 + seed * 3.1);
    let radius = mix(1.0, 0.22, pow(t, 1.15));
    let r = abs(i.uv.x + wobble) / radius;
    if (r >= 1.0) { discard; }
    let along = pow(1.0 - t, 1.3);
    let core = exp(-r * r * 7.0) * (1.0 - smoothstep(0.0, mix(0.35, 0.78, ab), t));
    let outer = exp(-r * r * 2.6) * along;
    // shock diamonds in an afterburner plume
    let diamonds = ab * pow(max(cos(t * 6.2832 * 4.5), 0.0), 6.0) * exp(-r * r * 14.0)
        * (1.0 - t) * smoothstep(0.05, 0.15, t);
    let edge = mix(vec3(1.0, 0.42, 0.1), vec3(0.65, 0.1, 0.03), t);
    let hot = mix(vec3(0.45, 0.55, 1.0) * 0.8, vec3(1.0, 0.93, 0.85), ab);
    let inner = mix(hot, vec3(1.0, 0.5, 0.15), smoothstep(0.2, 0.7, t));
    var c = edge * outer * (0.4 + 0.8 * ab) + inner * core * 1.8 + vec3(1.0, 0.85, 0.62) * diamonds * 2.4;
    c *= (0.85 + 0.15 * sin(t * 40.0 - time * 90.0 + seed)) * i.color.r * (1.0 - smoothstep(0.85, 1.0, t));
    return vec4(c * keep, 0.0);
}

// ---- trees (`trees.rs`) -----------------------------------------------------
// A card facing the camera: upright from the side (a conifer's cone or a
// broadleaf's round crown on a trunk), the crown's disc from above.
struct TIn {
    @location(0) pos: vec3<f32>,
    @location(1) height: f32,
    @location(2) rank: f32,
};
struct TOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec3<f32>,
    // x: broadleaf (0/1), y: seen from above (0..1), z: seed, w: how far
    // faded in (0..1)
    @location(3) info: vec4<f32>,
    @location(4) right: vec3<f32>,
    @location(5) up: vec3<f32>,
};

// The share of the trees drawn at `d` metres from the eye: all of them
// near, a quarter (`trees.rs` COARSE, all the distant chunks hold) from
// 900 m, none by 2400 m (inside the chunks' reach, and above the forest
// from high up).  Each tree shows where this exceeds its rank.
fn tree_density(d: f32) -> f32 {
    let near = mix(1.0, 0.25, smoothstep(560.0, 900.0, d));
    return near * (1.0 - smoothstep(1500.0, 2400.0, d));
}

fn hash2(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453);
}

// The photograph under a point, blurred a little (vertex stage).
fn photo_at(p: vec2<f32>) -> vec3<f32> {
    let edge = max(abs(p.x), abs(p.y));
    if (edge < 0.95 * CLOSE_HALF) {
        let k = 0.5 / CLOSE_HALF;
        return textureSampleLevel(aerial, aerial_sampler, vec2(0.5 + p.x * k, 0.5 - p.y * k), 2, 2.0).rgb;
    }
    let k = 0.5 / NEAR_HALF;
    return textureSampleLevel(aerial, aerial_sampler, vec2(0.5 + p.x * k, 0.5 - p.y * k), 0, 1.0).rgb;
}

@vertex
fn vs_tree(t: TIn, @builtin(vertex_index) vi: u32) -> TOut {
    var corners = array<vec2<f32>, 6>(
        vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0),
        vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
    let c = corners[vi];
    let seed = hash2(t.pos.xz);
    // fade in / out as the density passes the tree's rank
    let fade = clamp((tree_density(distance(t.pos, g.eye.xyz)) - t.rank) / 0.1, 0.0, 1.0);
    // conifers on the slopes, mostly broadleaf (cottonwood, aspen) below
    let broad = select(0.0, 1.0, seed < select(0.12, 0.65, t.pos.y < 60.0));
    let h = t.height * select(1.0, 0.75, broad > 0.5);
    let w = h * select(0.24, 0.36, broad > 0.5);
    let mid = t.pos + vec3(0.0, h * 0.5, 0.0);
    let view = normalize(mid - g.eye.xyz);
    var right = cross(view, vec3(0.0, 1.0, 0.0));
    if (dot(right, right) < 1e-4) { right = vec3(1.0, 0.0, 0.0); }
    right = normalize(right);
    let up = normalize(cross(right, view));
    let top = smoothstep(0.55, 0.95, -view.y);
    let half_h = mix(h * 0.5, w, top);
    var o: TOut;
    o.world = mid + right * (c.x * w) + up * (c.y * half_h);
    o.clip = g.view_proj * vec4(o.world, 1.0);
    o.uv = c;
    let p = photo_at(t.pos.xz);
    // foliage, tinted by the photograph (its forest texel mixes crowns
    // and their shadows, so it is darker than a crown)
    let leaf = select(vec3(0.19, 0.27, 0.16), vec3(0.31, 0.39, 0.19), broad > 0.5);
    o.color = mix(leaf, p * 1.5, 0.35) * (0.82 + 0.36 * fract(seed * 7.13));
    o.info = vec4(broad, top, seed, fade);
    if (fade <= 0.0) {
        // not drawn: a degenerate card
        o.clip = vec4(0.0, 0.0, 2.0, 1.0);
    }
    o.right = right;
    o.up = up;
    return o;
}

@fragment
fn fs_tree(i: TOut) -> @location(0) vec4<f32> {
    let x = i.uv.x;
    let y = i.uv.y * 0.5 + 0.5; // 0 at the foot, 1 at the top
    let seed = i.info.z;
    // ragged edges: branches
    let rag = 0.09 * sin(y * 37.0 + seed * 40.0) + 0.06 * sin(y * 71.0 + x * 9.0 + seed * 13.0);
    var side: f32;
    if (i.info.x > 0.5) {
        let crown = length(vec2(x / 0.95, (y - 0.6) / 0.42)) - 1.0 + rag;
        let trunk = max(abs(x) - 0.07, y - 0.4);
        side = min(crown, trunk);
    } else {
        // a cone in tiers, on a short trunk
        let tier = fract(y * 5.0 + seed) * 0.16;
        let cone = abs(x) - (1.0 - y) * 0.95 * (0.85 + tier) + rag * 0.6;
        let trunk = max(abs(x) - 0.06, y - 0.12);
        side = min(max(cone, 0.08 - y), trunk);
    }
    let r = length(i.uv);
    let disc = r - 0.92 + rag * 0.8;
    let d = mix(side, disc, i.info.y);
    if (d > 0.0) { discard; }
    // fading: a dither (stable on screen, different per tree)
    if (i.info.w < 1.0 && hash2(floor(i.clip.xy) + vec2(seed * 97.0, seed * 61.0)) >= i.info.w) { discard; }
    // a rounded crown: the normal leans out from the card's centre
    let view = normalize(i.world - g.eye.xyz);
    let bulge = sqrt(max(1.0 - x * x, 0.0));
    let n = normalize(i.right * x * 0.75 + i.up * (i.uv.y * 0.35) - view * bulge * 0.6 + vec3(0.0, 0.85, 0.0));
    // clumps of leaves; darker inside and underneath
    let q = i.uv * vec2(7.0, 11.0) + vec2(seed * 31.0, seed * 17.0);
    let clumps = 0.5 * vnoise(q) + 0.5 * vnoise(q * 2.3 + 5.1);
    var base = i.color * (0.7 + 0.6 * clumps)
        * mix(0.66, 1.08, clamp(y * 0.8 + 0.25 + i.info.y * 0.4, 0.0, 1.0)) * (0.85 - 0.3 * d);
    let trunk_col = vec3(0.22, 0.18, 0.14);
    if (i.info.y < 0.5 && y < select(0.12, 0.4, i.info.x > 0.5) && abs(x) < 0.08) { base = trunk_col; }
    let c = shade(base, 1.0, n, i.world);
    return vec4(rain(finish(fog(c, i.world)), i.clip.xy), depth_code(i.world));
}
