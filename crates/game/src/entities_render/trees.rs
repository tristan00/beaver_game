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

const FOLIAGE_SATURATION: f32 = 1.22;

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

fn root_flare(mb: &mut Mb, at: Vec3, r: f32, bark: [f32; 3]) {
    mb.lathe(Mat4::from_translation(at), &[(0.0, -0.1), (r * 1.8, -0.1), (r * 1.2, 0.1), (r, 0.4)], 8, mix(bark, hex(INK), 0.25), bark, true);
}

fn stem(mb: &mut Mb, a: Vec3, b: Vec3, r0: f32, r1: f32, foot: [f32; 3], bark: [f32; 3], foot_h: f32, seg: usize) {
    let d = b - a;
    let t = (foot_h / d.length().max(0.01)).clamp(0.0, 0.9);
    let m = a + d * t;
    let rm = r0 + (r1 - r0) * t;
    mb.cyl(a + v(0.0, -0.1, 0.0), m, r0, rm, foot, mix(foot, bark, 0.6), seg);
    mb.cyl(m, b, rm, r1, mix(foot, bark, 0.6), bark, seg);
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
            if detail && leaves < 0.3 {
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
    tips
}

fn willow_strands(mb: &mut Mb, sh: &Shape, tips: &[(Vec3, f32)], leaves: f32, dark: [f32; 3], light: [f32; 3], detail: bool) {
    let withy = hex(0xB0984A);
    let grow = leaves.powf(0.6);
    let mut r = Rng(19);
    let per = if detail { 3 } else { 1 };
    for &(t, y) in tips.iter().filter(|t| t.1 < 0.6) {
        let out = v(t.x - sh.centre.x, 0.0, t.z - sh.centre.z).normalize_or_zero();
        for k in 0..per {
            let side = out.cross(Vec3::Y) * (k as f32 - (per as f32 - 1.0) * 0.5) * 0.45;
            let len = r.range(1.4, 2.0) * (1.0 - 0.3 * y.max(0.0));
            let p1 = t + out * 0.3 + side + Vec3::Y * 0.06;
            let p2 = p1 + out * 0.12 - Vec3::Y * len * 0.5;
            let p3 = p2 + out * 0.04 - Vec3::Y * len * 0.5;
            for (a, b) in [(t, p1), (p1, p2), (p2, p3)] {
                mb.cyl(a, b, 0.018, 0.01, withy, withy, 3);
            }
            if grow < 0.02 {
                continue;
            }
            let n = if detail { 7 } else { 3 };
            for i in 0..n {
                let u = (i as f32 + 0.5) / n as f32;
                let (p, d) = if u < 0.5 { (p1.lerp(p2, u * 2.0), p2 - p1) } else { (p2.lerp(p3, (u - 0.5) * 2.0), p3 - p2) };
                let s = 0.11 * grow * (1.0 - 0.3 * u);
                let rot = Quat::from_rotation_arc(Vec3::Y, -d.normalize_or_zero());
                let c = mix(mix(dark, light, 0.2 + 0.4 * r.next()), withy, 0.1);
                mb.ellipsoid_m(Mat4::from_rotation_translation(rot, p + out * 0.04) * Mat4::from_scale(v(s, s * 3.2, s * 0.7)), 5, 3, c, mix(c, light, 0.3));
            }
        }
    }
}

fn bark_eyes(mb: &mut Mb, h: f32, r0: f32, r1: f32, n: usize, seed: u32) {
    let mut rng = Rng(seed);
    for _ in 0..n {
        let y = rng.range(0.6, h * 0.9);
        let a = rng.range(0.0, TAU);
        let rr = r0 + (r1 - r0) * (y / h) + 0.004;
        let rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2 - a);
        mb.ellipsoid_r(v(a.cos() * rr, y, a.sin() * rr), v(0.07, 0.03, 0.018), rot, hex(0x3E362E));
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
        let r = r0 + (r1 - r0) * t + 0.003;
        let rot = Quat::from_rotation_arc(Vec3::X, d.cross(out).normalize_or_zero());
        mb.ellipsoid_m(Mat4::from_rotation_translation(rot, a.lerp(b, t) + out * r) * Mat4::from_scale(v(rng.range(0.05, 0.1), 0.012, 0.014)), 5, 3, hex(0x2E2A26), hex(0x2E2A26));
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
    if detail && !matches!(style, TreeStyle::Clump | TreeStyle::Twin) {
        root_flare(mb, Vec3::ZERO, sh.trunk_r, mix(foot, bark, 0.4));
    }
    let foot_h = match style { TreeStyle::Twin => 0.55, TreeStyle::Slim => 0.7, _ => 0.4 };
    let used: &[_] = if detail { &stems } else { &stems[..1.min(stems.len())] };
    for &(a, b, r0, r1) in used {
        stem(mb, a, b, r0, r1, foot, bark, foot_h, seg);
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

fn pine_crown(mb: &mut Mb, sh: &Shape, dark: [f32; 3], light: [f32; 3], snow: f32, lod: u8) {
    let bark = hex(sh.bark);
    let top = mix(light, hex(0xE6EEF0), snow * 0.45);
    let detail = lod == 0;
    let res = if detail { (9, 5) } else { (6, 3) };
    let mut r = Rng(sh.seed);
    let whorls: &[f32] = if lod == 0 { &[2.3, 2.95, 3.6, 4.2, 4.75] } else { &[2.5, 3.5, 4.4] };
    for (w, &y) in whorls.iter().enumerate() {
        let n = if detail { 3 } else { 2 };
        let reach = 1.4 * (1.0 - (y - 2.3) / 3.2 * 0.55);
        for k in 0..n {
            if detail && w > 0 && r.next() < 0.2 {
                continue;
            }
            let a = k as f32 * TAU / n as f32 + w as f32 * 1.1 + r.range(-0.4, 0.4);
            let l = reach * r.range(0.8, 1.15);
            let tip = v(a.cos() * l, y + r.range(0.1, 0.3), a.sin() * l);
            mb.cyl(v(0.0, y, 0.0), tip, sh.limb, sh.limb * 0.4, bark, bark, 4);
            let s = r.range(0.85, 1.1) * (1.0 - 0.25 * w as f32 / whorls.len() as f32);
            let rot = Quat::from_rotation_y(-a);
            for (f, k) in [(1.0f32, 1.0f32), (0.55, 0.7)] {
                let c = v(0.0, y, 0.0).lerp(tip, f) + v(0.0, 0.08, 0.0);
                let start = mb.len();
                mb.ellipsoid_m(Mat4::from_rotation_translation(rot, c) * Mat4::from_scale(v(0.7, 0.28, 0.55) * s * k), res.0, res.1, mix(dark, hex(INK), 0.15), top);
                let sd = a + y;
                mb.displace(start, move |p| {
                    let q = p - c;
                    c + q * (1.0 + 0.16 * (q.x * 6.0 + sd).sin() * (q.z * 5.0 - sd).cos())
                });
            }
        }
    }
    mb.ellipsoid_g(v(0.0, 5.35, 0.0), v(0.5, 0.45, 0.5), mix(dark, hex(INK), 0.1), top, res.0, res.1);
}

fn pine(mb: &mut Mb, sh: &Shape, dark: [f32; 3], light: [f32; 3], snow: f32, lod: u8) {
    let (bark, foot) = (hex(sh.bark), hex(sh.foot));
    let detail = lod == 0;
    if detail {
        root_flare(mb, Vec3::ZERO, sh.trunk_r, foot);
    }
    mb.cyl(v(0.0, -0.1, 0.0), v(0.0, 5.5, 0.0), sh.trunk_r, 0.05, foot, bark, if detail { 7 } else { 5 });
    pine_crown(mb, sh, dark, light, snow, lod);
}

fn spruce_crown(mb: &mut Mb, dark: [f32; 3], light: [f32; 3], snow: f32, lod: u8) {
    let top = mix(mix(dark, light, 0.6), hex(0xEAF0F2), snow * 0.5);
    let under = mix(dark, hex(INK), 0.2);
    let tiers = match lod { 0 => 8, 1 => 5, _ => 3 };
    let seg = match lod { 0 => 14, 1 => 9, _ => 7 };
    let (base, height) = (0.55f32, 6.0f32);
    let step = (height - base - 0.6) / tiers as f32;
    for k in 0..tiers {
        let t = k as f32 / tiers as f32;
        let y0 = base + k as f32 * step;
        let rr = 1.35 * (1.0 - t).powf(1.1) + 0.15;
        let h = step * 1.9;
        let prof = [(0.1, y0 + 0.2), (rr * 0.92, y0 - 0.16), (rr, y0 - 0.05), (rr * 0.7, y0 + h * 0.35), (rr * 0.3, y0 + h * 0.75), (0.0, y0 + h)];
        let start = mb.len();
        mb.lathe(Mat4::from_rotation_y(k as f32 * 0.9), &prof, seg, under, mix(top, light, 0.1 * t), true);
        let ph = k as f32 * 1.7;
        mb.displace(start, move |p| {
            let a = p.z.atan2(p.x);
            let kk = 1.0 + 0.13 * (7.0 * a + ph).cos() + 0.05 * (13.0 * a - ph).sin();
            v(p.x * kk, p.y, p.z * kk)
        });
    }
    mb.cyl(v(0.0, height - 0.3, 0.0), v(0.0, height + 0.5, 0.0), 0.06, 0.01, under, top, 4);
}

fn spruce(mb: &mut Mb, sh: &Shape, dark: [f32; 3], light: [f32; 3], snow: f32, lod: u8) {
    let (bark, foot) = (hex(sh.bark), hex(sh.foot));
    mb.cyl(v(0.0, -0.1, 0.0), v(0.0, 1.2, 0.0), sh.trunk_r, sh.trunk_r * 0.85, foot, bark, 6);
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
    let trunk = mix(hex(sh.bark), hex(0x3e3024), 0.75);
    root_flare(&mut mb, Vec3::ZERO, sh.trunk_r, trunk);
    mb.cyl(v(0.0, -0.1, 0.0), v(0.0, 0.55, 0.0), sh.trunk_r, sh.trunk_r * 0.6, trunk, trunk, 7);
    for i in 0..3 {
        let angle = i as f32 * TAU / 3.0;
        mb.cyl(v(0.0, 0.35, 0.0), v(angle.cos() * 0.3, 0.5, angle.sin() * 0.3), 0.07, 0.025, trunk, trunk, 5);
    }
    mb.build()
}

pub fn snag_mesh() -> Mesh {
    let mut mb = Mb::new();
    let (g0, g1) = (hex(0x6e675d), hex(0x9a9283));
    mb.cyl(v(0.0, -0.4, 0.0), v(0.28, 3.4, 0.1), 0.24, 0.12, g0, g1, 7);
    mb.cyl(v(0.28, 3.3, 0.1), v(0.4, 3.9, 0.12), 0.12, 0.03, g1, hex(0xc8c0b0), 5);
    mb.cyl(v(0.15, 2.2, 0.05), v(1.0, 3.0, 0.3), 0.08, 0.03, g0, g1, 5);
    mb.cyl(v(0.2, 1.5, 0.0), v(-0.65, 2.2, 0.3), 0.07, 0.03, g0, g1, 5);
    mb.cyl(v(0.1, 2.9, 0.0), v(-0.4, 3.5, -0.2), 0.05, 0.02, g0, g1, 4);
    mb.ellipsoid_g(v(0.0, 0.1, 0.0), v(0.36, 0.25, 0.36), hex(0x4f6b2c), hex(0x7da83f), 8, 4);
    mb.build()
}

fn add_stump(mb: &mut Mb, r: f32, foot: [f32; 3], bark: [f32; 3], snag: bool) {
    let (cut, heart) = if snag { (hex(0xa89f8e), hex(0xc2b9a8)) } else { (hex(0xe4c690), hex(0xf6e2b8)) };
    root_flare(mb, Vec3::ZERO, r, mix(foot, bark, 0.35));
    mb.lathe(Mat4::IDENTITY, &[(r * 1.12, 0.02), (r * 0.96, 0.14), (r * 0.72, 0.27), (r * 0.62, 0.34)], 9, foot, bark, true);
    mb.lathe(Mat4::IDENTITY, &[(r * 0.62, 0.34), (r * 0.32, 0.39), (0.0, 0.41)], 9, cut, heart, false);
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
