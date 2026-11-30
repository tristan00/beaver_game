use super::meshgen::{hex, mix, Mb, Rng};
use super::models::Season;
use super::scene::TreeStyle;
use sim::trees::Tree;
use crate::palette::{self, pack};
use bevy::prelude::*;
use std::f32::consts::TAU;
use crate::seasonal::smooth as smooth01;
use super::meshgen::v;

const INK: u32 = pack(palette::INK);

const FOLIAGE_SATURATION: f32 = 1.06;

fn foliage(t: Tree, s: Season) -> ([f32; 3], [f32; 3]) {
    let k = t.row().look.leaves;
    let dark = k.map(|(a, _)| palette::rgb(a));
    let light = k.map(|(_, b)| palette::rgb(b));
    let richer = |c: [f32; 3]| {
        let g = (c[0] + c[1] + c[2]) / 3.0;
        c.map(|x| (g + (x - g) * FOLIAGE_SATURATION).clamp(0.0, 1.0))
    };
    let colour = |k: &[_; 4]| palette::display_linear(richer(crate::seasonal::blend(k, s.phase(), palette::mix)));
    (colour(&dark), colour(&light))
}

fn leaf_cover(t: Tree, phase: f32) -> (f32, f32) {
    const KEPT: f32 = 0.45;
    let l = crate::seasonal::leaves(phase);
    let look = &t.row().look;
    if look.evergreen { (1.0, 0.0) } else if look.keeps_leaves { (l.max(KEPT), smooth01(KEPT, 0.08, l)) } else { (l, 0.0) }
}

struct Shape {
    bark: u32,
    foot: u32,
    trunk_r: f32,
    fork: Vec3,
    centre: Vec3,
    radius: Vec3,
    tips: usize,
    clump: f32,
    flat: f32,
    droop: f32,
    limb: f32,
    seed: u32,
}

fn shape(t: Tree) -> Shape {
    let l = &t.row().look;
    Shape {
        bark: l.bark, foot: l.foot, trunk_r: l.trunk_r, fork: v(0.0, l.fork, 0.0), centre: v(0.0, l.centre, 0.0), radius: Vec3::from(l.radius),
        tips: l.tips, clump: l.clump, flat: l.flat, droop: l.droop, limb: l.limb, seed: l.seed,
    }
}

fn stem(mb: &mut Mb, a: Vec3, b: Vec3, r0: f32, r1: f32, foot: [f32; 3], bark: [f32; 3], foot_h: f32, flare: f32, seg: usize) {
    let d = b - a;
    let len = d.length();
    if len < 1e-4 {
        return;
    }
    let dir = d / len;
    let m = Mat4::from_rotation_translation(Quat::from_rotation_arc(Vec3::Y, dir), a);
    let t = (foot_h / len).clamp(0.14, 0.85);
    let rm = r0 + (r1 - r0) * t;
    let start = mb.len();
    let h1 = (len * 0.14).min(0.18);
    let h2 = (len * 0.34).min(0.45);
    mb.lathe(
        m,
        &[
            (0.0, -0.18),
            (r0 * flare, -0.14),
            (r0 * (1.0 + (flare - 1.0) * 0.42), h1),
            (r0 * (1.0 + (flare - 1.0) * 0.08), h2),
            (rm, (len * t).max(h2 + 0.05)),
            (r1, len),
            (0.0, len),
        ],
        seg,
        foot,
        bark,
        true,
    );
    if flare > 1.15 && seg >= 7 {
        mb.displace(start, move |p| {
            let q = p - a;
            let h = q.dot(dir);
            let k = smooth01(0.5, -0.05, h);
            if k <= 0.001 {
                return p;
            }
            let ang = q.z.atan2(q.x);
            let buttress = 1.0 + 0.12 * k * (4.0 * ang + a.x * 3.0).cos();
            a + v(q.x * buttress, q.y, q.z * buttress)
        });
        mb.renormal(start);
    }
    let fh = foot_h.max(0.22);
    let dark_foot = mix(foot, hex(INK), 0.16);
    mb.paint(start, move |p, _, _| {
        let q = p - a;
        let h = q.dot(dir);
        let ang = q.z.atan2(q.x);
        let grain = 0.94 + 0.06 * (8.0 * ang + h * 0.7).sin();
        let c = mix(dark_foot, bark, smooth01(-0.08, fh * 1.45, h));
        [c[0] * grain, c[1] * grain, c[2] * grain]
    });
}

fn clump(mb: &mut Mb, c: Vec3, r: Vec3, lo: [f32; 3], hi: [f32; 3], (seg, rings): (usize, usize), seed: f32) {
    let start = mb.len();
    mb.ellipsoid_g(c, r, lo, hi, seg, rings);
    let s = r.max_element().max(0.01);
    mb.displace(start, move |p| {
        let q = (p - c) / s;
        let k = 1.0 + 0.14 * (q.x * 5.3 + seed).sin() * (q.z * 4.7 - seed * 1.7).cos() + 0.07 * (q.y * 6.1 + seed * 2.3).sin();
        c + (p - c) * k
    });
    mb.renormal(start);
}

