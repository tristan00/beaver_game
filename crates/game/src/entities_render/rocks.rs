use super::meshgen::{hex, mix, v, Mb, Rng};
use bevy::prelude::*;
use std::f32::consts::TAU;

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

pub(super) fn pebble_colour(r: &mut Rng, bleached: bool) -> [f32; 3] {
    let cols = [0x827e76, 0x968b7c, 0x7c6858, 0xa8a298, 0x6c7074, 0x76726a, 0x9c9488];
    let c = hex(cols[(r.next() * cols.len() as f32) as usize % cols.len()]);
    if bleached { mix(c, hex(0xbcb8b0), 0.24) } else { c }
}
