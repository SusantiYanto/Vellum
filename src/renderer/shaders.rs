//! Modular WGSL shader templates for Vellum's 30 GPU transitions.
//! Each transition compiles lazily on first use (< 20 ms) and is cached as its own
//! dedicated `RenderPipeline`, keeping startup instant and GPU register usage minimal.

const SHADER_COMMON: &str = r#"
const PI: f32 = 3.14159265359;
const TAU: f32 = 6.28318530718;

struct Uniforms {
    viewport_size: vec2<f32>,
    prev_size: vec2<f32>,
    curr_size: vec2<f32>,
    progress: f32,
    transition_type: u32,
    transition_dir: u32,       // 0=Left, 1=Right, 2=Up, 3=Down
    scale_mode: u32,           // 0=Fill, 1=Fit, 2=Stretch, 3=Center
    prev_format: u32,          // 0=RGBA, 1=NV12, 2=Empty
    curr_format: u32,          // 0=RGBA, 1=NV12, 2=Empty
    surface_is_srgb: u32,
    _pad: u32,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var prev_y_tex: texture_2d<f32>;
@group(0) @binding(3) var prev_uv_tex: texture_2d<f32>;
@group(0) @binding(4) var curr_y_tex: texture_2d<f32>;
@group(0) @binding(5) var curr_uv_tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    let x = f32((vid & 1u) << 2u) - 1.0;
    let y = f32((vid & 2u) << 1u) - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, -y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (y + 1.0) * 0.5);
    return out;
}

fn map_uv(uv: vec2<f32>, vp: vec2<f32>, media: vec2<f32>, mode: u32) -> vec2<f32> {
    if (mode == 2u) {
        return uv;
    }
    let safe_media = max(media, vec2<f32>(1.0, 1.0));
    let safe_vp = max(vp, vec2<f32>(1.0, 1.0));

    if (mode == 3u) {
        let ratio = safe_vp / safe_media;
        return (uv - vec2<f32>(0.5, 0.5)) * ratio + vec2<f32>(0.5, 0.5);
    }

    let vp_aspect = safe_vp.x / safe_vp.y;
    let media_aspect = safe_media.x / safe_media.y;

    if (mode == 0u) {
        if (vp_aspect > media_aspect) {
            let scale_y = media_aspect / vp_aspect;
            return vec2<f32>(uv.x, (uv.y - 0.5) * scale_y + 0.5);
        } else {
            let scale_x = vp_aspect / media_aspect;
            return vec2<f32>((uv.x - 0.5) * scale_x + 0.5, uv.y);
        }
    } else {
        if (vp_aspect > media_aspect) {
            let scale_x = vp_aspect / media_aspect;
            return vec2<f32>((uv.x - 0.5) * scale_x + 0.5, uv.y);
        } else {
            let scale_y = media_aspect / vp_aspect;
            return vec2<f32>(uv.x, (uv.y - 0.5) * scale_y + 0.5);
        }
    }
}

fn ambient_fallback(uv: vec2<f32>) -> vec3<f32> {
    let top = vec3<f32>(0.05, 0.06, 0.07);
    let bottom = vec3<f32>(0.08, 0.10, 0.11);
    let glow = exp(-length(uv - vec2<f32>(0.5, 0.42)) * 2.6) * vec3<f32>(0.03, 0.08, 0.07);
    return mix(top, bottom, clamp(uv.y, 0.0, 1.0)) + glow;
}

