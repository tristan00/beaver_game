use super::meshgen::{build_mesh, hex, mix, v, Mb};
use crate::flow::height_at_world;
use super::sim_view::cell_xz;
use super::Models;
use crate::seasonal::smooth as smooth01;
use crate::sim_driver::BASE_DAYS_PER_SECOND;
use crate::state::Sim;
use bevy::prelude::*;
use sim::predators::WolfState;
use std::collections::{HashMap, VecDeque};
use std::f32::consts::{PI, TAU};

const WOLF_SIZE: f32 = 0.55;
const NECK_PIVOT: Vec3 = Vec3::new(0.0, 1.24, 0.62);
const HEAD_ON_NECK: Vec3 = Vec3::new(0.0, 0.34, 0.3);
const JAW_ON_HEAD: Vec3 = Vec3::new(0.0, -0.055, 0.14);
const EAR_ON_HEAD: Vec3 = Vec3::new(0.09, 0.2, 0.0);
const TAIL_PIVOT: Vec3 = Vec3::new(0.0, 1.27, -0.84);
const LEG_PIVOTS: [Vec3; 4] = [Vec3::new(-0.105, 1.06, 0.46), Vec3::new(0.105, 1.06, 0.46), Vec3::new(-0.105, 1.12, -0.6), Vec3::new(0.105, 1.12, -0.6)];
const FRONT_BONES: (f32, f32) = (0.4, 0.72);
const HIND_BONES: (f32, f32) = (0.46, 0.74);

pub struct WolfPlugin;

impl Plugin for WolfPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AlarmSlaps>()
            .init_resource::<WolfDrawn>()
            .add_systems(Startup, init_wolf_meshes)
            .add_systems(Update, (force_wolf, sync_wolf, animate_wolf, follow_wolf).chain())
            .add_systems(Update, (tail_slaps, force_lookout, select_wolf));
    }
}

pub(super) type GaitTable = [([f32; 4], f32, f32, f32); 3];

pub(super) fn ax(a: f32) -> Quat { Quat::from_rotation_x(a) }

pub(super) fn lerp_t(a: Transform, b: Transform, k: f32) -> Transform {
    Transform::from_translation(a.translation.lerp(b.translation, k))
        .with_rotation(a.rotation.slerp(b.rotation, k))
        .with_scale(a.scale.lerp(b.scale, k))
}

pub(super) fn terrain_slope(h: &sim::Grid<f32>, at: Vec2, yaw: f32) -> Quat {
    let (fwd, right) = (Vec2::new(yaw.sin(), yaw.cos()) * 0.45, Vec2::new(yaw.cos(), -yaw.sin()) * 0.35);
    let dh_f = height_at_world(h, at.x + fwd.x, at.y + fwd.y) - height_at_world(h, at.x - fwd.x, at.y - fwd.y);
    let dh_r = height_at_world(h, at.x + right.x, at.y + right.y) - height_at_world(h, at.x - right.x, at.y - right.y);
    Quat::from_rotation_x((-dh_f / 0.9).atan().clamp(-0.42, 0.42)) * Quat::from_rotation_z((dh_r / 0.7).atan().clamp(-0.32, 0.32))
}

pub(super) fn ease_toward(w: &mut f32, on: bool, rate: f32, dt: f32) {
    *w += (if on { 1.0 } else { 0.0 } - *w) * (1.0 - (-dt * rate).exp());
}

pub(super) fn ground_pt(s: &sim::SimState, xz: Vec2) -> Vec3 {
    let c = crate::flow::world_cell(&s.height, Vec3::new(xz.x, 0.0, xz.y));
    Vec3::new(xz.x, height_at_world(&s.height, xz.x, xz.y) + super::sim_view::land_lift(s, c.0.floor() as i32, c.1.floor() as i32), xz.y)
}

pub(super) fn coat(p: Vec3, n: Vec3, top: [f32; 3], side: [f32; 3], under: [f32; 3], f: (f32, f32, f32), grain: f32) -> [f32; 3] {
    let c = if n.y > 0.0 { mix(side, top, smooth01(0.28, 0.92, n.y)) } else { mix(side, under, smooth01(0.02, 0.52, -n.y)) };
    let g = 1.0 + (p.x * f.0).sin() * (p.y * f.1).sin() * (p.z * f.2).sin() * grain;
    [c[0] * g, c[1] * g, c[2] * g]
}

pub(super) fn env_floats(name: &str) -> Vec<f32> {
    std::env::var(name).map(|v| v.split(',').filter_map(|t| t.trim().parse().ok()).collect()).unwrap_or_default()
}

pub(super) fn gallery_env() -> (f32, Option<usize>) {
    (std::env::var("BC_GALLERY_YAW").ok().and_then(|v| v.parse().ok()).unwrap_or(std::f32::consts::FRAC_PI_2),
     std::env::var("BC_GALLERY_POSE").ok().and_then(|v| v.parse().ok()))
}

pub(super) fn gait_mix(table: &GaitTable, w: Vec3, f: impl Fn(&([f32; 4], f32, f32, f32)) -> f32) -> f32 {
    f(&table[0]) * w.x + f(&table[1]) * w.y + f(&table[2]) * w.z
}

#[allow(clippy::too_many_arguments)]
pub(super) fn quadruped_feet(table: &GaitTable, w: Vec3, m: f32, speed: f32, max_stride: f32, ph: f32, mut feet: [Vec2; 4], reach: (f32, f32), front_lift: f32) -> [Vec2; 4] {
    let (duty, lift) = (gait_mix(table, w, |g| g.1), gait_mix(table, w, |g| g.3) * m);
    let stride = (speed * duty / gait_mix(table, w, |g| g.2)).min(max_stride) * m;
    for (i, f) in feet.iter_mut().enumerate() {
        let p = (ph + gait_mix(table, w, |g| g.0[i])).rem_euclid(1.0);
        let r = if i < 2 { reach.0 } else { reach.1 } * w.z;
        if p < duty {
            f.y += r + stride * (0.5 - p / duty);
        } else {
            let s = (p - duty) / (1.0 - duty);
            f.y += r + stride * (smooth01(0.0, 1.0, s) - 0.5);
            f.x = lift * (PI * s).sin().powf(0.8) * if i < 2 { front_lift } else { 1.0 };
        }
    }
    feet
}

