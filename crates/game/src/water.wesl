import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::main_pass_post_lighting_processing,
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings as view_bindings,
    mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT,
    shadows::fetch_directional_shadow,
};
import bevy_render::color_operations::srgb_to_linear;

struct WaterStyle {
    shallow: vec4<f32>,
    deep: vec4<f32>,
    foam: vec4<f32>,
    ice: vec4<f32>,
    sky: vec4<f32>,
    look: vec4<f32>,
}
@group(3) @binding(100) var<uniform> water: WaterStyle;

fn water_sun_vis(world_pos: vec4<f32>, world_normal: vec3<f32>, frag_xy: vec2<f32>) -> f32 {
    if view_bindings::lights.n_directional_lights == 0u {
        return 1.0;
    }
    if (view_bindings::lights.directional_lights[0].flags & DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) == 0u {
        return 1.0;
    }
    let view_z = dot(vec4<f32>(
        view_bindings::view.view_from_world[0].z,
        view_bindings::view.view_from_world[1].z,
        view_bindings::view.view_from_world[2].z,
        view_bindings::view.view_from_world[3].z
    ), world_pos);
    return fetch_directional_shadow(0u, world_pos, world_normal, view_z, frag_xy);
}

fn hash2(p: vec2<f32>) -> vec2<f32> {
    let u = bitcast<vec2<u32>>(vec2<i32>(floor(p)));
    var a = u.x * 1664525u + u.y * 1013904223u + 374761393u;
    a = (a ^ (a >> 15u)) * 2246822519u;
    a = a ^ (a >> 13u);
    var b = u.x * 2246822519u + u.y * 3266489917u + 668265263u;
    b = (b ^ (b >> 15u)) * 3266489917u;
    b = b ^ (b >> 13u);
    return vec2<f32>(f32(a & 0xffffu), f32(b & 0xffffu)) / 32767.5 - 1.0;
}

