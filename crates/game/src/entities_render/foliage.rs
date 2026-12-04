use super::{PlantLook, TreeLod, ENTITY_GAIN};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use std::collections::HashMap;

pub struct FoliagePlugin;

impl Plugin for FoliagePlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "foliage.wesl");
        app.add_plugins(MaterialPlugin::<FoliageMaterial>::default())
            .init_resource::<Wind>()
            .init_resource::<Materials>()
            .add_systems(PostUpdate, (bind, weather).chain());
    }
}

pub type FoliageMaterial = ExtendedMaterial<StandardMaterial, Flex>;

#[derive(Component)]
pub struct Vegetation;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct Flex {
    #[uniform(100)]
    pub wind: Vec4,
    #[uniform(100)]
    pub weather: Vec4,
}

impl MaterialExtension for Flex {
    fn vertex_shader() -> ShaderRef { "embedded://beaver_colony/entities_render/foliage.wesl".into() }
    fn prepass_vertex_shader() -> ShaderRef { Self::vertex_shader() }
}

#[derive(Resource)]
pub struct Wind { pub time: f32, pub strength: f32, pub direction: Vec2, pub rain: f32, pub snow: f32, pub autumn: f32, pub preview: bool, pub paused: bool }

impl Default for Wind {
    fn default() -> Self { Self { time: 0.0, strength: 0.6, direction: Vec2::from_angle(1.1), rain: 0.0, snow: 0.0, autumn: 0.0, preview: false, paused: false } }
}

#[derive(Resource, Default)]
struct Materials {
    sources: HashMap<AssetId<StandardMaterial>, Handle<FoliageMaterial>>,
    values: Vec<(Handle<FoliageMaterial>, Color, f32)>,
    detail: Option<Handle<FoliageMaterial>>,
    last: Option<([u32; 6], usize)>,
}

fn add(base: &StandardMaterial, mats: &mut Assets<FoliageMaterial>, cache: &mut Materials) -> Handle<FoliageMaterial> {
    let mut base = base.clone();
    base.cull_mode = None;
    base.double_sided = true;
    let (color, rough) = (base.base_color, base.perceptual_roughness);
    let h = mats.add(FoliageMaterial { base, extension: Flex { wind: Vec4::ZERO, weather: Vec4::ZERO } });
    cache.values.push((h.clone(), color, rough));
    h
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn bind(
    mut commands: Commands,
    source: Res<Assets<StandardMaterial>>,
    mut mats: ResMut<Assets<FoliageMaterial>>,
    mut cache: ResMut<Materials>,
    q: Query<(Entity, &MeshMaterial3d<StandardMaterial>), (Added<MeshMaterial3d<StandardMaterial>>, Or<(With<TreeLod>, With<PlantLook>, With<Vegetation>)>)>,
    details: Query<Entity, (Added<crate::terrain_render::TerrainDetail>, With<MeshMaterial3d<crate::terrain_render::TerrainMaterial>>)>,
) {
    for (e, material) in &q {
        let h = if let Some(h) = cache.sources.get(&material.0.id()) {
            h.clone()
        } else {
            let Some(base) = source.get(&material.0) else { continue; };
            let h = add(base, &mut mats, &mut cache);
            cache.sources.insert(material.0.id(), h.clone());
            h
        };
        commands.entity(e).remove::<MeshMaterial3d<StandardMaterial>>().insert(MeshMaterial3d(h));
    }
    for e in &details {
        let h = if let Some(h) = &cache.detail {
            h.clone()
        } else {
            let base = StandardMaterial {
                base_color: Color::linear_rgb(ENTITY_GAIN, ENTITY_GAIN, ENTITY_GAIN),
                perceptual_roughness: 0.90,
                reflectance: 0.08,
                ..default()
            };
            let h = add(&base, &mut mats, &mut cache);
            cache.detail = Some(h.clone());
            h
        };
        commands.entity(e).remove::<MeshMaterial3d<crate::terrain_render::TerrainMaterial>>().insert(MeshMaterial3d(h));
    }
}

fn weather(
    time: Res<Time>,
    clock: Option<Res<crate::sim_driver::SimClock>>,
    sim: Option<Res<crate::state::Sim>>,
    mut wind: ResMut<Wind>,
    mut cache: ResMut<Materials>,
    mut mats: ResMut<Assets<FoliageMaterial>>,
) {
    let dt = if wind.paused || clock.as_ref().is_some_and(|c| c.paused) { 0.0 } else { time.delta_secs().min(0.1) };
    wind.time += dt;
    if !wind.preview && let Some(s) = sim {
        let now = s.0.weather_now();
        wind.direction = crate::weather_render::wind_direction(s.0.time_days);
        wind.strength = now.wind.clamp(0.0, 2.6);
        wind.rain = (now.rain * 1000.0 / 12.0).clamp(0.0, 1.0);
        wind.snow = crate::seasonal::snow(crate::seasonal::phase(s.0.time_days));
        wind.autumn = crate::seasonal::autumn(crate::seasonal::phase(s.0.time_days));
    }
    let sig = ([wind.time.to_bits(), wind.strength.to_bits(), wind.direction.x.to_bits(), wind.direction.y.to_bits(), wind.rain.to_bits(), wind.snow.to_bits()], cache.values.len());
    if cache.last == Some(sig) { return; }
    cache.last = Some(sig);
    for (handle, color, rough) in &cache.values {
        if let Some(mut mat) = mats.get_mut(handle) {
            mat.extension.wind = Vec4::new(wind.direction.x, wind.direction.y, wind.strength, wind.time);
            mat.extension.weather = Vec4::new(wind.rain, wind.snow, dt, 0.0);
            let c = color.to_linear();
            let gain = 1.0 - wind.rain * 0.13;
            mat.base.base_color = Color::linear_rgba(c.red * gain, c.green * gain, c.blue * gain, c.alpha);
            mat.base.perceptual_roughness = rough * (1.0 - wind.rain * 0.24);
        }
    }
}