pub(super) fn leg_ik(hip: Vec2, foot: Vec2, (a, b): (f32, f32), knee_back: bool) -> (f32, f32) {
    let d = foot - hip;
    let dist = d.length().clamp((a - b).abs() + 1e-3, a + b - 1e-3);
    let reach = (-d.y).atan2(-d.x);
    let at_hip = ((a * a + dist * dist - b * b) / (2.0 * a * dist)).clamp(-1.0, 1.0).acos();
    let at_knee = ((a * a + b * b - dist * dist) / (2.0 * a * b)).clamp(-1.0, 1.0).acos();
    let s = if knee_back { 1.0 } else { -1.0 };
    (reach + s * at_hip, -s * (PI - at_knee))
}

pub(super) fn quadruped_legs(body: Transform, pivots: [Vec3; 4], front: (f32, f32), hind: (f32, f32), feet: [Vec2; 4]) -> [(f32, f32); 4] {
    let (pitch, _, _) = body.rotation.to_euler(EulerRot::XYZ);
    std::array::from_fn(|k| {
        let hip = body.transform_point(pivots[k]);
        let (up, low) = leg_ik(Vec2::new(hip.y, hip.z), feet[k], if k < 2 { front } else { hind }, k < 2);
        (up - pitch, low)
    })
}

#[derive(Resource)]
pub(super) struct WolfMeshes {
    body: Handle<Mesh>,
    neck: Handle<Mesh>,
    head: Handle<Mesh>,
    jaw: Handle<Mesh>,
    ear: Handle<Mesh>,
    tail: Handle<Mesh>,
    upper: [Handle<Mesh>; 2],
    lower: [Handle<Mesh>; 2],
}

#[derive(Component)]
struct WolfRig {
    body: Entity,
    neck: Entity,
    head: Entity,
    jaw: Entity,
    ears: [Entity; 2],
    tail: Entity,
    upper: [Entity; 4],
    lower: [Entity; 4],
    phase: f32,
    moving: f32,
    gait: Vec3,
    last: Vec3,
    kill_t: f32,
    kill_w: f32,
    pursue_w: f32,
    howl_w: f32,
}

#[derive(Component)]
struct SimWolf(u32);

#[derive(Component)]
struct GalleryWolf { pace: f32, kill: bool }

fn fur(p: Vec3, n: Vec3) -> [f32; 3] {
    coat(p, n, hex(0x46433f), hex(0x8e8981), hex(0xd9d3c7), (41.0, 37.0, 29.0), 0.05)
}

fn furred(mb: &mut Mb, f: impl FnOnce(&mut Mb)) {
    let start = mb.len();
    f(mb);
    mb.paint(start, |p, n, _| fur(p, n));
}

fn body_mesh(mb: &mut Mb) {
    let rings = [
        (v(0.0, 1.17, -0.93), 0.02, 0.02), (v(0.0, 1.18, -0.88), 0.1, 0.12), (v(0.0, 1.19, -0.76), 0.16, 0.19),
        (v(0.0, 1.19, -0.58), 0.18, 0.22), (v(0.0, 1.19, -0.38), 0.16, 0.2), (v(0.0, 1.16, -0.15), 0.17, 0.25),
        (v(0.0, 1.12, 0.1), 0.19, 0.32), (v(0.0, 1.11, 0.32), 0.2, 0.35), (v(0.0, 1.15, 0.52), 0.19, 0.31),
        (v(0.0, 1.21, 0.66), 0.15, 0.23), (v(0.0, 1.26, 0.72), 0.06, 0.08),
    ];
    furred(mb, |mb| mb.loft(&rings, 16, [0.0; 3]));
}

fn neck_mesh(mb: &mut Mb) {
    let (up, start) = (HEAD_ON_NECK, mb.len());
    mb.loft(&[(v(0.0, -0.22, -0.22), 0.06, 0.06), (v(0.0, -0.12, -0.1), 0.16, 0.24), (up * 0.2, 0.17, 0.24), (up * 0.6, 0.145, 0.185), (up * 0.95, 0.125, 0.135), (up * 1.06, 0.05, 0.05)], 14, [0.0; 3]);
    mb.paint(start, |p, n, _| {
        let ruff = smooth01(0.15, 0.72, n.z) * smooth01(0.28, -0.05, p.y);
        mix(fur(p, n), hex(0xd9d3c7), ruff * 0.42)
    });
}

fn head_mesh(mb: &mut Mb) {
    let (dark, pale) = (hex(0x4b4843), hex(0xa29c92));
    furred(mb, |mb| {
        mb.ellipsoid_g(v(0.0, 0.06, 0.06), v(0.175, 0.16, 0.185), dark, dark, 14, 9);
        mb.loft(&[(v(0.0, 0.05, 0.08), 0.03, 0.03), (v(0.0, 0.04, 0.14), 0.15, 0.135), (v(0.0, 0.02, 0.26), 0.118, 0.106), (v(0.0, -0.005, 0.36), 0.094, 0.086), (v(0.0, -0.015, 0.42), 0.078, 0.074), (v(0.0, -0.015, 0.45), 0.032, 0.03)], 12, dark);
    });
    let start = mb.len();
    for s in [-1.0f32, 1.0] { mb.ellipsoid_r(v(0.12 * s, -0.04, 0.06), v(0.102, 0.115, 0.125), Quat::from_rotation_z(0.32 * s), pale); }
    mb.paint(start, |p, n, c| mix(c, fur(p, n), 0.55));
    mb.ellipsoid(v(0.0, -0.004, 0.45), v(0.048, 0.037, 0.032), hex(0x1a1816));
    for s in [-1.0f32, 1.0] {
        mb.ellipsoid(v(0.08 * s, 0.092, 0.2), v(0.036, 0.025, 0.02), hex(0xd49a32));
        mb.ellipsoid(v(0.083 * s, 0.092, 0.215), v(0.016, 0.016, 0.01), hex(0x1a1816));
        mb.ellipsoid(v(0.089 * s, 0.098, 0.222), v(0.006, 0.006, 0.006), hex(0xfff8e6));
        mb.ellipsoid_r(v(0.08 * s, 0.122, 0.2), v(0.048, 0.013, 0.026), Quat::from_rotation_z(0.25 * s), dark);
        mb.cyl(v(0.04 * s, -0.04, 0.36), v(0.038 * s, -0.088, 0.37), 0.012, 0.002, hex(0xf6f2e8), hex(0xf6f2e8), 4);
    }
}

