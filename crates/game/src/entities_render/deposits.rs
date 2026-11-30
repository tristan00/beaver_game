use super::meshgen::{hex, mix, Mb, Rng};
use bevy::prelude::*;
use std::f32::consts::TAU;
use super::meshgen::v;

pub const BOULDER_VARIANTS: usize = 8;

pub fn boulder_mesh(variant: usize) -> Mesh {
    let mut mb = Mb::new();
    let mut r = Rng(variant as u32 * 7919 + 101);
    let (base, light, banded) = match variant % 4 {
        0 => (0x8A7C78, 0xC4B4AC, false),
        1 => (0x7A7A7E, 0xB6B4B0, true),
        2 => (0x5E6064, 0x8E9090, false),
        _ => (0x8E8A80, 0xC2BCB0, false),
    };
    let blocky = variant % 3 == 1;
    let squat = 0.55 + 0.25 * r.next();
    let (rx, rz) = (0.5 * r.range(0.85, 1.15), 0.5 * r.range(0.75, 1.05));
    let start = mb.len();
    mb.ellipsoid_g(v(0.0, 0.12, 0.0), v(rx, squat, rz), hex(base), hex(light), 14, 9);
    let planes: Vec<(Vec3, f32)> = (0..if blocky { 9 } else { 6 })
        .map(|_| {
            let n = v(r.range(-1.0, 1.0), r.range(-0.2, 1.0), r.range(-1.0, 1.0)).normalize_or(Vec3::Y);
            (n, r.range(0.30, 0.44) * if blocky { 0.88 } else { 1.06 })
        })
        .collect();
    let ph = r.range(0.0, TAU);
    mb.displace(start, |p| {
        let mut q = p - v(0.0, 0.12, 0.0);
        for &(n, d) in &planes {
            let over = q.dot(n) - d;
            if over > 0.0 {
                q -= n * over * 0.96;
            }
        }
        let k = 1.0 + 0.06 * (q.x * 9.0 + ph).sin() * (q.z * 8.0 - ph).cos() + 0.03 * (q.y * 17.0 + ph).sin();
        let mut out = q * k + v(0.0, 0.12, 0.0);
        if out.y < -0.05 {
            out.y = -0.05 - (out.y + 0.05) * 0.2;
        }
        out
    });
    mb.crease(start, 0.58);
    let lichen = [hex(0xB8C27E), hex(0xD9A04E), hex(0xC8CCB4)];
    let moss = variant % 4 == 3 || variant == 5;
    let (dark, pale) = (hex(base), hex(light));
    mb.paint(start, move |p, n, c| {
        let mut c = mix(c, if n.y > 0.4 { pale } else { dark }, 0.35);
        if banded {
            let band = ((p.y * 11.0 + p.x * 3.0).sin() * 0.5 + 0.5).powi(3);
            c = mix(c, hex(0x4A4A50), band * 0.5);
        }
        let s = ((p.x * 37.0).sin() * (p.z * 41.0).cos() * (p.y * 29.0).sin()).abs();
        c = mix(c, if s > 0.6 { hex(0x3A3A3E) } else { pale }, 0.12 * s);
        let blot = (p.x * 6.3 + 1.7).sin() * (p.z * 5.9 - 0.4).cos() + 0.4 * (p.y * 7.0).sin();
        if n.y > 0.35 && blot > 0.55 {
            c = mix(c, lichen[((p.x * 3.0).abs() as usize) % 3], 0.6);
        }
        if moss && n.y > 0.75 && blot > -0.1 {
            c = mix(c, hex(0x5E7E3A), 0.7);
        }
        mix(c, hex(0x3A342C), (1.0 - (p.y + 0.05) / 0.25).clamp(0.0, 1.0) * 0.45)
    });
    mb.build()
}

fn stone(mb: &mut Mb, c: Vec3, s: f32, yaw: f32, col: [f32; 3], r: &mut Rng) {
    let rot = Quat::from_rotation_y(yaw) * Quat::from_rotation_z(r.range(-0.4, 0.4));
    mb.ellipsoid_m(Mat4::from_rotation_translation(rot, c) * Mat4::from_scale(v(s * r.range(1.0, 1.5), s * r.range(0.55, 0.8), s)), 6, 4, mix(col, hex(0x2E2A26), 0.3), col);
}

