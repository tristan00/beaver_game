use super::meshgen::{build_mesh, hex, mix, v, Mb};
use super::sim_view::cell_xz;
use super::wolf::{ax, coat as base_coat, ease_toward, gait_mix, ground_pt, lerp_t, quadruped_feet, quadruped_legs, terrain_slope, GaitTable, WolfTrack};
use super::Models;
use crate::flow::height_at_world;
use crate::seasonal::smooth as smooth01;
use crate::state::Sim;
use bevy::prelude::*;
use sim::fauna::Species;
use sim::wildlife::{Doing, Kind};
use std::f32::consts::{PI, TAU};

const D_NECK: Vec3 = Vec3::new(0.0, 0.95, 0.5);
const D_HEAD: Vec3 = Vec3::new(0.0, 0.52, 0.28);
const D_EAR: Vec3 = Vec3::new(0.06, 0.1, 0.0);
const D_TAIL: Vec3 = Vec3::new(0.0, 0.98, -0.63);
const D_LEGS: [Vec3; 4] = [Vec3::new(-0.11, 0.86, 0.42), Vec3::new(0.11, 0.86, 0.42), Vec3::new(-0.11, 0.9, -0.48), Vec3::new(0.11, 0.9, -0.48)];
const D_FRONT: (f32, f32) = (0.38, 0.52);
const D_HIND: (f32, f32) = (0.42, 0.54);
const D_CENTRE: Vec3 = Vec3::new(0.0, 0.92, 0.0);

const R_HEAD: Vec3 = Vec3::new(0.0, 0.5, 0.3);
const R_EAR: Vec3 = Vec3::new(0.05, 0.15, 0.02);
const R_HIND: [Vec3; 2] = [Vec3::new(-0.15, 0.26, -0.22), Vec3::new(0.15, 0.26, -0.22)];
const R_FRONT: [Vec3; 2] = [Vec3::new(-0.08, 0.24, 0.22), Vec3::new(0.08, 0.24, 0.22)];
const R_CENTRE: Vec3 = Vec3::new(0.0, 0.33, 0.0);

const B_HEAD: Vec3 = Vec3::new(0.0, 0.62, 0.24);
const B_TAIL: Vec3 = Vec3::new(0.0, 0.48, -0.28);
const B_WINGS: [Vec3; 2] = [Vec3::new(-0.17, 0.56, 0.06), Vec3::new(0.17, 0.56, 0.06)];
const B_LEGS: [Vec3; 2] = [Vec3::new(-0.07, 0.3, 0.02), Vec3::new(0.07, 0.3, 0.02)];
const FLY_HEIGHT: f32 = 2.4;

#[derive(Resource, Default)]
pub struct WildlifeDrawn(pub std::collections::HashMap<u32, Vec3>);

pub struct WildlifePlugin;

impl Plugin for WildlifePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WildlifeDrawn>()
            .add_systems(Startup, init_meshes)
            .add_systems(Update, drive);
    }
}

struct CervidSet {
    body: Handle<Mesh>,
    neck: Handle<Mesh>,
    head: [Handle<Mesh>; 2],
    ear: Handle<Mesh>,
    tail: Handle<Mesh>,
    upper: [Handle<Mesh>; 2],
    lower: [Handle<Mesh>; 2],
}

struct HareSet {
    body: Handle<Mesh>,
    head: Handle<Mesh>,
    ear: Handle<Mesh>,
    hind: Handle<Mesh>,
    foot: Handle<Mesh>,
    front: Handle<Mesh>,
}

struct BirdSet {
    body: Handle<Mesh>,
    head: Handle<Mesh>,
    tail: Handle<Mesh>,
    wing: [Handle<Mesh>; 2],
}

#[derive(Resource)]
pub(super) struct WildMeshes {
    cervids: [CervidSet; 4],
    hares: [HareSet; 5],
    birds: [BirdSet; 6],
    bird_leg: Handle<Mesh>,
}

#[derive(Component)]
pub(super) struct Beast {
    kind: Kind,
    size: f32,
    parts: [Entity; 14],
    phase: f32,
    moving: f32,
    gait: Vec3,
    speed: f32,
    last: Option<Vec2>,
    alt: f32,
    flap: f32,
    feed: f32,
    rest: f32,
    down: f32,
    bank: f32,
    last_yaw: f32,
    seed: f32,
    winter_coat: bool,
    posed: bool,
}

#[derive(Component)]
pub(super) struct Wild(u32);

#[derive(Component)]
pub(super) struct Carcass(u64);

fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    ((x ^ (x >> 12)) & 0xFFFF) as f32 / 65535.0
}

fn coat(p: Vec3, n: Vec3, top: [f32; 3], side: [f32; 3], under: [f32; 3]) -> [f32; 3] {
    base_coat(p, n, top, side, under, (53.0, 47.0, 43.0), 0.04)
}

#[derive(Clone, Copy)]
struct CervidLook { top: u32, side: u32, under: u32, leg: u32, moose: bool, red: bool, roe: bool }

fn cervid_look(i: usize) -> CervidLook {
    match i {
        1 => CervidLook { top: 0x8d633e, side: 0xc28f5e, under: 0xeee6d8, leg: 0xc69e72, moose: false, red: false, roe: true },
        2 => CervidLook { top: 0x6b3f28, side: 0x9c6142, under: 0xe0d2be, leg: 0x9e7052, moose: false, red: true, roe: false },
        3 => CervidLook { top: 0x382e28, side: 0x55483f, under: 0x76685d, leg: 0x6a5f56, moose: true, red: false, roe: false },
        _ => CervidLook { top: 0x7a5233, side: 0xa2724a, under: 0xe9e1d3, leg: 0xb08a64, moose: false, red: false, roe: false },
    }
}

fn cervid_coat(l: CervidLook, p: Vec3, n: Vec3) -> [f32; 3] { coat(p, n, hex(l.top), hex(l.side), hex(l.under)) }

fn deer_body(mb: &mut Mb, l: CervidLook) {
    let start = mb.len();
    let h = if l.moose { 1.15 } else { 1.0 };
    let w = if l.moose { 1.24 } else { 1.0 };
    mb.loft(&[
        (v(0.0, 0.95, -0.67), 0.02, 0.02), (v(0.0, 0.95, -0.63), 0.1 * w, 0.12), (v(0.0, 0.95, -0.53), 0.15 * w, 0.19),
        (v(0.0, 0.93, -0.36), 0.165 * w, 0.21), (v(0.0, 0.9, -0.15), 0.165 * w, 0.215), (v(0.0, 0.92, 0.1), 0.175 * w, 0.23 * h),
        (v(0.0, 0.96 * h, 0.32), 0.165 * w, 0.235 * h), (v(0.0, 0.99 * h, 0.48), 0.14 * w, 0.20 * h), (v(0.0, 1.02 * h, 0.58), 0.085 * w, 0.12),
        (v(0.0, 1.03 * h, 0.62), 0.02, 0.02),
    ], 16, [0.0; 3]);
    mb.paint(start, |p, n, _| if !l.moose && p.z < -0.56 && n.z < -0.3 && p.y < 1.0 { hex(l.under) } else { cervid_coat(l, p, n) });
}

fn deer_neck(mb: &mut Mb, l: CervidLook) {
    let (up, start) = (D_HEAD, mb.len());
    let thick = if l.moose { 1.38 } else if l.red { 1.18 } else { 1.0 };
    mb.loft(&[(v(0.0, -0.08, -0.1), 0.03, 0.03), (v(0.0, -0.04, -0.05), 0.11 * thick, 0.16 * thick), (up * 0.3, 0.09 * thick, 0.12 * thick), (up * 0.7, 0.075 * thick, 0.095 * thick), (up * 1.0, 0.07 * thick, 0.085 * thick), (up * 1.08, 0.03, 0.03)], 12, [0.0; 3]);
    if l.moose {
        mb.ellipsoid(v(0.0, 0.22, 0.24), v(0.045, 0.11, 0.055), hex(l.top));
    }
    mb.paint(start, |p, n, _| {
        let throat = if l.moose { 0.0 } else { smooth01(0.32, 0.65, n.z) * smooth01(0.18, 0.42, p.y) };
        mix(cervid_coat(l, p, n), hex(l.under), throat)
    });
}