fn ice_voronoi(p: vec2<f32>) -> f32 {
    let n = floor(p);
    let f = p - n;
    var d1 = 8.0;
    var d2 = 8.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let g = vec2(f32(i), f32(j));
            let o = hash2(n + g) * 0.5 + 0.5;
            let r = g + 0.12 + 0.76 * o - f;
            let d = dot(r, r);
            if d < d1 {
                d2 = d1;
                d1 = d;
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    return sqrt(d2) - sqrt(d1);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let a = dot(hash2(i), f);
    let b = dot(hash2(i + vec2(1.0, 0.0)), f - vec2(1.0, 0.0));
    let c = dot(hash2(i + vec2(0.0, 1.0)), f - vec2(0.0, 1.0));
    let d = dot(hash2(i + vec2(1.0, 1.0)), f - vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y) * 1.6;
}

fn ripples(p: vec2<f32>, dir: vec2<f32>, stretch: f32, detail: f32) -> f32 {
    var h = 0.0;
    let hi = detail > 0.01;
    for (var k = 0; k < 3; k++) {
        let q = p - dir * (f32(k) * 0.45 * stretch);
        h += noise(q * 0.62) * 0.65;
        if hi {
            h += noise(q * 1.55 + 7.3) * 0.35 * detail;
        }
    }
    return h / 3.0;
}

fn surface(p: vec2<f32>, vel_in: vec2<f32>, t: f32, detail: f32) -> f32 {
    let vel = vel_in * min(1.0, 1.2 / max(length(vel_in), 1e-4));
    let speed = length(vel);
    let dir = select(vec2(1.0, 0.0), vel / max(speed, 1e-4), speed > 1e-3);
    let stretch = smoothstep(0.03, 0.4, speed);
    let drift = vec2(0.05, 0.03);
    let flow = vel + drift * (1.0 - stretch);
    let period = 2.0;
    var acc = 0.0;
    for (var k = 0; k < 2; k++) {
        let ph = fract(t / period + f32(k) * 0.5);
        let w = 1.0 - abs(2.0 * ph - 1.0);
        let q = p - flow * ph * period + f32(k) * vec2(3.7, 1.9);
        let h0 = ripples(q, dir, stretch, detail);
        acc += w * h0;
    }
    return acc;
}

fn tm_curve(v: f32) -> f32 {
    return 1.0 - exp(-v);
}

fn display_transform(col: vec3<f32>) -> vec3<f32> {
    let ycbcr = col * mat3x3<f32>(0.2126, 0.7152, 0.0722, -0.1146, -0.3854, 0.5, 0.5, -0.4542, -0.0458);
    let bt = tm_curve(length(ycbcr.yz) * 2.4);
    var desat = max((bt - 0.7) * 0.8, 0.0);
    desat *= desat;
    let desat_col = mix(col, ycbcr.xxx, desat);
    let tm0 = col * max(0.0, tm_curve(ycbcr.x) / max(1e-5, dot(col, vec3(0.2126, 0.7152, 0.0722))));
    let tm1 = vec3(tm_curve(desat_col.r), tm_curve(desat_col.g), tm_curve(desat_col.b));
    return mix(tm0, tm1, bt * bt) * 0.97;
}

fn undo_display_transform(d: vec3<f32>) -> vec3<f32> {
    let goal = clamp(d, vec3(1e-4), vec3(0.95));
    var x = -log(max(vec3(1.0) - goal / 0.97, vec3(0.02)));
    for (var i = 0; i < 2; i++) {
        x = x * goal / max(display_transform(x), vec3(1e-5));
    }
    return x;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let pbr_input = pbr_input_from_standard_material(in, is_front);
    var depth = 0.0;
    var white = 0.0;
    var frozen = 0.0;
    @if(VERTEX_COLORS) {
        depth = max(in.color.r, 0.0);
        white = clamp(in.color.g, 0.0, 1.0);
        frozen = smoothstep(0.04, 0.92, in.color.b);
    }
    var vel = vec2(0.0);
    @if(VERTEX_UVS_B) {
        vel = in.uv_b;
    }
    var uv0 = in.world_position.xz;
    @if(VERTEX_UVS_A) {
        uv0 = in.uv;
    }
    let base_n = normalize(in.world_normal);
    let is_fall = base_n.y < 0.92;
    let p = select(in.world_position.xz, uv0, is_fall);
    let flow_vel = select(vel, vec2(0.0, max(length(vel), 2.4)), is_fall);
    let t = water.look.w;
    let pix = length(fwidth(p));
    let detail = 1.0 - smoothstep(0.08, 0.35, pix);
    let speed = length(flow_vel);
    let overcast = water.shallow.w;
    let vis = smoothstep(0.20, 0.80, water_sun_vis(in.world_position, base_n, pbr_input.frag_coord.xy));

    var s = 0.0;
    var n = base_n;
    if frozen < 0.999 {
        let unfrozen = 1.0 - frozen;
        s = surface(p, flow_vel, t, detail) * unfrozen;
        let amp = (0.032 + 0.11 * smoothstep(0.05, 0.6, speed)) * (1.0 - 0.65 * smoothstep(0.15, 0.8, pix));
        let eps = max(0.06, pix * 0.5);
        let sx = surface(p + vec2(eps, 0.0), flow_vel, t, detail) * unfrozen;
        let sz = surface(p + vec2(0.0, eps), flow_vel, t, detail) * unfrozen;
        let dx = (s - sx) * amp / eps;
        let dz = (s - sz) * amp / eps;
        if is_fall {
            let ref_up = select(vec3(0.0, 1.0, 0.0), vec3(1.0, 0.0, 0.0), abs(base_n.y) > 0.99);
            let tx = normalize(cross(ref_up, base_n));
            let tz = cross(base_n, tx);
            n = normalize(base_n + tx * dx + tz * dz);
        } else {
            n = normalize(vec3(dx, 1.0, dz));
        }
    }
    let v = normalize(view_bindings::view.world_position - in.world_position.xyz);

    let deep = 1.0 - exp(-depth / water.look.x);
    var col = mix(water.shallow.rgb, water.deep.rgb, deep);
    col *= 1.0 + 0.075 * s * (0.4 + 1.1 * smoothstep(0.03, 0.4, speed));
    let streak = smoothstep(0.12, 0.36, s) * smoothstep(0.04, 0.35, speed);
    col = mix(col, water.shallow.rgb * 1.28, streak * 0.22);
    var alpha = mix(water.look.y, water.look.z, 1.0 - exp(-depth / 0.55));

    let fresnel = pow(1.0 - max(dot(n, v), 0.0), 4.0);
    col = mix(col, water.sky.rgb, fresnel * 0.28);
    var glint = 0.0;
    var ice_glint = 0.0;
    if view_bindings::lights.n_directional_lights > 0u {
        let l = normalize(view_bindings::lights.directional_lights[0].direction_to_light);
        let h = normalize(l + v);
        glint = pow(max(dot(n, h), 0.0), 72.0) * 0.42 * vis * (1.0 - 0.7 * overcast);
        ice_glint = pow(max(dot(base_n, h), 0.0), 36.0) * 0.20 * vis * (1.0 - 0.7 * overcast);
    }

    var edge_d = depth;
    if depth < 0.14 {
        let edge_n = (noise(p * 1.9 + vec2(3.1, 7.4)) * 0.65 + noise(p * 4.2 - vec2(5.2, 1.7)) * 0.35) * 0.036;
        edge_d = max(depth + edge_n * smoothstep(0.0, 0.08, depth), 0.0);
    }
    var shore = 0.0;
    if edge_d < 0.038 && !is_fall {
        let lace = noise(p * 2.5 + vec2(t * 0.15, -t * 0.11)) * 0.5 + 0.5;
        shore = (1.0 - smoothstep(0.0, 0.038, edge_d)) * smoothstep(0.48, 0.86, lace) * (0.10 + 0.22 * smoothstep(0.05, 0.4, speed));
    }
    var rapids = 0.0;
    if white > 0.001 {
        let direction = flow_vel / max(speed, 1e-4);
        var ribbons = 0.0;
        var bubbles = 0.0;
        for (var k = 0; k < 2; k++) {
            let phase = fract(t / 3.0 + f32(k) * 0.5);
            let weight = 1.0 - abs(2.0 * phase - 1.0);
            let q = p - flow_vel * phase * 3.0 + f32(k) * vec2(3.7, 1.9);
            let stretch = direction * 0.45;
            let ribbon = noise(q * 3.5) * 0.4 + noise((q + stretch) * 3.5) * 0.3 + noise((q - stretch) * 3.5) * 0.3;
            ribbons += weight * ribbon;
            bubbles += weight * noise(q * 8.0);
        }
        let crest = smoothstep(0.1, 0.6, ribbons);
        let lace = smoothstep(-0.16, 0.4, ribbons + bubbles * 0.16 * detail + white * 0.22);
        rapids = clamp(white * (lace * 0.88 + crest * 0.52), 0.0, 0.96);
        col = mix(col, water.deep.rgb * 0.78, white * (1.0 - lace) * 0.22);
    }
    let foam = clamp(max(shore, rapids), 0.0, 1.0);
    col = mix(col, water.foam.rgb, foam);
    col *= mix(vec3(0.72, 0.76, 0.88), vec3(1.0), mix(1.0, vis, 1.0 - 0.35 * overcast));
    col *= 1.0 - 0.14 * overcast;
    alpha *= smoothstep(0.0, 0.065, edge_d);
    alpha = max(alpha, foam * 0.85 * smoothstep(0.0, 0.025, edge_d));

    let ice = frozen * smoothstep(0.0, 0.045, edge_d);
    var spec = glint * (1.0 - ice);
    if ice > 0.001 {
        let ice_grain = noise(p * 0.18) * 0.5 + 0.5;
        let pw = p + vec2(noise(p * 0.42 + vec2(1.4, 5.2)), noise(p * 0.42 + vec2(9.7, 2.8))) * 0.65
            + vec2(noise(p * 1.15 - vec2(3.3, 6.1)), noise(p * 1.15 + vec2(7.2, 1.9))) * 0.18;
        let crack_mask = smoothstep(-0.15, 0.55, noise(p * 0.14 + vec2(6.1, 2.4)));
        let crack_a = (1.0 - smoothstep(0.0, 0.048, ice_voronoi(pw * 0.21 + vec2(2.3, 1.7)))) * (0.35 + 0.65 * crack_mask);
        var crack_b = 0.0;
        if detail > 0.01 {
            crack_b = (1.0 - smoothstep(0.0, 0.032, ice_voronoi(pw * 0.52 - vec2(4.1, 3.2)))) * 0.38 * detail * crack_mask;
        }
        let cracks = clamp(max(crack_a, crack_b), 0.0, 1.0);
        let winter = water.foam.w;
        let frost = smoothstep(-0.15, 0.55, noise(p * 0.12 + vec2(2.0, 5.0)) + 0.3 * noise(p * 0.38));
        let ice_base = mix(srgb_to_linear(vec3(0.46, 0.53, 0.58)), water.ice.rgb, 0.35 + 0.65 * winter);
        let frost_col = srgb_to_linear(vec3(0.88, 0.93, 0.96));
        var ice_col = mix(ice_base * (0.88 + ice_grain * 0.12), frost_col, mix(0.18 + 0.28 * frost, 0.38 + 0.48 * frost, winter));
        ice_col = mix(ice_col, water.deep.rgb * 0.64, cracks * 0.32);
        ice_col *= mix(vec3(0.62, 0.70, 0.84), vec3(1.0), mix(1.0, vis, 1.0 - 0.35 * overcast));
        ice_col *= 1.0 - 0.12 * overcast;
        col = mix(col, ice_col, ice * 0.96);
        alpha = mix(alpha, 0.96 * smoothstep(0.0, 0.055, edge_d), ice);
        spec += ice_glint * ice * (1.0 - cracks * 0.6);
    }

    let scene_col = undo_display_transform(col) + vec3(spec);
    alpha = min(1.0, alpha + spec * 0.6);
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr_input, vec4(scene_col, alpha));
    return out;
}