fn nv12_to_rgb(y_val: f32, uv_val: vec2<f32>) -> vec3<f32> {
    let y = (y_val - 16.0 / 255.0) * (255.0 / 219.0);
    let cb = uv_val.x - 0.5;
    let cr = uv_val.y - 0.5;
    let r = y + 1.5748 * cr;
    let g = y - 0.187324 * cb - 0.468124 * cr;
    let b = y + 1.8556 * cb;
    return clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn sample_layer(uv: vec2<f32>, media_size: vec2<f32>, format: u32, is_curr: bool) -> vec3<f32> {
    if (format == 2u) {
        return ambient_fallback(uv);
    }
    let muv = map_uv(uv, u.viewport_size, media_size, u.scale_mode);
    let in_bounds = muv.x >= 0.0 && muv.x <= 1.0 && muv.y >= 0.0 && muv.y <= 1.0;
    let safe_uv = clamp(muv, vec2<f32>(0.0), vec2<f32>(1.0));

    var rgb: vec3<f32>;
    if (is_curr) {
        if (format == 1u) {
            let y = textureSampleLevel(curr_y_tex, samp, safe_uv, 0.0).r;
            let cbcr = textureSampleLevel(curr_uv_tex, samp, safe_uv, 0.0).rg;
            rgb = nv12_to_rgb(y, cbcr);
        } else {
            rgb = textureSampleLevel(curr_y_tex, samp, safe_uv, 0.0).rgb;
        }
    } else {
        if (format == 1u) {
            let y = textureSampleLevel(prev_y_tex, samp, safe_uv, 0.0).r;
            let cbcr = textureSampleLevel(prev_uv_tex, samp, safe_uv, 0.0).rg;
            rgb = nv12_to_rgb(y, cbcr);
        } else {
            rgb = textureSampleLevel(prev_y_tex, samp, safe_uv, 0.0).rgb;
        }
    }

    if (!in_bounds) {
        return vec3<f32>(0.0, 0.0, 0.0);
    }
    return rgb;
}

fn sample_prev(uv: vec2<f32>) -> vec3<f32> {
    return sample_layer(uv, u.prev_size, u.prev_format, false);
}

fn sample_curr(uv: vec2<f32>) -> vec3<f32> {
    return sample_layer(uv, u.curr_size, u.curr_format, true);
}

fn in_unit(uv: vec2<f32>) -> bool {
    return uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0;
}

fn ease_in_out_cubic(t: f32) -> f32 {
    let c = clamp(t, 0.0, 1.0);
    if (c < 0.5) {
        return 4.0 * c * c * c;
    } else {
        let f = -2.0 * c + 2.0;
        return 1.0 - (f * f * f) * 0.5;
    }
}

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += vec3<f32>(dot(p3, p3.yzx + vec3<f32>(33.33)));
    return fract((p3.x + p3.y) * p3.z);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let sm = f * f * (3.0 - 2.0 * f);
    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, sm.x), mix(c, d, sm.x), sm.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var val = 0.0;
    var amp = 0.5;
    var pos = p;
    for (var i: i32 = 0; i < 4; i = i + 1) {
        val += amp * value_noise(pos);
        pos = pos * 2.03 + vec2<f32>(17.1, 31.7);
        amp *= 0.5;
    }
    return val;
}

fn dir_coord(uv: vec2<f32>, dir: u32) -> f32 {
    if (dir == 0u) {
        return uv.x;
    } else if (dir == 1u) {
        return 1.0 - uv.x;
    } else if (dir == 2u) {
        return uv.y;
    }
    return 1.0 - uv.y;
}

fn hex_snap(uv: vec2<f32>, steps: f32, aspect: f32) -> vec2<f32> {
    let p = vec2<f32>(uv.x * aspect, uv.y) * steps;
    let r = vec2<f32>(1.0, 1.7320508);
    let h = r * 0.5;
    let a = (p - r * floor(p / r)) - h;
    let pb = p - h;
    let b = (pb - r * floor(pb / r)) - h;
    let gv = select(b, a, dot(a, a) < dot(b, b));
    let cell = p - gv;
    return clamp(vec2<f32>(cell.x / (steps * aspect), cell.y / steps), vec2<f32>(0.0), vec2<f32>(1.0));
}

fn srgb_to_linear_channel(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        srgb_to_linear_channel(c.r),
        srgb_to_linear_channel(c.g),
        srgb_to_linear_channel(c.b),
    );
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let p = clamp(u.progress, 0.0, 1.0);
    let aspect = u.viewport_size.x / max(u.viewport_size.y, 1.0);
    var color: vec3<f32>;
    if (p >= 1.0) {
        color = sample_curr(uv);
    } else {
        color = transition_color(uv, p, ease_in_out_cubic(p), aspect);
    }
    if (u.surface_is_srgb == 1u) {
        color = srgb_to_linear(color);
    }
    return vec4<f32>(color, 1.0);
}
"#;