fn crown(mb: &mut Mb, sh: &Shape, forks: &[Vec3], leaves: f32, bark: [f32; 3], dark: [f32; 3], light: [f32; 3], detail: bool) -> Vec<(Vec3, f32)> {
    let mut rng = Rng(sh.seed * 7919 + 13);
    let n = if detail { sh.tips } else { (sh.tips / 2).max(5) };
    let tips: Vec<(Vec3, f32)> = (0..n)
        .map(|i| {
            let y = 0.85 - (i as f32 + 0.5) / n as f32 * 1.4;
            let ring = (1.0 - y * y).max(0.0).sqrt();
            let a = i as f32 * 2.399_963 + rng.range(-0.3, 0.3);
            let p = sh.centre + v(a.cos() * ring * sh.radius.x, y * sh.radius.y - sh.droop * ring * sh.radius.y * 0.6, a.sin() * ring * sh.radius.z) * 0.82;
            (p, y)
        })
        .collect();
    let seg = if detail { 5 } else { 4 };
    let tip_col = mix(bark, hex(0xb8a68c), 0.3);
    let lean = |from: Vec3, to: Vec3| v((to - from).x * 0.3, (to - from).y * 0.65, (to - from).z * 0.3);
    let mut splits = Vec::new();
    for pair in tips.chunks(2) {
        let m = pair.iter().map(|t| t.0).sum::<Vec3>() / pair.len() as f32;
        let fork = forks.iter().copied().min_by(|a, b| a.xz().distance_squared(m.xz()).total_cmp(&b.xz().distance_squared(m.xz()))).unwrap_or(sh.fork);
        let elbow = fork + lean(fork, m);
        let split = m.lerp(elbow, 0.35);
        mb.cyl(fork, elbow, sh.limb, sh.limb * 0.7, bark, bark, seg);
        mb.cyl(elbow, split, sh.limb * 0.7, sh.limb * 0.45, bark, bark, seg);
        for &(t, _) in pair {
            mb.cyl(split, t, sh.limb * 0.42, (sh.limb * 0.15).max(0.012), bark, tip_col, seg - 1);
            if detail && leaves < 0.08 {
                let out = (t - sh.centre).normalize_or_zero();
                for k in [-1.0f32, 1.0] {
                    let side = out.cross(Vec3::Y).normalize_or_zero() * 0.35 * k;
                    let end = t + (out * 0.6 + Vec3::Y * 0.55 + side).normalize() * 0.26;
                    mb.cyl(t, end, 0.016, 0.006, tip_col, tip_col, 3);
                }
            }
        }
        splits.push(split);
    }
    if leaves < 0.02 {
        return tips;
    }
    let leaves_start = mb.len();
    let grow = leaves.powf(0.6);
    let fill = smooth01(0.3, 1.0, leaves);
    let res = if detail { (9, 6) } else { (6, 4) };
    let col = |y: f32, j: f32| {
        let up = (y * 0.5 + 0.5).clamp(0.0, 1.0);
        let lo = mix(mix(dark, hex(INK), 0.18 * (1.0 - up)), light, (0.02 + 0.28 * up + j).clamp(0.0, 1.0));
        let hi = mix(dark, light, (0.5 + 0.35 * up + j).clamp(0.0, 1.0));
        (lo, hi)
    };
    if fill > 0.02 {
        let (lo, hi) = col(-0.3, 0.0);
        clump(mb, sh.centre, sh.radius * v(0.8, 0.8 * sh.flat.max(0.75), 0.8) * fill, lo, hi, res, sh.seed as f32);
    }
    for &(t, y) in &tips {
        let s = sh.clump * rng.range(0.85, 1.15) * (1.0 - 0.12 * y.max(0.0)) * grow;
        let (lo, hi) = col(y, rng.range(-0.1, 0.1));
        clump(mb, t, v(s, s * 0.82 * sh.flat, s), lo, hi, res, rng.range(0.0, 9.0));
    }
    if detail && fill > 0.02 {
        for &f in &splits {
            let y = ((f.y - sh.centre.y) / sh.radius.y).clamp(-1.0, 1.0);
            let s = sh.clump * 0.85 * fill;
            let (lo, hi) = col(y, rng.range(-0.1, 0.1));
            clump(mb, f, v(s, s * 0.82 * sh.flat, s), lo, hi, res, rng.range(0.0, 9.0));
        }
        for i in 0..n / 2 {
            let a = i as f32 * 2.399_963 * 2.0 + 1.1;
            let y = rng.range(-0.3, 0.75);
            let ring = (1.0 - y * y).max(0.0).sqrt() * 0.6;
            let p = sh.centre + v(a.cos() * ring * sh.radius.x, y * sh.radius.y * 0.7, a.sin() * ring * sh.radius.z);
            let s = sh.clump * rng.range(0.8, 1.0) * fill;
            let (lo, hi) = col(y, rng.range(-0.1, 0.1));
            clump(mb, p, v(s, s * 0.82 * sh.flat, s), lo, hi, res, rng.range(0.0, 9.0));
        }
    }
    let centre = sh.centre;
    let rad = sh.radius.max(Vec3::splat(0.1));
    mb.paint(leaves_start, move |p, n, c| {
        let q = (p - centre) / rad;
        let radial = q.length().clamp(0.0, 1.25);
        let up = (n.y * 0.5 + 0.5).clamp(0.0, 1.0);
        let ao = 0.58 + 0.42 * (0.55 * smooth01(0.2, 1.05, radial) + 0.45 * up);
        [c[0] * ao, c[1] * ao, c[2] * ao]
    });
    tips
}

