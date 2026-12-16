use crate::camera::OrbitCamera;
use crate::state::Sim;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

pub struct WeatherRenderPlugin;

impl Plugin for WeatherRenderPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (spawn_precip, spawn_surface_fx))
            .add_systems(Update, (fall, surface_fx).after(crate::sim_driver::step_sim));
    }
}

const RAIN: usize = 900;
const SNOW: usize = 700;

#[derive(Resource)]
struct PrecipFx {
    rain_mesh: Handle<Mesh>,
    snow_mesh: Handle<Mesh>,
    rain_entity: Entity,
    snow_entity: Entity,
    last_sig: Option<(u32, IVec3, IVec3, u8, u8)>,
}

fn spawn_precip(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let mat = materials.add(StandardMaterial { base_color: Color::WHITE, unlit: true, alpha_mode: AlphaMode::Blend, cull_mode: None, ..default() });
    let rain_mesh = meshes.add(fx_mesh());
    let snow_mesh = meshes.add(fx_mesh());
    let rain_entity = commands.spawn((Mesh3d(rain_mesh.clone()), MeshMaterial3d(mat.clone()), Transform::IDENTITY, Visibility::Hidden, NotShadowCaster, bevy::camera::visibility::NoFrustumCulling)).id();
    let snow_entity = commands.spawn((Mesh3d(snow_mesh.clone()), MeshMaterial3d(mat), Transform::IDENTITY, Visibility::Hidden, NotShadowCaster, bevy::camera::visibility::NoFrustumCulling)).id();
    commands.insert_resource(PrecipFx { rain_mesh, snow_mesh, rain_entity, snow_entity, last_sig: None });
}

fn hash(i: u32, salt: u32) -> f32 {
    let mut z = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (salt as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

pub fn wind_direction(days: f64) -> Vec2 { Vec2::from_angle(1.1 + 0.6 * (days as f32 * 0.37).sin()) }

fn wrap(x: f32, centre: f32, width: f32) -> f32 {
    centre + (x - centre + width * 0.5).rem_euclid(width) - width * 0.5
}

fn fx_mesh() -> Mesh {
    Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0; 3]; 3])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 3])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0; 4]; 3])
        .with_inserted_indices(bevy::mesh::Indices::U32(vec![0, 1, 2]))
}

fn write_precip_mesh(meshes: &mut Assets<Mesh>, handle: &Handle<Mesh>, pos: Vec<[f32; 3]>, col: Vec<[f32; 4]>, idx: Vec<u32>) -> bool {
    if pos.is_empty() { return false; }
    let Some(mut mesh) = meshes.get_mut(handle) else { return false; };
    let n = pos.len();
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; n]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    mesh.insert_indices(bevy::mesh::Indices::U32(idx));
    true
}

