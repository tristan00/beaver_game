use super::meshgen::{hex, mix, Mb, Rng};
use super::models::Season;
use bevy::prelude::*;
use sim::plants::Plant;
use std::f32::consts::TAU;
use crate::seasonal::smooth;
use super::meshgen::v;

#[derive(Clone, Copy)]
struct Year {
    green: f32,
    flower: f32,
    fruit: f32,
    fall: f32,
    dead: f32,
    snow: f32,
}

fn year(phase: f32) -> Year {
    let day = phase.rem_euclid(1.0) * sim::calendar::YEAR_DAYS as f32;
    let green = crate::seasonal::leaves(phase);
    let fall = crate::seasonal::autumn(phase);
    Year {
        green,
        flower: smooth(110.0, 140.0, day) * (1.0 - smooth(190.0, 215.0, day)),
        fruit: smooth(165.0, 185.0, day) * (1.0 - smooth(225.0, 245.0, day)),
        fall,
        dead: (1.0 - green) * (1.0 - fall).max(0.0).max(smooth(240.0, 280.0, day)),
        snow: crate::seasonal::snow(phase),
    }
}

fn leaf(y: Year, spring: u32, summer: u32, autumn: u32, straw: u32) -> [f32; 3] {
    let live = mix(hex(spring), hex(summer), smooth(0.6, 1.0, y.green));
    mix(mix(live, hex(autumn), y.fall), hex(straw), y.dead)
}

fn pad(mb: &mut Mb, c: Vec3, r: f32, yaw: f32, slit: f32, col: [f32; 3], tilt: f32) {
    let n = 12;
    let start = mb.len();
    let at = |a: f32| {
        let d = v(a.cos(), 0.0, a.sin());
        c + d * r + Vec3::Y * (tilt * r * d.dot(v(yaw.cos(), 0.0, yaw.sin())).max(0.0))
    };
    for i in 0..n {
        let a0 = yaw + slit * 0.5 + (TAU - slit) * i as f32 / n as f32;
        let a1 = yaw + slit * 0.5 + (TAU - slit) * (i + 1) as f32 / n as f32;
        mb.tri2([c, at(a0), at(a1)], col);
    }
    let inner = mix(col, hex(0x22401A), 0.32);
    let rim = mix(col, hex(0xBCE086), 0.16);
    let inv_r = 1.0 / r.max(0.01);
    mb.paint(start, move |p, _, _| {
        let d = ((p.x - c.x).hypot(p.z - c.z) * inv_r).clamp(0.0, 1.0);
        mix(inner, rim, d * d)
    });
}

fn snowed(c: [f32; 3], y: Year) -> [f32; 3] { mix(c, hex(0xEEF2F2), y.snow * 0.5) }

fn forb(mb: &mut Mb, y: Year, r: &mut Rng, tall: f32, stem: u32, leafc: (u32, u32), bloom: u32, dome: bool) {
    let lc = leaf(y, 0x6EA050, leafc.0, 0x9A7A3A, 0x8A6E4E);
    let lc2 = leaf(y, 0x9CC874, leafc.1, 0xB89A50, 0xA88A64);
    let h = tall * (0.3 + 0.7 * y.green.max(0.8 * y.dead));
    let stem_c = mix(hex(stem), hex(0x7A6048), y.dead);
    for k in 0..5 {
        let a = k as f32 * 1.256 + r.range(-0.3, 0.3);
        let foot = v(a.cos() * 0.1, 0.0, a.sin() * 0.1);
        let top = foot + v(a.cos() * 0.06, h * r.range(0.8, 1.1), a.sin() * 0.06);
        mb.cyl(foot, top, 0.018, 0.012, stem_c, stem_c, 4);
        if y.green > 0.05 {
            for j in 1..4 {
                let p = foot.lerp(top, j as f32 * 0.24);
                for s in [-1.0f32, 1.0] {
                    let d = Quat::from_rotation_y(a + j as f32 * 1.1) * v(s, 0.0, 0.0);
                    mb.ellipsoid_r(p + d * 0.08 + v(0.0, 0.02, 0.0), v(0.09, 0.015, 0.035) * y.green.max(0.4), Quat::from_rotation_y(-(a + j as f32 * 1.1)) * Quat::from_rotation_z(-0.3 * s), mix(lc, lc2, 0.3 * j as f32));
                }
            }
        }
        let head = mix(mix(hex(0x6A8A48), hex(bloom), y.flower), hex(0x7A5A40), (1.0 - y.flower) * (y.fruit + y.dead).min(1.0));
        if y.flower > 0.05 || y.fruit + y.dead > 0.3 {
            let n = if dome { 7 } else { 6 };
            for i in 0..n {
                let b = i as f32 * TAU / n as f32 + a;
                let o = if dome { v(b.cos() * 0.06, 0.02, b.sin() * 0.06) } else { v(b.cos() * 0.05, r.range(-0.02, 0.05), b.sin() * 0.05) };
                let s = if dome { 0.05 } else { 0.04 };
                mb.ellipsoid_g(top + o, v(s, s * 0.8, s), mix(head, hex(0x3A3020), 0.15), head, 5, 3);
            }
            mb.ellipsoid_g(top + v(0.0, 0.04, 0.0), v(0.05, 0.04, 0.05), mix(head, hex(0x3A3020), 0.1), head, 5, 3);
        }
    }
}

