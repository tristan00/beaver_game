use super::meshgen::{hex, mix, Mb, Rng};
use super::{islands, structures};
use sim::buildings::BuildingKind;
use bevy::prelude::*;
use std::f32::consts::TAU;

use crate::palette::{self, pack};
use crate::seasonal::smooth as smooth01;
use super::meshgen::v;

pub fn gnaw_chips(mb: &mut Mb) {
    let (cut, bark) = (hex(0xf6dfb0), hex(0xc99c5e));
    for (p, r, s) in [
        (v(0.0, 0.0, 0.0), 0.0f32, 1.1f32),
        (v(0.22, 0.16, -0.08), 0.9, 1.0),
        (v(-0.18, 0.24, 0.10), 1.8, 0.95),
        (v(0.28, -0.06, 0.14), 2.6, 0.9),
        (v(-0.24, 0.04, -0.10), 1.3, 0.85),
    ] {
        mb.cuboid(p, v(0.10 * s, 0.036 * s, 0.068 * s), Quat::from_rotation_y(r) * Quat::from_rotation_x(r * 0.7), cut, bark);
    }
}

pub fn dig_clods(mb: &mut Mb) {
    let (a, b, c) = (hex(0x6b4f35), hex(0x9c805e), hex(0xb8afa6));
    for (p, col, s) in [
        (v(0.0, 0.0, 0.0), a, 0.11f32),
        (v(0.24, 0.18, -0.10), b, 0.095),
        (v(-0.22, 0.22, 0.08), a, 0.09),
        (v(0.14, -0.08, 0.18), c, 0.085),
        (v(-0.18, 0.04, -0.16), b, 0.08),
    ] {
        mb.ellipsoid_g(p, v(s, s * 0.78, s * 0.92), col, col, 6, 4);
    }
}

pub fn forage_bits(mb: &mut Mb) {
    let (leaf, light, berry) = (hex(0x65b84c), hex(0x9cd86a), hex(0xf05650));
    for (p, col, s) in [
        (v(0.0, 0.0, 0.0), leaf, 0.10f32),
        (v(0.22, 0.16, 0.06), berry, 0.085),
        (v(-0.20, 0.22, -0.06), light, 0.095),
        (v(0.10, 0.26, 0.14), berry, 0.075),
        (v(-0.14, 0.06, 0.16), leaf, 0.085),
    ] {
        mb.ellipsoid_g(p, v(s, s * 0.7, s * 0.9), col, col, 6, 4);
    }
}

pub fn wake(mb: &mut Mb) {
    let foam = hex(0xD8EEF2);
    for s in [-1.0f32, 1.0] {
        let n = 7;
        let pt = |k: f32, side: f32| {
            let along = k / n as f32;
            let centre = v(s * (0.42 + 0.85 * along), 0.0, -0.55 - 2.65 * along);
            let w = 0.044 * (1.0 - along) + 0.010;
            let out = v(s * 0.94, 0.0, 0.30).normalize();
            centre + out * w * side
        };
        for k in 0..n {
            let (a, b) = (k as f32, k as f32 + 1.0);
            mb.quad2([pt(a, -1.0), pt(a, 1.0), pt(b, 1.0), pt(b, -1.0)], foam);
        }
    }
    let n = 6;
    for k in 0..n {
        let ang = |i: f32| -0.92 + 1.84 * i / n as f32;
        let p = |i: f32, r: f32| v(ang(i).sin() * r, 0.0, ang(i).cos() * r + 0.08);
        let (a, b) = (k as f32, k as f32 + 1.0);
        mb.quad2([p(a, 0.38), p(a, 0.425), p(b, 0.425), p(b, 0.38)], foam);
    }
}