/// Build the complete standalone WGSL source for a single transition ID (`0..=30`).
pub fn build_transition_wgsl(kind: u32) -> String {
    let body = match kind {
        // 0. None (instant)
        0 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, _e: f32, _aspect: f32) -> vec3<f32> {
    return sample_curr(uv);
}
"#,
        // 1. Fade
        1 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    return mix(sample_prev(uv), sample_curr(uv), e);
}
"#,
        // 2. Slide
        2 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    var delta = vec2<f32>(0.0, 0.0);
    if (u.transition_dir == 0u) {
        delta = vec2<f32>(e, 0.0);
    } else if (u.transition_dir == 1u) {
        delta = vec2<f32>(-e, 0.0);
    } else if (u.transition_dir == 2u) {
        delta = vec2<f32>(0.0, e);
    } else {
        delta = vec2<f32>(0.0, -e);
    }
    let prev_uv = uv - delta;
    let curr_uv = prev_uv + sign(delta) * vec2<f32>(
        select(0.0, 1.0, abs(delta.x) > 0.0),
        select(0.0, 1.0, abs(delta.y) > 0.0),
    );
    if (in_unit(prev_uv)) {
        return sample_prev(prev_uv);
    }
    return sample_curr(curr_uv);
}
"#,
        // 3. Zoom
        3 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let zoom_scale = mix(0.25, 1.0, e);
    let curr_uv = (uv - vec2<f32>(0.5)) / max(zoom_scale, 0.001) + vec2<f32>(0.5);
    let prev_scale = mix(1.0, 1.08, e);
    let prev_uv = (uv - vec2<f32>(0.5)) / prev_scale + vec2<f32>(0.5);
    let edge = max(abs(curr_uv.x - 0.5), abs(curr_uv.y - 0.5));
    let mask = (1.0 - smoothstep(0.49, 0.505, edge)) * smoothstep(0.0, 0.25, e);
    return mix(sample_prev(prev_uv), sample_curr(curr_uv), mask);
}
"#,
        // 4. Circle Grow (swww grow)
        4 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, aspect: f32) -> vec3<f32> {
    let dist = length((uv - vec2<f32>(0.5)) * vec2<f32>(aspect, 1.0));
    let max_r = length(vec2<f32>(0.5 * aspect, 0.5)) + 0.04;
    let radius = e * max_r;
    let mask = 1.0 - smoothstep(radius - 0.025, radius + 0.025, dist);
    return mix(sample_prev(uv), sample_curr(uv), mask);
}
"#,
        // 5. Wipe
        5 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let coord = dir_coord(uv, u.transition_dir);
    let edge = e * 1.12 - 0.06;
    let mask = 1.0 - smoothstep(edge - 0.04, edge + 0.04, coord);
    return mix(sample_prev(uv), sample_curr(uv), mask);
}
"#,
        // 6. Dissolve
        6 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let cell = floor(uv * (u.viewport_size / 4.0));
    let n = hash12(cell);
    let threshold = e * 1.08 - 0.04;
    let mask = 1.0 - smoothstep(threshold - 0.04, threshold + 0.04, n);
    return mix(sample_prev(uv), sample_curr(uv), mask);
}
"#,
        // 7. Diagonal / Angled Wipe (swww wipe --transition-angle)
        7 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    var d = vec2<f32>(0.82, 0.57);
    if (u.transition_dir == 1u) {
        d = vec2<f32>(-0.82, 0.57);
    } else if (u.transition_dir == 2u) {
        d = vec2<f32>(0.57, 0.82);
    } else if (u.transition_dir == 3u) {
        d = vec2<f32>(-0.57, -0.82);
    }
    let proj = dot(uv - vec2<f32>(0.5), d) + 0.72;
    let edge = e * 1.54 - 0.05;
    let mask = 1.0 - smoothstep(edge - 0.035, edge + 0.035, proj);
    return mix(sample_prev(uv), sample_curr(uv), mask);
}
"#,
        // 8. Iris Shrink / Outer (swww outer)
        8 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, aspect: f32) -> vec3<f32> {
    let dist = length((uv - vec2<f32>(0.5)) * vec2<f32>(aspect, 1.0));
    let max_r = length(vec2<f32>(0.5 * aspect, 0.5)) + 0.04;
    let radius = (1.0 - e) * max_r;
    let mask = smoothstep(radius - 0.025, radius + 0.025, dist);
    return mix(sample_prev(uv), sample_curr(uv), mask);
}
"#,
        // 9. Clock Sweep
        9 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let d = uv - vec2<f32>(0.5);
    let angle = (atan2(d.x, -d.y) + PI) / TAU;
    let sweep = e * 1.04 - 0.02;
    let mask = 1.0 - smoothstep(sweep - 0.015, sweep + 0.015, angle);
    return mix(sample_prev(uv), sample_curr(uv), mask);
}
"#,
        // 10. Diamond Reveal
        10 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, aspect: f32) -> vec3<f32> {
    let d = abs((uv.x - 0.5) * aspect) + abs(uv.y - 0.5);
    let max_d = 0.5 * aspect + 0.5 + 0.05;
    let edge = e * max_d;
    let mask = 1.0 - smoothstep(edge - 0.03, edge + 0.03, d);
    return mix(sample_prev(uv), sample_curr(uv), mask);
}
"#,
        // 11. Split Curtain
        11 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let is_vert = u.transition_dir == 2u || u.transition_dir == 3u;
    let axis = select(uv.x, uv.y, is_vert);
    let dist_center = abs(axis - 0.5);
    let open_half = e * 0.52;
    if (dist_center < open_half) {
        let z = mix(0.95, 1.0, e);
        let cuv = (uv - vec2<f32>(0.5)) / z + vec2<f32>(0.5);
        return sample_curr(cuv);
    }
    let shift = select(-open_half, open_half, axis < 0.5);
    let puv = select(vec2<f32>(uv.x + shift, uv.y), vec2<f32>(uv.x, uv.y + shift), is_vert);
    let seam_shadow = smoothstep(0.0, 0.03, dist_center - open_half);
    return sample_prev(puv) * mix(0.65, 1.0, seam_shadow);
}
"#,
        // 12. Venetian Blinds
        12 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let is_vert = u.transition_dir == 2u || u.transition_dir == 3u;
    let count = 12.0;
    let axis = select(uv.x, uv.y, is_vert);
    let idx = floor(axis * count) / count;
    let local = fract(axis * count);
    let delay = idx * 0.42;
    let local_p = clamp((e - delay) / 0.58, 0.0, 1.0);
    let flip = abs(local - 0.5) * 2.0;
    if (local_p < 0.5) {
        let squash = max(1.0 - local_p * 2.0, 0.001);
        if (flip < squash) {
            return sample_prev(uv) * mix(0.65, 1.0, squash);
        }
        return sample_curr(uv) * 0.25;
    }
    let expand = (local_p - 0.5) * 2.0;
    if (flip < expand) {
        return sample_curr(uv) * mix(0.7, 1.0, expand);
    }
    return sample_prev(uv) * 0.25;
}
"#,
        // 13. Grid Flip (GL Transitions GridFlip)
        13 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let cols = 8.0;
    let rows = 5.0;
    let grid = vec2<f32>(cols, rows);
    let cell = floor(uv * grid);
    let local = fract(uv * grid);
    let stagger = (cell.x / cols + cell.y / rows) * 0.26 + hash12(cell) * 0.18;
    let lp = clamp((e - stagger) / 0.56, 0.0, 1.0);
    let centered_x = local.x - 0.5;
    if (lp < 0.5) {
        let s = max(1.0 - lp * 2.0, 0.001);
        let tx = centered_x / s + 0.5;
        if (tx >= 0.0 && tx <= 1.0) {
            return sample_prev((cell + vec2<f32>(tx, local.y)) / grid) * mix(0.55, 1.0, s);
        }
        return vec3<f32>(0.04, 0.04, 0.05);
    }
    let s = max((lp - 0.5) * 2.0, 0.001);
    let tx = centered_x / s + 0.5;
    if (tx >= 0.0 && tx <= 1.0) {
        return sample_curr((cell + vec2<f32>(tx, local.y)) / grid) * mix(0.55, 1.0, s);
    }
    return vec3<f32>(0.04, 0.04, 0.05);
}
"#,
        // 14. Hexagonalize (GL Transitions Hexagonalize)
        14 => r#"