fn jaw_mesh(mb: &mut Mb) {
    let cream = hex(0xe2d9c8);
    mb.ellipsoid_r(v(0.0, -0.015, 0.135), v(0.072, 0.038, 0.165), ax(-0.04), cream);
    mb.ellipsoid_r(v(0.0, 0.006, 0.145), v(0.048, 0.016, 0.12), ax(-0.04), hex(0x9a4a4a));
    for s in [-1.0f32, 1.0] {
        mb.cyl(v(0.036 * s, 0.0, 0.23), v(0.034 * s, 0.038, 0.24), 0.009, 0.002, hex(0xf6f2e8), hex(0xf6f2e8), 4);
    }
}

fn ear_mesh(mb: &mut Mb) {
    let dark = hex(0x4b4843);
    let mid = hex(0x7c766e);
    mb.ellipsoid_g(v(0.0, 0.08, -0.006), v(0.058, 0.105, 0.034), dark, mid, 8, 5);
    mb.ellipsoid_g(v(0.0, 0.075, 0.016), v(0.036, 0.078, 0.016), hex(0xc6b4a0), hex(0xdad0c2), 6, 4);
}

fn tail_mesh(mb: &mut Mb) {
    let start = mb.len();
    mb.loft(&[(v(0.0, 0.03, 0.05), 0.03, 0.03), (v(0.0, 0.0, -0.02), 0.07, 0.07), (v(0.0, -0.12, -0.12), 0.1, 0.1), (v(0.0, -0.3, -0.2), 0.12, 0.12), (v(0.0, -0.5, -0.24), 0.11, 0.11), (v(0.0, -0.66, -0.25), 0.07, 0.07), (v(0.0, -0.74, -0.25), 0.02, 0.02)], 12, [0.0; 3]);
    mb.paint(start, |p, n, _| mix(fur(p, n), hex(0x1f1d1a), smooth01(-0.5, -0.62, p.y)));
}

fn upper_mesh(mb: &mut Mb, front: bool) {
    let (len, start) = (if front { FRONT_BONES.0 } else { HIND_BONES.0 }, mb.len());
    if front {
        mb.ellipsoid_g(v(0.0, 0.04, 0.01), v(0.105, 0.13, 0.135), [0.0; 3], [0.0; 3], 10, 6);
        mb.loft(&[(v(0.0, 0.14, 0.02), 0.02, 0.02), (v(0.0, 0.08, 0.02), 0.1, 0.13), (v(0.0, -0.15, 0.0), 0.09, 0.11), (v(0.0, -len, 0.0), 0.072, 0.076), (v(0.0, -len - 0.05, 0.0), 0.02, 0.02)], 10, [0.0; 3]);
        mb.ellipsoid_g(v(0.0, -len, 0.0), v(0.074, 0.074, 0.078), [0.0; 3], [0.0; 3], 8, 5);
    } else {
        mb.ellipsoid_g(v(0.0, 0.04, -0.02), v(0.125, 0.16, 0.175), [0.0; 3], [0.0; 3], 10, 6);
        mb.loft(&[(v(0.0, 0.16, -0.02), 0.02, 0.02), (v(0.0, 0.08, -0.03), 0.12, 0.17), (v(0.0, -0.14, 0.0), 0.11, 0.15), (v(0.0, -len, 0.0), 0.076, 0.09), (v(0.0, -len - 0.05, 0.0), 0.02, 0.02)], 10, [0.0; 3]);
        mb.ellipsoid_g(v(0.0, -len, 0.0), v(0.078, 0.08, 0.092), [0.0; 3], [0.0; 3], 8, 5);
    }
    mb.paint(start, |p, n, _| fur(p, n));
}

fn lower_mesh(mb: &mut Mb, front: bool) {
    let (len, leg, start) = (if front { FRONT_BONES.1 } else { HIND_BONES.1 }, hex(0xb3ab9e), mb.len());
    if front {
        mb.loft(&[(v(0.0, 0.05, 0.0), 0.02, 0.02), (v(0.0, 0.0, 0.0), 0.072, 0.076), (v(0.0, -0.22, 0.0), 0.058, 0.064), (v(0.0, -len + 0.14, 0.0), 0.042, 0.048), (v(0.0, -len + 0.06, 0.02), 0.042, 0.046), (v(0.0, -len + 0.03, 0.03), 0.02, 0.02)], 8, leg);
    } else {
        let hock = v(0.0, -0.36, -0.15);
        mb.loft(&[(v(0.0, 0.05, 0.0), 0.02, 0.02), (v(0.0, 0.0, 0.0), 0.076, 0.09), (hock * 0.5, 0.058, 0.072), (hock, 0.045, 0.055), (v(0.0, -len + 0.08, -0.02), 0.04, 0.045), (v(0.0, -len + 0.03, 0.0), 0.02, 0.02)], 8, leg);
    }
    mb.paint(start, |p, n, c| mix(fur(p, n), c, smooth01(-0.14, -0.46, p.y)));
    mb.ellipsoid(v(0.0, -len + 0.035, 0.05), v(0.058, 0.038, 0.085), hex(0x86807a));
    mb.ellipsoid(v(0.0, -len + 0.012, 0.06), v(0.05, 0.012, 0.07), hex(0x2c2926));
}