fn willow_strands(mb: &mut Mb, sh: &Shape, tips: &[(Vec3, f32)], leaves: f32, dark: [f32; 3], light: [f32; 3], detail: bool) {
    let withy = mix(hex(0x887C44), dark, 0.28);
    let grow = leaves.powf(0.6);
    let mut r = Rng(19);
    let per = if detail { 3 } else { 1 };
    for &(t, y) in tips.iter().filter(|t| t.1 < 0.6) {
        let out = v(t.x - sh.centre.x, 0.0, t.z - sh.centre.z).normalize_or_zero();
        for k in 0..per {
            let side = out.cross(Vec3::Y) * (k as f32 - (per as f32 - 1.0) * 0.5) * 0.42;
            let reach = r.range(0.32, 0.52);
            let len = r.range(1.45, 2.15) * (1.0 - 0.28 * y.max(0.0));
            let pt = |u: f32| {
                let spread = 1.0 - (1.0 - u).powi(2);
                t + (out * reach + side) * spread + Vec3::Y * (0.28 * u - (0.28 + len) * u * u)
            };
            let pts = [pt(0.0), pt(0.25), pt(0.55), pt(0.8), pt(1.0)];
            for seg_i in 0..4 {
                let r0 = 0.017 * (1.0 - seg_i as f32 * 0.17);
                let r1 = 0.017 * (1.0 - (seg_i + 1) as f32 * 0.17);
                mb.cyl(pts[seg_i], pts[seg_i + 1], r0, r1.max(0.004), withy, withy, 3);
            }
            if grow < 0.08 {
                continue;
            }
            let c0 = mix(mix(dark, hex(INK), 0.16), light, 0.2 + 0.35 * r.next());
            let c1 = mix(c0, light, 0.35);
            let f_start = mb.len();
            let s = 0.13 * grow;
            let frond: Vec<(Vec3, f32, f32)> = (0..6).map(|i| {
                let u = 0.16 + 0.84 * (i as f32 / 5.0) * grow.max(0.45);
                let w = s * (0.25 + 0.9 * (std::f32::consts::PI * i as f32 / 5.0).sin());
                (pt(u.min(1.0)) + out * 0.02, w, w * 0.65)
            }).collect();
            mb.loft(&frond, if detail { 6 } else { 4 }, c0);
            let y_top = pt(0.16).y;
            let y_bot = pt(1.0).y;
            mb.paint(f_start, move |p, n, _| {
                let t = ((p.y - y_bot) / (y_top - y_bot).max(0.1)).clamp(0.0, 1.0);
                let lit = 0.72 + 0.28 * (n.y * 0.5 + 0.5);
                let c = mix(c0, c1, t * 0.7);
                [c[0] * lit, c[1] * lit, c[2] * lit]
            });
        }
    }
}

fn bark_eyes(mb: &mut Mb, h: f32, r0: f32, r1: f32, n: usize, seed: u32) {
    let mut rng = Rng(seed);
    for _ in 0..n {
        let y = rng.range(0.6, h * 0.9);
        let a = rng.range(0.0, TAU);
        let rr = (r0 + (r1 - r0) * (y / h)) * 0.94;
        let rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2 - a);
        mb.ellipsoid_r(v(a.cos() * rr, y, a.sin() * rr), v(0.062, 0.024, 0.004), rot, hex(0x3E362E));
    }
}

fn birch_dashes(mb: &mut Mb, a: Vec3, b: Vec3, r0: f32, r1: f32, n: usize, seed: u32) {
    let mut rng = Rng(seed);
    let d = (b - a).normalize_or_zero();
    let side = d.cross(Vec3::X).normalize_or_zero();
    for _ in 0..n {
        let t = rng.range(0.15, 0.9);
        let ang = rng.range(0.0, TAU);
        let out = Quat::from_axis_angle(d, ang) * side;
        let r = (r0 + (r1 - r0) * t) * 0.92;
        let rot = Quat::from_rotation_arc(Vec3::X, d.cross(out).normalize_or_zero());
        mb.ellipsoid_m(Mat4::from_rotation_translation(rot, a.lerp(b, t) + out * r) * Mat4::from_scale(v(rng.range(0.045, 0.095), 0.01, 0.003)), 5, 3, hex(0x2E2A26), hex(0x2E2A26));
    }
}