fn transition_color(uv: vec2<f32>, p: f32, e: f32, aspect: f32) -> vec3<f32> {
    let dist_mid = 1.0 - abs(p - 0.5) * 2.0;
    let strength = pow(dist_mid, 1.3);
    let steps = mix(110.0, 14.0, strength);
    let huv = select(hex_snap(uv, steps, aspect), uv, strength < 0.02);
    return mix(sample_prev(huv), sample_curr(huv), e);
}
"#,
        // 15. Wave Sweep (swww wave)
        15 => r#"
fn transition_color(uv: vec2<f32>, p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let is_vert = u.transition_dir == 2u || u.transition_dir == 3u;
    let primary = dir_coord(uv, u.transition_dir);
    let perp = select(uv.y, uv.x, is_vert);
    let wave = sin(perp * 18.0 + p * 6.0) * 0.055;
    let edge = e * 1.24 - 0.12 + wave;
    let mask = 1.0 - smoothstep(edge - 0.025, edge + 0.025, primary);
    return mix(sample_prev(uv), sample_curr(uv), mask);
}
"#,
        // 16. Water Ripple (GL Transitions Ripple)
        16 => r#"
fn transition_color(uv: vec2<f32>, p: f32, e: f32, aspect: f32) -> vec3<f32> {
    let dir = (uv - vec2<f32>(0.5)) * vec2<f32>(aspect, 1.0);
    let dist = length(dir);
    let envelope = sin(p * PI);
    let offset = normalize(dir + vec2<f32>(0.0001)) * (sin(dist * 34.0 - p * 18.0) * 0.024 * envelope);
    let ruv = clamp(uv + offset / vec2<f32>(aspect, 1.0), vec2<f32>(0.0), vec2<f32>(1.0));
    let ring = smoothstep(e * 1.35 + 0.08, e * 1.35 - 0.25, dist);
    return mix(sample_prev(ruv), sample_curr(ruv), clamp(ring * 0.65 + e * 0.35, 0.0, 1.0));
}
"#,
        // 17. Vortex Swirl (GL Transitions Swirl)
        17 => r#"
