struct U {
    flags: vec4<f32>,
    post: vec4<f32>,
    post2: vec4<f32>,
    lens: vec4<f32>,
    // shutter fraction, sharp distance (m), unused, unused
    motion: vec4<f32>,
    eye: vec4<f32>,
    inv_view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
};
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

// ---- camera motion blur ------------------------------------------------------
// Each pixel's world position (view ray x depth code) reprojected through
// the previous frame's camera gives its screen motion; the colour is
// averaged along it.  Points nearer than the sharp distance (the aircraft
// the camera tracks) neither blur nor smear into the background.

fn sharpness(a: f32) -> f32 {
    if (u.motion.y <= 0.0) { return 1.0; }
    return smoothstep(u.motion.y * 1.3, u.motion.y * 2.5, depth_of(a));
}

fn screen_motion(uv: vec2<f32>, a: f32) -> vec2<f32> {
    let ndc = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let n = u.inv_view_proj * vec4(ndc, 0.0, 1.0);
    let f = u.inv_view_proj * vec4(ndc, 1.0, 1.0);
    let dir = normalize(f.xyz / f.w - n.xyz / n.w);
    let world = u.eye.xyz + dir * depth_of(a);
    let pc = u.prev_view_proj * vec4(world, 1.0);
    if (pc.w <= 0.0) { return vec2(0.0); }
    let p = pc.xy / pc.w;
    return uv - vec2(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
}

fn motion_blur(uv: vec2<f32>, base: vec3<f32>) -> vec3<f32> {
    let a = textureSampleLevel(dtex, smp, uv, 0.0).r;
    let keep = sharpness(a);
    if (keep <= 0.0) { return base; }
    let dim = vec2<f32>(textureDimensions(tex));
    var v = screen_motion(uv, a) * u.motion.x * keep;
    let len_px = length(v * dim);
    let max_px = 32.0 * dim.y / 720.0;
    if (len_px < 0.75) { return base; }
    if (len_px > max_px) { v = v * (max_px / len_px); }
    var acc = base;
    var tot = 1.0;
    for (var i = 0; i < 12; i = i + 1) {
        let t = (f32(i) + 0.5) / 12.0 - 0.5;
        let tc = uv + v * t;
        let w = sharpness(textureSampleLevel(dtex, smp, tc, 0.0).r);
        acc = acc + textureSampleLevel(tex, smp, tc, 0.0).rgb * w;
        tot = tot + w;
    }
    return acc / tot;
}

@fragment
fn fs_final(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(tex, smp, in.uv, 0.0);
    var rgb = c.rgb;
    if (u.motion.x > 0.0) {
        rgb = motion_blur(in.uv, rgb);
    }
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
