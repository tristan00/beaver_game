use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::Indices;
use bevy::prelude::*;
use bevy::render::render_resource::PrimitiveTopology;

pub struct RapidsPlugin;

impl Plugin for RapidsPlugin {
    fn build(&self, app: &mut App) { app.add_systems(Startup, setup).add_systems(Update, update); }
}

#[derive(Resource)]
struct Spray { mesh: Handle<Mesh>, entity: Entity, clock: f32, refresh: f32, instance: u64, sources: Vec<(Vec3, Vec2, f32)>, last_cam: Option<(Vec3, Vec3, f32)> }

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let mesh = meshes.add(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()));
    let material = materials.add(StandardMaterial { base_color: Color::WHITE, unlit: true, alpha_mode: AlphaMode::Blend, cull_mode: None, ..default() });
    let entity = commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material), Transform::IDENTITY, Visibility::Hidden, NoFrustumCulling, bevy::light::NotShadowCaster)).id();
    commands.insert_resource(Spray { mesh, entity, clock: 0.0, refresh: 0.0, instance: u64::MAX, sources: Vec::new(), last_cam: None });
}

#[allow(clippy::too_many_arguments)]
fn update(
    sim: Res<crate::state::Sim>, time: Res<Time>, orbit: Res<crate::camera::OrbitCamera>, clock: Option<Res<crate::sim_driver::SimClock>>,
    camera: Query<&GlobalTransform, With<crate::camera::MainCamera>>, hud: Option<Res<crate::hud::ActiveLens>>,
    mut spray: ResMut<Spray>, mut meshes: ResMut<Assets<Mesh>>, mut visibility: Query<&mut Visibility>, mut transforms: Query<&mut Transform>,
) {
    let Some(camera) = camera.iter().next() else { return; };
    let paused = clock.as_ref().is_some_and(|c| c.paused);
    let dt = if paused { 0.0 } else { time.delta_secs().min(0.1) };
    spray.clock += dt;
    spray.refresh -= dt;
    let lens = hud.as_ref().is_some_and(|h| h.0 != crate::hud::MapLens::World);
    if let Ok(mut v) = visibility.get_mut(spray.entity) { v.set_if_neq(if lens { Visibility::Hidden } else { Visibility::Inherited }); }
    if lens { return; }
    let s = &sim.0;
    let mut refreshed = false;
    if spray.refresh <= 0.0 || spray.instance != s.instance {
        refreshed = true;
        spray.instance = s.instance;
        spray.refresh = 0.3;
        spray.sources.clear();
        let center = crate::flow::world_cell(&s.height, orbit.target);
        let n = s.height.width() as i32;
        for y in ((center.1 as i32 - 70).max(0)..(center.1 as i32 + 70).min(n)).step_by(2) {
            for x in ((center.0 as i32 - 70).max(0)..(center.0 as i32 + 70).min(n)).step_by(2) {
                let (x, y) = (x as usize, y as usize);
                let depth = *s.water.depth.get(x, y).unwrap_or(&0.0);
                if depth < 0.04 || depth > 2.5 || s.water.ice_cover(x, y) > 0.15 || crate::fog_render::unexplored(s, (x, y)) { continue; }
                let (u, v) = s.water.velocity.get(x, y).copied().unwrap_or((0.0, 0.0));
                let vel = Vec2::new(u, v);
                let speed = vel.length();
                let froude = speed / (9.81 * depth).sqrt();
                if speed < 0.5 || froude < 0.6 { continue; }
                let xz = crate::flow::cell_xz(&s.height, (x as f32 + 0.5, y as f32 + 0.5));
                let height = crate::flow::height_at_world(&s.height, xz.x, xz.y) + s.water.dam_height.get(x, y).copied().unwrap_or(0.0) + depth + 0.025;
                let strength = ((froude - 0.5) * 0.8).clamp(0.0, 1.0);
                spray.sources.push((Vec3::new(xz.x, height, xz.y), vel, strength));
            }
        }
        spray.sources.sort_by(|a, b| a.0.distance_squared(camera.translation()).total_cmp(&b.0.distance_squared(camera.translation())));
        spray.sources.truncate(80);
        for wf in &s.water.env.water.waterfalls {
            if wf.drop_m < 0.25 || wf.discharge_m3_s < 1e-3 || crate::fog_render::unexplored(s, (wf.origin_x, wf.origin_y)) {
                continue;
            }
            let dx = wf.landing_x as f32 - center.0;
            let dy = wf.landing_y as f32 - center.1;
            if dx * dx + dy * dy > 85.0 * 85.0 { continue; }
            let xz = crate::flow::cell_xz(&s.height, (wf.landing_x as f32 + 0.5, wf.landing_y as f32 + 0.5));
            let dir = match wf.dir {
                sim::env::FaceDir::North => Vec2::new(0.0, -1.0),
                sim::env::FaceDir::South => Vec2::new(0.0, 1.0),
                sim::env::FaceDir::West => Vec2::new(-1.0, 0.0),
                sim::env::FaceDir::East => Vec2::new(1.0, 0.0),
            };
            let strength = (0.5 + wf.drop_m * 0.25 + wf.discharge_m3_s * 0.35).clamp(0.5, 1.0);
            spray.sources.push((Vec3::new(xz.x, wf.landing_z + 0.08, xz.y), dir * (0.9 + wf.drop_m * 0.35), strength));
            spray.sources.push((Vec3::new(xz.x, wf.landing_z + 0.14, xz.y), -dir * 0.45, strength * 0.85));
        }
        spray.sources.truncate(120);
    }
    let cam_sig = (camera.translation(), camera.forward().as_vec3(), spray.clock);
    if !refreshed && spray.last_cam == Some(cam_sig) { return; }
    spray.last_cam = Some(cam_sig);
    let origin = orbit.target + Vec3::Y * 4.0;
    if let Ok(mut tr) = transforms.get_mut(spray.entity) { tr.translation = origin; }
    let right = camera.right().as_vec3();
    let up = camera.up().as_vec3();
    let normal = -camera.forward().as_vec3();
    let mut pos = Vec::new();
    let mut normals = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    for &(orig, vel, strength) in &spray.sources {
        for k in 0..4 {
            let seed = (orig.x * 12.9898 + orig.z * 78.233 + k as f32 * 34.17).sin() * 43758.547;
            let hash = seed.fract().abs();
            let phase = (spray.clock * (1.25 + hash * 0.5) + hash).fract();
            let lift = (0.20 + strength * 0.48) * 4.0 * phase * (1.0 - phase);
            let side = Vec2::new(-vel.y, vel.x).normalize_or_zero() * (hash - 0.5) * 0.9;
            let drift = vel * phase * 0.55 + side;
            let center = orig + Vec3::new(drift.x, lift, drift.y) - origin;
            let width = (0.024 + hash * 0.028) * (0.5 + strength);
            let length = width * (1.3 + phase * 1.2);
            let base = pos.len() as u32;
            let alpha = (1.0 - phase) * strength * 0.72;
            pos.push(center.to_array());
            normals.push(normal.to_array());
            colors.push([0.86, 0.95, 1.0, alpha]);
            for rim in [center - right * width, center - up * length, center + right * width, center + up * length] {
                pos.push(rim.to_array());
                normals.push(normal.to_array());
                colors.push([0.86, 0.95, 1.0, 0.0]);
            }
            for i in 0..4u32 {
                indices.extend_from_slice(&[base, base + 1 + i, base + 1 + (i + 1) % 4]);
            }
        }
    }
    if let Some(mut mesh) = meshes.get_mut(&spray.mesh) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
        mesh.insert_indices(Indices::U32(indices));
    }
}