pub(super) fn pebble_colour(r: &mut Rng, bleached: bool) -> [f32; 3] {
    let cols = [0x827e76, 0x968b7c, 0x7c6858, 0xa8a298, 0x6c7074, 0x76726a, 0x9c9488];
    let c = hex(cols[(r.next() * cols.len() as f32) as usize % cols.len()]);
    if bleached { mix(c, hex(0xbcb8b0), 0.24) } else { c }
}

pub fn pebble_heap_mesh(q: u8) -> Mesh {
    let mut mb = Mb::new();
    let mut r = Rng(4040 + q as u32);
    let start = mb.len();
    mb.ellipsoid_g(v(0.0, -0.02, 0.0), v(0.46, 0.06 + 0.02 * q as f32, 0.4), hex(0x6E6454), hex(0x9A8E7A), 10, 4);
    mb.displace(start, |p| {
        let a = p.z.atan2(p.x);
        let k = 1.0 + 0.14 * (3.0 * a + 0.5).sin() + 0.08 * (5.0 * a).cos();
        v(p.x * k, p.y.max(-0.04), p.z * k)
    });
    mb.renormal(start);
    let n = 12 + 12 * q as usize;
    let top = 0.08 + 0.055 * q as f32;
    for i in 0..n {
        let a = i as f32 * 2.399 + r.range(-0.2, 0.2);
        let d = 0.44 * ((i as f32 + 0.4) / n as f32).sqrt();
        let h = top * (1.0 - (d / 0.48).powi(2)).max(0.0);
        let s = r.range(0.055, 0.115) * (1.15 - 0.35 * d / 0.44);
        stone(&mut mb, v(a.cos() * d, h + s * 0.22, a.sin() * d * 0.9), s, r.range(0.0, TAU), pebble_colour(&mut r, false), &mut r);
    }
    mb.build()
}

pub const GRAVEL_BAR_H: f32 = 0.22;

pub fn gravel_bar_mesh(q: u8) -> Mesh {
    let mut mb = Mb::new();
    let mut r = Rng(5050 + q as u32);
    let start = mb.len();
    mb.ellipsoid_g(v(0.0, -0.03, 0.0), v(0.56, GRAVEL_BAR_H, 0.34), hex(0x6C6456), hex(0x9C9282), 10, 5);
    mb.displace(start, |p| {
        let a = p.z.atan2(p.x);
        let k = 1.0 + 0.1 * (2.0 * a + 0.8).sin() + 0.06 * (5.0 * a).cos();
        v(p.x * k, p.y.max(-0.04), p.z * k)
    });
    mb.renormal(start);
    let n = 10 + 10 * q as usize;
    for i in 0..n {
        let a = i as f32 * 2.399;
        let d = ((i as f32 + 0.4) / n as f32).sqrt();
        let (x, z) = (a.cos() * d * 0.52, a.sin() * d * 0.30);
        let h = (1.0 - (x / 0.58).powi(2) - (z / 0.35).powi(2)).max(0.0).sqrt();
        let s = r.range(0.06, 0.115) * (1.1 - 0.3 * d);
        stone(&mut mb, v(x, (h * GRAVEL_BAR_H - 0.035).max(0.0), z), s, r.range(0.0, TAU), pebble_colour(&mut r, true), &mut r);
    }
    mb.build()
}