fn transition_color(uv: vec2<f32>, p: f32, e: f32, aspect: f32) -> vec3<f32> {
    let d = (uv - vec2<f32>(0.5)) * vec2<f32>(aspect, 1.0);
    let dist = length(d);
    let radius = 0.85 * max(aspect, 1.0);
    let envelope = sin(p * PI);
    var suv = uv;
    if (dist < radius) {
        let pct = (radius - dist) / radius;
        let theta = pct * pct * envelope * 7.5;
        let s = sin(theta);
        let c = cos(theta);
        let rot = vec2<f32>(d.x * c - d.y * s, d.x * s + d.y * c);
        suv = clamp(rot / vec2<f32>(aspect, 1.0) + vec2<f32>(0.5), vec2<f32>(0.0), vec2<f32>(1.0));
    }
    return mix(sample_prev(suv), sample_curr(suv), e);
}
"#,
        // 18. Fluid Morph (GL Transitions Morph)
        18 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let ca = sample_prev(uv);
    let cb = sample_curr(uv);
    let oa = ((ca.rg + ca.b) * 0.5 - vec2<f32>(0.5)) * 0.14;
    let ob = ((cb.rg + cb.b) * 0.5 - vec2<f32>(0.5)) * 0.14;
    let oc = mix(oa, ob, 0.5);
    let w0 = clamp(uv + oc * e, vec2<f32>(0.0), vec2<f32>(1.0));
    let w1 = clamp(uv - oc * (1.0 - e), vec2<f32>(0.0), vec2<f32>(1.0));
    return mix(sample_prev(w0), sample_curr(w1), e);
}
"#,
        // 19. Ember Burn
        19 => r#"