fn stems(style: TreeStyle, sh: &Shape) -> Vec<(Vec3, Vec3, f32, f32)> {
    let r = sh.trunk_r;
    match style {
        TreeStyle::Twin => vec![(v(-0.14, 0.0, 0.05), v(-0.5, 4.1, 0.2), r, r * 0.35), (v(0.14, 0.0, -0.05), v(0.42, 3.8, -0.25), r * 0.9, r * 0.35)],
        TreeStyle::Clump => (0..3)
            .map(|k| {
                let a = k as f32 * TAU / 3.0 + 0.4;
                (v(a.cos() * 0.1, 0.0, a.sin() * 0.1), v(a.cos() * 0.6, 3.1 - 0.25 * k as f32, a.sin() * 0.6), r, r * 0.4)
            })
            .collect(),
        TreeStyle::Weeping => vec![(v(0.0, 0.0, 0.0), v(0.25, 1.35, 0.0), r, r * 0.75)],
        TreeStyle::Slim => vec![(Vec3::ZERO, v(0.04, 4.5, 0.0), r, r * 0.35)],
        _ => vec![(Vec3::ZERO, sh.fork + v(0.0, 0.25, 0.0), r, r * 0.65)],
    }
}

fn broadleaf(mb: &mut Mb, t: Tree, sh: &Shape, phase: f32, dark: [f32; 3], light: [f32; 3], lod: u8) {
    let (bark, foot) = (hex(sh.bark), hex(sh.foot));
    let style = TreeStyle::of(t);
    let (leaves, dead) = leaf_cover(t, phase);
    let (dark, light) = if dead > 0.0 { (mix(dark, hex(0x8E6E4A), dead), mix(light, hex(0xB89A70), dead)) } else { (dark, light) };
    let detail = lod == 0;
    let seg = if detail { 8 } else { 5 };
    let stems = stems(style, sh);
    let flare = if matches!(style, TreeStyle::Clump | TreeStyle::Twin) { 1.24 } else { 1.48 };
    let foot_h = match style { TreeStyle::Twin => 0.55, TreeStyle::Slim => 0.7, _ => 0.45 };
    let used: &[_] = if detail { &stems } else { &stems[..1.min(stems.len())] };
    for &(a, b, r0, r1) in used {
        stem(mb, a, b, r0, r1, foot, bark, foot_h, flare, seg);
        if detail && style == TreeStyle::Twin {
            birch_dashes(mb, a, b, r0, r1, 14, (b.x * 100.0).abs() as u32 + 3);
        }
    }
    if detail && style == TreeStyle::Slim {
        bark_eyes(mb, 4.4, sh.trunk_r, sh.trunk_r * 0.35, 10, 11);
    }
    let mut forks: Vec<Vec3> = match style {
        TreeStyle::Twin | TreeStyle::Clump => used.iter().map(|&(a, b, ..)| a.lerp(b, 0.62)).collect(),
        TreeStyle::Weeping => {
            let top = stems[0].1;
            let leaders = [(top, v(-0.5, 2.35, 0.35)), (top, v(0.75, 2.45, -0.3))];
            for (a, b) in leaders {
                mb.cyl(a, b, sh.trunk_r * 0.7, sh.trunk_r * 0.45, bark, bark, seg);
            }
            leaders.iter().map(|l| l.1).collect()
        }
        _ => vec![sh.fork],
    };
    if forks.is_empty() {
        forks.push(sh.fork);
    }
    let tips = crown(mb, sh, &forks, leaves, mix(bark, foot, 0.3), dark, light, detail);
    match style {
        TreeStyle::Weeping => willow_strands(mb, sh, &tips, leaves, dark, light, detail),
        TreeStyle::Dome if detail => {
            let bloom = crate::seasonal::bloom(phase) * (1.0 - smooth01(0.4, 0.8, leaves));
            if bloom > 0.1 {
                let mut r = Rng(77);
                let reach = sh.clump * leaves.powf(0.6).max(0.45);
                for &(t, _) in &tips {
                    for _ in 0..3 {
                        let d = v(r.range(-1.0, 1.0), r.range(-0.2, 1.0), r.range(-1.0, 1.0)).normalize_or_zero();
                        mb.ellipsoid(t + d * reach, v(0.07, 0.05, 0.07) * bloom, mix(hex(0xC8483A), hex(0xF0907A), r.range(0.0, 0.5)));
                    }
                }
            }
        }
        TreeStyle::Clump if detail && leaves < 0.5 => {
            let mut r = Rng(29);
            for &(t, _) in &tips {
                for _ in 0..3 {
                    let p = t + v(r.range(-0.2, 0.2), r.range(-0.15, 0.05), r.range(-0.2, 0.2));
                    mb.ellipsoid(p, v(0.045, 0.08, 0.045), hex(0x5A3E30));
                }
            }
        }
        _ => {}
    }
}

