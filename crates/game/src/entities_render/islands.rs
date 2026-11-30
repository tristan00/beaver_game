use super::meshgen::{hex, mix, Mb, Rng};
use super::models::{branch, col, leaf_palette, mud_lump, site_markers, stick, stick_c};
use super::structures::{mud_mound, pebble_cairn, stick_crib};
use crate::palette;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};
use super::meshgen::v;

fn after(f: f32, from: f32) -> f32 {
    ((f - from) / (1.0 - from)).clamp(0.0, 1.0)
}

fn fill_scale(fill: u8) -> f32 {
    match fill { 0 => 0.0, 1 => 0.5, _ => 1.0 }
}

fn island(mb: &mut Mb, rx: f32, rz: f32, h: f32, f: f32, seed: u32, far: bool) {
    let mut r = Rng(seed);
    let h = h * (0.3 + 0.7 * (f / 0.5).min(1.0));
    let prof = [(0.0, -0.3), (1.15, -0.3), (1.08, h * 0.35), (0.9, h * 0.85), (0.6, h), (0.0, h + 0.02)];
    let start = mb.len();
    mb.lathe(Mat4::from_scale(v(rx, 1.0, rz)), &prof, if far { 10 } else { 20 }, col(palette::MUD_WET), col(palette::DAM_MUD), true);
    let ph = seed as f32 * 0.37;
    let wob = move |p: Vec3| {
        let a = p.z.atan2(p.x);
        let k = 1.0 + 0.06 * (3.0 * a + ph).sin() + 0.04 * (7.0 * a - ph).cos();
        v(p.x * k, p.y, p.z * k)
    };
    mb.displace(start, wob);
    mb.renormal(start);
    let n = ((if far { 3.5 } else { 14.0 }) * (rx + rz) * (0.3 + 0.7 * f)) as usize;
    for i in 0..n {
        let a = r.range(0.0, TAU);
        let t = r.range(0.0, 0.85);
        let k = 1.1 - 0.3 * t;
        let p = wob(v(a.cos() * rx * k, t * h, a.sin() * rz * k)) + v(a.cos(), 0.0, a.sin()) * 0.05;
        let down = v(a.cos() * 0.3, -1.0, a.sin() * 0.3).normalize();
        let around = v(-a.sin(), 0.0, a.cos());
        let phi = if i % 2 == 0 { r.range(0.4, 1.2) } else { -r.range(0.4, 1.2) };
        let d = (down * phi.cos() + around * phi.sin()).normalize();
        let l = r.range(0.7, 1.2);
        stick(mb, p - d * l * 0.5, p + d * l * 0.5, r.range(0.05, 0.07), r.next());
    }
}

fn hood(mb: &mut Mb, c: Vec3, w: f32, g: f32, r: &mut Rng, far: bool) {
    if g <= 0.0 {
        return;
    }
    let start = mb.len();
    mb.ellipsoid_g(c, v(w, 0.75 * g, 0.8), col(palette::MUD_DARK), col(palette::DAM_MUD), if far { 7 } else { 12 }, if far { 4 } else { 7 });
    mb.displace(start, |p| if p.y < c.y { v(p.x, c.y, p.z) } else { p });
    mb.renormal(start);
    if g >= 1.0 {
        mb.ellipsoid_g(c + v(0.0, 0.22, -0.58), v(w * 0.52, 0.36, 0.12), hex(0x16100b), hex(0x221912), if far { 6 } else { 10 }, if far { 4 } else { 5 });
        if !far {
            for k in 0..5 {
                let a0 = 0.18 + (PI - 0.36) * k as f32 / 5.0;
                let a1 = 0.18 + (PI - 0.36) * (k + 1) as f32 / 5.0;
                let p0 = c + v(a0.cos() * w * 0.56, a0.sin() * 0.44 + 0.04, -0.66);
                let p1 = c + v(a1.cos() * w * 0.56, a1.sin() * 0.44 + 0.04, -0.66);
                stick(mb, p0, p1, 0.058, r.next());
            }
        }
    }
    if !far {
        for _ in 0..(14.0 * g) as usize {
            let a = r.range(0.2, PI - 0.2);
            let p = c + v(a.cos() * w * 0.95, a.sin() * 0.7 * g, r.range(-0.4, 0.6));
            let d = v(-a.sin(), a.cos(), r.range(-0.3, 0.3)).normalize();
            stick(mb, p - d * 0.4, p + d * 0.4, 0.05, r.next());
        }
    }
}