#[allow(clippy::too_many_arguments)]
fn fall(
    time: Res<Time>,
    clock: Option<Res<crate::sim_driver::SimClock>>,
    sim: Option<Res<Sim>>,
    wind_state: Option<Res<crate::entities_render::foliage::Wind>>,
    orbit: Option<Res<OrbitCamera>>,
    mut anim_t: Local<f32>,
    mut fx: ResMut<PrecipFx>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut vis: Query<&mut Visibility>,
    mut transforms: Query<&mut Transform>,
) {
    let Some(orbit) = orbit else { return };
    if !clock.as_ref().is_some_and(|c| c.paused) && !wind_state.as_ref().is_some_and(|w| w.paused) {
        *anim_t = (*anim_t + time.delta_secs()).rem_euclid(10_000.0);
    }
    let (rain_mm, snow_mm, wind) = if let Some(s) = &sim {
        let now = s.0.water.sky.at(s.0.time_days);
        (now.rain * 1000.0, now.snow * 1000.0, wind_direction(s.0.time_days) * now.wind)
    } else if let Some(w) = wind_state {
        (w.rain * 12.0, w.snow * 7.0, w.direction * w.strength)
    } else {
        return;
    };
    let amount = |mm: f32| if mm < 0.4 { 0.0 } else { (0.35 + mm / 22.0).min(1.0) };
    let (rain_on, snow_on) = (amount(rain_mm), amount(snow_mm));
    if let Ok(mut v) = vis.get_mut(fx.rain_entity) { v.set_if_neq(if rain_on > 0.0 { Visibility::Inherited } else { Visibility::Hidden }); }
    if let Ok(mut v) = vis.get_mut(fx.snow_entity) { v.set_if_neq(if snow_on > 0.0 { Visibility::Inherited } else { Visibility::Hidden }); }
    if rain_on == 0.0 && snow_on == 0.0 {
        fx.last_sig = None;
        return;
    }
    let t = *anim_t;
    let d = orbit.distance;
    let eye = orbit.eye();
    let sig = (t.to_bits(), (orbit.target * 2.0).as_ivec3(), (eye * 2.0).as_ivec3(), (rain_on * 255.0) as u8, (snow_on * 255.0) as u8);
    if fx.last_sig == Some(sig) {
        return;
    }
    fx.last_sig = Some(sig);
    let near_sq = (d * 0.24).max(3.5).powi(2);
    let (w, h) = ((d * 0.95).clamp(10.0, 145.0), (d * 0.65).clamp(8.0, 110.0));
    let c = orbit.target;
    let origin = c + Vec3::Y * 4.0;
    let scale = (d / 40.0).clamp(0.4, 4.0);
    let sq = scale.sqrt();
    let clip_pos = |pos: Vec3| -> bool {
        if pos.distance_squared(eye) < near_sq { return true; }
        if let Some(s) = &sim {
            let cell_f = crate::flow::world_cell(&s.0.height, pos);
            let cell = (cell_f.0.max(0.0) as usize, cell_f.1.max(0.0) as usize);
            if crate::fog_render::unexplored(&s.0, cell) { return true; }
            let floor_y = crate::flow::height_at_world(&s.0.height, pos.x, pos.z) + s.0.water.depth.get(cell.0, cell.1).copied().unwrap_or(0.0);
            if pos.y < floor_y + 0.15 { return true; }
        }
        false
    };
    if rain_on > 0.0 {
        if let Ok(mut tr) = transforms.get_mut(fx.rain_entity) { tr.translation = origin; }
        let count = (rain_on * RAIN as f32).ceil() as u32;
        let lean = wind * 0.55;
        let up = Vec3::new(-lean.x, 1.0, -lean.y).normalize() * (0.24 * sq);
        let half_w = 0.015 * sq;
        let (mut pos, mut col, mut idx) = (Vec::with_capacity(count as usize * 4), Vec::with_capacity(count as usize * 4), Vec::with_capacity(count as usize * 6));
        for i in 0..count {
            let (hx, hz, hy) = (hash(i, 1), hash(i, 2), hash(i, 3));
            let fallen = t * (11.0 + 4.0 * hash(i, 4)) * sq + hy * h;
            let p = Vec3::new(wrap(hx * 600.0 + lean.x * fallen, c.x, w), c.y + h * 0.8 - fallen.rem_euclid(h), wrap(hz * 600.0 + lean.y * fallen, c.z, w));
            if clip_pos(p) { continue; }
            let side = up.cross(eye - p).normalize_or(Vec3::X) * half_w;
            let rel = p - origin;
            let base = pos.len() as u32;
            pos.push((rel - up - side).to_array());
            pos.push((rel - up + side).to_array());
            pos.push((rel + up + side).to_array());
            pos.push((rel + up - side).to_array());
            col.push([0.74, 0.84, 0.94, 0.25]);
            col.push([0.74, 0.84, 0.94, 0.25]);
            col.push([0.74, 0.84, 0.94, 0.06]);
            col.push([0.74, 0.84, 0.94, 0.06]);
            idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        let shown = write_precip_mesh(&mut meshes, &fx.rain_mesh, pos, col, idx);
        if let Ok(mut v) = vis.get_mut(fx.rain_entity) { v.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden }); }
    }
    if snow_on > 0.0 {
        if let Ok(mut tr) = transforms.get_mut(fx.snow_entity) { tr.translation = origin; }
        let count = (snow_on * SNOW as f32).ceil() as u32;
        let view_fwd = (c - eye).normalize_or(Vec3::NEG_Z);
        let right = view_fwd.cross(Vec3::Y).normalize_or(Vec3::X);
        let cam_up = right.cross(view_fwd).normalize_or(Vec3::Y);
        let rad = 0.042 * sq;
        let (mut pos, mut col, mut idx) = (Vec::with_capacity(count as usize * 4), Vec::with_capacity(count as usize * 4), Vec::with_capacity(count as usize * 6));
        for i in 0..count {
            let (hx, hz, hy) = (hash(i, 1), hash(i, 2), hash(i, 3));
            let fallen = t * (1.1 + 0.6 * hash(i, 4)) * sq + hy * h;
            let sway = (t * (0.8 + hash(i, 5)) + hx * 6.3).sin() * 0.4 * scale;
            let p = Vec3::new(wrap(hx * 600.0 + wind.x * fallen * 1.5 + sway, c.x, w), c.y + h * 0.8 - fallen.rem_euclid(h), wrap(hz * 600.0 + wind.y * fallen * 1.5, c.z, w));
            if clip_pos(p) { continue; }
            let (sa, ca) = (t * (1.1 + hx) + hy * 6.0).sin_cos();
            let u = (right * ca + cam_up * sa) * rad;
            let v = (-right * sa + cam_up * ca) * (rad * 0.72);
            let rel = p - origin;
            let base = pos.len() as u32;
            pos.push((rel - u).to_array());
            pos.push((rel - v).to_array());
            pos.push((rel + u).to_array());
            pos.push((rel + v).to_array());
            let tint = [0.95, 0.97, 1.0, 0.78];
            col.extend_from_slice(&[tint; 4]);
            idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        let shown = write_precip_mesh(&mut meshes, &fx.snow_mesh, pos, col, idx);
        if let Ok(mut v) = vis.get_mut(fx.snow_entity) { v.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden }); }
    }
}

