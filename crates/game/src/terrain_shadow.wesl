import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings as view_bindings,
    mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT,
    mesh_types::MESH_FLAGS_SHADOW_RECEIVER_BIT,
    shadows::fetch_directional_shadow,
};
import bevy_render::color_operations::{linear_to_srgb, srgb_to_linear};

struct PlumShadow {
    plum: vec4<f32>,
    edge: vec4<f32>,
    env: vec4<f32>,
    lens: vec4<f32>,
}
@group(3) @binding(100) var<uniform> plum_shadow: PlumShadow;
@group(3) @binding(101) var lens_tex: texture_2d<f32>;
@group(3) @binding(102) var lens_sampler: sampler;

fn sun_visibility(p: ptr<function, bevy_pbr::render::pbr_types::PbrInput>) -> f32 {
    if ((*p).flags & MESH_FLAGS_SHADOW_RECEIVER_BIT) == 0u || view_bindings::lights.n_directional_lights == 0u {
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
    ), (*p).world_position);
    return fetch_directional_shadow(0u, (*p).world_position, (*p).world_normal, view_z, (*p).frag_coord.xy);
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

fn hash2(p: vec2<f32>) -> vec2<f32> {
    let u = bitcast<vec2<u32>>(vec2<i32>(p));
    var a = u.x * 1664525u + u.y * 1013904223u + 374761393u;
    a = (a ^ (a >> 15u)) * 2246822519u;
    a = a ^ (a >> 13u);
    var b = u.x * 2246822519u + u.y * 3266489917u + 668265263u;
    b = (b ^ (b >> 15u)) * 3266489917u;
    b = b ^ (b >> 13u);
    return vec2<f32>(f32(a & 0xffffu), f32(b & 0xffffu)) / 65535.0;
}

fn gnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let g00 = hash2(i) * 2.0 - 1.0;
    let g10 = hash2(i + vec2(1.0, 0.0)) * 2.0 - 1.0;
    let g01 = hash2(i + vec2(0.0, 1.0)) * 2.0 - 1.0;
    let g11 = hash2(i + vec2(1.0, 1.0)) * 2.0 - 1.0;
    let a = dot(g00, f);
    let b = dot(g10, f - vec2(1.0, 0.0));
    let c = dot(g01, f - vec2(0.0, 1.0));
    let d = dot(g11, f - vec2(1.0, 1.0));
    return clamp(mix(mix(a, b, u.x), mix(c, d, u.x), u.y) * 0.75 + 0.5, 0.0, 1.0);
}