pub fn cache_island(mb: &mut Mb, f: f32, sticks: u8, mud: u8, far: bool) {
    let mut r = Rng(11);
    let h = 0.45;
    island(mb, 2.6, 1.9, h, f, 11, far);
    let g = after(f, 0.45);
    let sf = fill_scale(sticks);
    let mf = fill_scale(mud);
    for (i, x) in [-1.15f32, 1.15].into_iter().enumerate() {
        hood(mb, v(x, h, 0.55), 0.85, (g * 2.0 - i as f32).clamp(0.0, 1.0), &mut r, far);
    }
    if g > 0.2 {
        for x in [-1.8f32, -0.45] {
            stick_c(mb, v(x, h + 0.06, -1.2), v(x, h + 0.06, 0.1), 0.09, col(palette::PEELED));
        }
        for z in [-1.05f32, -0.1] {
            stick_c(mb, v(-1.95, h + 0.14, z), v(-0.3, h + 0.14, z), 0.085, col(palette::PEELED));
        }
        if sticks > 0 {
            stick_crib(mb, v(-1.12, h + 0.1, -0.58), (0.25 + 0.75 * sf) * g, &mut r);
        }
        if mud == 0 {
            mud_lump(mb, v(1.12, h + 0.04, -0.58), 0.45 * g);
        } else {
            mud_mound(mb, v(1.12, h + 0.02, -0.58), 0.72 * (0.25 + 0.75 * mf) * g, &mut r);
        }
    }
    if f < 1.0 && !far {
        site_markers(mb, 3.3, 2.6, 0.0);
    }
}

pub fn feed_pile(mb: &mut Mb, f: f32, fill: u8, season: u8, far: bool) {
    let mut r = Rng(22);
    mb.ellipsoid_g(v(0.0, -0.1, 0.0), v(1.6, 0.25 + 0.1 * f, 1.3), col(palette::MUD_WET), col(palette::DAM_MUD), if far { 8 } else { 12 }, 5);
    let (la, lb) = leaf_palette(season);
    let leaf = |k: usize| match k % 3 { 0 => la, 1 => mix(la, hex(0xB59A3C), 0.35), _ => lb };
    let fl = if f >= 1.0 { 0.35 + 0.65 * fill_scale(fill) } else { f };
    let n = ((if far { 4.0 } else { 8.0 }) + (if far { 8.0 } else { 32.0 }) * fl) as usize;
    for i in 0..n {
        let a = i as f32 * 2.399 + r.range(-0.2, 0.2);
        let butt = v(a.cos() * 0.5, -0.3, a.sin() * 0.45);
        let dir = v(a.cos() * 0.8, r.range(0.7, 1.5), a.sin() * 0.8).normalize();
        branch(mb, butt, butt + dir * r.range(1.3, 2.3) * (0.55 + 0.45 * fl), 0.06, leaf(i), 100 + i as u32);
    }
    if !far {
        for i in 0..(8.0 * f) as usize {
            let a = i as f32 * TAU / 8.0;
            let p = v(a.cos() * 1.5, -0.05, a.sin() * 1.2);
            stick(mb, p, p + v(-a.sin(), 0.05, a.cos()), 0.06, r.next());
        }
    }
    if f < 1.0 && !far {
        site_markers(mb, 2.4, 2.2, 0.0);
    }
}

pub fn stone_cache(mb: &mut Mb, f: f32, fill: u8, far: bool) {
    let mut r = Rng(33);
    let h = 0.4;
    island(mb, 1.6, 1.4, h, f, 33, far);
    let fl = if f >= 1.0 { 0.25 + 0.75 * fill_scale(fill) } else { after(f, 0.5) };
    if far {
        mb.ellipsoid_g(v(0.0, h + 0.12 + 0.3 * fl, 0.0), v(1.15, 0.22 + 0.42 * fl, 0.98), hex(0x888684), hex(0xDAD6CE), 8, 4);
        return;
    }
    for ring in 0..2 {
        if f < 0.35 + 0.25 * ring as f32 {
            break;
        }
        let n = 16 - ring * 3;
        for i in 0..n {
            let a = i as f32 * TAU / n as f32 + ring as f32 * 0.2;
            let s = r.range(0.18, 0.25);
            let c = super::deposits::pebble_colour(&mut r, false);
            mb.ellipsoid_g(v(a.cos() * 1.02, h + s * 0.45 + ring as f32 * 0.22, a.sin() * 0.88), v(s * 1.3, s * 0.7, s), mix(c, hex(0x302C28), 0.32), c, 7, 4);
        }
    }
    if fl > 0.1 {
        pebble_cairn(mb, v(0.0, h, 0.0), 0.95 * fl, &mut r);
    }
    if f >= 1.0 {
        for i in 0..10 {
            let a = i as f32 * TAU / 10.0 + 0.3;
            let p = v(a.cos() * 1.35, h * 0.6, a.sin() * 1.15);
            stick_c(mb, p, p + v(-a.sin(), 0.08, a.cos()) * 0.8, 0.04, col(palette::PEELED));
        }
    } else {
        site_markers(mb, 2.2, 2.0, 0.0);
    }
}