fn transition_color(uv: vec2<f32>, p: f32, e: f32, aspect: f32) -> vec3<f32> {
    let n = fbm(uv * vec2<f32>(6.0 * aspect, 6.0));
    let threshold = e * 1.24 - 0.12;
    let diff = n - threshold;
    let mask = 1.0 - smoothstep(-0.02, 0.02, diff);
    let glow = exp(-abs(diff) * 28.0) * sin(p * PI);
    let ember = vec3<f32>(1.0, 0.42, 0.10) * glow * 1.45;
    return mix(sample_prev(uv), sample_curr(uv), mask) + ember;
}
"#,
        // 20. Ink Bleed (signature Vellum transition)
        20 => r#"
fn transition_color(uv: vec2<f32>, p: f32, e: f32, aspect: f32) -> vec3<f32> {
    let n1 = fbm(uv * vec2<f32>(4.5 * aspect, 4.5));
    let n2 = fbm(uv * vec2<f32>(9.0 * aspect, 9.0) + vec2<f32>(n1 * 1.6));
    let radial = length((uv - vec2<f32>(0.5)) * vec2<f32>(aspect, 1.0)) * 0.35;
    let field = n2 * 0.78 + radial;
    let edge = e * 1.25 - 0.10;
    let mask = 1.0 - smoothstep(edge - 0.055, edge + 0.055, field);
    let rim = exp(-abs(field - edge) * 32.0) * 0.18 * sin(p * PI);
    return mix(sample_prev(uv), sample_curr(uv), mask) * (1.0 - rim);
}
"#,
        // 21. Optical Lens Blur
        21 => r#"
fn transition_color(uv: vec2<f32>, p: f32, e: f32, aspect: f32) -> vec3<f32> {
    let blur_amt = sin(p * PI) * 0.022;
    var acc_prev = vec3<f32>(0.0);
    var acc_curr = vec3<f32>(0.0);
    for (var i: i32 = 0; i < 8; i = i + 1) {
        let ang = f32(i) * (TAU / 8.0) + p * 1.5;
        let off = vec2<f32>(cos(ang) / aspect, sin(ang)) * blur_amt;
        let suv = clamp(uv + off, vec2<f32>(0.0), vec2<f32>(1.0));
        acc_prev += sample_prev(suv);
        acc_curr += sample_curr(suv);
    }
    return mix(acc_prev * 0.125, acc_curr * 0.125, e);
}
"#,
        // 22. Whip Zoom Blur (DaVinci Resolve speed zoom)
        22 => r#"
fn transition_color(uv: vec2<f32>, p: f32, _e: f32, _aspect: f32) -> vec3<f32> {
    let strength = sin(p * PI) * 0.24;
    let to_center = vec2<f32>(0.5) - uv;
    var acc = vec3<f32>(0.0);
    let samples = 8;
    for (var i: i32 = 0; i < samples; i = i + 1) {
        let frac = f32(i) / f32(samples - 1);
        let suv = clamp(uv + to_center * (frac * strength), vec2<f32>(0.0), vec2<f32>(1.0));
        if (p < 0.5) {
            acc += sample_prev(suv);
        } else {
            acc += sample_curr(suv);
        }
    }
    let base = acc / f32(samples);
    let cross = mix(sample_prev(uv), sample_curr(uv), smoothstep(0.35, 0.65, p));
    return mix(cross, base, sin(p * PI));
}
"#,
        // 23. 3D Cube Rotate (GL Transitions Cube)
        23 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let is_vert = u.transition_dir == 2u || u.transition_dir == 3u;
    let flip_dir = u.transition_dir == 1u || u.transition_dir == 3u;
    let prog = select(e, 1.0 - e, flip_dir);
    let axis = select(uv.x, uv.y, is_vert);
    let other = select(uv.y, uv.x, is_vert);

    let split = 1.0 - prog;
    let persp = 0.22;
    if (axis < split) {
        let u_face = axis / max(split, 0.001);
        let tilt = (1.0 - u_face) * prog * persp;
        let v_face = (other - 0.5) / max(1.0 - tilt, 0.25) + 0.5;
        if (v_face >= 0.0 && v_face <= 1.0) {
            let fuv = select(vec2<f32>(u_face, v_face), vec2<f32>(v_face, u_face), is_vert);
            let shade = mix(1.0, 0.48, prog);
            return select(sample_prev(fuv), sample_curr(fuv), flip_dir) * shade;
        }
        return vec3<f32>(0.03, 0.03, 0.04);
    }
    let u_face = (axis - split) / max(1.0 - split, 0.001);
    let tilt = u_face * (1.0 - prog) * persp;
    let v_face = (other - 0.5) / max(1.0 - tilt, 0.25) + 0.5;
    if (v_face >= 0.0 && v_face <= 1.0) {
        let fuv = select(vec2<f32>(u_face, v_face), vec2<f32>(v_face, u_face), is_vert);
        let shade = mix(0.48, 1.0, prog);
        return select(sample_curr(fuv), sample_prev(fuv), flip_dir) * shade;
    }
    return vec3<f32>(0.03, 0.03, 0.04);
}
"#,
        // 24. Page Curl (Vellum paper peel)
        24 => r#"
