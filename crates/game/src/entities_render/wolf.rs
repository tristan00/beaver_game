use super::meshgen::{build_mesh, v};
use crate::flow::height_at_world;
use super::sim_view::cell_xz;
use crate::state::Sim;
use bevy::prelude::*;
use sim::predators::WolfState;
use std::collections::{HashMap, VecDeque};
use std::f32::consts::TAU;

pub struct WolfPlugin;

impl Plugin for WolfPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AlarmSlaps>().init_resource::<WolfDrawn>()
            .add_systems(Update, (sync_wolf,tail_slaps));
    }
}

#[derive(Component)]
pub(super) struct SimWolf(u32);

pub(super) fn terrain_slope(h: &sim::Grid<f32>, at: Vec2, yaw: f32) -> Quat {
    let (fwd, right) = (Vec2::new(yaw.sin(), yaw.cos()) * 0.45, Vec2::new(yaw.cos(), -yaw.sin()) * 0.35);
    let dh_f = height_at_world(h, at.x + fwd.x, at.y + fwd.y) - height_at_world(h, at.x - fwd.x, at.y - fwd.y);
    let dh_r = height_at_world(h, at.x + right.x, at.y + right.y) - height_at_world(h, at.x - right.x, at.y - right.y);
    Quat::from_rotation_x((-dh_f / 0.9).atan().clamp(-0.42, 0.42)) * Quat::from_rotation_z((dh_r / 0.7).atan().clamp(-0.32, 0.32))
}

pub(super) fn ground_pt(s: &sim::SimState, xz: Vec2) -> Vec3 {
    let c = crate::flow::world_cell(&s.height, Vec3::new(xz.x, 0.0, xz.y));
    Vec3::new(xz.x, height_at_world(&s.height, xz.x, xz.y) + super::sim_view::land_lift(s, c.0.floor() as i32, c.1.floor() as i32), xz.y)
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
pub(super) fn sync_wolf(
    mut commands: Commands, sim: Res<Sim>, time: Res<Time>, clock: Option<Res<crate::sim_driver::SimClock>>,
    mut drawn: ResMut<WolfDrawn>,
    mut epoch: Local<Option<u64>>,
    mut q: Query<(Entity, &SimWolf, &mut Transform, &mut WolfTrack, &mut Visibility, &mut super::authored::Motion)>,
) {
    let (s, dt) = (&sim.0, time.delta_secs());
    let fresh = *epoch != Some(s.instance);
    *epoch = Some(s.instance);
    let smoothing = clock.as_ref().map_or(1.0, |c| c.speed.smoothing());
    let now = clock.as_ref().map_or(s.time_days, |c| c.render_days(s.time_days));
    drawn.0.clear();
    let mut shown = Vec::new();
    for (e, id, mut tr, mut track, mut vis, mut motion) in &mut q {
        let Some(wolf) = (!fresh).then(|| s.predators.wolf(id.0)).flatten() else { commands.entity(e).despawn(); continue; };
        shown.push(id.0);
        motion.clip = if matches!(wolf.state, WolfState::Attack { .. }) { "Attack" } else if matches!(wolf.state, WolfState::Roam) && (s.time_days < wolf.rest_until() || !wolf.kind.awake(s.time_days)) { "Rest" } else { "Move" };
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
        let root = commands.spawn((Transform::from_translation(ground_pt(s, xz)).with_rotation(Quat::from_rotation_y(wolf.heading) * terrain_slope(&s.height, xz, wolf.heading)).with_scale(Vec3::splat(wolf.kind.size())), super::authored::Motion {species:wolf.kind.index(),clip:"Idle",altitude:0.0})).id();
        let mut track = WolfTrack::default();
        track.record(s.instance, s.time_days, xz);
        commands.entity(root).insert((SimWolf(wolf.id), track, Visibility::Inherited));
    }
}
