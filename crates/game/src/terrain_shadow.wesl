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
@group(3) @binding(103) var ground_tex: texture_2d<f32>;
@group(3) @binding(104) var ground_sampler: sampler;
@group(3) @binding(105) var strata_tex: texture_2d<f32>;
@group(3) @binding(106) var strata_sampler: sampler;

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

fn river_surface(
    base: vec3<f32>,
    p: vec2<f32>,
    world_y: f32,
    normal_y: f32,
    uv0: vec2<f32>,
    uv1: vec2<f32>,
    gstate: vec4<f32>,
    strata: vec4<f32>,
) -> vec3<f32> {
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
        let strata_r = gnoise(vec2((p.x + p.y) * 0.35, world_y * 2.4)) * 0.6 + n3 * 0.4;
        let cleft = smoothstep(0.28, 0.68, strata_r);
        land *= mix(1.0, 0.78 + 0.34 * cleft, rock * mid_fade);
    }

    let v_bed = uv0.x;
    let v_shore = uv0.y;
    let v_wet = uv1.x;
    let v_depth = uv1.y;
    let bank_allow = smoothstep(0.03, 0.35, v_bed + v_shore + v_wet + gstate.b);
    let wear = clamp(max(v_bed, gstate.r * bank_allow) * (1.0 - rock * 0.72), 0.0, 1.0);
    let flood = gstate.g;
    let wet_any = clamp(max(v_wet, gstate.b), 0.0, 1.0);
    let depth = max(v_depth, gstate.a * 1.54);
    if wear + v_shore + wet_any + flood <= 0.004 {
        return land;
    }

    let s_gravel = strata.r;
    let s_sand = strata.g;
    let s_clay = strata.b;
    let s_mud = strata.a;
    let s_bedrock = clamp(1.0 - (s_gravel + s_sand + s_clay + s_mud), 0.0, 1.0);
    let sw = max(s_bedrock + s_gravel + s_sand + s_clay + s_mud, 1e-4);
    let w_rock = s_bedrock / sw;
    let w_gravel = s_gravel / sw;
    let w_sand = s_sand / sw;
    let w_clay = s_clay / sw;
    let w_mud = s_mud / sw;

    let bar_n = gnoise(pr * 0.32 + vec2(6.4, 2.9));
    let warp = (bar_n - 0.5) * 0.24 + (n1 - 0.5) * 0.30 + (n2 - 0.5) * 0.14;
    let bank_steep = smoothstep(0.97, 0.84, normal_y);
    let gravel_bar = smoothstep(0.30, 0.74, bar_n) * (1.0 - bank_steep * 0.72);

    var pebble_h = 0.0;
    var pebble_id = 0.5;
    if w_gravel > 0.04 && (wear > 0.04 || v_shore > 0.04) {
        var cobble_h = 0.0;
        var cobble_id = 0.5;
        if mid_fade > 0.01 {
            let pm = pr + vec2(n1 - 0.5, n2 - 0.5) * 0.28;
            let big = pebbles(pm * 1.25 + vec2(1.9, 4.3));
            let big_mask = smoothstep(0.03, 0.16, big.y) * smoothstep(0.50, 0.18, big.x);
            cobble_h = big_mask * 0.55 * mid_fade;
            cobble_id = big.z;
        }
        pebble_h = cobble_h;
        pebble_id = cobble_id;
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
    }

    let ledge = smoothstep(0.28, 0.72, gnoise(vec2(pr.x * 1.35, pr.y * 0.42)) * 0.65 + n2 * 0.35);
    let rock_dry = mix(vec3(0.36, 0.39, 0.42), vec3(0.54, 0.56, 0.58), ledge);
    let rock_wet = mix(vec3(0.17, 0.20, 0.23), vec3(0.31, 0.34, 0.37), ledge);

    let grav_grout_d = mix(vec3(0.48, 0.43, 0.36), vec3(0.60, 0.54, 0.45), n1);
    let grav_stone_d = mix(vec3(0.54, 0.51, 0.46), vec3(0.72, 0.65, 0.55), pebble_id);
    let grav_dry = mix(grav_grout_d, grav_stone_d, 0.30 + 0.54 * pebble_h);
    let grav_silt_w = mix(vec3(0.21, 0.18, 0.14), vec3(0.33, 0.28, 0.21), n2 * 0.6 + bar_n * 0.4);
    let grav_stone_w = mix(vec3(0.32, 0.33, 0.31), vec3(0.60, 0.52, 0.40), smoothstep(0.25, 0.92, pebble_id));
    let grav_wet = mix(grav_silt_w, grav_stone_w, (0.26 + 0.62 * pebble_h) * (0.58 + 0.42 * gravel_bar));

    let ripple = sin(pr.x * 5.6 + n1 * 3.8 + bar_n * 2.2) * 0.5 + 0.5;
    let sand_dry = mix(vec3(0.66, 0.57, 0.40), vec3(0.79, 0.70, 0.51), ripple * 0.45 * mid_fade + n1 * 0.55);
    let sand_wet = mix(vec3(0.39, 0.33, 0.21), vec3(0.54, 0.45, 0.30), ripple * 0.40 * mid_fade + n2 * 0.60);

    let clay_dry = mix(vec3(0.49, 0.34, 0.25), vec3(0.60, 0.43, 0.32), n1 * 0.65 + n2 * 0.35);
    let clay_wet = mix(vec3(0.28, 0.19, 0.13), vec3(0.39, 0.27, 0.19), n1 * 0.55 + n2 * 0.45);

    let mud_dry = mix(vec3(0.28, 0.23, 0.17), vec3(0.39, 0.32, 0.24), n1 * 0.6 + n2 * 0.4);
    let mud_wet = mix(vec3(0.14, 0.12, 0.09), vec3(0.23, 0.19, 0.14), n2 * 0.55 + bar_n * 0.45);

    let strata_dry = rock_dry * w_rock + grav_dry * w_gravel + sand_dry * w_sand + clay_dry * w_clay + mud_dry * w_mud;
    let strata_wet = rock_wet * w_rock + grav_wet * w_gravel + sand_wet * w_sand + clay_wet * w_clay + mud_wet * w_mud;

    let frost_bank = mix(vec3(0.74, 0.80, 0.85), vec3(0.86, 0.90, 0.94), n1 * 0.65 + n3 * 0.35 * fine_fade);
    let damp_k = smoothstep(0.05, 0.72, wet_any) * (1.0 - rock * 0.65);

    var c = land;
    let puddle_soil = mix(0.22, 0.42, w_mud + w_clay * 0.8 + w_sand * 0.5) * (1.0 - w_rock * 0.5);
    let damp_land = mix(c * mix(1.0, 0.66, damp_k * (1.0 - winter * 0.55)), srgb_to_linear(strata_wet), damp_k * puddle_soil * (1.0 - winter * 0.7));
    c = mix(c, damp_land, damp_k);
    let sheen = smoothstep(0.18, 0.75, gstate.b) * (1.0 - smoothstep(0.05, 0.12, depth)) * (1.0 - winter * 0.85) * (1.0 - rock);
    c = mix(c, c + srgb_to_linear(vec3(0.10, 0.14, 0.16)), sheen * (0.28 + 0.22 * n2 * mid_fade));

    if flood > 0.01 {
        let flood_mid = smoothstep(0.04, 0.45, flood);
        let flood_mature = smoothstep(0.32, 0.92, flood);
        let dull_grass = mix(c, srgb_to_linear(vec3(0.36, 0.37, 0.19)), flood_mid * (1.0 - flood_mature * 0.5) * 0.52 * (1.0 - winter * 0.7));
        let receded = 1.0 - smoothstep(0.01, 0.07, depth);
        let pond_muck = mix(strata_wet, vec3(0.13, 0.12, 0.08), 0.58);
        let receded_silt = mix(strata_dry, pond_muck, 0.52 + 0.30 * damp_k);
        var pond_srgb = mix(pond_muck, receded_silt, receded * 0.65);
        pond_srgb = mix(pond_srgb, vec3(0.09, 0.11, 0.09), smoothstep(0.18, 0.85, depth) * 0.42);
        pond_srgb *= 0.94 + 0.12 * n3 * fine_fade;
        pond_srgb = mix(pond_srgb, frost_bank, winter * (1.0 - smoothstep(0.01, 0.14, depth)) * 0.82);
        let pond_cover = clamp(flood_mature * 0.92 + flood_mid * 0.32 * smoothstep(0.02, 0.18, depth), 0.0, 0.96);
        c = mix(dull_grass, srgb_to_linear(pond_srgb), pond_cover * (1.0 - rock * 0.7));
    }

    let shore_k = smoothstep(0.14, 0.68, v_shore + warp * 0.70) * (1.0 - rock * 0.85);
    if shore_k > 0.005 {
        let river_rim = smoothstep(0.15, 0.55, wear);
        let wet_rim = smoothstep(0.10, 0.56, wet_any + warp * 0.30);
        let loam_col = mix(strata_dry, vec3(0.35, 0.29, 0.21), 0.35);
        var shore_srgb = mix(loam_col, strata_wet, wet_rim * (0.52 + 0.22 * bank_steep));
        let mossy_rim = mix(vec3(0.20, 0.34, 0.17), vec3(0.29, 0.42, 0.21), n2 * 0.6 + bar_n * 0.4);
        let moss_w = (1.0 - river_rim * 0.68) * (1.0 - winter) * (0.42 + 0.48 * smoothstep(0.25, 0.72, n2 + flood * 0.35));
        shore_srgb = mix(shore_srgb, mossy_rim, clamp(moss_w, 0.0, 0.82));
        shore_srgb *= 0.94 + 0.12 * n3 * fine_fade;
        let snow_shore = winter * (1.0 - smoothstep(0.02, 0.20, depth)) * (0.76 + 0.22 * n1);
        shore_srgb = mix(shore_srgb, frost_bank, clamp(snow_shore, 0.0, 0.94));
        c = mix(c, srgb_to_linear(shore_srgb), shore_k * 0.84);
    }

    let bed_k = smoothstep(0.20, 0.64, wear + warp * 0.42) * (1.0 - rock * 0.75);
    if bed_k > 0.005 {
        var wet_bed = strata_wet;
        let thalweg = smoothstep(0.15, 0.85, depth);
        wet_bed = mix(wet_bed, vec3(0.12, 0.15, 0.14), thalweg * 0.50);
        let shallow_sun = smoothstep(0.03, 0.16, depth) * (1.0 - smoothstep(0.22, 0.65, depth)) * (1.0 - winter * 0.7);
        let dapple = smoothstep(0.42, 0.78, gnoise(pr * 1.85 + vec2(2.4, 5.1))) * mid_fade;
        wet_bed *= 1.0 + shallow_sun * dapple * 0.18;
        var dry_bed = mix(strata_dry, frost_bank, winter * 0.82);
        let bed_wet_k = smoothstep(0.06, 0.36, wet_any + depth * 0.9);
        var bed_srgb = mix(dry_bed, wet_bed, bed_wet_k) * (0.93 + 0.14 * n3 * fine_fade);
        bed_srgb = mix(bed_srgb, frost_bank, winter * (1.0 - smoothstep(0.01, 0.14, depth)) * 0.85);
        c = mix(c, srgb_to_linear(bed_srgb), bed_k);
    }

    c = mix(c, c * 0.72, rock * smoothstep(0.12, 0.58, wet_any) * (1.0 - winter * 0.6) * 0.85);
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
    let gstate = textureSample(ground_tex, ground_sampler, luv);
    let strata = textureSample(strata_tex, strata_sampler, luv);
    if plum_shadow.lens.x > 0.5 {
        pbr_input.material.base_color = vec4(lcol.rgb, pbr_input.material.base_color.a);
    } else {
        pbr_input.material.base_color = vec4(
            river_surface(pbr_input.material.base_color.rgb, in.world_position.xz, in.world_position.y, in.world_normal.y, uv0, uv1, gstate, strata),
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