fn transition_color(uv: vec2<f32>, p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let dir = normalize(vec2<f32>(-1.0, -0.55));
    let origin = vec2<f32>(1.0, 1.0) + dir * (e * 1.95 - 0.12);
    let d = dot(uv - origin, dir);
    let curl_r = 0.14;
    if (d < 0.0) {
        let shadow = smoothstep(-0.14, 0.0, d);
        return sample_curr(uv) * mix(1.0, 0.52, shadow * sin(p * PI));
    }
    if (d < curl_r * PI) {
        let angle = d / curl_r;
        let on_back = angle > (PI * 0.5);
        let peel_uv = uv - dir * (d - curl_r * sin(angle));
        if (on_back && in_unit(peel_uv)) {
            let back_shade = 0.55 + 0.35 * sin(angle);
            return mix(sample_prev(peel_uv), vec3<f32>(0.90, 0.88, 0.84), 0.35) * back_shade;
        }
        let front_shade = 0.72 + 0.28 * cos(angle);
        return sample_prev(clamp(peel_uv, vec2<f32>(0.0), vec2<f32>(1.0))) * front_shade;
    }
    return sample_prev(uv);
}
"#,
        // 25. 3D Doorway (GL Transitions Doorway)
        25 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let depth = 2.6;
    let middle = 0.5;
    let half_open = e * 0.52;
    let in_left = uv.x < middle - half_open;
    let in_right = uv.x > middle + half_open;
    if (in_left || in_right) {
        let side = select(1.0, -1.0, in_left);
        let shifted_x = uv.x - side * half_open;
        let persp_y = (uv.y - 0.5) / max(1.0 - e * 0.18, 0.4) + 0.5;
        let puv = vec2<f32>(shifted_x, persp_y);
        if (in_unit(puv)) {
            let edge_shade = smoothstep(0.0, 0.06, abs(uv.x - middle) - half_open);
            return sample_prev(puv) * mix(0.6, 1.0, edge_shade);
        }
        return vec3<f32>(0.02, 0.02, 0.03);
    }
    let scale = mix(1.0 / depth + 0.42, 1.0, e);
    let cuv = (uv - vec2<f32>(0.5)) / scale + vec2<f32>(0.5);
    if (in_unit(cuv)) {
        return sample_curr(cuv) * mix(0.55, 1.0, e);
    }
    return vec3<f32>(0.02, 0.02, 0.03);
}
"#,
        // 26. Pinwheel (GL Transitions Pinwheel)
        26 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, aspect: f32) -> vec3<f32> {
    let d = (uv - vec2<f32>(0.5)) * vec2<f32>(aspect, 1.0);
    let blades = 6.0;
    let angle = atan2(d.y, d.x) + e * 1.4;
    let sector = fract((angle + PI) / (TAU / blades));
    let mask = 1.0 - smoothstep(e - 0.03, e + 0.03, sector);
    return mix(sample_prev(uv), sample_curr(uv), mask);
}
"#,
        // 27. RGB Glitch
        27 => r#"