fn deer_head(mb: &mut Mb, l: CervidLook, antlers: bool) {
    let (brown, dark, pale, start) = (hex(l.side), hex(l.top), hex(l.under), mb.len());
    if l.moose {
        mb.ellipsoid_g(v(0.0, 0.04, 0.04), v(0.105, 0.105, 0.13), brown, brown, 12, 8);
        mb.loft(&[(v(0.0, 0.05, 0.04), 0.03, 0.03), (v(0.0, 0.03, 0.11), 0.095, 0.095), (v(0.0, -0.02, 0.24), 0.085, 0.092), (v(0.0, -0.06, 0.36), 0.082, 0.088), (v(0.0, -0.08, 0.41), 0.04, 0.04)], 10, brown);
    } else {
        mb.ellipsoid_g(v(0.0, 0.04, 0.04), v(0.085, 0.09, 0.11), brown, brown, 12, 8);
        mb.loft(&[(v(0.0, 0.05, 0.04), 0.03, 0.03), (v(0.0, 0.04, 0.09), 0.075, 0.075), (v(0.0, 0.0, 0.2), 0.055, 0.055), (v(0.0, -0.03, 0.28), 0.045, 0.042), (v(0.0, -0.035, 0.31), 0.02, 0.02)], 10, brown);
    }
    mb.paint(start, |p, n, c| {
        let base = mix(c, cervid_coat(l, p, n), 0.4);
        if l.moose { return base; }
        let chin = smooth01(-0.15, -0.45, n.y) * smooth01(0.06, 0.14, p.z);
        let ring = smooth01(0.22, 0.27, p.z) * (1.0 - smooth01(0.285, 0.305, p.z)) * 0.72;
        mix(base, pale, chin.max(ring))
    });
    let nose_p = if l.moose { v(0.0, -0.07, 0.40) } else { v(0.0, -0.022, 0.305) };
    mb.ellipsoid(nose_p, if l.moose { v(0.055, 0.042, 0.032) } else { v(0.034, 0.026, 0.02) }, hex(0x161210));
    for s in [-1.0f32, 1.0] {
        let ex = if l.moose { 0.085 * s } else { 0.07 * s };
        mb.ellipsoid(v(ex, 0.06, 0.08), v(0.022, 0.022, 0.025), hex(0x120e0c));
        mb.ellipsoid(v(ex + 0.002 * s, 0.067, 0.09), v(0.006, 0.006, 0.006), hex(0xffffff));
    }
    if antlers {
        let bone = hex(0xcbb894);
        for s in [-1.0f32, 1.0] {
            if l.moose {
                let (p0, p1) = (v(0.06 * s, 0.12, 0.01), v(0.24 * s, 0.22, -0.02));
                mb.cyl(p0, p1, 0.028, 0.024, dark, bone, 6);
                mb.ellipsoid_r(v(0.36 * s, 0.29, 0.01), v(0.18, 0.026, 0.13), Quat::from_rotation_z(0.32 * s) * Quat::from_rotation_y(-0.18 * s), bone);
                for k in 0..5 {
                    let t = k as f32 / 4.0 - 0.5;
                    let a = v((0.36 + 0.12 * t.abs()) * s, 0.30, t * 0.22);
                    mb.cyl(a, a + v(0.09 * s, 0.11, t * 0.08), 0.014, 0.004, bone, bone, 4);
                }
            } else {
                let sc = if l.red { 1.28 } else if l.roe { 0.62 } else { 1.0 };
                let (p0, p1, p2, p3) = (v(0.045 * s, 0.11, 0.02), v(0.13 * s * sc, 0.11 + 0.11 * sc, -0.04 * sc), v(0.17 * s * sc, 0.11 + 0.21 * sc, 0.04 * sc), v(0.12 * s * sc, 0.11 + 0.27 * sc, 0.16 * sc));
                mb.cyl(p0, p1, 0.02 * sc.sqrt(), 0.017 * sc.sqrt(), dark, bone, 5);
                mb.cyl(p1, p2, 0.017 * sc.sqrt(), 0.014 * sc.sqrt(), bone, bone, 5);
                mb.cyl(p2, p3, 0.014 * sc.sqrt(), 0.006, bone, bone, 5);
                for (a, b) in [(p1.lerp(p2, 0.2), v(0.1 * s * sc, 0.11 + 0.27 * sc, -0.02 * sc)), (p2.lerp(p3, 0.2), v(0.15 * s * sc, 0.11 + 0.36 * sc, 0.06 * sc)), (p0.lerp(p1, 0.35), v(0.06 * s * sc, 0.11 + 0.09 * sc, 0.1 * sc))] {
                    mb.cyl(a, b, 0.011, 0.004, bone, bone, 4);
                }
            }
        }
    }
}

fn deer_ear(mb: &mut Mb, l: CervidLook) {
    let sc = if l.moose { 1.22 } else { 1.0 };
    mb.ellipsoid_r(v(0.0, 0.09 * sc, 0.0), v(0.04 * sc, 0.1 * sc, 0.018), Quat::IDENTITY, hex(l.side));
    mb.ellipsoid_r(v(0.0, 0.09 * sc, 0.012), v(0.026 * sc, 0.075 * sc, 0.008), Quat::IDENTITY, hex(l.under));
}

fn deer_tail(mb: &mut Mb, l: CervidLook) {
    let start = mb.len();
    let len = if l.moose || l.roe { 0.55 } else { 1.0 };
    mb.loft(&[(v(0.0, 0.02, 0.0), 0.02, 0.02), (v(0.0, 0.0, -0.02), 0.055, 0.04), (v(0.0, -0.08 * len, -0.05 * len), 0.065, 0.045), (v(0.0, -0.16 * len, -0.05 * len), 0.04, 0.03), (v(0.0, -0.19 * len, -0.045 * len), 0.01, 0.01)], 10, [0.0; 3]);
    mb.paint(start, |_, n, _| if !l.moose && n.z > 0.1 { hex(0xf3eee6) } else { hex(l.top) });
}

fn deer_upper(mb: &mut Mb, l: CervidLook, front: bool) {
    let (len, start) = (if front { D_FRONT.0 } else { D_HIND.0 }, mb.len());
    let w = if l.moose { 1.2 } else { 1.0 };
    if front {
        mb.ellipsoid_g(v(0.0, 0.02, 0.01), v(0.074 * w, 0.10, 0.105 * w), [0.0; 3], [0.0; 3], 10, 6);
        mb.loft(&[(v(0.0, 0.07, 0.02), 0.02, 0.02), (v(0.0, 0.03, 0.01), 0.07 * w, 0.1 * w), (v(0.0, -0.14, 0.0), 0.06 * w, 0.08 * w), (v(0.0, -len, 0.0), 0.036 * w, 0.042 * w), (v(0.0, -len - 0.04, 0.0), 0.015, 0.015)], 10, [0.0; 3]);
        mb.ellipsoid_g(v(0.0, -len, 0.0), v(0.038 * w, 0.04, 0.044 * w), [0.0; 3], [0.0; 3], 7, 4);
    } else {
        mb.ellipsoid_g(v(0.0, 0.02, -0.02), v(0.09 * w, 0.13, 0.145 * w), [0.0; 3], [0.0; 3], 10, 6);
        mb.loft(&[(v(0.0, 0.09, -0.02), 0.02, 0.02), (v(0.0, 0.04, -0.03), 0.085 * w, 0.14 * w), (v(0.0, -0.14, 0.0), 0.075 * w, 0.11 * w), (v(0.0, -len, 0.0), 0.042 * w, 0.048 * w), (v(0.0, -len - 0.04, 0.0), 0.015, 0.015)], 10, [0.0; 3]);
        mb.ellipsoid_g(v(0.0, -len, 0.0), v(0.044 * w, 0.046, 0.052 * w), [0.0; 3], [0.0; 3], 7, 4);
    }
    mb.paint(start, |p, n, _| coat(p, n, hex(l.top), hex(l.side), hex(l.leg)));
}