fn conifer_snow(mb: &mut Mb, from: usize, snow: f32) {
    if snow < 0.04 {
        return;
    }
    mb.paint(from, move |p, n, c| {
        let drift = 0.12 * (p.x * 3.7 + p.z * 2.9).sin();
        let w = smooth01(0.48 + drift, 0.88 + drift, n.y) * snow;
        mix(c, hex(0xDEE8EE), w * 0.68)
    });
}

fn pine_crown(mb: &mut Mb, sh: &Shape, dark: [f32; 3], light: [f32; 3], snow: f32, lod: u8) {
    let bark = hex(sh.bark);
    let under = mix(dark, hex(INK), 0.34);
    let detail = lod == 0;
    let res = if detail { (8, 5) } else { (6, 3) };
    let mut r = Rng(sh.seed);
    let whorls: &[f32] = if lod == 0 { &[2.3, 2.95, 3.6, 4.2, 4.75] } else { &[2.5, 3.5, 4.4] };
    for (w, &y) in whorls.iter().enumerate() {
        let n = if detail { 3 } else { 2 };
        let reach = 1.42 * (1.0 - (y - 2.3) / 3.2 * 0.55);
        for k in 0..n {
            if detail && w > 0 && r.next() < 0.18 {
                continue;
            }
            let a = k as f32 * TAU / n as f32 + w as f32 * 1.1 + r.range(-0.4, 0.4);
            let l = reach * r.range(0.8, 1.15);
            let tip = v(a.cos() * l, y + r.range(0.08, 0.28), a.sin() * l);
            mb.cyl(v(0.0, y, 0.0), tip, sh.limb * 1.35, sh.limb * 0.55, bark, bark, 4);
            let s = r.range(0.85, 1.12) * (1.0 - 0.24 * w as f32 / whorls.len() as f32);
            let rot = Quat::from_rotation_y(-a);
            let side = v(-a.sin(), 0.0, a.cos());
            let puffs: &[(f32, f32, f32, f32)] = if detail {
                &[(0.96, 0.0, 0.06, 0.78), (0.78, 0.16, 0.03, 0.62), (0.72, -0.15, 0.02, 0.60), (0.48, 0.03, 0.08, 0.58)]
            } else {
                &[(0.96, 0.0, 0.06, 0.9), (0.55, 0.0, 0.06, 0.65)]
            };
            for &(f, lat, dy, ks) in puffs {
                let c = v(0.0, y, 0.0).lerp(tip, f) + side * (lat * s) + v(0.0, dy, 0.0);
                let start = mb.len();
                mb.ellipsoid_m(Mat4::from_rotation_translation(rot, c) * Mat4::from_scale(v(0.54, 0.26, 0.46) * s * ks), res.0, res.1, under, light);
                let sd = a + y + lat * 7.0;
                mb.displace(start, move |p| {
                    let q = p - c;
                    c + q * (1.0 + 0.20 * (q.x * 6.5 + sd).sin() * (q.z * 5.5 - sd).cos())
                });
                mb.renormal(start);
                conifer_snow(mb, start, snow);
            }
        }
    }
    let cap = mb.len();
    mb.ellipsoid_g(v(0.0, 5.35, 0.0), v(0.48, 0.42, 0.48), under, light, res.0, res.1);
    mb.displace(cap, |p| {
        let q = p - v(0.0, 5.35, 0.0);
        v(0.0, 5.35, 0.0) + q * (1.0 + 0.18 * (q.x * 7.0).sin() * (q.z * 6.0).cos())
    });
    mb.renormal(cap);
    conifer_snow(mb, cap, snow);
}

fn pine(mb: &mut Mb, sh: &Shape, dark: [f32; 3], light: [f32; 3], snow: f32, lod: u8) {
    let (bark, foot) = (hex(sh.bark), hex(sh.foot));
    let detail = lod == 0;
    stem(mb, Vec3::ZERO, v(0.0, 5.5, 0.0), sh.trunk_r, 0.05, foot, bark, 0.52, 1.48, if detail { 8 } else { 5 });
    pine_crown(mb, sh, dark, light, snow, lod);
}