fn transition_color(uv: vec2<f32>, p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let env = sin(p * PI);
    let band_y = floor(uv.y * 28.0);
    let time_step = floor(p * 24.0);
    let rnd = hash12(vec2<f32>(band_y, time_step));
    let tear = select(0.0, (rnd - 0.5) * 0.18 * env, rnd > 0.62);
    let rgb_off = 0.018 * env * (0.5 + rnd);
    let guv = vec2<f32>(clamp(uv.x + tear, 0.0, 1.0), uv.y);

    let r_uv = vec2<f32>(clamp(guv.x + rgb_off, 0.0, 1.0), guv.y);
    let b_uv = vec2<f32>(clamp(guv.x - rgb_off, 0.0, 1.0), guv.y);

    let use_curr = select(p > 0.5, rnd < e, abs(p - 0.5) < 0.35);
    var col: vec3<f32>;
    if (use_curr) {
        col = vec3<f32>(sample_curr(r_uv).r, sample_curr(guv).g, sample_curr(b_uv).b);
    } else {
        col = vec3<f32>(sample_prev(r_uv).r, sample_prev(guv).g, sample_prev(b_uv).b);
    }
    let scan = 1.0 - 0.10 * env * (0.5 + 0.5 * sin(uv.y * u.viewport_size.y * 0.8));
    return col * scan;
}
"#,
        // 28. Pixelate (GL Transitions Pixelize)
        28 => r#"
fn transition_color(uv: vec2<f32>, p: f32, e: f32, aspect: f32) -> vec3<f32> {
    let dist_mid = 1.0 - abs(p - 0.5) * 2.0;
    let strength = pow(dist_mid, 1.4);
    let blocks_y = mix(240.0, 16.0, strength);
    let blocks = vec2<f32>(blocks_y * aspect, blocks_y);
    let puv = select((floor(uv * blocks) + vec2<f32>(0.5)) / blocks, uv, strength < 0.02);
    return mix(sample_prev(puv), sample_curr(puv), e);
}
"#,
        // 29. Liquid Melt / Doom Melt
        29 => r#"
fn transition_color(uv: vec2<f32>, _p: f32, e: f32, _aspect: f32) -> vec3<f32> {
    let cols = 48.0;
    let col = floor(uv.x * cols);
    let delay = hash12(vec2<f32>(col, 13.7)) * 0.42;
    let speed = 1.0 + hash12(vec2<f32>(col, 71.3)) * 0.55;
    let drop = clamp((e - delay) * speed / 0.58, 0.0, 1.0);
    let drop_eased = drop * drop;
    let shifted_y = uv.y - drop_eased;
    if (shifted_y < 0.0) {
        return sample_curr(uv);
    }
    return sample_prev(vec2<f32>(uv.x, shifted_y));
}
"#,
        // 30. Kaleidoscope
        _ => r#"
fn transition_color(uv: vec2<f32>, p: f32, e: f32, aspect: f32) -> vec3<f32> {
    let env = sin(p * PI);
    let d = (uv - vec2<f32>(0.5)) * vec2<f32>(aspect, 1.0);
    let rad = length(d);
    let base_ang = atan2(d.y, d.x);
    let seg = TAU / 6.0;
    let spun = base_ang + env * 2.2;
    let m = abs(fract(spun / seg + 0.5) - 0.5) * seg;
    let k_ang = mix(base_ang, m, env * 0.92);
    let kuv = clamp(
        vec2<f32>(cos(k_ang), sin(k_ang)) * rad / vec2<f32>(aspect, 1.0) + vec2<f32>(0.5),
        vec2<f32>(0.0),
        vec2<f32>(1.0),
    );
    return mix(sample_prev(kuv), sample_curr(kuv), e);
}
"#,
    };

    format!("{SHADER_COMMON}\n{body}")
}
