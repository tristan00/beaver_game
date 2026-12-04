use super::meshgen::Mb;
use bevy::prelude::*;

#[derive(Component)]
pub struct Grow {
    pub base: Vec3,
    pub from: Vec3,
    pub since: f32,
    pub secs: f32,
}

#[derive(Component)]
pub struct Puff {
    age: f32,
    life: f32,
    from: Vec3,
    to: Vec3,
    rise: f32,
    splash: bool,
    step: usize,
}

#[derive(Resource, Default)]
pub struct PuffMesh {
    mesh: Option<Handle<Mesh>>,
    puff_mats: Vec<Handle<StandardMaterial>>,
    splash_mats: Vec<Handle<StandardMaterial>>,
}

const FADE_STEPS: usize = 12;

fn fade_pool<'a>(pool: &'a mut Vec<Handle<StandardMaterial>>, materials: &mut Assets<StandardMaterial>, color: [f32; 4], double_sided: bool) -> &'a [Handle<StandardMaterial>] {
    if pool.is_empty() {
        let [r, g, b, a] = color;
        *pool = (0..FADE_STEPS).map(|i| {
            let k = 1.0 - i as f32 / FADE_STEPS as f32;
            materials.add(StandardMaterial {
                base_color: Color::srgba(r, g, b, a * k),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided,
                cull_mode: if double_sided { None } else { Some(bevy::render::render_resource::Face::Back) },
                ..default()
            })
        }).collect();
    }
    pool
}

pub fn grow(clock: Res<super::RenderClock>, mut commands: Commands, mut q: Query<(Entity, &Grow, &mut Transform)>) {
    for (e, g, mut tr) in &mut q {
        let k = ((clock.0 - g.since) / g.secs).clamp(0.0, 1.0);
        let k = k * k * (3.0 - 2.0 * k);
        tr.scale = g.base * g.from.lerp(Vec3::ONE, k);
        if k >= 1.0 {
            commands.entity(e).remove::<Grow>();
        }
    }
}

#[derive(Component)]
pub struct Fall {
    pub from: Vec3,
    pub to: Vec3,
    pub since: f32,
    pub secs: f32,
}

pub fn falls(clock: Res<super::RenderClock>, mut commands: Commands, mut q: Query<(Entity, &Fall, &mut Transform, &mut Visibility)>) {
    for (e, f, mut tr, mut vis) in &mut q {
        if clock.0 < f.since {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        vis.set_if_neq(Visibility::Inherited);
        let k = ((clock.0 - f.since) / f.secs).clamp(0.0, 1.0);
        if clock.0 - f.since >= f.secs {
            commands.entity(e).despawn();
            continue;
        }
        tr.translation = f.from.lerp(f.to, k) + Vec3::Y * (0.12 * 4.0 * k * (1.0 - k));
        tr.rotation = Quat::from_rotation_x(0.30 * k * k);
    }
}

pub fn puff(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>, pool: &mut PuffMesh, at: Vec3, size: f32) {
    let m = pool.mesh.get_or_insert_with(|| {
        let mut mb = Mb::new();
        let c = [0.78, 0.7, 0.58];
        for (x, z, r) in [(0.0, 0.0, 0.55), (0.45, 0.2, 0.4), (-0.4, 0.25, 0.42), (0.1, -0.45, 0.38), (-0.25, -0.3, 0.35)] {
            mb.ellipsoid(Vec3::new(x, r * 0.6, z), Vec3::new(r, r * 0.7, r), c);
        }
        meshes.add(mb.build())
    }).clone();
    let mat = fade_pool(&mut pool.puff_mats, materials, [0.86, 0.8, 0.7, 0.6], false)[0].clone();
    let from = Vec3::splat(size * 0.3);
    commands.spawn((Mesh3d(m), MeshMaterial3d(mat), Transform::from_translation(at).with_scale(from), bevy::light::NotShadowCaster, Puff { age: 0.0, life: 1.1, from, to: Vec3::splat(size * 1.2), rise: 0.4, splash: false, step: 0 }));
}

pub fn splash(commands: &mut Commands, ring: Handle<Mesh>, plume: Handle<Mesh>, materials: &mut Assets<StandardMaterial>, pool: &mut PuffMesh, at: Vec3, delay: f32) {
    let mat = fade_pool(&mut pool.splash_mats, materials, [0.95, 0.98, 1.0, 0.9], true)[0].clone();
    let from = Vec3::splat(0.3);
    let init = if delay > 0.0 { Vec3::ZERO } else { from };
    commands.spawn((Mesh3d(ring), MeshMaterial3d(mat.clone()), Transform::from_translation(at).with_scale(init), bevy::light::NotShadowCaster, Puff { age: -delay, life: 1.4, from, to: Vec3::new(3.6, 1.0, 3.6), rise: 0.0, splash: true, step: 0 }));
    let p_from = Vec3::new(0.45, 0.35, 0.45);
    let p_init = if delay > 0.0 { Vec3::ZERO } else { p_from };
    commands.spawn((Mesh3d(plume), MeshMaterial3d(mat), Transform::from_translation(at).with_scale(p_init), bevy::light::NotShadowCaster, Puff { age: -delay, life: 0.62, from: p_from, to: Vec3::new(1.05, 1.25, 1.05), rise: 1.15, splash: true, step: 0 }));
}

pub fn puffs(clock: Res<super::RenderClock>, pool: Res<PuffMesh>, mut commands: Commands, mut q: Query<(Entity, &mut Puff, &mut Transform, &mut MeshMaterial3d<StandardMaterial>)>) {
    let dt = clock.1;
    if dt <= 0.0 { return; }
    for (e, mut p, mut tr, mut mat) in &mut q {
        p.age += dt;
        if p.age < 0.0 {
            tr.scale = Vec3::ZERO;
            continue;
        }
        let k = (p.age / p.life).min(1.0);
        if k >= 1.0 {
            commands.entity(e).despawn();
            continue;
        }
        tr.scale = p.from.lerp(p.to, 1.0 - (1.0 - k) * (1.0 - k));
        tr.translation.y += dt * p.rise;
        let step = ((k * FADE_STEPS as f32) as usize).min(FADE_STEPS - 1);
        if step != p.step {
            p.step = step;
            let list = if p.splash { &pool.splash_mats } else { &pool.puff_mats };
            if let Some(h) = list.get(step) { mat.0 = h.clone(); }
        }
    }
}