pub fn blob_shadow(mb: &mut Mb) {
    mb.disc(Vec3::ZERO, 0.42, 0.58, [0.0, 0.0, 0.0], 14);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Season(u8);

impl Season {
    pub const COUNT: usize = 24;
    pub fn all() -> impl Iterator<Item = Self> { (0..Self::COUNT as u8).map(Self) }
    pub fn at(phase: f32) -> Self { Self(((phase.rem_euclid(1.0) * Self::COUNT as f32).round() as usize % Self::COUNT) as u8) }
    pub fn index(self) -> usize { self.0 as usize }
    pub(super) fn phase(self) -> f32 { self.0 as f32 / Self::COUNT as f32 }
}

pub const STAGES: u8 = 6;
pub const DRY_STAGE: u8 = u8::MAX;

pub fn stage_of(progress: f32) -> u8 {
    if progress >= 1.0 { STAGES } else { ((progress.max(0.0) * STAGES as f32) as u8).min(STAGES - 1) }
}

pub(super) fn col(c: palette::Rgb) -> [f32; 3] { hex(pack(c)) }

pub(super) fn leaf_sprig(mb: &mut Mb, p: Vec3, seed: u32) {
    let mut r = Rng(seed * 31 + 7);
    for k in 0..3 {
        let a = k as f32 * 2.1 + r.range(-0.3, 0.3);
        let o = v(a.cos() * 0.06, r.range(-0.03, 0.05), a.sin() * 0.06);
        mb.ellipsoid_r(p + o, v(0.068, 0.018, 0.038), Quat::from_rotation_y(-a) * Quat::from_rotation_z(0.45), mix(col(palette::LEAF), hex(0xB89448), 0.35 + r.next() * 0.35));
    }
}

pub(super) fn stake(mb: &mut Mb, p: Vec3, h: f32, flag: bool) {
    let top = p + v(0.08, h, 0.04);
    stick_c(mb, p + v(0.0, -0.4, 0.0), top, 0.05, col(palette::PEELED));
    if flag {
        leaf_sprig(mb, top, (p.x * 13.0 + p.z * 7.0).abs() as u32);
    }
}

pub(super) fn site_markers(mb: &mut Mb, hx: f32, hz: f32, y: f32) {
    let corners = [v(-hx, y, -hz), v(hx, y, -hz), v(hx, y, hz), v(-hx, y, hz)];
    let mut r = Rng(97);
    for (i, c) in corners.iter().enumerate() {
        stake(mb, *c, 1.0, true);
        let n = corners[(i + 1) % 4];
        let segs = (((n - *c).length() / 0.7) as usize).max(2);
        for k in 0..segs {
            let (t0, t1) = ((k as f32 + 0.2) / segs as f32, (k as f32 + 0.8) / segs as f32);
            let j = v(r.range(-0.06, 0.06), 0.04, r.range(-0.06, 0.06));
            stick_c(mb, c.lerp(n, t0) + j, c.lerp(n, t1) - j, 0.035, col(palette::PEELED));
        }
    }
}

pub(super) fn stick(mb: &mut Mb, a: Vec3, b: Vec3, r: f32, k: f32) {
    let bark = mix(col(palette::BARK), col(palette::BARK_LIGHT), k);
    stick_c(mb, a, b, r, bark);
}

pub(super) fn stick_c(mb: &mut Mb, a: Vec3, b: Vec3, r: f32, c: [f32; 3]) {
    mb.log(a, b, r, c, mix(c, col(palette::CUT_WOOD), 0.45), 5);
}

pub(super) fn stick_pile(mb: &mut Mb, c: Vec3, yaw: f32, n: usize, seed: u32) {
    let mut r = Rng(seed);
    for i in 0..n {
        let layer = (i / 3) as f32;
        let a = yaw + r.range(-0.35, 0.35);
        let off = v(r.range(-0.3, 0.3), 0.1 + layer * 0.18, r.range(-0.25, 0.25));
        let (d, l) = (v(a.cos(), r.range(-0.05, 0.12), -a.sin()), r.range(0.9, 1.4));
        stick(mb, c + off - d * l * 0.5, c + off + d * l * 0.5, 0.075, r.next());
    }
}

pub(super) fn mud_lump(mb: &mut Mb, c: Vec3, s: f32) {
    mb.ellipsoid_g(c, v(0.55 * s, 0.26 * s, 0.45 * s), col(palette::MUD_DARK), hex(0x77573a), 8, 5);
}

pub(super) fn branch(mb: &mut Mb, a: Vec3, b: Vec3, r: f32, leaf: [f32; 3], seed: u32) {
    let mut rng = Rng(seed);
    stick(mb, a, b, r, rng.next());
    for k in 0..3 {
        let p = a.lerp(b, 0.45 + 0.22 * k as f32) + v(rng.range(-0.1, 0.1), 0.08, rng.range(-0.1, 0.1));
        let s = rng.range(0.18, 0.28);
        mb.ellipsoid_g(p, v(s, s * 0.6, s), mix(leaf, hex(pack(palette::INK)), 0.25), mix(leaf, col(palette::LEAF_LIGHT), 0.5), 7, 4);
    }
}

pub fn season_band(phase: f32) -> u8 {
    if crate::seasonal::snow(phase) > 0.35 { 2 } else if crate::seasonal::autumn(phase) > 0.35 { 1 } else { 0 }
}

pub(super) fn leaf_palette(season: u8) -> ([f32; 3], [f32; 3]) {
    match season {
        1 => (col(palette::AUTUMN_RUST), hex(0xE0B44E)),
        2 => (hex(0x6E7866), hex(0xB8C6CC)),
        _ => (col(palette::LEAF), col(palette::LEAF_LIGHT)),
    }
}

pub(super) fn snow_cap(mb: &mut Mb, from: usize) {
    let snow = hex(0xDCE8EE);
    mb.paint(from, |p, n, c| {
        if p.y > 0.08 && n.y > 0.56 {
            let drift = 0.76 + 0.24 * (p.x * 4.5 + p.z * 3.7).sin();
            mix(c, snow, smooth01(0.56, 0.90, n.y) * 0.62 * drift)
        } else {
            c
        }
    });
}

pub fn footing_of(kind: BuildingKind) -> Option<structures::Footing> {
    use structures::Footing::*;
    let row = kind.row();
    let (x, z) = row.footing_size;
    Some(match row.footing.as_deref()? {
        "mound" => Mound(x, z),
        "piles" => Piles(x, z),
        f => panic!("building {}: no footing {f}", kind.key()),
    })
}

pub fn struct_mesh(kind: BuildingKind, stage: u8, look_bits: u8, far: bool) -> Mesh {
    let mut mb = Mb::new();
    let dry = stage == DRY_STAGE;
    let f = if dry { 1.0 } else { stage.min(STAGES) as f32 / STAGES as f32 };
    let season = look_bits & 3;
    let fill = if stage == STAGES { ((look_bits >> 2) & 3).min(2) } else if dry { 1 } else { 0 };
    let fill2 = if stage == STAGES { ((look_bits >> 4) & 3).min(2) } else { 0 };
    match kind.row().model.as_str() {
        "lodge" => lodge(&mut mb, f, season, far),
        "cache_island" => islands::cache_island(&mut mb, f, fill, fill2, far),
        "feed_pile" => islands::feed_pile(&mut mb, f, fill, season, far),
        "stone_cache" => islands::stone_cache(&mut mb, f, fill, far),
        "haul_island" => islands::haul_island(&mut mb, f, far),
        "watch_mound" => islands::watch_mound(&mut mb, f, far),
        "seedbed" => islands::seedbed(&mut mb, f, season, far),
        "raft_landing" => structures::raft_landing(&mut mb, f, fill, fill2, season, far),
        m => panic!("building {}: no model {m}", kind.key()),
    }
    if let Some(fo) = footing_of(kind) {
        let (hx, hz) = match fo {
            structures::Footing::Mound(x, z) | structures::Footing::Piles(x, z) => (x, z),
        };
        if dry {
            structures::decay(&mut mb, hx, hz, far);
        }
        structures::footing(&mut mb, fo, dry, far);
        if dry {
            mb.weather(col(palette::DECAY), 0.15);
        }
    }
    if season == 2 {
        snow_cap(&mut mb, 0);
    }
    mb.build()
}

pub fn reinforcement_mesh(kind: BuildingKind) -> Mesh {
    let mut mb = Mb::new();
    let (dark, light) = (col(palette::MUD_DARK), col(palette::DAM_MUD));
    let stone = (hex(0x77777c), hex(0xb7b5b2));
    match footing_of(kind).unwrap_or(structures::Footing::Piles(2.5, 1.4)) {
        structures::Footing::Mound(rx, rz) => {
            let mut r = Rng(55);
            for k in 0..16 {
                let angle = k as f32 * TAU / 16.0 + r.range(-0.14, 0.14);
                let out = r.range(0.02, 0.18);
                let p = v(angle.cos() * (rx + out), 0.06 + r.range(-0.02, 0.04), angle.sin() * (rz + out));
                let s = r.range(0.78, 1.24);
                if k % 3 == 0 {
                    mb.ellipsoid_g(p, v(0.4, 0.28, 0.34) * s, stone.0, stone.1, 7, 4);
                } else {
                    mb.ellipsoid_r(p, v(0.54, 0.29, 0.38) * s, Quat::from_rotation_y(-angle + r.range(-0.3, 0.3)), if k % 2 == 0 { dark } else { light });
                }
            }
        }
        structures::Footing::Piles(x, z) => {
            let mut r = Rng(55);
            for a in [-1.0, 1.0] {
                for b in [-1.0, 1.0] {
                    let c = v(a * x, 0.0, b * z);
                    mb.ellipsoid_g(c + v(0.0, -0.1, 0.0), v(0.6, 0.45, 0.6), dark, light, 9, 5);
                    for _ in 0..3 {
                        let o = v(r.range(-0.45, 0.45), r.range(-0.05, 0.15), r.range(-0.45, 0.45));
                        let s = r.range(0.14, 0.24);
                        mb.ellipsoid_g(c + o, v(s * 1.2, s * 0.8, s), stone.0, stone.1, 7, 4);
                    }
                }
            }
        }
    }
    mb.build()
}

pub fn pebble_facing_mesh(kind: BuildingKind) -> Mesh {
    let mut mb = Mb::new();
    let (dark, light) = (hex(0x6e6e74), hex(0xc2c0bc));
    let mut r = Rng(77);
    let (rx, rz, n) = match footing_of(kind).unwrap_or(structures::Footing::Piles(2.5, 1.4)) {
        structures::Footing::Mound(x, z) => (x + 0.42, z + 0.42, 22),
        structures::Footing::Piles(x, z) => (x + 0.55, z + 0.55, 20),
    };
    for k in 0..n {
        let a = k as f32 * TAU / n as f32 + r.range(-0.05, 0.05);
        let p = v(a.cos() * rx, 0.02, a.sin() * rz);
        let s = r.range(0.28, 0.4);
        mb.ellipsoid_r(p, v(s * 1.3, s * 0.75, s), Quat::from_rotation_y(-a + r.range(-0.3, 0.3)), mix(dark, light, r.next()));
    }
    mb.build()
}

fn lodge(mb: &mut Mb, f: f32, season: u8, far: bool) {
    let (rad, hgt) = (3.3f32, 3.0f32);
    let done = f >= 1.0;
    let built = if done { 1.0 } else { 0.22 + 0.7 * f };
    let shape = |t: f32| rad * (1.0 - t.powf(1.5)).max(0.0).powf(0.75);
    let n = if far { 6 } else { 9 };
    let top_t = built.min(0.97);
    let mut prof: Vec<(f32, f32)> = (0..=n).map(|k| {
        let t = top_t * k as f32 / n as f32;
        (shape(t), hgt * t)
    }).collect();
    if done {
        prof.push((0.0, hgt * 0.99));
    }
    let start = mb.len();
    mb.lathe(Mat4::IDENTITY, &prof, if far { 10 } else { 20 }, col(palette::MUD_DARK), col(palette::DAM_MUD), true);
    if !done {
        let y = hgt * top_t;
        mb.lathe(Mat4::from_translation(v(0.0, y - 0.04, 0.0)), &[(shape(top_t) * 0.92, 0.0), (0.0, -0.3)], if far { 10 } else { 18 }, hex(0x24170e), hex(0x24170e), false);
    }
    let wob = |p: Vec3| {
        let a = p.z.atan2(p.x);
        let k = 1.0 + 0.06 * (3.0 * a + 1.3 + p.y * 0.8).sin() + 0.04 * (7.0 * a + p.y * 2.1).sin();
        v(p.x * k, p.y * (1.0 + 0.03 * (5.0 * a).sin()), p.z * k)
    };
    mb.displace(start, wob);
    mb.renormal(start);
    let surface = |t: f32, a: f32| wob(v(shape(t) * a.cos(), hgt * t, shape(t) * a.sin()));
    let mut r = Rng(1234);
    let count = ((if far { 28.0 } else { 140.0 }) * built) as usize;
    for i in 0..count {
        let t = r.range(0.02, (top_t - 0.04).max(0.05));
        let a = r.range(0.0, TAU);
        let p = surface(t, a);
        let down = (surface((t - 0.05).max(0.0), a) - surface((t + 0.05).min(0.99), a)).normalize_or_zero();
        let around = v(-a.sin(), 0.0, a.cos());
        let out = around.cross(down).normalize_or_zero();
        let out = if out.dot(v(p.x, 0.0, p.z)) < 0.0 { -out } else { out };
        let phi = if i % 2 == 0 { r.range(0.35, 1.2) } else { -r.range(0.35, 1.2) };
        let dir = (down * phi.cos() + around * phi.sin()).normalize();
        let l = r.range(1.0, 1.9);
        let rr = r.range(0.06, 0.095);
        let c = p + out * rr * 0.7;
        let k = r.next();
        if k < 0.14 {
            stick_c(mb, c - dir * l * 0.5, c + dir * l * 0.5, rr, mix(col(palette::PEELED), col(palette::BARK_LIGHT), 0.3));
        } else {
            stick(mb, c - dir * l * 0.5, c + dir * l * 0.5, rr, k);
        }
    }
    if done {
        let mut m = Rng(4321);
        mb.disc(v(0.0, hgt * 0.99, 0.0), 0.52, 0.52, hex(0x281B12), if far { 8 } else { 12 });
        if !far {
            for _ in 0..16 {
                let (t, a) = (m.range(0.05, 0.7), m.range(0.0, TAU));
                let p = surface(t, a);
                let up = (p - v(0.0, p.y * 0.3, 0.0)).normalize_or_zero();
                let s = m.range(0.4, 0.65);
                mb.ellipsoid_r(p, v(s, 0.06, s * 0.8), Quat::from_rotation_arc(Vec3::Y, up), mix(col(palette::MUD_DARK), col(palette::DAM_MUD), 0.4 + 0.4 * m.next()));
            }
        }
        for k in 0..(if far { 4 } else { 7 }) {
            let a = k as f32 * TAU / (if far { 4.0 } else { 7.0 }) + m.range(-0.2, 0.2);
            let base = v(a.cos() * 0.42, hgt * 0.9, a.sin() * 0.42);
            stick_c(mb, base, base + v(a.cos() * 0.28, m.range(0.55, 0.85), a.sin() * 0.28), 0.065, col(palette::BARK_DARK));
        }
        if !far {
            let (la, lb) = leaf_palette(season);
            for _ in 0..5 {
                let (t, a) = (m.range(0.15, 0.55), m.range(0.0, TAU));
                let s = m.range(0.3, 0.5);
                mb.ellipsoid_g(surface(t, a), v(s, s * 0.35, s), la, lb, 7, 4);
            }
        }
    } else if !far {
        site_markers(mb, rad + 1.3, rad + 1.3, 0.0);
        stick_pile(mb, v(-3.2, 0.0, 3.9), 0.8, 9, 17);
        mud_lump(mb, v(3.9, 0.15, 2.9), 1.4);
        mud_lump(mb, v(-4.2, 0.1, -1.2), 1.1);
    }
}

pub fn load_mesh(good: sim::buildings::Good) -> Mesh {
    let mut mb = Mb::new();
    match good.row().model.as_str() {
        "sticks" => {
            for (i, dy) in [-0.03f32, 0.03, 0.09].iter().enumerate() {
                let k = i as f32 - 1.0;
                stick(&mut mb, v(-0.52, -0.02 + dy, 0.06 + k * 0.045), v(0.52, 0.01 + dy, 0.06 - k * 0.055), 0.032, 0.3 + 0.3 * i as f32);
            }
            mb.ellipsoid(v(0.46, 0.08, 0.03), v(0.085, 0.025, 0.05), col(palette::LEAF_LIGHT));
            mb.ellipsoid(v(-0.46, 0.08, 0.09), v(0.085, 0.025, 0.05), col(palette::LEAF));
        }
        "mud" => {
            mb.ellipsoid_g(v(0.0, -0.02, 0.02), v(0.2, 0.15, 0.17), col(palette::MUD_DARK), hex(0x80603f), 8, 5);
        }
        "pebbles" => {
            mb.ellipsoid_g(v(0.0, -0.02, 0.02), v(0.18, 0.13, 0.15), hex(0x66666b), hex(0xb5b3ae), 7, 5);
        }
        "food" => {
            let (stem, bark) = (hex(0x52742C), col(palette::BARK));
            let (la, lb) = (col(palette::LEAF), col(palette::LEAF_LIGHT));
            let (berry, bloom) = (hex(0xD84C68), hex(0xF294A8));
            stick_c(&mut mb, v(-0.30, -0.02, 0.05), v(0.28, 0.05, 0.08), 0.020, bark);
            stick_c(&mut mb, v(-0.26, 0.03, 0.08), v(0.30, -0.01, 0.05), 0.017, stem);
            for (pos, rot, sc, hi) in [
                (v(-0.24, 0.03, 0.09), Quat::from_euler(EulerRot::YXZ, 0.55, 0.25, 0.35), v(0.09, 0.022, 0.052), 0.15f32),
                (v(-0.12, 0.07, 0.08), Quat::from_euler(EulerRot::YXZ, -0.40, -0.15, 0.25), v(0.085, 0.020, 0.048), 0.55),
                (v(0.06, 0.07, 0.10), Quat::from_euler(EulerRot::YXZ, 0.35, -0.22, -0.20), v(0.095, 0.022, 0.052), 0.80),
                (v(0.22, 0.04, 0.08), Quat::from_euler(EulerRot::YXZ, -0.55, 0.20, -0.35), v(0.088, 0.020, 0.046), 0.35),
                (v(0.15, -0.02, 0.09), Quat::from_euler(EulerRot::YXZ, 0.25, 0.35, -0.25), v(0.075, 0.018, 0.042), 0.65),
                (v(-0.18, -0.03, 0.07), Quat::from_euler(EulerRot::YXZ, -0.30, 0.30, 0.25), v(0.075, 0.018, 0.042), 0.25),
            ] {
                mb.ellipsoid_r(pos, sc, rot, mix(la, lb, hi));
            }
            for (pos, rad, c) in [
                (v(-0.26, 0.06, 0.10), 0.032f32, berry),
                (v(0.24, 0.07, 0.09), 0.034, berry),
                (v(0.02, 0.09, 0.11), 0.028, bloom),
            ] {
                mb.ellipsoid_g(pos, Vec3::splat(rad), mix(c, hex(0x6E1E32), 0.35), c, 6, 4);
            }
        }
        m => panic!("good {}: no model {m}", good.key()),
    }
    mb.build()
}

pub fn paw_load_mesh(good: sim::buildings::Good) -> Mesh {
    let mut mb = Mb::new();
    match good.row().model.as_str() {
        "sticks" => {
            for k in 0..3 {
                let y = k as f32 * 0.07 - 0.07;
                stick(&mut mb, v(-0.45, y, 0.0), v(0.45, y + 0.03, 0.02 * k as f32), 0.04, 0.3 * k as f32);
            }
        }
        "mud" => {
            let s0 = mb.len();
            mb.ellipsoid_g(v(0.0, 0.0, 0.0), v(0.26, 0.21, 0.22), col(palette::MUD_WET), col(palette::DAM_MUD), 10, 6);
            mb.displace(s0, |p| p * (1.0 + 0.09 * (p.x * 16.0).sin() * (p.z * 14.0).cos() + 0.06 * (p.y * 19.0).sin()));
            mb.renormal(s0);
            mb.ellipsoid(v(0.09, 0.11, 0.06), v(0.09, 0.06, 0.075), hex(0x5e452e));
        }
        "pebbles" => {
            let mut r = Rng(831);
            for (pos, rad, yaw) in [
                (v(0.0, -0.02, 0.0), v(0.16, 0.11, 0.13), 0.3f32),
                (v(-0.12, 0.06, 0.04), v(0.12, 0.09, 0.10), 1.4),
                (v(0.11, 0.07, -0.02), v(0.13, 0.085, 0.11), 2.5),
                (v(0.01, 0.12, 0.04), v(0.10, 0.075, 0.09), 0.9),
            ] {
                let c = super::rocks::pebble_colour(&mut r, false);
                mb.ellipsoid_m(Mat4::from_rotation_translation(Quat::from_rotation_y(yaw), pos) * Mat4::from_scale(rad), 7, 4, mix(c, hex(0x2E2A26), 0.3), c);
            }
        }
        "food" => {
            let (stem, bark) = (hex(0x4F722A), col(palette::BARK));
            let (la, lb) = (col(palette::LEAF), col(palette::LEAF_LIGHT));
            let (berry, bloom, cream) = (hex(0xD84866), hex(0xEE8CA0), hex(0xECE4B4));
            for (a, b, rad, c) in [
                (v(-0.28, -0.07, -0.03), v(0.27, 0.08, 0.06), 0.024f32, bark),
                (v(-0.24, 0.04, 0.05), v(0.26, -0.04, -0.02), 0.021, stem),
                (v(-0.16, -0.10, 0.04), v(0.18, 0.15, 0.11), 0.019, stem),
                (v(0.15, -0.09, 0.03), v(-0.18, 0.16, 0.09), 0.019, bark),
                (v(-0.04, -0.11, -0.01), v(0.05, 0.19, 0.08), 0.018, stem),
            ] {
                stick_c(&mut mb, a, b, rad, c);
            }
            for (pos, sc, rot, k) in [
                (v(-0.22, 0.05, 0.08), v(0.105, 0.028, 0.062), Quat::from_euler(EulerRot::YXZ, 0.55, 0.28, 0.42), 0.25f32),
                (v(0.23, 0.07, 0.07), v(0.105, 0.028, 0.060), Quat::from_euler(EulerRot::YXZ, -0.52, 0.22, -0.38), 0.65),
                (v(-0.14, 0.14, 0.09), v(0.095, 0.026, 0.055), Quat::from_euler(EulerRot::YXZ, 0.32, -0.34, 0.30), 0.82),
                (v(0.14, 0.15, 0.09), v(0.095, 0.026, 0.055), Quat::from_euler(EulerRot::YXZ, -0.36, -0.30, -0.28), 0.45),
                (v(0.0, 0.16, 0.11), v(0.090, 0.025, 0.054), Quat::from_euler(EulerRot::YXZ, 0.10, -0.45, 0.08), 0.90),
                (v(-0.18, -0.04, 0.10), v(0.085, 0.024, 0.050), Quat::from_euler(EulerRot::YXZ, 0.70, 0.35, 0.22), 0.15),
                (v(0.17, -0.03, 0.09), v(0.085, 0.024, 0.050), Quat::from_euler(EulerRot::YXZ, -0.68, 0.32, -0.20), 0.55),
                (v(0.01, 0.04, 0.12), v(0.095, 0.028, 0.058), Quat::from_euler(EulerRot::YXZ, -0.15, 0.18, 0.12), 0.40),
            ] {
                mb.ellipsoid_r(pos, sc, rot, mix(la, lb, k));
            }
            for (pos, rad, c) in [
                (v(-0.16, 0.17, 0.11), 0.040f32, berry),
                (v(-0.11, 0.13, 0.13), 0.032, bloom),
                (v(0.16, 0.16, 0.11), 0.038, berry),
                (v(0.04, 0.20, 0.10), 0.036, cream),
                (v(-0.02, 0.09, 0.14), 0.034, berry),
            ] {
                mb.ellipsoid_g(pos, Vec3::splat(rad), mix(c, hex(0x6C1E30), 0.35), c, 6, 4);
            }
        }
        m => panic!("good {}: no model {m}", good.key()),
    }
    mb.build()
}

pub fn heap_mesh(good: sim::buildings::Good) -> Mesh {
    let mut mb = Mb::new();
    match good.row().model.as_str() {
        "sticks" => stick_pile(&mut mb, v(0.0, 0.0, 0.0), 0.4, 7, 11),
        "mud" => {
            for (x, z, r, h) in [(0.0f32, 0.0f32, 0.42f32, 0.2f32), (0.3, 0.22, 0.25, 0.14), (-0.28, 0.18, 0.22, 0.12)] {
                mb.ellipsoid_g(v(x, 0.0, z), v(r, h, r * 0.85), col(palette::MUD_DARK), hex(0x80603f), 9, 5);
            }
        }
        "pebbles" => {
            let mut r = Rng(649);
            for (k, (x, z)) in [(0.0f32, 0.0f32), (0.22, 0.12), (-0.2, 0.15), (0.05, -0.22), (-0.15, -0.12), (0.18, -0.12), (-0.06, 0.2)].into_iter().enumerate() {
                let rad = 0.13 + 0.03 * (k % 2) as f32;
                let c = super::rocks::pebble_colour(&mut r, false);
                mb.ellipsoid_m(Mat4::from_rotation_translation(Quat::from_rotation_y(r.range(0.0, TAU)), v(x, rad * 0.55, z)) * Mat4::from_scale(v(rad * 1.15, rad * 0.7, rad * 0.9)), 7, 4, mix(c, hex(0x2E2A26), 0.32), c);
            }
        }
        "food" => {
            let mut r = Rng(77);
            for k in 0..5 {
                let a = k as f32 * 0.62 + r.range(-0.35, 0.35);
                let len = r.range(0.28, 0.42);
                let (dx, dz) = (len * a.cos(), len * a.sin());
                let (ox, oz) = (r.range(-0.1, 0.1), r.range(-0.1, 0.1));
                let y = 0.04 + 0.032 * k as f32;
                let c = mix(col(palette::BARK_DARK), col(palette::BARK), r.next());
                stick_c(&mut mb, v(ox - dx, y, oz - dz), v(ox + dx, y + r.range(-0.02, 0.05), oz + dz), r.range(0.024, 0.034), c);
            }
            let dark = mix(col(palette::LEAF), col(palette::BARK_DARK), 0.28);
            for (x, z, y, k) in [(0.02f32, 0.01f32, 0.17f32, 1.0f32), (0.16, 0.06, 0.12, 0.78), (-0.15, 0.09, 0.11, 0.82), (0.04, -0.14, 0.11, 0.74), (-0.07, -0.06, 0.22, 0.62), (0.11, -0.08, 0.16, 0.58)] {
                mb.ellipsoid_g(v(x, y, z), v(0.17 * k, 0.095 * k, 0.14 * k), dark, col(palette::LEAF_LIGHT), 7, 5);
            }
        }
        m => panic!("good {}: no model {m}", good.key()),
    }
    mb.build()
}