fn init_wolf_meshes(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    commands.insert_resource(WolfMeshes {
        body: build_mesh(&mut meshes, body_mesh),
        neck: build_mesh(&mut meshes, neck_mesh),
        head: build_mesh(&mut meshes, head_mesh),
        jaw: build_mesh(&mut meshes, jaw_mesh),
        ear: build_mesh(&mut meshes, ear_mesh),
        tail: build_mesh(&mut meshes, tail_mesh),
        upper: [build_mesh(&mut meshes, |m| upper_mesh(m, true)), build_mesh(&mut meshes, |m| upper_mesh(m, false))],
        lower: [build_mesh(&mut meshes, |m| lower_mesh(m, true)), build_mesh(&mut meshes, |m| lower_mesh(m, false))],
    });
}

#[derive(Resource, Default)]
pub struct WolfDrawn(pub Vec<(u32, Vec3)>);

impl WolfDrawn {
    pub fn at(&self, id: u32) -> Option<Vec3> { self.0.iter().find(|w| w.0 == id).map(|w| w.1) }
}

#[derive(Resource, Default)]
pub struct AlarmSlaps { pub count: u32, pub amp: f32 }

const SLAP_EVERY: f32 = 2.5;

#[allow(clippy::too_many_arguments)]
fn tail_slaps(
    mut commands: Commands, sim: Res<Sim>, orbit: Res<crate::camera::OrbitCamera>,
    mut slaps: ResMut<AlarmSlaps>, render: Res<super::RenderClock>, mut slap_times: ResMut<super::TailSlapTimes>,
    mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, mut puff_mesh: ResMut<super::effects::PuffMesh>,
    mut ring: Local<Option<(Handle<Mesh>, Handle<Mesh>)>>, mut next: Local<HashMap<u64, f32>>,
) {
    if render.1 <= 0.0 { return; }
    let now = render.0;
    let s = &sim.0;
    next.retain(|id, _| s.predators.alarms.iter().any(|b| b.0 == *id));
    for &id in &s.predators.alarms {
        let due = next.entry(id.0).or_insert(now);
        if now < *due { continue; }
        *due = now + SLAP_EVERY;
        let Some(at) = slap_spot(s, id) else { continue };
        if let Some(sentry) = s.work.place(id).and_then(|p| p.slots.iter().find_map(|sl| sl.beaver)) {
            slap_times.0.insert(sentry.0, render.0);
        }
        let (r_mesh, p_mesh) = ring.get_or_insert_with(|| {
            let r = build_mesh(&mut meshes, |mb| {
                mb.lathe(Mat4::IDENTITY, &[(1.0, 0.0), (0.82, 0.0)], 40, [1.0; 3], [1.0; 3], false);
                mb.lathe(Mat4::IDENTITY, &[(0.58, 0.0), (0.44, 0.0)], 32, [1.0; 3], [1.0; 3], false);
            });
            let p = build_mesh(&mut meshes, |mb| {
                for k in 0..6 {
                    let a = k as f32 * TAU / 6.0;
                    let q = Quat::from_rotation_y(-a) * Quat::from_rotation_z(-0.42);
                    mb.ellipsoid_m(Mat4::from_rotation_translation(q, v(a.cos() * 0.22, 0.28 + 0.06 * (k % 2) as f32, a.sin() * 0.22)) * Mat4::from_scale(v(0.08, 0.24, 0.08)), 6, 4, [0.92, 0.97, 1.0], [1.0; 3]);
                }
                mb.ellipsoid_g(v(0.0, 0.36, 0.0), v(0.11, 0.34, 0.11), [0.92, 0.97, 1.0], [1.0; 3], 7, 4);
            });
            (r, p)
        });
        super::effects::splash(&mut commands, r_mesh.clone(), p_mesh.clone(), &mut materials, &mut puff_mesh, at + Vec3::Y * 0.08, 0.25);
        slaps.count = slaps.count.wrapping_add(1);
        slaps.amp = (1.3 - orbit.target.distance(at) / 90.0).clamp(0.25, 1.2);
    }
}

pub(super) fn slap_spot(s: &sim::SimState, id: sim::buildings::BuildingId) -> Option<Vec3> {
    let b = s.buildings.building(id)?;
    let (w, h) = b.kind.spec().footprint;
    let center = (b.pos.0 + w / 2, b.pos.1 + h / 2);
    let inside = |c: (usize, usize)| c.0 >= b.pos.0 && c.0 < b.pos.0 + w && c.1 >= b.pos.1 && c.1 < b.pos.1 + h;
    let (c, _) = (-4i32..=4).flat_map(|dy| (-4i32..=4).map(move |dx| (dx, dy)))
        .filter_map(|(dx, dy)| {
            let c = ((center.0 as i32 + dx).max(0) as usize, (center.1 as i32 + dy).max(0) as usize);
            let d = *s.water.depth.get(c.0, c.1)?;
            (d > 0.05).then_some((c, (inside(c) as usize) * 100 + (dx * dx + dy * dy) as usize))
        }).min_by_key(|x| x.1)?;
    let xz = cell_xz(s, (c.0 as f32 + 0.5, c.1 as f32 + 0.5));
    Some(Vec3::new(xz.x, height_at_world(&s.height, xz.x, xz.y) + s.water.depth.get(c.0, c.1).copied().unwrap_or(0.0), xz.y))
}

fn ring_spot(s: &sim::SimState, centre: (f32, f32), ring: f32, steps: usize) -> Option<(f32, f32)> {
    (0..steps).map(|k| k as f32 / steps as f32 * TAU).find_map(|a| {
        let cell = ((centre.0 + ring * a.cos()).max(0.0) as usize, (centre.1 + ring * a.sin()).max(0.0) as usize);
        sim::predators::walkable(s, cell).then_some((cell.0 as f32 + 0.5, cell.1 as f32 + 0.5))
    })
}