fn spruce_crown(mb: &mut Mb, dark: [f32; 3], light: [f32; 3], snow: f32, lod: u8) {
    let under = mix(dark, hex(INK), 0.42);
    let top = mix(dark, light, 0.62);
    let tiers = match lod { 0 => 8, 1 => 5, _ => 3 };
    let seg = match lod { 0 => 14, 1 => 9, _ => 7 };
    let (base, height) = (1.12f32, 6.1f32);
    let step = (height - base - 0.55) / tiers as f32;
    let crown_start = mb.len();
    for k in 0..tiers {
        let t = k as f32 / tiers as f32;
        let y0 = base + k as f32 * step;
        let rr = 1.32 * (1.0 - t).powf(1.08) + 0.16;
        let h = step * 1.95;
        let prof = [(0.1, y0 + 0.22), (rr * 0.90, y0 - 0.22), (rr, y0 - 0.08), (rr * 0.68, y0 + h * 0.35), (rr * 0.28, y0 + h * 0.76), (0.0, y0 + h)];
        let start = mb.len();
        mb.lathe(Mat4::from_rotation_y(k as f32 * 0.9), &prof, seg, under, mix(top, light, 0.2 * t), true);
        let ph = k as f32 * 1.9;
        mb.displace(start, move |p| {
            let a = p.z.atan2(p.x);
            let r_xz = p.x.hypot(p.z);
            let lobe = 1.0 + 0.18 * (6.0 * a + ph).cos() + 0.09 * (11.0 * a - ph * 1.3).sin();
            let droop = -0.14 * (r_xz / rr.max(0.1)).powi(2) * (0.5 + 0.5 * (6.0 * a + ph).cos());
            v(p.x * lobe, p.y + droop, p.z * lobe)
        });
        mb.renormal(start);
    }
    mb.cyl(v(0.0, height - 0.3, 0.0), v(0.0, height + 0.5, 0.0), 0.06, 0.01, under, top, 4);
    conifer_snow(mb, crown_start, snow);
}

fn spruce(mb: &mut Mb, sh: &Shape, dark: [f32; 3], light: [f32; 3], snow: f32, lod: u8) {
    let (bark, foot) = (hex(sh.bark), hex(sh.foot));
    stem(mb, Vec3::ZERO, v(0.0, 1.5, 0.0), sh.trunk_r, sh.trunk_r * 0.78, foot, bark, 0.45, 1.42, if lod == 0 { 8 } else { 5 });
    spruce_crown(mb, dark, light, snow, lod);
}

pub fn tree_mesh(t: Tree, season: Season, lod: u8) -> Mesh {
    let mut mb = Mb::new();
    let sh = shape(t);
    let (dark, light) = foliage(t, season);
    let phase = season.phase();
    let snow = crate::seasonal::snow(phase);
    match (TreeStyle::of(t), lod) {
        (TreeStyle::Tufted, l) if l < 2 => pine(&mut mb, &sh, dark, light, snow, l),
        (TreeStyle::Spire, l) => spruce(&mut mb, &sh, dark, light, snow, l),
        (_, l) if l < 2 => broadleaf(&mut mb, t, &sh, phase, dark, light, l),
        _ => far_tree(&mut mb, t, &sh, phase, dark, light, snow),
    }
    mb.build()
}

fn far_tree(mb: &mut Mb, t: Tree, sh: &Shape, phase: f32, dark: [f32; 3], light: [f32; 3], snow: f32) {
    let (bark, foot) = (hex(sh.bark), hex(sh.foot));
    let (leaves, dead) = leaf_cover(t, phase);
    if TreeStyle::of(t) == TreeStyle::Tufted {
        let top = mix(light, hex(0xE6EEF0), snow * 0.6);
        mb.cyl(v(0.0, -0.1, 0.0), v(0.0, 5.3, 0.0), sh.trunk_r, 0.06, foot, bark, 4);
        for (y, r) in [(3.1f32, 1.25f32), (4.3, 0.95), (5.2, 0.55)] {
            mb.ellipsoid_g(v(0.0, y, 0.0), v(r, r * 0.4, r), dark, top, 6, 3);
        }
        return;
    }
    let (dark, light) = (mix(dark, hex(0x8E6E4A), dead), mix(light, hex(0xB89A70), dead));
    mb.cyl(v(0.0, -0.1, 0.0), sh.fork + v(0.0, 0.2, 0.0), sh.trunk_r * 1.2, sh.trunk_r * 0.6, foot, bark, 4);
    if leaves < 0.035 {
        for k in 0..3 {
            let a = k as f32 * TAU / 3.0;
            mb.cyl(sh.fork, sh.centre + v(a.cos() * sh.radius.x * 0.7, sh.radius.y * 0.5, a.sin() * sh.radius.z * 0.7), sh.limb, 0.02, bark, bark, 3);
        }
        return;
    }
    let s = leaves.sqrt();
    clump(mb, sh.centre, sh.radius * v(s, sh.flat.max(0.75) * s, s), mix(dark, hex(INK), 0.1), mix(dark, light, 0.6), (7, 4), sh.seed as f32);
}