fn deer_lower(mb: &mut Mb, l: CervidLook, front: bool) {
    let (len, leg, start) = (if front { D_FRONT.1 } else { D_HIND.1 }, hex(l.leg), mb.len());
    if front {
        mb.loft(&[(v(0.0, 0.04, 0.0), 0.015, 0.015), (v(0.0, 0.0, 0.0), 0.036, 0.042), (v(0.0, -0.2, 0.0), 0.026, 0.03), (v(0.0, -len + 0.08, 0.0), 0.022, 0.026), (v(0.0, -len + 0.04, 0.01), 0.028, 0.03), (v(0.0, -len + 0.02, 0.01), 0.01, 0.01)], 8, leg);
    } else {
        mb.loft(&[(v(0.0, 0.04, 0.0), 0.015, 0.015), (v(0.0, 0.0, 0.0), 0.042, 0.05), (v(0.0, -0.22, -0.1), 0.026, 0.035), (v(0.0, -len + 0.08, -0.01), 0.022, 0.026), (v(0.0, -len + 0.04, 0.0), 0.028, 0.03), (v(0.0, -len + 0.02, 0.0), 0.01, 0.01)], 8, leg);
    }
    mb.paint(start, |p, n, c| mix(coat(p, n, hex(l.top), hex(l.side), hex(l.leg)), c, smooth01(-0.04, -0.28, p.y)));
    mb.ellipsoid(v(0.0, -len + 0.022, 0.02), v(0.03, 0.024, 0.04), hex(0x1d1713));
}

#[derive(Clone, Copy)]
struct HareLook { top: u32, side: u32, under: u32, ear_len: f32 }

fn hare_look(i: usize) -> HareLook {
    match i {
        1 => HareLook { top: 0x7c5f3c, side: 0xb28e5c, under: 0xe8dec8, ear_len: 1.24 },
        2 => HareLook { top: 0x676562, side: 0x92908c, under: 0xdedcd8, ear_len: 0.96 },
        3 => HareLook { top: 0xd4dbe0, side: 0xe8edf0, under: 0xf6f8fa, ear_len: 1.0 },
        4 => HareLook { top: 0xd2d8de, side: 0xe6ebef, under: 0xf4f7f9, ear_len: 0.96 },
        _ => HareLook { top: 0x6d5b48, side: 0x9a8670, under: 0xdcd3c4, ear_len: 1.0 },
    }
}

fn hare_slot(kind: Kind, winter: bool) -> usize {
    match kind {
        Kind::SnowshoeHare => if winter { 3 } else { 0 },
        Kind::EuropeanBrownHare => 1,
        Kind::MountainHare => if winter { 4 } else { 2 },
        _ => 0,
    }
}

fn hare_coat(l: HareLook, p: Vec3, n: Vec3) -> [f32; 3] { coat(p, n, hex(l.top), hex(l.side), hex(l.under)) }

fn rabbit_body(mb: &mut Mb, l: HareLook) {
    let start = mb.len();
    mb.loft(&[(v(0.0, 0.3, -0.43), 0.02, 0.02), (v(0.0, 0.32, -0.39), 0.15, 0.17), (v(0.0, 0.34, -0.26), 0.23, 0.26), (v(0.0, 0.34, -0.06), 0.21, 0.23), (v(0.0, 0.36, 0.14), 0.16, 0.19), (v(0.0, 0.42, 0.27), 0.11, 0.14), (v(0.0, 0.46, 0.32), 0.03, 0.03)], 14, [0.0; 3]);
    mb.paint(start, |p, n, _| hare_coat(l, p, n));
    mb.ellipsoid(v(0.0, 0.42, -0.43), v(0.08, 0.08, 0.06), hex(0xf4f1ea));
}

fn rabbit_head(mb: &mut Mb, l: HareLook) {
    let start = mb.len();
    mb.ellipsoid_g(v(0.0, 0.05, 0.08), v(0.13, 0.13, 0.17), [0.0; 3], [0.0; 3], 12, 8);
    mb.ellipsoid(v(0.0, -0.01, 0.2), v(0.085, 0.075, 0.075), [0.0; 3]);
    mb.paint(start, |p, n, _| if p.y < -0.03 && p.z > 0.1 { hex(l.under) } else { hare_coat(l, p, n) });
    mb.ellipsoid(v(0.0, 0.0, 0.272), v(0.025, 0.018, 0.012), hex(0xb07a78));
    for s in [-1.0f32, 1.0] {
        mb.ellipsoid(v(0.1 * s, 0.08, 0.11), v(0.035, 0.04, 0.04), hex(0x120d0b));
        mb.ellipsoid(v(0.112 * s, 0.09, 0.125), v(0.009, 0.009, 0.009), hex(0xffffff));
    }
}

fn rabbit_ear(mb: &mut Mb, l: HareLook) {
    let start = mb.len();
    let e = l.ear_len;
    mb.ellipsoid_r(v(0.0, 0.17 * e, -0.003), v(0.05, 0.18 * e, 0.02), Quat::IDENTITY, hex(l.side));
    mb.paint(start, |p, _, c| mix(c, hex(0x28221c), smooth01(0.24 * e, 0.34 * e, p.y)));
    mb.ellipsoid_r(v(0.0, 0.165 * e, 0.015), v(0.031, 0.135 * e, 0.008), Quat::IDENTITY, hex(0xc9a29a));
}

fn rabbit_hind(mb: &mut Mb, l: HareLook) {
    let start = mb.len();
    mb.ellipsoid_g(v(0.0, -0.05, 0.0), v(0.075, 0.14, 0.14), [0.0; 3], [0.0; 3], 10, 7);
    mb.paint(start, |p, n, _| hare_coat(l, p, n));
}

fn rabbit_foot(mb: &mut Mb, l: HareLook) {
    mb.cyl(v(0.0, 0.02, 0.0), v(0.0, -0.075, 0.02), 0.038, 0.032, hex(l.side), hex(l.under), 6);
    mb.ellipsoid_r(v(0.0, -0.085, 0.07), v(0.05, 0.03, 0.145), Quat::IDENTITY, hex(l.under));
}

fn rabbit_front(mb: &mut Mb, l: HareLook) {
    mb.cyl(v(0.0, 0.02, 0.0), v(0.0, -0.21, 0.02), 0.038, 0.03, hex(l.side), hex(l.under), 6);
    mb.ellipsoid(v(0.0, -0.225, 0.04), v(0.035, 0.02, 0.05), hex(l.under));
}

#[derive(Clone, Copy)]
struct BirdLook { top: u32, side: u32, belly: u32, dark: u32, beak: u32, crest: bool, long_beak: bool, long_tail: bool, bib: bool }

fn bird_look(i: usize) -> BirdLook {
    match i {
        0 => BirdLook { top: 0x423d39, side: 0x625a52, belly: 0xcf5d2a, dark: 0x262321, beak: 0xd9a520, crest: false, long_beak: false, long_tail: false, bib: false },
        1 => BirdLook { top: 0x3b6cb5, side: 0x6f96cc, belly: 0xe7e9ea, dark: 0x17191c, beak: 0x1c1c1c, crest: true, long_beak: true, long_tail: false, bib: false },
        2 => BirdLook { top: 0x8a9096, side: 0xb6bcc0, belly: 0xe6e9eb, dark: 0x454a50, beak: 0x252628, crest: false, long_beak: false, long_tail: false, bib: false },
        3 => BirdLook { top: 0x4c3a2e, side: 0x3e3b3a, belly: 0xf4f4f0, dark: 0x282524, beak: 0x1d1b1a, crest: false, long_beak: false, long_tail: false, bib: true },
        4 => BirdLook { top: 0x6a7682, side: 0x8a95a0, belly: 0xe4c63a, dark: 0x2a2f34, beak: 0x242628, crest: false, long_beak: false, long_tail: true, bib: false },
        _ => BirdLook { top: 0x7a6c54, side: 0xa8987c, belly: 0xeeeae2, dark: 0x4a4134, beak: 0x423a30, crest: false, long_beak: true, long_tail: false, bib: false },
    }
}