fn pebbles(p: vec2<f32>) -> vec3<f32> {
    let n = floor(p);
    let f = p - n;
    var d1 = 8.0;
    var d2 = 8.0;
    var id = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let g = vec2(f32(i), f32(j));
            let o = hash2(n + g);
            let r = g + 0.15 + 0.7 * o - f;
            let d = dot(r, r);
            if d < d1 {
                d2 = d1;
                d1 = d;
                id = o.x;
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    return vec3(sqrt(d1), sqrt(d2) - sqrt(d1), id);
}

fn river_surface(base: vec3<f32>, p: vec2<f32>, world_y: f32, normal_y: f32, uv0: vec2<f32>, uv1: vec2<f32>) -> vec3<f32> {
    let pix = length(fwidth(p));
    let fine_fade = 1.0 - smoothstep(0.05, 0.30, pix);
    let mid_fade = 1.0 - smoothstep(0.18, 0.85, pix);
    let rot = mat2x2<f32>(0.8, -0.6, 0.6, 0.8);
    let pr = rot * p;
    let n1 = gnoise(pr * 0.85);
    let n2 = gnoise(p * 2.1 + vec2(4.1, 7.3));
    let winter = plum_shadow.env.x;
    let rock = smoothstep(0.78, 0.52, normal_y);
    var n3 = 0.5;
    if fine_fade > 0.01 || rock > 0.01 {
        n3 = gnoise(pr * 5.5 + vec2(11.2, 3.7));
    }

    var land = base;
    let macro_n = gnoise(p * 0.14 + vec2(3.1, 8.7)) - 0.5;
    let grass_grain = (n2 - 0.5) * 0.11 * mid_fade + (n3 - 0.5) * 0.09 * fine_fade + macro_n * 0.09;
    let snow_spark = (n3 - 0.5) * 0.07 * fine_fade * winter;
    let meadow = (1.0 - rock) * (1.0 - winter);
    land *= 1.0 + grass_grain * (1.0 - rock * 0.5) + snow_spark;
    land += vec3(macro_n * 0.028, macro_n * 0.018, -macro_n * 0.016) * meadow;
    if rock > 0.01 {
        let strata = gnoise(vec2((p.x + p.y) * 0.35, world_y * 2.4)) * 0.6 + n3 * 0.4;
        let cleft = smoothstep(0.28, 0.68, strata);
        land *= mix(1.0, 0.78 + 0.34 * cleft, rock * mid_fade);
    }

    let bed = uv0.x;
    let shore = uv0.y;
    let wet = uv1.x;
    let depth = uv1.y;
    if bed + shore + wet <= 0.002 {
        return land;
    }
    let bar_n = gnoise(pr * 0.32 + vec2(6.4, 2.9));
    let warp = (bar_n - 0.5) * 0.24 + (n1 - 0.5) * 0.30 + (n2 - 0.5) * 0.14;
    let bank_steep = smoothstep(0.97, 0.84, normal_y);

    var cobble_h = 0.0;
    var cobble_id = 0.5;
    if mid_fade > 0.01 {
        let pm = pr + vec2(n1 - 0.5, n2 - 0.5) * 0.28;
        let big = pebbles(pm * 1.25 + vec2(1.9, 4.3));
        let big_mask = smoothstep(0.03, 0.16, big.y) * smoothstep(0.50, 0.18, big.x);
        cobble_h = big_mask * 0.55 * mid_fade;
        cobble_id = big.z;
    }
    var pebble_h = cobble_h;
    var pebble_id = cobble_id;
    if fine_fade > 0.01 {
        let pw = p + vec2(n1 - 0.5, n2 - 0.5) * 0.20;
        let cob = pebbles(pw * 2.65);
        let cob_small = pebbles(pw * 5.2 + vec2(5.7, 2.1));
        let stone_mask = smoothstep(0.02, 0.14, cob.y) * smoothstep(0.47, 0.15, cob.x);
        let small_mask = smoothstep(0.02, 0.14, cob_small.y) * smoothstep(0.45, 0.14, cob_small.x);
        let fine_h = max(stone_mask, small_mask * 0.65) * fine_fade;
        let fine_id = mix(cob.z, cob_small.z, step(stone_mask, small_mask * 0.65));
        pebble_h = max(cobble_h * 0.72, fine_h);
        pebble_id = mix(cobble_id, fine_id, step(cobble_h * 0.72, fine_h));
    }

    let gravel_bar = smoothstep(0.32, 0.74, bar_n) * (1.0 - bank_steep * 0.75);
    let shore_k = smoothstep(0.14, 0.68, shore + warp * 0.75) * (1.0 - rock * 0.85);
    let wet_rim = smoothstep(0.12, 0.58, wet + warp * 0.35);
    let bed_k = smoothstep(0.24, 0.68, bed + warp * 0.52) * (1.0 - rock * 0.75);

    let loam_col = mix(vec3(0.34, 0.29, 0.22), vec3(0.47, 0.41, 0.32), n1 * 0.65 + n2 * 0.35);
    let gravel_col = mix(vec3(0.50, 0.47, 0.42), vec3(0.64, 0.59, 0.52), n1 * 0.5 + pebble_id * 0.5);
    let shore_stone = mix(vec3(0.45, 0.44, 0.42), vec3(0.66, 0.61, 0.54), pebble_id);
    var shore_srgb = mix(loam_col, gravel_col, gravel_bar * 0.78);
    shore_srgb = mix(shore_srgb, shore_stone, pebble_h * (0.28 + 0.34 * gravel_bar));
    let mossy_rim = vec3(0.27, 0.34, 0.21);
    shore_srgb = mix(shore_srgb, mossy_rim, (1.0 - gravel_bar) * smoothstep(0.38, 0.75, n2) * (1.0 - winter) * 0.28);
    shore_srgb *= 0.94 + 0.12 * n3 * fine_fade;

    let wet_bank_srgb = mix(vec3(0.24, 0.20, 0.15), vec3(0.36, 0.31, 0.24), n2 * 0.55 + pebble_id * 0.45);
    shore_srgb = mix(shore_srgb, wet_bank_srgb, wet_rim * (0.58 + 0.24 * bank_steep));

    let frost_bank = mix(vec3(0.74, 0.80, 0.85), vec3(0.86, 0.90, 0.94), n1 * 0.65 + n3 * 0.35 * fine_fade);
    let snow_shore = winter * (1.0 - smoothstep(0.02, 0.20, depth)) * (0.76 + 0.22 * n1);
    shore_srgb = mix(shore_srgb, frost_bank, clamp(snow_shore, 0.0, 0.94));

    let silt_col = mix(vec3(0.18, 0.17, 0.14), vec3(0.29, 0.26, 0.20), n2 * 0.6 + bar_n * 0.4);
    let slate_stone = mix(vec3(0.28, 0.30, 0.30), vec3(0.48, 0.45, 0.39), pebble_id);
    let warm_quartz = vec3(0.56, 0.49, 0.39);
    let wet_stone = mix(slate_stone, warm_quartz, smoothstep(0.62, 0.92, pebble_id) * 0.65);
    var wet_bed = mix(silt_col, wet_stone, (0.24 + 0.64 * pebble_h) * (0.55 + 0.45 * gravel_bar));
    let thalweg = smoothstep(0.15, 0.85, depth);
    wet_bed = mix(wet_bed, vec3(0.13, 0.15, 0.14), thalweg * 0.56);
    let shallow_sun = smoothstep(0.03, 0.16, depth) * (1.0 - smoothstep(0.22, 0.65, depth)) * (1.0 - winter * 0.7);
    let dapple = smoothstep(0.42, 0.78, gnoise(pr * 1.85 + vec2(2.4, 5.1))) * mid_fade;
    wet_bed *= 1.0 + shallow_sun * dapple * 0.16;

    let dry_grout = mix(vec3(0.46, 0.42, 0.36), vec3(0.58, 0.53, 0.45), n1);
    let dry_stone = mix(vec3(0.52, 0.51, 0.48), vec3(0.70, 0.65, 0.57), pebble_id);
    var dry_bed = mix(dry_grout, dry_stone, 0.32 + 0.52 * pebble_h);
    dry_bed = mix(dry_bed, frost_bank, winter * 0.82);

    let bed_wet_k = smoothstep(0.08, 0.40, wet + depth * 0.9);
    var bed_srgb = mix(dry_bed, wet_bed, bed_wet_k) * (0.93 + 0.14 * n3 * fine_fade);
    bed_srgb = mix(bed_srgb, frost_bank, winter * (1.0 - smoothstep(0.01, 0.14, depth)) * 0.85);

    var c = mix(land, srgb_to_linear(shore_srgb), shore_k * 0.88);
    c = mix(c, srgb_to_linear(bed_srgb), bed_k);
    c = mix(c, c * 0.72, rock * wet_rim * (1.0 - winter * 0.6) * 0.85);
    return c;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(pbr_input.material.flags, pbr_input.material.alpha_cutoff, pbr_input.material.base_color);
    var uv0 = vec2(0.0);
    var uv1 = vec2(0.0);
    @if(VERTEX_UVS_A) {
        uv0 = in.uv;
    }
    @if(VERTEX_UVS_B) {
        uv1 = in.uv_b;
    }
    let luv = clamp(in.world_position.xz / max(plum_shadow.lens.yz, vec2(1.0)) + vec2(0.5), vec2(0.0), vec2(1.0));
    let lcol = textureSample(lens_tex, lens_sampler, luv);
    if plum_shadow.lens.x > 0.5 {
        pbr_input.material.base_color = vec4(lcol.rgb, pbr_input.material.base_color.a);
    } else {
        pbr_input.material.base_color = vec4(
            river_surface(pbr_input.material.base_color.rgb, in.world_position.xz, in.world_position.y, in.world_normal.y, uv0, uv1),
            pbr_input.material.base_color.a
        );
    }

    let vis = smoothstep(plum_shadow.edge.x, plum_shadow.edge.y, sun_visibility(&pbr_input));
    let base = pbr_input.material.base_color.rgb;
    let amb = view_bindings::lights.ambient_color.rgb;
    var sun_col = vec3(0.0);
    var sun_dir = vec3(0.0, 1.0, 0.0);
    if view_bindings::lights.n_directional_lights > 0u {
        sun_col = view_bindings::lights.directional_lights[0].color.rgb;
        sun_dir = view_bindings::lights.directional_lights[0].direction_to_light;
    }
    let ndl = max(dot(normalize(in.world_normal), sun_dir), 0.0);
    let flat_ndl = max(sun_dir.y, 0.0);
    let relief = (amb + sun_col * ndl) / max(amb + sun_col * flat_ndl, vec3(1e-4));
    let lit = vec4(base * mix(vec3(1.0), relief, plum_shadow.edge.w), pbr_input.material.base_color.a);
    let cool = mix(vec3(0.55, 0.57, 0.73), vec3(0.65, 0.72, 0.86), plum_shadow.env.x);
    let shade = lit.rgb * mix(vec3(1.0), cool, 0.90 * (1.0 - 0.35 * plum_shadow.env.y));

    var out: FragmentOutput;
    let shown = undo_display_transform(mix(shade, lit.rgb, vis));
    out.color = main_pass_post_lighting_processing(pbr_input, vec4(shown, lit.a));
    return out;
}