pub fn tree_cutaway_mesh(t: Tree) -> Mesh {
    let mut mb = Mb::new();
    let sh = shape(t);
    let style = TreeStyle::of(t);
    let (bark, foot, cut) = (hex(sh.bark), hex(sh.foot), mix(hex(0xD8BC8E), hex(sh.bark), 0.35));
    let flare = if matches!(style, TreeStyle::Clump | TreeStyle::Twin) { 1.24 } else { 1.48 };
    let cap_h = (sh.fork.y * 0.34).clamp(0.55, 0.95);
    for (i, (a, b, r0, r1)) in stems(style, &sh).into_iter().enumerate() {
        let frac = (cap_h / (b.y - a.y).max(0.2)).clamp(0.18, 0.95);
        let top = a.lerp(b, frac);
        let r_top = r0 + (r1 - r0) * frac;
        stem(&mut mb, a, top, r0, r_top, foot, bark, 0.35, flare, 7);
        mb.disc(top + v(0.0, 0.006, 0.0), r_top * 0.94, r_top * 0.94, cut, 7);
        if style == TreeStyle::Twin {
            birch_dashes(&mut mb, a, top, r0, r_top, 4, i as u32 * 13 + 7);
        }
    }
    if style == TreeStyle::Slim {
        bark_eyes(&mut mb, cap_h, sh.trunk_r, sh.trunk_r * 0.78, 2, 11);
    }
    mb.build()
}

pub fn snag_mesh(variant: usize, winter: bool) -> Mesh {
    let mut mb = Mb::new();
    let (g0, g1) = (hex(0x6e675d), hex(0x9a9283));
    if variant == 0 {
        mb.cyl(v(0.0, -0.4, 0.0), v(0.28, 3.4, 0.1), 0.24, 0.12, g0, g1, 7);
        mb.cyl(v(0.28, 3.3, 0.1), v(0.4, 3.9, 0.12), 0.12, 0.03, g1, hex(0xc8c0b0), 5);
        mb.cyl(v(0.15, 2.2, 0.05), v(1.0, 3.0, 0.3), 0.08, 0.03, g0, g1, 5);
        mb.cyl(v(0.2, 1.5, 0.0), v(-0.65, 2.2, 0.3), 0.07, 0.03, g0, g1, 5);
        mb.cyl(v(0.1, 2.9, 0.0), v(-0.4, 3.5, -0.2), 0.05, 0.02, g0, g1, 4);
    } else {
        mb.cyl(v(0.0, -0.4, 0.0), v(-0.14, 2.5, -0.06), 0.25, 0.14, g0, g1, 7);
        mb.cyl(v(-0.14, 2.4, -0.06), v(-0.85, 3.65, 0.25), 0.12, 0.035, g1, hex(0xc8c0b0), 5);
        mb.cyl(v(-0.14, 2.4, -0.06), v(0.68, 3.45, -0.3), 0.11, 0.03, g1, hex(0xc8c0b0), 5);
        mb.cyl(v(0.24, 2.9, -0.18), v(0.95, 3.3, 0.12), 0.055, 0.02, g0, g1, 4);
    }
    let (m0, m1) = if winter { (hex(0x98a4a6), hex(0xdce8ee)) } else { (hex(0x4f6b2c), hex(0x7da83f)) };
    mb.ellipsoid_g(v(0.0, 0.1, 0.0), v(0.36, 0.25, 0.36), m0, m1, 8, 4);
    if winter {
        super::models::snow_cap(&mut mb, 0);
    }
    mb.build()
}

fn add_stump(mb: &mut Mb, r: f32, foot: [f32; 3], bark: [f32; 3], snag: bool) {
    let (cut, heart) = if snag { (hex(0xa89f8e), hex(0xc2b9a8)) } else { (hex(0xe4c690), hex(0xf6e2b8)) };
    stem(mb, Vec3::ZERO, v(0.0, 0.34, 0.0), r * 0.98, r * 0.64, foot, bark, 0.2, 1.48, 9);
    mb.lathe(Mat4::IDENTITY, &[(r * 0.64, 0.34), (r * 0.32, 0.39), (0.0, 0.41)], 9, cut, heart, false);
    let mut rng = Rng((r * 1000.0) as u32 + 41);
    for k in 0..5 {
        let a = k as f32 * TAU / 5.0 + rng.range(-0.3, 0.3);
        let d = r * rng.range(1.3, 2.2);
        mb.ellipsoid_r(v(a.cos() * d, 0.05, a.sin() * d), v(0.08, 0.02, 0.035), Quat::from_rotation_y(a + 0.7), mix(cut, heart, rng.next()));
    }
}

fn tip_to_ground(mb: &mut Mb, from: usize, pivot_y: f32, x_shift: f32, scale: Vec3, lift: f32) {
    let m = Mat4::from_translation(v(x_shift, lift, 0.0))
        * Mat4::from_scale(scale)
        * Mat4::from_rotation_z(-std::f32::consts::FRAC_PI_2 * 0.95)
        * Mat4::from_translation(v(0.0, -pivot_y, 0.0));
    mb.place(from, m);
    mb.displace(from, |p| v(p.x, p.y.max(0.06), p.z));
    mb.renormal(from);
}