fn force_wolf(mut sim: ResMut<Sim>, mut done: Local<bool>) {
    if *done || !sim.0.colony.is_founded() || sim.0.agents.by_id.is_empty() { return; }
    let Ok(how) = std::env::var("BC_WOLF") else { *done = true; return; };
    let s = &mut sim.0;
    let close = how.starts_with("close");
    let near = close || how.starts_with("near");
    if s.time_days < how.split_once(':').and_then(|(_, d)| d.parse().ok()).unwrap_or(0.0) { return; }
    let outdoor: Vec<_> = s.agents.by_id.values().filter(|a| !a.inside && matches!(s.nav.surface_at(a.cell), Some(sim::nav::Surface::Land))).map(|a| a.cell).collect();
    let dry_round = |c: (usize, usize)| (-8i32..=8).all(|dy| (-8i32..=8).all(|dx| {
        !matches!(s.nav.surface_at(((c.0 as i32 + dx).max(0) as usize, (c.1 as i32 + dy).max(0) as usize)), Some(sim::nav::Surface::Water | sim::nav::Surface::Canal))
    }));
    let prey = outdoor.iter().copied().find(|&c| dry_round(c)).or(outdoor.first().copied());
    if near && prey.is_none() { return; }
    *done = true;
    if !sim::predators::summon(s) { warn!("BC_WOLF: no edge of the map a wolf could walk in from"); return; }
    if let (true, Some(home)) = (near, prey) {
        let ring = if close { 20.0 } else { sim::predators::WOLF_SIGHT - 2.0 };
        if let (Some(p), Some(w)) = (ring_spot(s, (home.0 as f32, home.1 as f32), ring, 32), s.predators.wolves.last_mut()) { w.pos = p; }
    }
    info!("BC_WOLF: a wolf is on the map");
}

fn force_lookout(mut sim: ResMut<Sim>, mut orbit: ResMut<crate::camera::OrbitCamera>, mut stage: Local<u8>) {
    use sim::buildings::BuildingKind;
    if *stage >= 3 || std::env::var_os("BC_LOOKOUT").is_none() || !sim.0.colony.is_founded() { return; }
    let s = &mut sim.0;
    let Some(near) = s.agents.by_id.values().next().map(|a| a.cell) else { return };
    let build = |s: &mut sim::SimState, kind: BuildingKind| -> Option<sim::buildings::BuildingId> {
        let pos = (3..40usize).flat_map(|r| (0..=2 * r).flat_map(move |i| [(near.0 + i - r, near.1 - r), (near.0 + i - r, near.1 + r), (near.0 - r, near.1 + i - r), (near.0 + r, near.1 + i - r)])).find(|&p| s.check_site(kind, p).is_ok())?;
        let id = s.place_site(kind, pos).ok()?;
        for &(g, a) in &kind.spec().cost { let _ = s.work.deliver(id, g, a); }
        let _ = s.work.add_labour(id, kind.spec().work);
        Some(id)
    };
    match *stage {
        0 => { if !s.has_building(BuildingKind::home()) { build(s, BuildingKind::home()); } *stage = 1; }
        1 if s.has_building(BuildingKind::home()) => {
            *stage = if BuildingKind::all().find(|k| k.watches()).and_then(|k| build(s, k)).is_some() { 2 } else { warn!("BC_LOOKOUT: no site for a lookout"); 3 };
        }
        2 => {
            let Some(b) = s.buildings.buildings.iter().find(|b| b.kind.watches() && b.is_complete()).map(|b| (b.id, sim::predators::lookout_centre(b))) else { return };
            let _ = s.apply(sim::Command::StaffBuilding { building: b.0, delta: 1 });
            orbit.target = ground_pt(s, cell_xz(s, b.1));
            let cam = env_floats("BC_LOOKOUT");
            orbit.distance = cam.first().copied().unwrap_or(90.0);
            if let Some(&p) = cam.get(1) { orbit.pitch = p; }
            if let Some(&y) = cam.get(2) { orbit.yaw = y; }
            info!("BC_LOOKOUT: a manned lookout at {:?}", b.1);
            *stage = 3;
            if let (Some(p), Some(w)) = (ring_spot(s, b.1, sim::predators::LOOKOUT_SIGHT - 8.0, 64), s.predators.wolves.first_mut()) { w.pos = p; }
        }
        _ => {}
    }
}

fn select_wolf(sim: Res<Sim>, sel: Option<ResMut<crate::flow::Selection>>) {
    let Some(first) = sim.0.predators.wolves.first() else { return };
    if std::env::var_os("BC_SELECT_WOLF").is_none() { return; }
    if let Some(mut sel) = sel {
        if !matches!(*sel, crate::flow::Selection::Wolf(k) if sim.0.predators.wolf(k).is_some()) {
            *sel = crate::flow::Selection::Wolf(first.id);
        }
    }
}

fn follow_wolf(sim: Res<Sim>, mut orbit: ResMut<crate::camera::OrbitCamera>, rigs: Query<&Transform, With<SimWolf>>, mut spec: Local<Option<Vec<f32>>>) {
    let p = spec.get_or_insert_with(|| env_floats("BC_WOLF_CAM"));
    if p.is_empty() || sim.0.predators.wolves.is_empty() { return; }
    if let Some(tr) = rigs.iter().next() {
        orbit.target = tr.translation;
        orbit.distance = p[0];
        if let Some(&y) = p.get(1) { orbit.yaw = y; }
        if let Some(&pt) = p.get(2) { orbit.pitch = pt; }
    }
}

#[derive(Component, Default)]
pub(super) struct WolfTrack {
    samples: VecDeque<(f64, Vec2)>,
    instance: u64,
    shown: Option<Vec2>,
}

impl WolfTrack {
    pub(super) fn record(&mut self, instance: u64, t: f64, p: Vec2) { self.record_with(instance, t, p, 8.0); }