fn bird_body(mb: &mut Mb, i: usize) {
    let (l, start) = (bird_look(i), mb.len());
    mb.ellipsoid_m(Mat4::from_translation(v(0.0, 0.45, 0.0)) * Mat4::from_quat(ax(-0.25)) * Mat4::from_scale(v(0.2, 0.2, 0.34)), 14, 9, [0.0; 3], [0.0; 3]);
    mb.paint(start, |p, n, _| {
        let c = coat(p, n, hex(l.top), hex(l.side), hex(l.belly));
        if l.bib && n.z > 0.15 && p.y > 0.38 { hex(l.belly) }
        else if i == 0 && n.z > 0.1 && n.y < 0.45 { mix(c, hex(l.belly), 0.9) }
        else if i == 1 {
            let belt = (1.0 - smooth01(0.03, 0.07, (p.y - 0.48).abs())) * smooth01(0.1, 0.5, n.z);
            mix(c, hex(l.top), belt * 0.85)
        } else { c }
    });
}

fn bird_head(mb: &mut Mb, i: usize) {
    let (l, start) = (bird_look(i), mb.len());
    mb.ellipsoid_g(v(0.0, 0.06, 0.06), v(0.14, 0.14, 0.15), [0.0; 3], [0.0; 3], 12, 8);
    mb.paint(start, |p, n, _| {
        if i == 1 {
            let collar = (1.0 - smooth01(0.025, 0.055, (p.y + 0.025).abs())) * smooth01(-0.2, 0.3, n.z);
            let base = if n.y < -0.18 { hex(l.belly) } else { coat(p, n, hex(l.top), hex(l.side), hex(l.side)) };
            mix(base, hex(l.dark), collar * 0.92)
        } else if i == 2 {
            if p.z < 0.04 && p.y > 0.08 { hex(l.dark) } else { hex(l.belly) }
        } else {
            mix(hex(l.dark), hex(l.top), 0.5)
        }
    });
    if l.crest {
        mb.cyl(v(0.0, 0.16, 0.02), v(0.0, 0.27, -0.1), 0.07, 0.01, hex(l.top), hex(l.top), 6);
    }
    let tip_z = if l.long_beak { 0.40 } else { 0.31 };
    mb.cyl(v(0.0, 0.04, 0.17), v(0.0, 0.02, tip_z), if l.long_beak { 0.036 } else { 0.044 }, 0.004, hex(l.beak), hex(l.beak), 6);
    for s in [-1.0f32, 1.0] {
        mb.ellipsoid(v(0.095 * s, 0.09, 0.12), v(0.025, 0.025, 0.025), hex(0x0d0d0d));
        mb.ellipsoid(v(0.104 * s, 0.098, 0.132), v(0.008, 0.008, 0.008), hex(0xffffff));
        if i == 0 { mb.ellipsoid(v(0.1 * s, 0.11, 0.12), v(0.02, 0.008, 0.02), hex(0xf0ece4)); }
    }
}

fn bird_tail(mb: &mut Mb, i: usize) {
    let (l, start) = (bird_look(i), mb.len());
    let len = if l.long_tail { 0.34 } else { 0.22 };
    mb.ellipsoid_r(v(0.0, -0.02, -len * 0.9), v(0.11, 0.024, len), ax(-0.1), hex(l.top));
    mb.paint(start, |p, _, c| if i == 1 && p.z < -0.34 { hex(0xf2f2f2) } else if p.z < -len * 1.3 { mix(c, hex(l.dark), 0.45) } else { mix(c, hex(l.side), 0.2) });
}

fn bird_wing(mb: &mut Mb, i: usize, s: f32) {
    let (l, start) = (bird_look(i), mb.len());
    mb.ellipsoid_r(v(0.22 * s, 0.0, -0.04), v(0.24, 0.025, 0.14), Quat::from_rotation_y(0.15 * s), hex(l.top));
    mb.ellipsoid_r(v(0.37 * s, 0.0, -0.1), v(0.13, 0.018, 0.08), Quat::from_rotation_y(0.5 * s), hex(l.dark));
    mb.paint(start, |p, _, c| if p.x.abs() < 0.12 { mix(c, hex(l.side), 0.45) } else { c });
}

fn bird_leg(mb: &mut Mb) {
    let leg = hex(0x5b4a3e);
    let knee = v(0.0, -0.11, -0.045);
    let foot = v(0.0, -0.3, 0.025);
    mb.cyl(v(0.0, 0.02, 0.0), knee, 0.017, 0.013, leg, leg, 5);
    mb.cyl(knee, foot, 0.013, 0.011, leg, leg, 5);
    for a in [-0.5f32, 0.0, 0.5] { mb.cyl(foot, foot + v(0.08 * a.sin(), 0.0, 0.08 * a.cos()), 0.01, 0.006, leg, leg, 4); }
    mb.cyl(foot, foot + v(0.0, 0.0, -0.06), 0.01, 0.006, leg, leg, 4);
}

pub(super) fn init_meshes(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    let cervids = std::array::from_fn(|i| {
        let l = cervid_look(i);
        CervidSet {
            body: build_mesh(&mut meshes, |m| deer_body(m, l)),
            neck: build_mesh(&mut meshes, |m| deer_neck(m, l)),
            head: [build_mesh(&mut meshes, |m| deer_head(m, l, false)), build_mesh(&mut meshes, |m| deer_head(m, l, true))],
            ear: build_mesh(&mut meshes, |m| deer_ear(m, l)),
            tail: build_mesh(&mut meshes, |m| deer_tail(m, l)),
            upper: [build_mesh(&mut meshes, |m| deer_upper(m, l, true)), build_mesh(&mut meshes, |m| deer_upper(m, l, false))],
            lower: [build_mesh(&mut meshes, |m| deer_lower(m, l, true)), build_mesh(&mut meshes, |m| deer_lower(m, l, false))],
        }
    });
    let hares = std::array::from_fn(|i| {
        let l = hare_look(i);
        HareSet {
            body: build_mesh(&mut meshes, |m| rabbit_body(m, l)),
            head: build_mesh(&mut meshes, |m| rabbit_head(m, l)),
            ear: build_mesh(&mut meshes, |m| rabbit_ear(m, l)),
            hind: build_mesh(&mut meshes, |m| rabbit_hind(m, l)),
            foot: build_mesh(&mut meshes, |m| rabbit_foot(m, l)),
            front: build_mesh(&mut meshes, |m| rabbit_front(m, l)),
        }
    });
    let birds = std::array::from_fn(|i| BirdSet {
        body: build_mesh(&mut meshes, |m| bird_body(m, i)),
        head: build_mesh(&mut meshes, |m| bird_head(m, i)),
        tail: build_mesh(&mut meshes, |m| bird_tail(m, i)),
        wing: [build_mesh(&mut meshes, |m| bird_wing(m, i, -1.0)), build_mesh(&mut meshes, |m| bird_wing(m, i, 1.0))],
    });
    commands.insert_resource(WildMeshes { cervids, hares, birds, bird_leg: build_mesh(&mut meshes, bird_leg) });
}