fn raspberry(mb: &mut Mb, y: Year, r: &mut Rng) {
    let cane = snowed(mix(hex(0x6E5640), hex(0x70463A), y.dead), y);
    let lc = leaf(y, 0x7AAA58, 0x4E8040, 0xB0542E, 0x7A5040);
    let lc2 = leaf(y, 0xA8CC80, 0x76A85E, 0xD08A3A, 0x8A6448);
    for k in 0..6 {
        let a = k as f32 * 1.05 + r.range(-0.2, 0.2);
        let out = v(a.cos(), 0.0, a.sin());
        let foot = out * 0.06;
        let h = r.range(0.44, 0.58);
        let reach = r.range(0.38, 0.48);
        let pt = |u: f32| foot + out * (reach * u) + Vec3::Y * (h * (1.85 * u - 1.25 * u * u));
        let pts = [pt(0.0), pt(0.33), pt(0.67), pt(1.0)];
        for s in 0..3 {
            mb.cyl(pts[s], pts[s + 1], 0.017 - 0.003 * s as f32, 0.014 - 0.003 * s as f32, cane, cane, 4);
        }
        if y.green > 0.05 {
            for j in 0..3 {
                let p = pt(0.35 + j as f32 * 0.26);
                let s = 0.09 * y.green.max(0.3);
                for (o, rot) in [(v(0.05, 0.0, 0.0), 0.0f32), (v(-0.03, 0.0, 0.04), 2.1), (v(-0.03, 0.0, -0.04), 4.2)] {
                    let q = Quat::from_rotation_y(a);
                    mb.ellipsoid_r(p + q * o, v(s, s * 0.22, s * 0.65), q * Quat::from_rotation_y(rot), mix(lc, lc2, 0.4 * j as f32));
                }
            }
        }
        if y.fruit > 0.2 {
            for j in 0..2 {
                let p = pt(0.58 + 0.28 * j as f32) - Vec3::Y * 0.05;
                mb.ellipsoid(p, v(0.03, 0.035, 0.03) * y.fruit, hex(0xC8202E));
            }
        } else if y.flower > 0.3 {
            mb.ellipsoid(pt(0.68), v(0.025, 0.02, 0.025), hex(0xF6F0E6));
        }
    }
}

fn arrowhead(mb: &mut Mb, y: Year, r: &mut Rng) {
    if y.green < 0.1 {
        return;
    }
    let c = leaf(y, 0x7AB65A, 0x4E9448, 0xA8A048, 0x8A7A50);
    let c2 = leaf(y, 0xA8D47E, 0x7AB868, 0xC8B860, 0xA08C60);
    let stem = mix(hex(0x5A8A40), hex(0x8A7A50), y.fall);
    let g = y.green.sqrt();
    for k in 0..6 {
        let a = k as f32 * 1.05 + r.range(-0.2, 0.2);
        let foot = v(a.cos() * 0.05, 0.0, a.sin() * 0.05);
        let top = foot + v(a.cos() * 0.08, r.range(0.22, 0.34) * g, a.sin() * 0.08);
        mb.cyl(foot, top, 0.012, 0.01, stem, stem, 3);
        let face = Quat::from_rotation_y(-a) * Quat::from_rotation_z(1.2);
        let s = 0.1 * g;
        mb.ellipsoid_r(top + face * v(s * 0.6, 0.0, 0.0), v(s, s * 0.08, s * 0.45), face, c2);
        for side in [-1.0f32, 1.0] {
            let lobe = face * Quat::from_rotation_y(side * 0.6);
            mb.ellipsoid_r(top + lobe * v(-s * 0.7, 0.0, 0.0), v(s * 0.8, s * 0.08, s * 0.25), lobe, c);
        }
    }
    if y.flower > 0.2 {
        let top = v(0.0, 0.4 * g, 0.0);
        mb.cyl(Vec3::ZERO, top, 0.01, 0.008, stem, stem, 3);
        for i in 0..3 {
            let b = i as f32 * TAU / 3.0;
            mb.ellipsoid_r(top + v(b.cos() * 0.03, 0.0, b.sin() * 0.03), v(0.035, 0.01, 0.025) * y.flower, Quat::from_rotation_y(-b), hex(0xFBFAF4));
        }
        mb.ellipsoid(top + v(0.0, 0.01, 0.0), v(0.012, 0.012, 0.012), hex(0xE8C040));
    }
}