    pub(super) fn record_with(&mut self, instance: u64, t: f64, p: Vec2, jump: f32) {
        if self.instance != instance { self.samples.clear(); self.instance = instance; }
        match self.samples.back() {
            Some(&(last, _)) if last >= t => return,
            Some(&(_, q)) if q.distance(p) > jump => self.samples.clear(),
            _ => {}
        }
        self.samples.push_back((t, p));
        while self.samples.len() > 64 { self.samples.pop_front(); }
    }

    pub(super) fn at(&self, t: f64) -> Option<(Vec2, Option<Vec2>)> {
        let &(t0, first) = self.samples.front()?;
        if t <= t0 { return Some((first, None)); }
        let Some(k) = self.samples.iter().position(|s| s.0 > t) else { return Some((self.samples.back()?.1, None)); };
        let ((ta, a), (tb, b)) = (self.samples[k - 1], self.samples[k]);
        let d = b - a;
        Some((a.lerp(b, ((t - ta) / (tb - ta)).clamp(0.0, 1.0) as f32), (d.length() > 1e-4).then(|| d.normalize())))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn advance(&mut self, s: &sim::SimState, track: &sim::wildlife::Track, pos: (f32, f32), jump: f32, snap: f32, now: f64, dt: f32, smoothing: f32) -> (Vec2, Option<Vec2>) {
        let here = cell_xz(s, pos);
        for &(t, p) in &track.0 { self.record_with(s.instance, t, cell_xz(s, p), jump); }
        self.record_with(s.instance, s.time_days, here, jump);
        let (aim, going) = self.at(now).unwrap_or((here, None));
        let k = crate::sim_driver::ease_k(dt, 10.0, smoothing);
        let xz = match self.shown { Some(p) if p.distance(aim) < snap => p.lerp(aim, k), _ => aim };
        self.shown = Some(xz);
        (xz, going)
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_wolf(
    mut commands: Commands, sim: Res<Sim>, time: Res<Time>, clock: Option<Res<crate::sim_driver::SimClock>>,
    meshes: Option<Res<WolfMeshes>>, models: Option<Res<Models>>, mut drawn: ResMut<WolfDrawn>,
    mut epoch: Local<Option<u64>>,
    mut q: Query<(Entity, &SimWolf, &mut Transform, &mut WolfTrack, &mut Visibility), With<WolfRig>>,
) {
    let _p = ::sim::prof::scope("game/sync wolf");
    let (Some(wm), Some(m)) = (meshes, models) else { return };
    let (s, dt) = (&sim.0, time.delta_secs());
    let fresh = *epoch != Some(s.instance);
    *epoch = Some(s.instance);
    let smoothing = clock.as_ref().map_or(1.0, |c| c.speed.smoothing());
    let now = clock.as_ref().map_or(s.time_days, |c| c.render_days(s.time_days));
    drawn.0.clear();
    let mut shown = Vec::new();
    for (e, id, mut tr, mut track, mut vis) in &mut q {
        let Some(wolf) = (!fresh).then(|| s.predators.wolf(id.0)).flatten() else { commands.entity(e).despawn(); continue; };
        shown.push(id.0);
        let hidden = crate::fog_render::unexplored(s, wolf.cell());
        vis.set_if_neq(if hidden { Visibility::Hidden } else { Visibility::Inherited });
        let (xz, going) = track.advance(s, &wolf.track, wolf.pos, 8.0, 4.0, now, dt, smoothing);
        tr.translation = ground_pt(s, xz);
        if !hidden { drawn.0.push((id.0, tr.translation)); }
        let yaw = going.map_or(wolf.heading, |d| d.x.atan2(d.y));
        let want = Quat::from_rotation_y(yaw) * terrain_slope(&s.height, xz, yaw);
        tr.rotation = tr.rotation.slerp(want, crate::sim_driver::ease_k(dt, 8.0, smoothing));
    }
    for wolf in s.predators.wolves.iter().filter(|w| !shown.contains(&w.id)) {
        let xz = cell_xz(s, wolf.pos);
        let root = spawn_rig(&mut commands, &wm, &m, Transform::from_translation(ground_pt(s, xz)).with_rotation(Quat::from_rotation_y(wolf.heading) * terrain_slope(&s.height, xz, wolf.heading)));
        let mut track = WolfTrack::default();
        track.record(s.instance, s.time_days, xz);
        commands.entity(root).insert((SimWolf(wolf.id), track, Visibility::Inherited));
    }
}

fn spawn_rig(commands: &mut Commands, wm: &WolfMeshes, m: &Models, at: Transform) -> Entity {
    let mesh = |h: &Handle<Mesh>| (Mesh3d(h.clone()), MeshMaterial3d(m.white.clone()));
    let root = commands.spawn((at.with_scale(Vec3::splat(WOLF_SIZE)), Visibility::Inherited)).id();
    let body = commands.spawn((Transform::default(), Visibility::Inherited, ChildOf(root))).id();
    commands.spawn((Mesh3d(m.blob.clone()), MeshMaterial3d(m.blob_mat.clone()), Transform::from_xyz(0.0, 0.05, 0.0).with_scale(Vec3::new(0.45, 1.0, 1.15)), bevy::light::NotShadowCaster, ChildOf(root)));
    commands.spawn((mesh(&wm.body), Transform::default(), ChildOf(body)));
    let neck = commands.spawn((mesh(&wm.neck), Transform::from_translation(NECK_PIVOT), ChildOf(body))).id();
    let head = commands.spawn((mesh(&wm.head), Transform::from_translation(HEAD_ON_NECK), ChildOf(neck))).id();
    let jaw = commands.spawn((mesh(&wm.jaw), Transform::from_translation(JAW_ON_HEAD), ChildOf(head))).id();
    let ears = [-1.0f32, 1.0].map(|s| commands.spawn((mesh(&wm.ear), Transform::from_translation(EAR_ON_HEAD * Vec3::new(s, 1.0, 1.0)), ChildOf(head))).id());
    let tail = commands.spawn((mesh(&wm.tail), Transform::from_translation(TAIL_PIVOT), ChildOf(body))).id();
    let (mut upper, mut lower) = ([Entity::PLACEHOLDER; 4], [Entity::PLACEHOLDER; 4]);
    for (k, &pivot) in LEG_PIVOTS.iter().enumerate() {
        let (f, len) = if k < 2 { (0, FRONT_BONES.0) } else { (1, HIND_BONES.0) };
        upper[k] = commands.spawn((mesh(&wm.upper[f]), Transform::from_translation(pivot), ChildOf(body))).id();
        lower[k] = commands.spawn((mesh(&wm.lower[f]), Transform::from_xyz(0.0, -len, 0.0), ChildOf(upper[k]))).id();
    }
    commands.entity(root).insert(WolfRig { body, neck, head, jaw, ears, tail, upper, lower, phase: 0.0, moving: 0.0, gait: Vec3::Y, last: at.translation, kill_t: 0.0, kill_w: 0.0, pursue_w: 0.0, howl_w: 0.0 });
    root
}

pub(super) fn spawn_gallery_wolves(commands: &mut Commands, wm: &WolfMeshes, m: &Models, centre: Vec3, ground: impl Fn(f32, f32) -> f32) {
    let (yaw, only) = gallery_env();
    let (roam, charge) = (sim::predators::WOLF_ROAM_PER_DAY, sim::predators::WOLF_CHARGE_PER_DAY);
    for (i, (pace, kill)) in [(0.0, false), (roam * 0.4, false), (roam, false), (charge, false), (0.0, true)].into_iter().enumerate() {
        if only.is_some_and(|o| o != i) { continue; }
        let x = if only.is_some() { centre.x } else { centre.x + (i as f32 - 2.0) * 2.2 };
        let root = spawn_rig(commands, wm, m, Transform::from_xyz(x, ground(x, centre.z), centre.z).with_rotation(Quat::from_rotation_y(yaw)));
        commands.entity(root).insert(GalleryWolf { pace, kill });
    }
}

#[derive(Clone, Copy)]
struct Pose { body: Transform, neck: Quat, head: Quat, jaw: f32, ear: f32, tail: Quat, feet: [Vec2; 4] }

impl Pose {
    fn lerp(self, o: Pose, k: f32) -> Pose {
        Pose {
            body: lerp_t(self.body, o.body, k),
            neck: self.neck.slerp(o.neck, k),
            head: self.head.slerp(o.head, k),
            jaw: self.jaw + (o.jaw - self.jaw) * k,
            ear: self.ear + (o.ear - self.ear) * k,
            tail: self.tail.slerp(o.tail, k),
            feet: std::array::from_fn(|i| self.feet[i].lerp(o.feet[i], k)),
        }
    }
}

fn rest_feet() -> [Vec2; 4] { LEG_PIVOTS.map(|p| Vec2::new(0.0, p.z + if p.z > 0.0 { 0.04 } else { -0.02 })) }

const GAITS: GaitTable = [([0.25, 0.75, 0.0, 0.5], 0.62, 1.2, 0.12), ([0.0, 0.5, 0.5, 0.0], 0.42, 1.9, 0.17), ([0.55, 0.65, 0.0, 0.1], 0.3, 2.6, 0.24)];

fn gait_pose(rig: &WolfRig, speed: f32, t: f32) -> Pose {
    let (w, m, c, idle, p) = (rig.gait, rig.moving, rig.phase * TAU, 1.0 - rig.moving, rig.pursue_w);
    let feet = quadruped_feet(&GAITS, w, m, speed, 1.15, rig.phase, rest_feet(), (0.08, -0.04), 1.1);
    let bob = (-0.02 * w.x - 0.03 * w.y) * (2.0 * c).cos() + 0.06 * w.z * (c + 0.6).sin() - 0.05 * w.z - 0.07 * p;
    let pitch = 0.11 * w.z * (c - 0.9).sin() + 0.02 * w.x * (2.0 * c).sin() + 0.06 * p;
    let body = Transform::from_xyz(0.0, bob * m + idle * 0.006 * (t * 2.4).sin(), 0.0).with_rotation(ax(pitch * m));
    let sniff = smooth01(0.55, 0.75, (t * 0.21).sin() * 0.5 + 0.5) * (1.0 - p);
    let look = (t * 0.37).sin() * 0.55 + (t * 0.83).sin() * 0.15;
    let neck = Quat::from_rotation_y(idle * look * (1.0 - sniff)) * ax(idle * (-0.1 + 0.85 * sniff) + m * (0.25 * w.x + 0.35 * w.y + 0.6 * w.z + 0.28 * p + 0.05 * w.x * (2.0 * c).sin()));
    let head = ax(idle * (0.1 + 0.35 * sniff + 0.04 * (t * 7.0).sin() * sniff) + m * (0.05 * w.y - 0.25 * w.z - 0.2 * p));
    let tail = ax(0.15 + m * (0.15 * w.x + 0.3 * w.y + 0.95 * w.z + 0.35 * p + 0.05 * (2.0 * c).sin())) * Quat::from_rotation_z((t * 1.3).sin() * 0.1 * idle + c.sin() * 0.12 * m);
    Pose { body, neck, head, jaw: 0.04 * m * w.z + 0.16 * p, ear: 0.15 - 0.4 * p - 0.25 * m * w.z, tail, feet }
}

fn howl_pose(t: f32) -> Pose {
    let b = (t * 2.4).sin();
    Pose {
        body: Transform::from_xyz(0.0, -0.02 + 0.01 * b, 0.0).with_rotation(ax(-0.08)),
        neck: ax(-0.55 + 0.04 * b),
        head: ax(-0.62 + 0.03 * b),
        jaw: 0.24 + 0.06 * (t * 3.5).sin().abs(),
        ear: -0.35,
        tail: ax(0.25) * Quat::from_rotation_z(0.08 * (t * 1.2).sin()),
        feet: rest_feet(),
    }
}

fn kill_pose(k: f32, loop_recover: bool) -> Pose {
    let recover = if loop_recover { smooth01(1.65, 2.15, k) } else { 0.0 };
    let crouch = smooth01(0.0, 0.2, k) * (1.0 - smooth01(0.2, 0.32, k));
    let (leap, air, landed) = (smooth01(0.2, 0.5, k) * (1.0 - recover), (PI * smooth01(0.22, 0.5, k)).sin(), smooth01(0.45, 0.6, k) * (1.0 - recover));
    let shake = if k > 0.6 { (k * 26.0).sin() * (0.4 * (1.0 - smooth01(1.1, 1.35, k)) + 0.16) * (1.0 - recover) } else { 0.0 };
    let body = Transform::from_xyz(0.0, -0.16 * crouch + 0.22 * air - 0.1 * landed, 0.85 * leap).with_rotation(ax(0.1 * crouch - 0.25 * air + 0.22 * landed));
    let mut feet = rest_feet();
    for (i, f) in feet.iter_mut().enumerate() {
        let (s, ahead, high) = if i < 2 { (smooth01(0.2, 0.5, k), 0.95, 0.3) } else { (smooth01(0.3, 0.62, k), 0.85, 0.2) };
        f.y += ahead * s * (1.0 - recover);
        f.x = high * (PI * s).sin() * (1.0 - recover);
    }
    Pose {
        body,
        neck: Quat::from_rotation_y(shake * 0.5) * ax(0.15 * crouch - 0.2 * air + 0.75 * landed),
        head: Quat::from_rotation_y(shake) * Quat::from_rotation_z(shake * 0.4) * ax(0.2 * crouch + 0.45 * landed),
        jaw: 0.48 * air + 0.14 * landed + 0.08 * shake.abs(),
        ear: -0.65 * (1.0 - recover) + 0.15 * recover,
        tail: ax(0.2 + 0.9 * air + 0.35 * landed) * Quat::from_rotation_z(shake * 0.3),
        feet,
    }
}

fn animate_wolf(
    time: Res<Time>, render: Res<super::RenderClock>, sim: Res<Sim>,
    mut rigs: Query<(&mut WolfRig, &Transform, Option<&GalleryWolf>, Option<&SimWolf>)>,
    mut parts: Query<&mut Transform, Without<WolfRig>>,
) {
    let raw_dt = time.delta_secs().clamp(1e-4, 0.1);
    for (mut rig, root, gallery, id) in &mut rigs {
        let (t, dt) = if gallery.is_some() { (time.elapsed_secs(), raw_dt) } else { (render.0, render.1) };
        let (pace, killing, pursuing, howling) = match (gallery, id.and_then(|id| sim.0.predators.wolf(id.0))) {
            (Some(g), _) => (g.pace, g.kill, g.pace > sim::predators::WOLF_ROAM_PER_DAY * 1.2, false),
            (None, Some(w)) => (
                w.pace,
                matches!(w.state, WolfState::Attack { .. }),
                matches!(w.state, WolfState::Pursue { .. }),
                matches!(w.state, WolfState::Roam) && (sim.0.time_days - w.arrived < 0.04 || sim.0.time_days < w.rest_until()),
            ),
            (None, None) => continue,
        };
        let speed = pace * BASE_DAYS_PER_SECOND / WOLF_SIZE;
        if dt > 0.0 {
            let moved = root.translation.xz().distance(rig.last.xz()) / dt;
            rig.last = root.translation;
            ease_toward(&mut rig.moving, speed > 0.1 && (gallery.is_some() || moved > 0.05), 5.0, dt);
            let (walk, gallop) = (1.0 - smooth01(1.2, 2.4, speed), smooth01(6.0, 8.5, speed));
            rig.gait = rig.gait.lerp(Vec3::new(walk, 1.0 - walk - gallop, gallop), 1.0 - (-dt * 5.0).exp());
            rig.phase = (rig.phase + dt * gait_mix(&GAITS, rig.gait, |g| g.2) * rig.moving).rem_euclid(1.0);
            if killing {
                rig.kill_t = if rig.kill_w < 0.01 { 0.0 } else { rig.kill_t + dt };
                if gallery.is_some() { rig.kill_t %= 2.2; }
            }
            ease_toward(&mut rig.kill_w, killing, if killing { 14.0 } else { 4.0 }, dt);
            ease_toward(&mut rig.pursue_w, pursuing, 6.0, dt);
            let still = rig.moving < 0.15;
            ease_toward(&mut rig.howl_w, howling && still, 3.0, dt);
        }
        let mut pose = gait_pose(&rig, speed, t);
        if rig.howl_w > 0.001 { pose = pose.lerp(howl_pose(t), rig.howl_w); }
        if rig.kill_w > 0.001 { pose = pose.lerp(kill_pose(rig.kill_t, gallery.is_some()), rig.kill_w); }
        if let Ok(mut tr) = parts.get_mut(rig.body) { *tr = pose.body; }
        let mut set_rot = |e: Entity, rot: Quat| if let Ok(mut tr) = parts.get_mut(e) { tr.rotation = rot; };
        set_rot(rig.neck, pose.neck);
        set_rot(rig.head, pose.head);
        set_rot(rig.jaw, ax(pose.jaw));
        for (k, &s) in [-1.0f32, 1.0].iter().enumerate() {
            set_rot(rig.ears[k], Quat::from_rotation_z(-0.35 * s) * ax(pose.ear));
        }
        set_rot(rig.tail, pose.tail);
        for (k, (up, low)) in quadruped_legs(pose.body, LEG_PIVOTS, FRONT_BONES, HIND_BONES, pose.feet).into_iter().enumerate() {
            set_rot(rig.upper[k], ax(up));
            set_rot(rig.lower[k], ax(low));
        }
    }
}