pub(super) fn spawn(commands: &mut Commands, wm: &WildMeshes, m: &Models, kind: Kind, id: u32, at: Transform, winter: bool) -> Entity {
    let part = |commands: &mut Commands, h: &Handle<Mesh>, pos: Vec3, parent: Entity| {
        commands.spawn((Mesh3d(h.clone()), MeshMaterial3d(m.animal.clone()), Transform::from_translation(pos), ChildOf(parent))).id()
    };
    let size = kind.size() * (0.9 + 0.2 * hash(id));
    let root = commands.spawn((at.with_scale(Vec3::splat(size)), Visibility::Inherited)).id();
    let mut parts = [Entity::PLACEHOLDER; 14];
    let body = commands.spawn((Transform::default(), Visibility::Inherited, ChildOf(root))).id();
    parts[0] = body;
    if kind.bird() {
        let set = &wm.birds[(kind.index() - 9).min(5)];
        part(commands, &set.body, Vec3::ZERO, body);
        parts[1] = part(commands, &set.head, B_HEAD, body);
        parts[2] = part(commands, &set.tail, B_TAIL, body);
        for k in 0..2 {
            parts[3 + k] = part(commands, &set.wing[k], B_WINGS[k], body);
            parts[5 + k] = part(commands, &wm.bird_leg, B_LEGS[k], body);
        }
    } else if kind.hare() {
        let set = &wm.hares[hare_slot(kind, winter)];
        parts[10] = part(commands, &set.body, Vec3::ZERO, body);
        parts[1] = part(commands, &set.head, R_HEAD, body);
        for (k, s) in [-1.0f32, 1.0].into_iter().enumerate() {
            parts[2 + k] = part(commands, &set.ear, R_EAR * Vec3::new(s, 1.0, 1.0), parts[1]);
            parts[4 + k] = part(commands, &set.hind, R_HIND[k], body);
            parts[6 + k] = part(commands, &set.front, R_FRONT[k], body);
            parts[8 + k] = part(commands, &set.foot, v(0.0, -0.15, -0.02), parts[4 + k]);
        }
    } else {
        let set = &wm.cervids[(kind.index() - 2).min(3)];
        part(commands, &set.body, Vec3::ZERO, body);
        parts[1] = part(commands, &set.neck, D_NECK, body);
        let stag = kind == Species::Moose || id.is_multiple_of(2);
        parts[2] = part(commands, &set.head[stag as usize], D_HEAD, parts[1]);
        for (k, s) in [-1.0f32, 1.0].into_iter().enumerate() { parts[3 + k] = part(commands, &set.ear, D_EAR * Vec3::new(s, 1.0, 1.0), parts[2]); }
        parts[5] = part(commands, &set.tail, D_TAIL, body);
        for (k, &pivot) in D_LEGS.iter().enumerate() {
            let (f, len) = if k < 2 { (0, D_FRONT.0) } else { (1, D_HIND.0) };
            parts[6 + k] = part(commands, &set.upper[f], pivot, body);
            parts[10 + k] = part(commands, &set.lower[f], Vec3::new(0.0, -len, 0.0), parts[6 + k]);
        }
    }
    let init_yaw = at.rotation.to_euler(EulerRot::YXZ).0;
    commands.entity(root).insert(Beast {
        kind, size, parts, phase: hash(id ^ 77), moving: 0.0, gait: Vec3::X, speed: 0.0, last: None,
        alt: 0.0, flap: 0.0, feed: 0.0, rest: 0.0, down: 0.0, bank: 0.0, last_yaw: init_yaw, seed: hash(id ^ 0xbeef) * 100.0,
        winter_coat: winter, posed: false,
    });
    root
}