pub fn haul_island(mb: &mut Mb, f: f32, far: bool) {
    let mut r = Rng(55);
    let h = 0.55;
    island(mb, 1.7, 1.5, h, f, 55, far);
    if f >= 0.5 {
        let start = mb.len();
        mb.ellipsoid_g(Vec3::ZERO, v(0.55, 0.08, 1.15), col(palette::MUD_WET), mix(col(palette::MUD_WET), hex(0x8A7A6A), 0.4), if far { 8 } else { 12 }, 4);
        mb.place(start, Mat4::from_rotation_translation(Quat::from_rotation_x(0.42), v(0.0, 0.24, 1.38)));
        for s in [-1.0f32, 1.0] {
            stick_c(mb, v(s * 0.62, h + 0.04, -0.7), v(s * 0.62, 0.06, 1.95), 0.085, col(palette::PEELED));
            stick_c(mb, v(s * 0.72, -0.3, 1.75), v(s * 0.72, 0.65, 1.75), 0.075, col(palette::PEELED));
        }
        if !far {
            for k in 0..5 {
                let z = -0.55 + k as f32 * 0.34;
                stick_c(mb, v(-0.62, h + 0.08, z), v(0.62, h + 0.08, z + r.range(-0.04, 0.04)), 0.055, col(palette::PEELED));
            }
        }
    }
    if f >= 1.0 && !far {
        stick_crib(mb, v(-0.85, h, -0.55), 0.25, &mut r);
        mud_lump(mb, v(0.8, h, -0.45), 0.8);
    } else if f < 1.0 && !far {
        site_markers(mb, 2.3, 2.1, 0.0);
    }
}

pub fn watch_mound(mb: &mut Mb, f: f32, far: bool) {
    let mut r = Rng(66);
    let tall = 0.25 + 0.75 * f;
    let full = [(0.0, -0.3), (1.6, -0.3), (1.35, 0.6), (1.02, 1.8), (0.85, 2.9), (0.82, 3.25), (0.0, 3.28)];
    let prof: Vec<(f32, f32)> = full.iter().map(|&(rr, y)| (rr, if y > 0.0 { y * tall } else { y })).collect();
    let start = mb.len();
    mb.lathe(Mat4::IDENTITY, &prof, if far { 10 } else { 18 }, col(palette::MUD_DARK), col(palette::DAM_MUD), true);
    let wob = |p: Vec3| {
        let a = p.z.atan2(p.x);
        let k = 1.0 + 0.07 * (3.0 * a + p.y * 1.1).sin() + 0.04 * (7.0 * a + p.y * 2.3).sin();
        v(p.x * k, p.y, p.z * k)
    };
    mb.displace(start, wob);
    mb.renormal(start);
    let radius = |y: f32| {
        let mut out = 0.0;
        for w in prof.windows(2) {
            let ((r0, y0), (r1, y1)) = (w[0], w[1]);
            if y >= y0 && y <= y1 && y1 > y0 {
                out = r0 + (r1 - r0) * (y - y0) / (y1 - y0);
            }
        }
        out
    };
    let top = 3.25 * tall;
    let count = if far { 14 } else { (30.0 + 80.0 * f) as usize };
    for i in 0..count {
        let y = r.range(0.05, top - 0.1);
        let a = r.range(0.0, TAU);
        let rr = radius(y);
        let p = wob(v(a.cos() * rr, y, a.sin() * rr)) + v(a.cos(), 0.0, a.sin()) * 0.05;
        let slope = (radius(y - 0.1) - radius(y + 0.1)) / 0.2;
        let down = v(a.cos() * slope, -1.0, a.sin() * slope).normalize();
        let around = v(-a.sin(), 0.0, a.cos());
        let phi = if i % 2 == 0 { r.range(0.3, 1.1) } else { -r.range(0.3, 1.1) };
        let d = (down * phi.cos() + around * phi.sin()).normalize();
        let l = r.range(0.7, 1.3);
        stick(mb, p - d * l * 0.5, p + d * l * 0.5, r.range(0.05, 0.075), r.next());
    }
    if f >= 1.0 {
        mb.disc(v(0.0, top + 0.04, 0.0), 0.84, 0.84, col(palette::PEELED), if far { 8 } else { 14 });
        let chute = mb.len();
        mb.ellipsoid_g(Vec3::ZERO, v(0.36, 0.09, 1.88), col(palette::MUD_WET), mix(col(palette::MUD_WET), hex(0x887866), 0.45), if far { 6 } else { 10 }, 4);
        mb.place(chute, Mat4::from_rotation_translation(Quat::from_rotation_x(1.06), v(0.0, top * 0.50, 1.28)));
        for s in [-1.0f32, 1.0] {
            stick_c(mb, v(s * 0.38, top + 0.02, 0.66), v(s * 0.44, -0.18, 2.12), 0.068, col(palette::PEELED));
            stick_c(mb, v(s * 0.48, -0.30, 1.98), v(s * 0.48, 0.42, 1.98), 0.065, col(palette::PEELED));
        }
        if !far {
            for k in 0..8 {
                let a0 = k as f32 * TAU / 8.0;
                let a1 = (k + 1) as f32 * TAU / 8.0;
                stick_c(mb, v(a0.cos() * 0.84, top + 0.06, a0.sin() * 0.84), v(a1.cos() * 0.84, top + 0.06, a1.sin() * 0.84), 0.055, col(palette::PEELED));
            }
        }
    } else if !far {
        site_markers(mb, 2.0, 2.0, 0.0);
    }
}