pub fn mud_heap_mesh(variant: usize) -> Mesh {
    let mut mb = Mb::new();
    let mut r = Rng(6060 + variant as u32 * 919);
    let (wet, mud, pale) = (hex(0x362B22), hex(0x5C4B3C), hex(0x826E58));
    let start = mb.len();
    let seed = variant as f32 * 2.1;
    mb.ellipsoid_g(v(0.0, -0.02, 0.0), v(0.62 + 0.04 * (variant as f32 - 1.0), 0.055, 0.50), wet, mix(wet, mud, 0.35), 14, 4);
    mb.displace(start, move |p| {
        let a = p.z.atan2(p.x);
        let k = 1.0 + 0.14 * (3.0 * a + 0.7 + seed).sin() + 0.07 * (5.0 * a - 0.3 - seed).cos();
        v(p.x * k, p.y, p.z * k)
    });
    mb.renormal(start);
    let lobes = [
        (v(0.02 + 0.06 * seed.sin(), 0.02, -0.02), v(0.40, 0.20 + 0.03 * (variant % 2) as f32, 0.34), 0.4 + seed),
        (v(-0.20, 0.01, 0.14 * seed.cos()), v(0.28, 0.14, 0.24), 2.1 + seed),
        (v(0.22, 0.0, 0.12 - 0.08 * (variant as f32 - 1.0)), v(0.24, 0.12, 0.22), 4.0 + seed),
    ];
    for (c, rad, ph) in lobes {
        let s0 = mb.len();
        mb.ellipsoid_g(c, rad, wet, mix(mud, pale, 0.75), 12, 6);
        mb.displace(s0, move |p| {
            let q = p - c;
            let a = q.z.atan2(q.x);
            let k = 1.0 + 0.1 * (3.0 * a + ph + q.y * 5.0).sin() + 0.05 * (7.0 * a - ph).cos();
            v(c.x + q.x * k, (c.y + q.y * (1.0 - 0.18 * (q.x * 4.0 + ph).cos())).max(-0.04), c.z + q.z * k)
        });
        mb.renormal(s0);
    }
    for (p, yaw, len) in [(v(0.1, 0.17, -0.05), 0.7f32, 0.18f32), (v(-0.14, 0.11, 0.08), 2.2, 0.15)] {
        let d = v(yaw.cos(), -0.18, yaw.sin()) * len;
        mb.cyl(p - d * 0.5, p + d * 0.5, 0.015, 0.011, hex(0x523E2E), hex(0x6E5640), 4);
    }
    for (pos, sx, sy, sz) in [
        (v(-0.46, 0.03, -0.14), 0.11, 0.06, 0.085),
        (v(0.44, 0.025, -0.22), 0.085, 0.05, 0.075),
        (v(-0.22, 0.02, 0.42), 0.095, 0.05, 0.07),
    ] {
        let s0 = mb.len();
        mb.ellipsoid_g(pos, v(sx, sy, sz), wet, mud, 7, 4);
        mb.displace(s0, move |p| p + v(0.0, 0.01 * (p.x * 18.0 + p.z * 14.0).sin(), 0.0));
        mb.renormal(s0);
    }
    for _ in 0..3 {
        let a = r.range(0.0, TAU);
        let d = r.range(0.28, 0.52);
        stone(&mut mb, v(a.cos() * d, 0.02, a.sin() * d * 0.8), r.range(0.035, 0.055), r.range(0.0, TAU), pebble_colour(&mut r, false), &mut r);
    }
    mb.build()
}

pub fn river_mud_mesh() -> Mesh {
    let mut mb = Mb::new();
    let mut r = Rng(7070);
    let (deep, silt, clay, sand) = (hex(0x302923), hex(0x4E4338), hex(0x685A4B), hex(0x887660));
    let start = mb.len();
    mb.ellipsoid_g(v(0.0, -0.02, 0.0), v(0.62, 0.14, 0.44), deep, clay, 16, 6);
    mb.displace(start, |p| {
        let a = p.z.atan2(p.x);
        let k = 1.0 + 0.12 * (2.0 * a + 1.1).sin() + 0.06 * (5.0 * a).cos();
        let ripple = 0.016 * (p.x * 14.0 + (p.z * 5.0).sin() * 1.4).sin();
        v(p.x * k, (p.y * (1.0 + 0.25 * (p.x * 2.2).sin()) + ripple).max(-0.04), p.z * k)
    });
    mb.renormal(start);
    mb.paint(start, move |p, n, c| {
        let rim = (1.0 - (p.y / 0.13).clamp(0.0, 1.0)).powf(1.5);
        let streak = ((p.x * 11.0 + p.z * 4.0).sin() * 0.5 + 0.5) * 0.35;
        let base = mix(c, silt, streak);
        let c = mix(base, deep, rim * 0.5);
        mix(c, sand, ((n.y - 0.65) * 2.5).clamp(0.0, 0.35))
    });
    for i in 0..5 {
        let a = i as f32 * 2.399 + 0.4;
        let d = 0.14 + 0.28 * (i as f32 / 4.0);
        stone(&mut mb, v(a.cos() * d, 0.065 - d * 0.08, a.sin() * d * 0.72), r.range(0.045, 0.075), r.range(0.0, TAU), pebble_colour(&mut r, false), &mut r);
    }
    mb.cyl(v(-0.32, 0.08, 0.12), v(0.06, 0.11, 0.03), 0.018, 0.012, hex(0x4E3E30), hex(0x766450), 5);
    mb.cyl(v(0.14, 0.09, -0.16), v(0.38, 0.05, -0.05), 0.014, 0.009, hex(0x5A4838), hex(0x7E6B56), 4);
    mb.build()
}