pub fn felled_tree_mesh(t: Tree, season: Season, logs: u8, branches: bool, snag: bool) -> Mesh {
    let mut mb = Mb::new();
    let sh = shape(t);
    let style = TreeStyle::of(t);
    let (bark, foot, cut, r0) = if snag {
        (hex(0x888072), hex(0x6e675d), hex(0xa89f8e), 0.22)
    } else {
        (hex(sh.bark), hex(sh.foot), hex(0xe8cc98), sh.trunk_r)
    };
    add_stump(&mut mb, r0, foot, bark, snag);
    if logs == 0 && !branches {
        return mb.build();
    }
    let trunk_len = match style {
        TreeStyle::Spire => 1.7,
        TreeStyle::Tufted => 2.5,
        _ => (sh.fork.y + 0.65).clamp(1.75, 2.75),
    };
    let n = logs.min(3) as usize;
    let seg_len = trunk_len / 3.0;
    let mut end_x = 0.44f32;
    for i in 0..n {
        let (u0, u1) = (i as f32 / 3.0, (i + 1) as f32 / 3.0);
        let x0 = 0.44 + i as f32 * (seg_len + 0.05);
        let x1 = x0 + seg_len - 0.03;
        let rad = r0 * (0.98 - 0.34 * (u0 + u1) * 0.5);
        let a = v(x0, rad + 0.04, 0.04 * (i as f32 * 1.9).sin());
        let b = v(x1, rad * 0.94 + 0.04, 0.04 * ((i + 1) as f32 * 1.9).sin());
        mb.log(a, b, rad, mix(foot, bark, (0.35 + u0 * 0.65).clamp(0.0, 1.0)), cut, 8);
        if !snag && style == TreeStyle::Twin {
            birch_dashes(&mut mb, a, b, rad, rad, 5, i as u32 * 17 + 5);
        }
        end_x = x1;
    }
    if n < 3 && n > 0 {
        let mut rng = Rng(sh.seed + n as u32 * 53);
        for k in 0..3 {
            mb.ellipsoid_r(v(end_x + 0.14 + k as f32 * 0.16, 0.05, rng.range(-0.32, 0.32)), v(0.09, 0.025, 0.04), Quat::from_rotation_y(rng.range(0.0, TAU)), cut);
        }
    }
    if branches {
        let crown_x = if n > 0 { end_x + 0.04 } else { 0.52 };
        let from = mb.len();
        if snag {
            let (g0, g1) = (hex(0x6e675d), hex(0x9a9283));
            mb.cyl(v(0.0, 0.0, 0.0), v(0.12, 1.6, 0.05), 0.14, 0.04, g0, g1, 6);
            mb.cyl(v(0.05, 0.5, 0.0), v(0.65, 1.25, 0.22), 0.06, 0.02, g0, g1, 4);
            mb.cyl(v(0.08, 0.85, 0.0), v(-0.55, 1.45, -0.2), 0.05, 0.02, g0, g1, 4);
            tip_to_ground(&mut mb, from, 0.0, crown_x, v(1.0, 0.55, 1.0), 0.24);
        } else {
            let (dark, light) = foliage(t, season);
            let phase = season.phase();
            let snow = crate::seasonal::snow(phase);
            let scale = if n == 0 { v(0.72, 0.30, 0.85) } else { v(1.0, 0.52, 1.0) };
            match style {
                TreeStyle::Tufted => {
                    mb.cyl(v(0.0, 2.2, 0.0), v(0.0, 5.4, 0.0), sh.trunk_r * 0.55, 0.05, bark, bark, 5);
                    pine_crown(&mut mb, &sh, dark, light, snow, 1);
                    tip_to_ground(&mut mb, from, 2.2, crown_x, scale, 0.42 * scale.y / 0.52);
                }
                TreeStyle::Spire => {
                    spruce_crown(&mut mb, dark, light, snow, 1);
                    tip_to_ground(&mut mb, from, 0.65, crown_x, scale, 0.48 * scale.y / 0.52);
                }
                _ => {
                    let (leaves, dead) = leaf_cover(t, phase);
                    let (dark, light) = if dead > 0.0 { (mix(dark, hex(0x8E6E4A), dead), mix(light, hex(0xB89A70), dead)) } else { (dark, light) };
                    let tips = crown(&mut mb, &sh, &[sh.fork], leaves, mix(bark, foot, 0.3), dark, light, false);
                    if style == TreeStyle::Weeping {
                        willow_strands(&mut mb, &sh, &tips, leaves, dark, light, false);
                    }
                    let lift = (sh.radius.x * scale.y * 0.58 + 0.14).min(0.85);
                    tip_to_ground(&mut mb, from, sh.fork.y, crown_x, scale, lift);
                }
            }
        }
    }
    mb.build()
}