#[derive(Resource)]
struct SurfaceFx { mesh: Handle<Mesh>, entity: Entity, trees: Vec<Vec3>, next_refresh: f32, last_sig: Option<(u32, IVec3)> }

fn spawn_surface_fx(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let mesh = meshes.add(fx_mesh());
    let mat = materials.add(StandardMaterial { base_color: Color::WHITE, unlit: true, alpha_mode: AlphaMode::Blend, cull_mode: None, ..default() });
    let entity = commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat), Transform::IDENTITY, Visibility::Hidden, NotShadowCaster, bevy::camera::visibility::NoFrustumCulling)).id();
    commands.insert_resource(SurfaceFx { mesh, entity, trees: Vec::new(), next_refresh: 0.0, last_sig: None });
}

#[allow(clippy::too_many_arguments)]
fn surface_fx(
    sim: Option<Res<Sim>>,
    wind: Res<crate::entities_render::foliage::Wind>,
    orbit: Option<Res<OrbitCamera>>,
    mut fx: ResMut<SurfaceFx>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut vis: Query<&mut Visibility>,
    mut transforms: Query<&mut Transform>,
) {
    let Some(orbit) = orbit else { return; };
    let enabled = wind.rain > 0.02 || wind.autumn > 0.05;
    if let Ok(mut v) = vis.get_mut(fx.entity) { v.set_if_neq(if enabled { Visibility::Inherited } else { Visibility::Hidden }); }
    if !enabled { return; }
    let t = wind.time;
    let sig = (t.to_bits(), (orbit.target * 2.0).as_ivec3());
    if fx.last_sig == Some(sig) { return; }
    fx.last_sig = Some(sig);
    if t >= fx.next_refresh {
        fx.next_refresh = t + 1.0;
        fx.trees.clear();
        if let Some(s) = &sim {
            for r in s.0.resources.items().iter().filter(|r| r.kind.is_tree() && !r.snag) {
                let Some(species) = r.species.filter(|sp| !sp.row().look.evergreen) else { continue; };
                let p = crate::flow::cell_world(&s.0.height, (r.cell.0 as f32 + 0.5, r.cell.1 as f32 + 0.5));
                if p.distance_squared(orbit.target) > 45.0 * 45.0 || crate::fog_render::unexplored(&s.0, r.cell) { continue; }
                let height = (species.row().look.centre + species.row().look.radius[1]) * crate::entities_render::sim_sync::growing_scale(sim::forestry::TreeStage::of_age(r.age_days), r.growth()).y;
                fx.trees.push(p + Vec3::Y * (height * 0.75).max(0.4));
                if fx.trees.len() >= 48 { break; }
            }
        } else {
            for i in 0..16 { fx.trees.push(Vec3::new((i % 4) as f32 * 4.0 - 6.0, 4.0, (i / 4) as f32 * 3.0 - 4.0)); }
        }
    }
    let origin = orbit.target + Vec3::Y * 3.0;
    if let Ok(mut tr) = transforms.get_mut(fx.entity) { tr.translation = origin; }
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    let mut quad = |points: [Vec3; 4], color: [f32; 4]| {
        let base = positions.len() as u32;
        for p in points {
            positions.push((p - origin).to_array());
            colors.push(color);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    };
    let radius = (orbit.distance * 0.4).clamp(5.0, 30.0);
    for i in 0..(96.0 * wind.rain) as u32 {
        let phase = (t * (1.4 + hash(i, 4) * 0.7) + hash(i, 3)).fract();
        let x = orbit.target.x + (hash(i, 1) * 2.0 - 1.0) * radius;
        let z = orbit.target.z + (hash(i, 2) * 2.0 - 1.0) * radius;
        let y = if let Some(s) = &sim {
            let c = crate::flow::world_cell(&s.0.height, Vec3::new(x, 0.0, z));
            let cell = (c.0.max(0.0) as usize, c.1.max(0.0) as usize);
            if crate::fog_render::unexplored(&s.0, cell) { continue; }
            let depth = s.0.water.depth.get(cell.0, cell.1).copied().unwrap_or(0.0);
            if depth <= 0.02 || s.0.water.ice_cover(cell.0, cell.1) > 0.15 { continue; }
            crate::flow::height_at_world(&s.0.height, x, z) + depth
        } else {
            0.0
        };
        let center = Vec3::new(x, y + 0.02, z);
        let r = 0.025 + phase * 0.17;
        let color = [0.76, 0.88, 0.95, (1.0 - phase) * 0.42];
        for k in 0..10 {
            let a = k as f32 * std::f32::consts::TAU / 10.0;
            let b = (k + 1) as f32 * std::f32::consts::TAU / 10.0;
            let u = Vec3::new(a.cos(), 0.0, a.sin());
            let v = Vec3::new(b.cos(), 0.0, b.sin());
            quad([center + u * r, center + v * r, center + v * (r + 0.012), center + u * (r + 0.012)], color);
        }
    }
    for (i, &orig) in fx.trees.iter().enumerate().take((48.0 * wind.autumn) as usize) {
        let phase = (t * (0.16 + hash(i as u32, 7) * 0.08) + hash(i as u32, 5)).fract();
        let drift = wind.direction * wind.strength * phase * 1.4;
        let ground = sim.as_ref().map_or(0.0, |s| crate::flow::height_at_world(&s.0.height, orig.x, orig.z));
        let center = orig + Vec3::new(drift.x + (t * 1.8 + i as f32).sin() * 0.25, -phase * (orig.y - ground).max(0.0), drift.y + (t * 1.4 + i as f32).cos() * 0.22);
        let spin = Quat::from_euler(EulerRot::XYZ, t * 1.6 + i as f32, t * 1.2, t * 0.8);
        let a = spin * Vec3::X * 0.075;
        let b = spin * Vec3::Z * 0.13;
        quad([center - a, center - b, center + a, center + b], [0.62 + hash(i as u32, 9) * 0.20, 0.24 + hash(i as u32, 10) * 0.18, 0.05, (1.0 - phase).min(0.3) * 3.0]);
    }
    let shown = write_precip_mesh(&mut meshes, &fx.mesh, positions, colors, indices);
    if let Ok(mut v) = vis.get_mut(fx.entity) { v.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden }); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_meshes_keep_matching_attributes_when_particle_counts_change() {
        let mut meshes = Assets::<Mesh>::default();
        let handle = meshes.add(fx_mesh());
        for n in [4, 120, 1088, 12] {
            let indices = (0..n as u32).step_by(4).flat_map(|i| [i, i + 1, i + 2, i, i + 2, i + 3]).collect();
            assert!(write_precip_mesh(&mut meshes, &handle, vec![[0.0; 3]; n], vec![[1.0; 4]; n], indices));
            let mesh = meshes.get(&handle).unwrap();
            assert_eq!(mesh.attributes().count(), 3);
            assert!(mesh.attributes().all(|(_, values)| values.len() == n));
            assert!(mesh.indices().unwrap().iter().all(|i| i < n));
        }
        assert!(!write_precip_mesh(&mut meshes, &handle, vec![], vec![], vec![]));
    }
}