fn lily(mb: &mut Mb, y: Year, r: &mut Rng, white: bool) {
    if y.green < 0.08 {
        mb.ellipsoid(v(0.0, -0.12, 0.0), v(0.08, 0.02, 0.08), hex(0x3A4A30));
        return;
    }
    let c = leaf(y, 0x6EA048, 0x3E7E3A, 0x9A8A3A, 0x7A6A40);
    let c2 = leaf(y, 0x8CBC60, 0x5A9A48, 0xB09A48, 0x8A7A48);
    let g = y.green.sqrt();
    let n = if white { 8 } else { 6 };
    for k in 0..n {
        let a = k as f32 * 2.399 + r.range(-0.3, 0.3);
        let d = if k == 0 { 0.0 } else { r.range(0.18, 0.42) };
        let rr = if white { r.range(0.1, 0.14) } else { r.range(0.13, 0.18) } * g;
        let tilt = if !white && k % 3 == 1 { 0.9 } else { 0.0 };
        let h = if tilt > 0.0 { 0.08 } else { 0.02 };
        pad(mb, v(a.cos() * d, h, a.sin() * d), rr, r.range(0.0, TAU), if white { 0.25 } else { 0.5 }, mix(c, c2, r.next()), tilt);
    }
    if y.flower > 0.15 {
        for (k, &(x, z)) in [(0.1f32, 0.05f32), (-0.22, 0.2)].iter().enumerate() {
            let s = y.flower * if k == 0 { 1.0 } else { 0.8 };
            let p = v(x, 0.05, z);
            if white {
                for ring in 0..2 {
                    for i in 0..8 {
                        let b = i as f32 * TAU / 8.0 + ring as f32 * 0.4;
                        let rad = 0.05 - 0.018 * ring as f32;
                        let q = Quat::from_rotation_y(-b) * Quat::from_rotation_z(0.35 + 0.35 * ring as f32);
                        mb.ellipsoid_r(p + v(b.cos() * rad, 0.015 * ring as f32, b.sin() * rad) * s, v(0.05, 0.01, 0.02) * s, q, hex(0xFCFAF6));
                    }
                }
                mb.ellipsoid(p + v(0.0, 0.025, 0.0) * s, v(0.02, 0.015, 0.02) * s, hex(0xF0C840));
            } else {
                mb.cyl(p - v(0.0, 0.05, 0.0), p + v(0.0, 0.06, 0.0), 0.01, 0.01, hex(0x5A8A40), hex(0x5A8A40), 3);
                mb.ellipsoid_g(p + v(0.0, 0.08, 0.0), v(0.045, 0.04, 0.045) * s, hex(0xC89A20), hex(0xF2D040), 7, 5);
            }
        }
    }
}

fn pondweed(mb: &mut Mb, y: Year, r: &mut Rng) {
    if y.green < 0.08 {
        mb.ellipsoid(v(0.0, -0.12, 0.0), v(0.06, 0.02, 0.06), hex(0x3A4A30));
        return;
    }
    let c = leaf(y, 0x8AA850, 0x6A8A3A, 0x9A8040, 0x7A6A40);
    let c2 = leaf(y, 0xA8C06A, 0x8AA452, 0xB09450, 0x8A7A48);
    let g = y.green.sqrt();
    for k in 0..26 {
        let a = k as f32 * 2.399;
        let d = 0.45 * (k as f32 / 26.0).sqrt() * g + r.range(-0.03, 0.03);
        let p = v(a.cos() * d, 0.02, a.sin() * d);
        mb.ellipsoid_r(p, v(0.07, 0.008, 0.032) * g.max(0.5), Quat::from_rotation_y(r.range(0.0, TAU)), mix(c, c2, r.next()));
    }
    if y.flower > 0.2 {
        for k in 0..3 {
            let a = k as f32 * 2.1;
            let p = v(a.cos() * 0.15, 0.0, a.sin() * 0.15);
            mb.cyl(p, p + v(0.0, 0.1, 0.0), 0.01, 0.01, c, c, 3);
            mb.ellipsoid(p + v(0.0, 0.12, 0.0), v(0.018, 0.04, 0.018), hex(0x7A8A3A));
        }
    }
}

pub fn plant_mesh_far(p: Plant, season: Season) -> Option<Mesh> {
    super::grass_asset::supports(p).then(|| super::grass_asset::mesh(p.key(), season, 1))
}

pub fn plant_mesh(p: Plant, season: Season) -> Mesh {
    if super::grass_asset::supports(p) {return super::grass_asset::mesh(p.key(),season,0);}
    let mut mb = Mb::new();
    let y = year(season.phase());
    let mut r = Rng(p.index() as u32 * 977 + 31);
    let l = &p.row().look;
    match l.model.as_str() {
        "forb" => forb(&mut mb, y, &mut r, l.height, l.stem, l.leaf, l.flower, l.variant),
        "raspberry" => raspberry(&mut mb, y, &mut r),
        "arrowhead" => arrowhead(&mut mb, y, &mut r),
        "lily" => lily(&mut mb, y, &mut r, l.variant),
        "pondweed" => pondweed(&mut mb, y, &mut r),
        m => panic!("plant {}: no plant model {m}", p.key()),
    }
    if mb.len() == 0 {
        mb.ellipsoid(v(0.0, -0.12, 0.0), v(0.05, 0.02, 0.05), hex(0x3A4A30));
    }
    mb.build()
}
