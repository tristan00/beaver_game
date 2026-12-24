use bevy::light::CascadeShadowConfigBuilder;
use bevy::prelude::*;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};

#[derive(Resource, Clone, Copy, Debug)]
pub struct OrbitCamera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

impl OrbitCamera {
    pub const MIN_DISTANCE: f32 = 5.0;
    pub const MAX_DISTANCE: f32 = 400.0;
    pub const MAX_PITCH: f32 = 1.55;
    pub const MIN_PITCH: f32 = 0.05;

    pub fn clamp(&mut self) {
        self.pitch = self.pitch.clamp(Self::MIN_PITCH, Self::MAX_PITCH);
        self.distance = self.distance.clamp(Self::MIN_DISTANCE, Self::MAX_DISTANCE);
    }

    pub fn eye(&self) -> Vec3 {
        let dir = Vec3::new(self.yaw.sin() * self.pitch.cos(), self.pitch.sin(), self.yaw.cos() * self.pitch.cos());
        self.target + dir * self.distance
    }

    pub(crate) fn transform(&self) -> Transform {
        Transform::from_translation(self.eye()).looking_at(self.target, Vec3::Y)
    }
}

#[derive(Component)]
pub struct MainCamera;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(OrbitCamera { target: Vec3::new(0.0, 6.0, 0.0), yaw: 0.8, pitch: 0.7, distance: 150.0 })
            .insert_resource(ClearColor(Color::srgb(0.55, 0.75, 0.92)))
            .add_systems(Startup, spawn_camera)
            .add_systems(Update, adapt_shadows)
            .add_systems(PostUpdate, apply_orbit.before(bevy::transform::TransformSystems::Propagate));
    }

    fn finish(&self, app: &mut App) {
        if let Some(mut s) = app.world_mut().get_resource_mut::<bevy::light::cluster::GlobalClusterSettings>() {
            s.gpu_clustering = None;
        }
    }
}

fn shadow_delay(enabled: bool, dt: f32, elapsed: f32) -> f32 {
    if (enabled && dt > 0.023) || (!enabled && dt < 0.018) {
        elapsed + dt.min(0.05)
    } else {
        (elapsed - dt).max(0.0)
    }
}

fn adapt_shadows(time: Res<Time<Real>>, mut sun: Query<&mut DirectionalLight>, mut elapsed: Local<f32>) {
    let Ok(mut light) = sun.single_mut() else { return };
    let enabled = light.shadow_maps_enabled;
    *elapsed = shadow_delay(enabled, time.delta_secs(), *elapsed);
    if *elapsed >= if enabled { 0.12 } else { 4.0 } {
        light.shadow_maps_enabled = !enabled;
        *elapsed = 0.0;
    }
}

#[test]
fn shadow_pressure_ignores_isolated_stalls() {
    assert!(shadow_delay(true, 1.0, 0.0) < 0.12);
    assert!((0..5).fold(0., |t, _| shadow_delay(true, 0.029, t)) >= 0.12);
    assert_eq!(shadow_delay(false, 0.029, 0.), 0.);
}

fn spawn_camera(mut commands: Commands, orbit: Res<OrbitCamera>) {
    commands.spawn((
        Camera3d::default(),
        Msaa::Off,
        bevy::light::cluster::ClusterConfig::None,
        Tonemapping::SomewhatBoringDisplayTransform,
        DebandDither::Enabled,
        DistanceFog { color: Color::srgb(0.65, 0.85, 0.93), falloff: FogFalloff::Linear { start: 180.0, end: 460.0 }, ..default() },
        orbit.transform(),
        MainCamera,
    ));
    commands.spawn((
        DirectionalLight { illuminance: 5_200.0, shadow_maps_enabled: true, ..default() },
        CascadeShadowConfigBuilder { num_cascades: 1, minimum_distance: 1.0, maximum_distance: 85.0, first_cascade_far_bound: 28.0, overlap_proportion: 0.25 }.build(),
        Transform::from_xyz(-70.0, 90.0, -45.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight { brightness: crate::terrain_render::AMBIENT_LUX, ..default() });
}

fn apply_orbit(orbit: Res<OrbitCamera>, mut q: Query<(&mut Transform, &mut DistanceFog), With<MainCamera>>) {
    if orbit.is_changed() {
        let start = (orbit.distance * 1.15).max(160.0);
        let end = (orbit.distance * 2.65).max(460.0);
        for (mut t, mut fog) in &mut q {
            *t = orbit.transform();
            fog.falloff = FogFalloff::Linear { start, end };
        }
    }
}