fn carcass_key(c: &sim::wildlife::Carcass) -> u64 {
    c.died.to_bits() ^ ((c.pos.0.to_bits() as u64) << 32) ^ c.pos.1.to_bits() as u64
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn drive(
    mut commands: Commands, sim: Res<Sim>, render: Res<super::RenderClock>, clock: Option<Res<crate::sim_driver::SimClock>>,
    meshes: Option<Res<WildMeshes>>, models: Option<Res<Models>>, mut epoch: Local<Option<u64>>, mut drawn: ResMut<WildlifeDrawn>,
    mut beasts: Query<(Entity, &mut Beast, &mut Transform, &mut Visibility, Option<&mut WolfTrack>, Option<&Wild>, Option<&Carcass>)>,
    mut parts: Query<&mut Transform, Without<Beast>>,
    mut mesh_q: Query<&mut Mesh3d>,
) {
    let (Some(wm), Some(m)) = (meshes, models) else { return; };
    let (s, wl) = (&sim.0, &sim.0.wildlife);
    let winter = crate::seasonal::snow(crate::seasonal::phase(s.time_days)) > 0.35;
    drawn.0.clear();
    let fresh = *epoch != Some(s.instance);
    *epoch = Some(s.instance);
    let smoothing = clock.as_ref().map_or(1.0, |c| c.speed.smoothing());
    let now = clock.as_ref().map_or(s.time_days, |c| c.render_days(s.time_days));
    let (mut seen, mut seen_dead) = (Vec::with_capacity(wl.animals.len()), Vec::with_capacity(wl.carcasses.len()));
    let (t, dt) = (render.0, render.1);
    for (e, mut b, mut tr, mut vis, track, wild, carcass) in &mut beasts {
        let (speed, doing, dead, fly_alt) = if fresh {
            commands.entity(e).despawn(); continue;
        } else if let Some(&Carcass(key)) = carcass {
            let Some(c) = wl.carcasses.iter().find(|c| carcass_key(c) == key) else { commands.entity(e).despawn(); continue; };
            seen_dead.push(key);
            let age = ((s.time_days - c.died) / sim::wildlife::CARCASS_DAYS) as f32;
            tr.translation = ground_pt(s, cell_xz(s, c.pos)) - Vec3::Y * 0.3 * b.size * smooth01(0.8, 1.0, age);
            (0.0, Doing::Caught, true, Some(0.0))
        } else if let (Some(&Wild(id)), Some(mut track)) = (wild, track) {
            let Some(a) = wl.get(id) else { commands.entity(e).despawn(); continue; };
            seen.push(id);
            let (xz, going) = track.advance(s, &a.track, a.pos, 60.0, 6.0, now, dt.max(1e-4), smoothing);
            let mut pos = ground_pt(s, xz);
            let cell = (a.pos.0.max(0.0) as usize, a.pos.1.max(0.0) as usize);
            let depth = s.water.depth.get(cell.0, cell.1).copied().unwrap_or(0.0);
            if b.kind.bird() {
                pos.y = pos.y.max(height_at_world(&s.height, xz.x, xz.y) + depth);
            }
            tr.translation = pos;
            if dt > 0.0 {
                let dist = b.last.map_or(0.0, |l| l.distance(xz));
                b.last = Some(xz);
                let raw = if dist < 6.0 { dist / dt } else { 0.0 };
                b.speed += (raw - b.speed) * crate::sim_driver::ease_k(dt, 6.0, smoothing);
                let yaw = going.map_or(a.heading, |d| d.x.atan2(d.y));
                let dyaw = (yaw - b.last_yaw + PI).rem_euclid(TAU) - PI;
                b.last_yaw = yaw;
                let want_bank = if b.kind.bird() && b.alt > 0.2 { (-dyaw / dt.max(1e-3) * 0.22).clamp(-0.55, 0.55) } else { 0.0 };
                b.bank += (want_bank - b.bank) * (1.0 - (-dt * 5.0).exp());
                let tilt = if !b.kind.bird() { terrain_slope(&s.height, xz, yaw) } else { Quat::from_rotation_z(b.bank) };
                tr.rotation = tr.rotation.slerp(Quat::from_rotation_y(yaw) * tilt, crate::sim_driver::ease_k(dt, 8.0, smoothing));
            }
            let fishing = matches!(a.doing, Doing::Feed { food: sim::wildlife::Food::Wild(_), .. }) && a.path.is_empty() && b.kind == Kind::BeltedKingfisher;
            let flying = b.kind.bird() && (matches!(a.doing, Doing::Flee | Doing::Leave) || fishing || b.speed > 0.08 && (a.path.last().is_some_and(|c| Vec2::new(c.0 as f32, c.1 as f32).distance(Vec2::new(a.pos.0, a.pos.1)) > 3.0) || depth > 0.05));
            let target_alt = if fishing { Some(if (t + id as f32).rem_euclid(5.0) < 1.1 { 0.15 } else { 1.4 }) } else if flying { Some(FLY_HEIGHT) } else { Some(0.0) };
            (b.speed, a.doing, false, target_alt)
        } else { continue; };
        if b.kind.hare() && b.winter_coat != winter && matches!(b.kind, Kind::SnowshoeHare | Kind::MountainHare) {
            b.winter_coat = winter;
            let set = &wm.hares[hare_slot(b.kind, winter)];
            let swaps = [(10, &set.body), (1, &set.head), (2, &set.ear), (3, &set.ear), (4, &set.hind), (5, &set.hind), (6, &set.front), (7, &set.front), (8, &set.foot), (9, &set.foot)];
            for (idx, handle) in swaps {
                if let Ok(mut mesh) = mesh_q.get_mut(b.parts[idx]) { mesh.0 = handle.clone(); }
            }
        }
        let cell = crate::flow::world_cell(&s.height, tr.translation);
        let hide = crate::fog_render::unexplored(s, (cell.0.max(0.0) as usize, cell.1.max(0.0) as usize));
        vis.set_if_neq(if hide { Visibility::Hidden } else { Visibility::Inherited });
        if hide { continue; }
        if let Some(id) = wild { drawn.0.insert(id.0, tr.translation + Vec3::Y * b.alt); }
        if dt == 0.0 && b.posed { continue; }
        animate(&mut b, speed, doing, dead, fly_alt, t, dt, &mut parts);
        b.posed = true;
    }
    for a in wl.animals.iter().filter(|a| !seen.contains(&a.id)) {
        let at = ground_pt(s, cell_xz(s, a.pos));
        let root = spawn(&mut commands, &wm, &m, a.kind, a.id, Transform::from_translation(at).with_rotation(Quat::from_rotation_y(a.heading)), winter);
        let mut track = WolfTrack::default();
        track.record_with(s.instance, s.time_days, at.xz(), 60.0);
        commands.entity(root).insert((Wild(a.id), track));
    }
    for c in &wl.carcasses {
        let key = carcass_key(c);
        if seen_dead.contains(&key) { continue; }
        let at = ground_pt(s, cell_xz(s, c.pos));
        let root = spawn(&mut commands, &wm, &m, c.kind, (key as u32) ^ (key >> 32) as u32, Transform::from_translation(at).with_rotation(Quat::from_rotation_y(c.heading)), winter);
        commands.entity(root).insert(Carcass(key));
    }
}

pub(super) fn preview_pose(b: &mut Beast, clip: &str, phase: f32, t: f32, parts: &mut Query<&mut Transform, Without<Beast>>) {
    b.phase = phase.rem_euclid(1.0);
    b.flap = phase.rem_euclid(1.0);
    let (speed, doing, alt) = match clip {
        "Walk" => (1.8 * b.size, Doing::Wander, Some(0.0)),
        "Run" => (7.0 * b.size, Doing::Flee, Some(0.0)),
        "Forage" => (0.0, Doing::Feed { food: sim::wildlife::Food::Wild((0, 0)), until: 1.0 }, Some(0.0)),
        "Rest" => (0.0, Doing::Rest { until: 1.0 }, Some(0.0)),
        "Fly" => (4.0 * b.size, Doing::Flee, Some(0.45)),
        _ => (0.0, Doing::Wander, Some(0.0)),
    };
    b.moving = if matches!(clip, "Walk" | "Run") { 1.0 } else { 0.0 };
    b.gait = if clip == "Run" { Vec3::Z } else { Vec3::X };
    b.feed = if clip == "Forage" { 1.0 } else { 0.0 };
    b.rest = if clip == "Rest" { 1.0 } else { 0.0 };
    b.down = 0.0;
    b.alt = alt.unwrap_or(0.0);
    animate(b, speed, doing, false, alt, t, 0.0, parts);
}

#[allow(clippy::too_many_arguments)]
fn animate(b: &mut Beast, speed: f32, doing: Doing, dead: bool, alt: Option<f32>, t: f32, dt: f32, parts: &mut Query<&mut Transform, Without<Beast>>) {
    let first = b.down == 0.0 && dead;
    if dt > 0.0 {
        ease_toward(&mut b.feed, matches!(doing, Doing::Feed { .. }) && speed < 0.3, 3.0, dt);
        ease_toward(&mut b.rest, matches!(doing, Doing::Rest { .. } | Doing::Digest { .. }) && speed < 0.3, 1.6, dt);
        ease_toward(&mut b.down, doing == Doing::Caught, 5.0, dt);
    }
    if first { b.down = 1.0; }
    let (local, tt) = (speed / b.size, t + b.seed);
    let mut set = |i: usize, tr: Transform| if let Ok(mut p) = parts.get_mut(b.parts[i]) { *p = tr; };
    if b.kind.bird() {
        let target = alt.unwrap_or(if matches!(doing, Doing::Flee | Doing::Leave) { FLY_HEIGHT } else { 0.0 });
        if dt > 0.0 {
            b.alt += (target - b.alt) * (1.0 - (-dt * if target > b.alt { 2.2 } else { 1.3 }).exp());
        }
        let air = smooth01(0.02, 0.25, b.alt);
        let climbing = target > b.alt + 0.2 || (dt == 0.0 && air > 0.5);
        if dt > 0.0 {
            b.flap = (b.flap + dt * if climbing { 7.5 } else { 4.0 } * air).rem_euclid(1.0);
            ease_toward(&mut b.moving, local > 0.3 && air < 0.5, 8.0, dt);
            b.phase = (b.phase + dt * 3.2 * b.moving).rem_euclid(1.0);
        }
        let mut pose = bird_ground(b.phase, b.moving, tt);
        if b.feed > 0.001 { pose = pose.lerp(bird_peck(tt), b.feed * (1.0 - air)); }
        if b.rest > 0.001 { pose = pose.lerp(bird_perch(tt), b.rest * (1.0 - air)); }
        if air > 0.001 { pose = pose.lerp(bird_fly(b.flap, !climbing && target < b.alt, tt), air); }
        if b.down > 0.001 { pose = pose.lerp(bird_down(), b.down); }
        pose.body.translation.y += b.alt / b.size;
        set(0, pose.body);
        set(1, Transform::from_translation(B_HEAD).with_rotation(pose.head));
        set(2, Transform::from_translation(B_TAIL).with_rotation(pose.tail));
        let wing_scale = Vec3::new(1.0 + 0.48 * air, 1.0, 1.0 + 0.16 * air);
        for k in 0..2 {
            set(3 + k, Transform::from_translation(B_WINGS[k]).with_rotation(pose.wings[k]).with_scale(wing_scale));
            set(5 + k, Transform::from_translation(B_LEGS[k]).with_rotation(ax(pose.legs[k])));
        }
    } else if b.kind.hare() {
        if dt > 0.0 {
            ease_toward(&mut b.moving, local > 0.3, 8.0, dt);
            b.phase = (b.phase + dt * (2.6 + 0.12 * local.min(30.0)) * b.moving).rem_euclid(1.0);
        }
        let mut pose = rabbit_hop(b.phase, b.moving, smooth01(8.0, 20.0, local), tt);
        if b.feed > 0.001 { pose = pose.lerp(rabbit_feed(tt), b.feed); }
        if b.rest > 0.001 { pose = pose.lerp(rabbit_rest(tt), b.rest); }
        if b.down > 0.001 { pose = pose.lerp(rabbit_down(tt, dead), b.down); }
        set(0, pose.body);
        set(1, Transform::from_translation(R_HEAD).with_rotation(pose.head));
        for k in 0..2 {
            let s = if k == 0 { -1.0 } else { 1.0 };
            set(2 + k, Transform::from_translation(R_EAR * Vec3::new(s, 1.0, 1.0)).with_rotation(Quat::from_rotation_z(-0.12 * s) * pose.ears[k]));
            set(4 + k, Transform::from_translation(R_HIND[k]).with_rotation(ax(pose.hind[k])));
            set(6 + k, Transform::from_translation(R_FRONT[k]).with_rotation(ax(pose.front[k])));
            set(8 + k, Transform::from_xyz(0.0, -0.15, -0.02).with_rotation(ax((-pose.hind[k] * 0.65).clamp(-0.55, 0.55))));
        }
    } else {
        if dt > 0.0 {
            ease_toward(&mut b.moving, local > 0.15, 5.0, dt);
            let (walk, bound) = (1.0 - smooth01(2.0, 3.0, local), smooth01(4.5, 6.5, local));
            b.gait = b.gait.lerp(Vec3::new(walk, 1.0 - walk - bound, bound), 1.0 - (-dt * 5.0).exp());
            b.phase = (b.phase + dt * gait_mix(&DEER_GAITS, b.gait, |g| g.2) * b.moving).rem_euclid(1.0);
        }
        let mut pose = deer_gait(b, local, tt);
        if b.feed > 0.001 { pose = pose.lerp(deer_graze(tt), b.feed); }
        if b.rest > 0.001 { pose = pose.lerp(deer_lie(tt), b.rest); }
        if b.down > 0.001 { pose = pose.lerp(deer_down(tt, dead), b.down); }
        set(0, pose.body);
        set(1, Transform::from_translation(D_NECK).with_rotation(pose.neck));
        set(2, Transform::from_translation(D_HEAD).with_rotation(pose.head));
        for k in 0..2 { let s = if k == 0 { -1.0 } else { 1.0 }; set(3 + k, Transform::from_translation(D_EAR * Vec3::new(s, 1.0, 1.0)).with_rotation(Quat::from_rotation_z(-0.95 * s) * pose.ears[k])); }
        set(5, Transform::from_translation(D_TAIL).with_rotation(pose.tail));
        for k in 0..4 {
            set(6 + k, Transform::from_translation(D_LEGS[k]).with_rotation(ax(pose.legs[k].0)));
            set(10 + k, Transform::from_xyz(0.0, -if k < 2 { D_FRONT.0 } else { D_HIND.0 }, 0.0).with_rotation(ax(pose.legs[k].1)));
        }
    }
}

fn on_side(centre: Vec3, low: f32) -> Transform {
    let r = Quat::from_rotation_z(1.45);
    Transform::from_translation(Vec3::new(0.0, low, 0.0) - r * centre).with_rotation(r)
}

fn pitched_about(pivot: Vec3, pitch: f32, lift: f32) -> Transform {
    let r = ax(pitch);
    Transform::from_translation(pivot - r * pivot + Vec3::Y * lift).with_rotation(r)
}

fn ear_flick(tt: f32, k: usize) -> Quat {
    let f = smooth01(0.85, 0.95, ((tt * 0.7 + k as f32 * 2.1).sin() * 0.5 + 0.5).powf(3.0));
    Quat::from_rotation_y(f * 0.9 * if k == 0 { -1.0 } else { 1.0 })
}

#[derive(Clone, Copy)]
struct DeerPose { body: Transform, neck: Quat, head: Quat, tail: Quat, ears: [Quat; 2], legs: [(f32, f32); 4] }

impl DeerPose {
    fn lerp(self, o: DeerPose, k: f32) -> DeerPose {
        DeerPose {
            body: lerp_t(self.body, o.body, k), neck: self.neck.slerp(o.neck, k), head: self.head.slerp(o.head, k), tail: self.tail.slerp(o.tail, k),
            ears: [self.ears[0].slerp(o.ears[0], k), self.ears[1].slerp(o.ears[1], k)],
            legs: std::array::from_fn(|i| (self.legs[i].0 + (o.legs[i].0 - self.legs[i].0) * k, self.legs[i].1 + (o.legs[i].1 - self.legs[i].1) * k)),
        }
    }
}

const DEER_GAITS: GaitTable = [([0.25, 0.75, 0.0, 0.5], 0.64, 1.05, 0.1), ([0.0, 0.5, 0.5, 0.0], 0.45, 1.8, 0.16), ([0.08, 0.14, 0.58, 0.64], 0.26, 1.75, 0.34)];

fn deer_legs(body: Transform, feet: [Vec2; 4]) -> [(f32, f32); 4] { quadruped_legs(body, D_LEGS, D_FRONT, D_HIND, feet) }

fn deer_gait(b: &Beast, speed: f32, tt: f32) -> DeerPose {
    let (w, m, c, idle) = (b.gait, b.moving, b.phase * TAU, 1.0 - b.moving);
    let feet = quadruped_feet(&DEER_GAITS, w, m, speed, 1.0, b.phase, D_LEGS.map(|p| Vec2::new(0.0, p.z)), (0.0, 0.0), 1.0);
    let bob = (-0.015 * w.x - 0.03 * w.y) * (2.0 * c).cos() + 0.22 * w.z * (c - 2.2).sin().max(0.0) - 0.04 * w.z;
    let pitch = 0.14 * w.z * (c - 1.0).sin() + 0.015 * w.x * (2.0 * c).sin();
    let body = Transform::from_xyz(0.0, bob * m + idle * 0.004 * (tt * 2.2).sin(), 0.0).with_rotation(ax(pitch * m));
    let look = (tt * 0.31).sin() * 0.5 + (tt * 0.77).sin() * 0.2;
    let neck = Quat::from_rotation_y(idle * look * 0.6) * ax(idle * -0.05 + m * (0.12 * w.x + 0.22 * w.y + 0.3 * w.z + 0.05 * w.x * (2.0 * c).sin() + 0.08 * w.z * (c - 1.0).sin()));
    let head = ax(idle * 0.15 + m * (0.12 - 0.15 * w.z));
    let flag = smooth01(3.0, 5.5, speed) * m;
    let tail = ax(-2.3 * flag) * Quat::from_rotation_z((tt * 3.0).sin() * 0.25 * (1.0 - flag) * smooth01(0.6, 0.9, (tt * 0.4).sin()));
    let ears = [0, 1].map(|k| ax(-0.5 * flag) * ear_flick(tt, k) * ax(-0.15 * idle));
    DeerPose { body, neck, head, tail, ears, legs: deer_legs(body, feet) }
}

fn deer_graze(tt: f32) -> DeerPose {
    let up = smooth01(0.78, 0.9, (tt * 0.45).sin() * 0.5 + 0.5);
    let body = Transform::from_xyz(0.0, -0.14 * (1.0 - up), 0.0).with_rotation(ax(0.28 * (1.0 - up)));
    let mut feet = D_LEGS.map(|p| Vec2::new(0.0, p.z));
    feet[0].y += 0.22 * (1.0 - up);
    feet[1].y -= 0.08 * (1.0 - up);
    DeerPose {
        body,
        neck: Quat::from_rotation_y(up * (tt * 0.5).sin() * 0.5) * ax(1.78 * (1.0 - up) - 0.05 * up),
        head: ax(-0.34 * (1.0 - up) + (tt * 5.0).sin() * 0.06 * (1.0 - up) + 0.12 * up) * Quat::from_rotation_z((tt * 4.0).sin() * 0.04 * up),
        tail: Quat::from_rotation_z((tt * 2.5).sin() * 0.2),
        ears: [ear_flick(tt, 0), ear_flick(tt, 1)],
        legs: deer_legs(body, feet),
    }
}

fn deer_lie(tt: f32) -> DeerPose {
    DeerPose {
        body: Transform::from_xyz(0.0, -0.64, 0.0).with_rotation(Quat::from_rotation_z(0.08)),
        neck: Quat::from_rotation_y((tt * 0.2).sin() * 0.4) * ax(-0.1),
        head: ax(0.2) * Quat::from_rotation_z((tt * 3.5).sin() * 0.04),
        tail: Quat::IDENTITY,
        ears: [ear_flick(tt, 0), ear_flick(tt, 1)],
        legs: [(-1.42, 2.82), (-1.28, 2.7), (-1.38, 2.78), (-1.22, 2.62)],
    }
}

fn deer_down(tt: f32, dead: bool) -> DeerPose {
    let kick = if dead { 0.0 } else { 1.0 };
    let base = [(-0.32, 0.55), (-0.12, 0.28), (0.30, -0.42), (0.12, -0.22)];
    let legs = std::array::from_fn(|k| {
        let w = (tt * 9.0 + k as f32 * 1.7).sin() * 0.26 * kick;
        (base[k].0 + w, base[k].1 - w * 0.4)
    });
    DeerPose {
        body: on_side(D_CENTRE, 0.15),
        neck: Quat::from_rotation_y(0.24 + 0.12 * kick * (tt * 6.0).sin()) * ax(0.42),
        head: Quat::from_rotation_y(0.15) * ax(0.14),
        tail: Quat::IDENTITY,
        ears: [ax(-0.6); 2],
        legs,
    }
}

#[derive(Clone, Copy)]
struct RabbitPose { body: Transform, head: Quat, ears: [Quat; 2], hind: [f32; 2], front: [f32; 2] }

impl RabbitPose {
    fn lerp(self, o: RabbitPose, k: f32) -> RabbitPose {
        let l = |a: f32, b: f32| a + (b - a) * k;
        RabbitPose {
            body: lerp_t(self.body, o.body, k), head: self.head.slerp(o.head, k),
            ears: [self.ears[0].slerp(o.ears[0], k), self.ears[1].slerp(o.ears[1], k)],
            hind: [l(self.hind[0], o.hind[0]), l(self.hind[1], o.hind[1])],
            front: [l(self.front[0], o.front[0]), l(self.front[1], o.front[1])],
        }
    }
}

fn rabbit_hop(p: f32, m: f32, bolt: f32, tt: f32) -> RabbitPose {
    let air_end = 0.55;
    let air = if p < air_end { (PI * p / air_end).sin() } else { 0.0 };
    let pitch = if p < air_end { -0.3 * (PI * p / air_end).cos() } else { 0.3 * (PI * (p - air_end) / (1.0 - air_end)).cos() };
    let hind = if p < 0.6 { 0.8 - 1.3 * smooth01(0.0, 0.6, p) } else { -0.5 + 1.3 * smooth01(0.6, 1.0, p) };
    let front = if p < 0.45 { 0.6 - 1.3 * smooth01(0.0, 0.45, p) } else { -0.7 + 1.3 * smooth01(0.45, 1.0, p) };
    let idle = 1.0 - m;
    RabbitPose {
        body: pitched_about(v(0.0, 0.2, -0.25), pitch * m * (1.0 - 0.3 * bolt), (0.16 + 0.12 * bolt) * air * m),
        head: ax(-pitch * 0.5 * m + idle * (0.05 + 0.03 * (tt * 17.0).sin().max(0.0))) * Quat::from_rotation_y(idle * (tt * 0.6).sin() * 0.4),
        ears: [0, 1].map(|k| ax(-0.25 * m - 0.9 * bolt) * Quat::from_rotation_y(idle * ear_flick(tt, k).to_axis_angle().1 * 0.5 * if k == 0 { -1.0 } else { 1.0 })),
        hind: [hind * m; 2],
        front: [front * m; 2],
    }
}

fn rabbit_feed(tt: f32) -> RabbitPose {
    RabbitPose {
        body: pitched_about(v(0.0, 0.2, -0.25), 0.18, -0.02),
        head: ax(0.55 + 0.04 * (tt * 14.0).sin()) * Quat::from_rotation_z((tt * 7.0).sin() * 0.03),
        ears: [0, 1].map(|k| ax(-0.3) * ear_flick(tt, k)),
        hind: [0.1; 2],
        front: [-0.2, 0.05 * (tt * 2.0).sin() - 0.2],
    }
}

fn rabbit_rest(tt: f32) -> RabbitPose {
    let loaf = RabbitPose { body: Transform::from_xyz(0.0, -0.07, 0.0), head: ax(0.1), ears: [ax(-1.1) * Quat::from_rotation_z(0.15), ax(-1.1) * Quat::from_rotation_z(-0.15)], hind: [-0.1; 2], front: [-1.2; 2] };
    let sit = RabbitPose { body: pitched_about(v(0.0, 0.15, -0.32), -1.05, 0.0), head: ax(0.9) * Quat::from_rotation_y((tt * 0.9).sin() * 0.6), ears: [ax(0.15); 2], hind: [-0.9; 2], front: [0.6; 2] };
    loaf.lerp(sit, smooth01(0.55, 0.75, (tt * 0.27).sin() * 0.5 + 0.5))
}

fn rabbit_down(tt: f32, dead: bool) -> RabbitPose {
    let kick = if dead { 0.0 } else { (tt * 11.0).sin() * 0.5 };
    RabbitPose { body: on_side(R_CENTRE, 0.2), head: ax(-0.3), ears: [ax(-1.3), ax(-1.2)], hind: [0.6 + kick, 0.4 - kick], front: [-0.4 - kick * 0.5, -0.2] }
}

#[derive(Clone, Copy)]
struct BirdPose { body: Transform, head: Quat, tail: Quat, wings: [Quat; 2], legs: [f32; 2] }

impl BirdPose {
    fn lerp(self, o: BirdPose, k: f32) -> BirdPose {
        BirdPose {
            body: lerp_t(self.body, o.body, k), head: self.head.slerp(o.head, k), tail: self.tail.slerp(o.tail, k),
            wings: [self.wings[0].slerp(o.wings[0], k), self.wings[1].slerp(o.wings[1], k)],
            legs: [self.legs[0] + (o.legs[0] - self.legs[0]) * k, self.legs[1] + (o.legs[1] - self.legs[1]) * k],
        }
    }
}

fn folded() -> [Quat; 2] { [-1.0f32, 1.0].map(|s| Quat::from_rotation_y(s * 1.42) * ax(0.12) * Quat::from_rotation_z(-s * 0.28)) }

fn glance(tt: f32, rate: f32, reach: f32) -> Quat {
    let (n, f) = ((tt * rate).floor(), smooth01(0.0, 0.12, (tt * rate).fract()));
    let (a, b) = ((hash(n as i32 as u32) - 0.5) * 2.0 * reach, (hash((n - 1.0) as i32 as u32) - 0.5) * 2.0 * reach);
    Quat::from_rotation_y(b + (a - b) * f)
}

fn bird_ground(p: f32, m: f32, tt: f32) -> BirdPose {
    let hop = (PI * p).sin() * 0.12 * m;
    BirdPose { body: Transform::from_xyz(0.0, hop, 0.0).with_rotation(ax(0.05 * m * (TAU * p).sin())), head: glance(tt, 1.3, 0.8), tail: ax(-0.15 * m * (PI * p).sin()), wings: folded(), legs: [-0.4 * hop / 0.12; 2] }
}

fn bird_peck(tt: f32) -> BirdPose {
    let c = (tt * 1.4).fract();
    let stab = smooth01(0.0, 0.08, c) * (1.0 - smooth01(0.16, 0.3, c)) + smooth01(0.35, 0.42, c) * (1.0 - smooth01(0.48, 0.6, c));
    BirdPose { body: pitched_about(v(0.0, 0.3, 0.0), 0.55 * stab + 0.1, 0.0), head: ax(0.7 * stab), tail: ax(-0.4 * stab), wings: folded(), legs: [-0.55 * stab - 0.1; 2] }
}

fn bird_perch(tt: f32) -> BirdPose {
    let preen = smooth01(0.7, 0.8, (tt * 0.35).sin() * 0.5 + 0.5);
    BirdPose {
        body: Transform::from_xyz(0.0, -0.08, 0.0).with_scale(Vec3::splat(1.0 + 0.08 * (1.0 - preen))),
        head: Quat::from_rotation_y(preen * 2.2) * ax(preen * (0.6 + 0.15 * (tt * 9.0).sin())) * glance(tt, 0.7, 0.6 * (1.0 - preen)),
        tail: Quat::IDENTITY, wings: folded(), legs: [0.15; 2],
    }
}

fn bird_fly(flap: f32, glide: bool, tt: f32) -> BirdPose {
    let a = if glide { 0.12 + 0.06 * (tt * 3.0).sin() } else { 0.85 * (TAU * flap).sin() + 0.1 };
    let wings = [-1.0f32, 1.0].map(|s| Quat::from_rotation_z(s * a) * ax(0.1 * (TAU * flap).cos()));
    BirdPose { body: Transform::from_xyz(0.0, if glide { 0.0 } else { -0.06 * (TAU * flap).sin() }, 0.0).with_rotation(ax(-0.05)), head: ax(-0.1), tail: ax(0.1), wings, legs: [1.55; 2] }
}

fn bird_down() -> BirdPose {
    let r = Quat::from_rotation_z(1.4);
    BirdPose { body: Transform::from_translation(v(0.0, 0.2, 0.0) - r * v(0.0, 0.45, 0.0)).with_rotation(r), head: ax(0.4), tail: Quat::IDENTITY, wings: [Quat::from_rotation_z(-0.3), Quat::from_rotation_y(1.2)], legs: [0.5, 0.3] }
}