pub fn seedbed(mb: &mut Mb, f: f32, season: u8, far: bool) {
    let mut r = Rng(77);
    let h = 0.36;
    island(mb, 2.55, 2.05, h, f, 77, far);
    let g = after(f, 0.35);
    let soil = hex(0x412D1C);
    let frame_col = col(palette::PEELED);
    let (la, lb) = leaf_palette(season);
    if g > 0.1 {
        let bx = 1.65 * g;
        let bz = 1.15 * g;
        mb.cuboid(v(0.0, h + 0.08, 0.0), v(bx, 0.10, bz), Quat::IDENTITY, soil, col(palette::MUD_DARK));
        for z in [-bz, 0.0, bz] {
            stick_c(mb, v(-bx, h + 0.16, z), v(bx, h + 0.16, z), 0.065, frame_col);
        }
        for x in [-bx, -bx * 0.33, bx * 0.33, bx] {
            stick_c(mb, v(x, h + 0.16, -bz), v(x, h + 0.16, bz), 0.06, frame_col);
            if !far {
                stick_c(mb, v(x, h, -bz), v(x, h + 0.34, -bz), 0.045, col(palette::BARK));
                stick_c(mb, v(x, h, bz), v(x, h + 0.34, bz), 0.045, col(palette::BARK));
            }
        }
        if !far && g > 0.45 {
            let sprout = ((g - 0.45) / 0.55).clamp(0.2, 1.0);
            for ix in 0..3 {
                for iz in 0..2 {
                    let x = (-0.66 + ix as f32 * 0.66) * bx;
                    let z = (-0.5 + iz as f32) * bz;
                    let c = mix(la, lb, (ix as f32 * 0.35 + iz as f32 * 0.25).min(1.0));
                    for k in 0..3 {
                        let a = k as f32 * 2.1 + r.range(-0.3, 0.3);
                        let p = v(x + a.cos() * 0.22, h + 0.16, z + a.sin() * 0.18);
                        stick_c(mb, p, p + v(0.0, 0.24 * sprout, 0.0), 0.022, hex(0x52742C));
                        mb.ellipsoid_g(p + v(0.0, 0.28 * sprout, 0.0), v(0.16 * sprout, 0.11 * sprout, 0.16 * sprout), c, lb, 6, 4);
                    }
                }
            }
        }
        mud_lump(mb, v(bx + 0.35, h + 0.02, bz * 0.55), 0.45 * g);
    }
    if f < 1.0 && !far {
        site_markers(mb, 3.1, 2.5, 0.0);
    }
}
