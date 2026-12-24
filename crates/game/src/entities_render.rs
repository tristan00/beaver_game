pub use wildlife::WildlifeDrawn;
mod species_assets;
pub(crate) mod grass_asset;
pub mod foliage;
pub mod vegetation_review;
mod authored;
pub mod review;
pub mod work_review;
mod effects;
mod fields;
mod goods;
mod islands;
mod meshgen;
mod models;
mod plants;
pub mod portrait;
pub(crate) mod raft_landing;
mod rocks;
mod scene;
pub mod sim_sync;
pub mod sim_view;
mod structures;
mod trees;
mod tree_asset;
mod wildlife;
mod wolf;

use crate::camera::MainCamera;
use crate::seasonal::smooth;
use bevy::prelude::*;
use meshgen::build_mesh;
use models::Season;
use scene::*;
use std::collections::HashMap;

pub use wolf::{AlarmSlaps, WolfDrawn};

const TREE_LOD0_IN: f32 = 18.0;
const TREE_LOD0_OUT: f32 = 23.0;
const TREE_LOD1_IN: f32 = 48.0;
const TREE_LOD1_OUT: f32 = 58.0;
const STRUCT_FAR_IN: f32 = 38.0;
const STRUCT_FAR_OUT: f32 = 46.0;
const PLANT_FAR_IN: f32 = 38.0;
const PLANT_FAR_OUT: f32 = 46.0;
const LOAD_LOOK: f32 = 1.5;
const TOPPLE_S: f32 = 1.1;
pub const ENTITY_GAIN: f32 = 0.55;
const DRY_FUR: (f32, f32) = (0.90, 0.08);

#[derive(Component)]
pub struct SetDown { pub until: f32 }

pub struct EntitiesRenderPlugin;

impl Plugin for EntitiesRenderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RenderClock>()
            .init_resource::<TailSlapTimes>()
            .init_resource::<effects::PuffMesh>()
            .init_resource::<CanopyView>()
            .init_resource::<BeaverDrawn>()
            .init_resource::<raft_landing::ActiveLocks>()
            .add_plugins((wolf::WolfPlugin, wildlife::WildlifePlugin, portrait::PortraitPlugin, foliage::FoliagePlugin))
            .add_systems(Startup, (init_models, authored::setup, raft_landing::init_raft_landing_meshes).chain())
            .add_systems(
                Update,
                (
                    update_clock, raft_landing::sync_locks, raft_landing::animate_locks,
                    sim_sync::sync_sim_beavers, sim_sync::sync_bodies,
                    sim_sync::sync_sim_resources, sim_sync::sync_sim_buildings, sim_sync::sync_sim_dams,
                    sim_sync::sync_dam_ghosts, sim_sync::sync_ground_goods, fields::sync_sim_fields,
                    authored::attach, authored::animate, raft_landing::sync_rafts, canopy_key, update_tree_lod, update_structure_lod, sway_plants, topple_trees,
                ).chain().after(crate::terrain_render::update_season).after(wolf::sync_wolf).after(wildlife::drive),
            )
            .add_systems(Update, (effects::grow, effects::puffs, effects::falls).chain().after(topple_trees))
            .add_systems(Update, update_plant_season.after(update_tree_lod))
            .add_systems(PostUpdate, foreground_visibility.before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate));
    }
}

#[derive(Resource, Default)]
struct RenderClock(f32, f32);

#[derive(Resource, Default)]
pub struct BeaverDrawn(pub HashMap<u64, Vec3>);

impl BeaverDrawn {
    pub fn at(&self, id: sim::colony::BeaverId) -> Option<Vec3> { self.0.get(&id.0).copied() }
}

#[derive(Resource, Default)]
pub(crate) struct TailSlapTimes(pub HashMap<u64, f32>);

#[derive(Resource, Default)]
pub(crate) struct CanopyView(pub bool);

fn canopy_key(keys: Res<ButtonInput<KeyCode>>, menu: Option<Res<crate::hud::MenuOpen>>, mut view: ResMut<CanopyView>) {
    if !menu.is_some_and(|m| m.0) && keys.just_pressed(KeyCode::F8) { view.0 = !view.0; }
}

#[derive(Resource)]
struct Models {
    white: Handle<StandardMaterial>,
    animal: Handle<StandardMaterial>,
    fur: [[[[Handle<StandardMaterial>; 5]; 5]; 3]; 2],
    tree_tints: [Handle<StandardMaterial>; 4],
    old_tree: Handle<StandardMaterial>,
    wake_mat: Handle<StandardMaterial>,
    wear: [Handle<StandardMaterial>; 3],
    rot: [Handle<StandardMaterial>; 2],
    trees: HashMap<(sim::trees::Tree, Season, u8, u8), Handle<Mesh>>,
    cutaway_trees: Vec<Handle<Mesh>>,
    snags: [[Handle<Mesh>; 2]; 2],
    chips: Handle<Mesh>,
    dig_clods: Handle<Mesh>,
    forage_bits: Handle<Mesh>,
    loads: Vec<Vec<Handle<Mesh>>>,
    heaps: Vec<Vec<Handle<Mesh>>>,
    felled: HashMap<(sim::trees::Tree, Season, u8, bool, bool), Handle<Mesh>>,
    plants: Vec<Handle<Mesh>>,
    plants_far: Vec<Option<Handle<Mesh>>>,
    boulders: Vec<Handle<Mesh>>,
    wake: Handle<Mesh>,
    structs: HashMap<(sim::buildings::BuildingKind, u8, u32, bool), Handle<Mesh>>,
    reinforcements: HashMap<(sim::buildings::BuildingKind, bool), Handle<Mesh>>,
    dams: HashMap<(u8, u32, u32, structures::DamStage, bool, u8, bool), Handle<Mesh>>,
    gate_frame: Handle<Mesh>,
    switch_frames: Vec<Handle<Mesh>>,
    basin_rim: Handle<Mesh>,
}

fn season_dist(a: Season, b: Season) -> usize {
    let d = a.index().abs_diff(b.index());
    d.min(Season::COUNT - d)
}

impl Models {
    fn fur(&self, species: usize, l: &sim::looks::Looks, wetness: f32) -> Handle<StandardMaterial> {
        let q = |x: f32| (((x.clamp(-1.0, 1.0) + 1.0) * 2.0).round() as usize).min(4);
        let w = if wetness > 0.65 { 2 } else if wetness > 0.20 { 1 } else { 0 };
        self.fur[species.min(1)][w][q(l.shade)][q(l.warmth)].clone()
    }
    fn plant(&self, p: sim::plants::Plant, season: Season, far: bool) -> Handle<Mesh> {
        let idx = p.index() * Season::COUNT + season.index();
        if far {
            if let Some(h) = &self.plants_far[idx] { return h.clone(); }
        }
        self.plants[idx].clone()
    }
    fn tree(&mut self, meshes: &mut Assets<Mesh>, sp: sim::trees::Tree, season: Season, lod: u8, stage: sim::forestry::TreeStage) -> Handle<Mesh> {
        if self.trees.len() > 256 {
            self.trees.retain(|(_, s, _, _), _| season_dist(*s, season) <= 2);
        }
        self.trees.entry((sp, season, lod, stage as u8)).or_insert_with(|| meshes.add(trees::tree_mesh(sp, season, lod, stage))).clone()
    }

    fn felled(&mut self, meshes: &mut Assets<Mesh>, sp: sim::trees::Tree, season: Season, logs: u8, branches: bool, snag: bool) -> Handle<Mesh> {
        let key = (sp, if logs == 0 && !branches { Season::at(0.0) } else { season }, logs, branches, snag);
        if self.felled.len() > 128 {
            self.felled.retain(|(_, s, _, _, _), _| *s == Season::at(0.0) || season_dist(*s, season) <= 2);
        }
        self.felled.entry(key).or_insert_with(|| meshes.add(trees::felled_tree_mesh(sp, key.1, logs, branches, snag))).clone()
    }

    fn struct_handle(&mut self, meshes: &mut Assets<Mesh>, kind: sim::buildings::BuildingKind, stage: u8, look_bits: u32, far: bool) -> Handle<Mesh> {
        if self.structs.len() > 256 { self.structs.clear(); }
        self.structs.entry((kind, stage, look_bits, far)).or_insert_with(|| meshes.add(models::struct_mesh(kind, stage, look_bits, far))).clone()
    }

    #[allow(clippy::too_many_arguments)]
    fn dam_handle(&mut self, meshes: &mut Assets<Mesh>, steps: u8, len: u32, variant: u32, stage: structures::DamStage, faced: bool, season: u8, far: bool) -> Handle<Mesh> {
        if self.dams.len() > 256 { self.dams.clear(); }
        self.dams.entry((steps, len, variant, stage, faced, season, far))
            .or_insert_with(|| meshes.add(structures::dam_cell_mesh(steps, len as f32 / 4.0, variant, stage, faced, season, far)))
            .clone()
    }
}

#[derive(Component)]
pub(crate) struct TreeLod { stage: sim::forestry::TreeStage, species: sim::trees::Tree, lod: u8, season: Season, pub(crate) cutaway: bool }

#[derive(Component)]
pub(super) struct BuildingLod { pub kind: sim::buildings::BuildingKind, pub stage: u8, pub look_bits: u32, pub far: bool }

#[derive(Component)]
pub(super) struct DamLod { pub steps: u8, pub len: u32, pub variant: u32, pub stage: structures::DamStage, pub faced: bool, pub season: u8, pub far: bool }

#[derive(Component)]
struct PlantLook { plant: sim::plants::Plant, season: Season, base_rot: Quat, base_y: f32, far: bool }

#[derive(Component)]
pub(super) struct SnagLook { pub variant: usize, pub winter: bool }

#[derive(Component)]
struct FelledLook { species: sim::trees::Tree, season: Season, logs: u8, branches: bool, snag: bool }

#[derive(Component)]
struct FelledHidden { until: f32, mesh: Handle<Mesh> }

#[derive(Component)]
struct SimBeaver;

#[derive(Component, Clone, Debug)]
pub struct BeaverSprite {
    pub id: u64,
    pub pose: Pose,
    pub load: Option<(sim::buildings::Good, f32)>,
    pub yaw: f32,
    pub slope: Vec2,
    pub wet: bool,
    pub kit: f32,
    pub look: Look,
    pub features: sim::looks::Looks,
}

pub fn looks_size(l: &sim::looks::Looks) -> f32 { 1.0 + 0.06 * l.size }

pub fn kit_factor(age_days: f32) -> f32 {
    use sim::colony::{ADULT_DAYS, KIT_DAYS};
    ((ADULT_DAYS - age_days) / (ADULT_DAYS - KIT_DAYS * 0.5)).clamp(0.0, 1.0)
}

fn fur_tint(l: &sim::looks::Looks) -> Color {
    let b = ENTITY_GAIN * (1.0 + 0.16 * l.shade);
    Color::LinearRgba(LinearRgba::rgb(b * (1.0 + 0.1 * l.warmth), b * (1.0 + 0.01 * l.warmth), b * (1.0 - 0.12 * l.warmth)))
}

pub fn looks_shape(l: &sim::looks::Looks) -> (Vec3, Vec3, Vec3) {
    (Vec3::new(1.0 + 0.08 * l.build, 1.0 + 0.06 * l.build, 1.0 - 0.02 * l.build), Vec3::splat(1.0 + 0.07 * l.head), Vec3::new(1.0 + 0.14 * l.tail, 1.0, 1.0 + 0.1 * l.tail))
}

#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub thin: f32, pub cold: f32, pub hurt: f32, pub tired: f32, pub old: f32, pub sad: f32,
    pub belly: f32, pub slap: f32, pub dead: Option<(f32, bool)>, pub fade: f32, pub sink: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self { thin: 0.0, cold: 0.0, hurt: 0.0, tired: 0.0, old: 0.0, sad: 0.0, belly: 0.0, slap: -100.0, dead: None, fade: 0.0, sink: 0.0 }
    }
}

pub fn age_scale_days(age_days: f32) -> f32 {
    use sim::colony::{ADULT_DAYS, KIT_DAYS};
    if age_days < KIT_DAYS { 0.55 + 0.19 * (age_days / KIT_DAYS).clamp(0.0, 1.0) }
    else { 0.74 + 0.26 * ((age_days - KIT_DAYS) / (ADULT_DAYS - KIT_DAYS)).clamp(0.0, 1.0) }
}

fn init_models(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let tint = |m: &mut Assets<StandardMaterial>, r: f32, g: f32, b: f32, rough: f32, refl: f32| {
        m.add(StandardMaterial { base_color: Color::linear_rgb(ENTITY_GAIN * r, ENTITY_GAIN * g, ENTITY_GAIN * b), perceptual_roughness: rough, reflectance: refl, ..default() })
    };
    let blend = |m: &mut Assets<StandardMaterial>, c: Color| m.add(StandardMaterial { base_color: c, alpha_mode: AlphaMode::Blend, unlit: true, ..default() });
    let white = tint(&mut materials, 1.0, 1.0, 1.0, 0.86, 0.14);
    let animal = tint(&mut materials, 1.0, 1.0, 1.0, DRY_FUR.0, DRY_FUR.1);
    let fur: [[[[Handle<StandardMaterial>; 5]; 5]; 3]; 2] = std::array::from_fn(|_| {
        std::array::from_fn(|wet| {
            let (gain, rough, refl) = match wet {
                2 => (0.82, 0.36, 0.28),
                1 => (0.91, 0.62, 0.17),
                _ => (1.0, DRY_FUR.0, DRY_FUR.1),
            };
            std::array::from_fn(|si| {
                let shade = si as f32 * 0.5 - 1.0;
                std::array::from_fn(|wi| {
                    let warmth = wi as f32 * 0.5 - 1.0;
                    let base = fur_tint(&sim::looks::Looks { shade, warmth, ..default() }).to_linear();
                    materials.add(StandardMaterial {
                        base_color: Color::linear_rgb(base.red * gain, base.green * gain, base.blue * gain),
                        perceptual_roughness: rough,
                        reflectance: refl,
                        double_sided: true,
                        cull_mode: None,
                        ..default()
                    })
                })
            })
        })
    });
    let tree_tints = [[1.0, 1.0, 1.0], [0.86, 0.96, 0.84], [1.05, 0.95, 0.80], [0.80, 0.88, 0.86]].map(|[r, g, b]| tint(&mut materials, r, g, b, 0.90, 0.08));
    for handle in &tree_tints {
        let mut material = materials.get_mut(handle).unwrap();
        material.cull_mode = None;
        material.double_sided = true;
    }
    let old_tree = tint(&mut materials, 0.86, 0.90, 0.82, 0.90, 0.08);
    if let Some(mut m) = materials.get_mut(&old_tree) {
        m.cull_mode = None;
        m.double_sided = true;
    }
    let wake_mat = blend(&mut materials, Color::srgba(0.88, 0.96, 0.98, 0.34));
    let wear = [[0.86, 0.84, 0.8], [0.72, 0.7, 0.66], [0.58, 0.56, 0.54]].map(|[r, g, b]| tint(&mut materials, r, g, b, 0.90, 0.08));
    let rot = [[0.84, 0.86, 0.66], [0.56, 0.6, 0.42]].map(|[r, g, b]| tint(&mut materials, r, g, b, 0.92, 0.06));
    let trees = HashMap::new();
    commands.insert_resource(Models {
        white, animal, fur, tree_tints, old_tree, wake_mat, wear, rot, trees,
        cutaway_trees: sim::trees::Tree::all().map(|sp| meshes.add(trees::tree_cutaway_mesh(sp))).collect(),
        snags: [[meshes.add(trees::snag_mesh(0, false)), meshes.add(trees::snag_mesh(1, false))], [meshes.add(trees::snag_mesh(0, true)), meshes.add(trees::snag_mesh(1, true))]],
        chips: build_mesh(&mut meshes, models::gnaw_chips),
        dig_clods: build_mesh(&mut meshes, models::dig_clods),
        forage_bits: build_mesh(&mut meshes, models::forage_bits),
        wake: build_mesh(&mut meshes, models::wake),
        loads: sim::buildings::Good::all().map(|g| (1..=goods::LOAD_ITEMS).map(|n| meshes.add(models::load_mesh(g, n))).collect()).collect(),
        heaps: sim::buildings::Good::all().map(|g| (1..=goods::PILE_ITEMS).map(|n| meshes.add(models::heap_mesh(g, n))).collect()).collect(),
        felled: HashMap::new(),
        plants: sim::plants::Plant::all().flat_map(|p| Season::all().map(move |s| (p, s))).map(|(p, s)| meshes.add(plants::plant_mesh(p, s))).collect(),
        plants_far: sim::plants::Plant::all().flat_map(|p| Season::all().map(move |s| (p, s))).map(|(p, s)| plants::plant_mesh_far(p, s).map(|m| meshes.add(m))).collect(),
        boulders: (0..rocks::BOULDER_VARIANTS).map(|v| meshes.add(rocks::boulder_mesh(v))).collect(),
        structs: HashMap::new(),
        reinforcements: HashMap::new(),
        dams: HashMap::new(),
        gate_frame: build_mesh(&mut meshes, structures::gate_frame),
        switch_frames: (0..16u8).map(|m| build_mesh(&mut meshes, |mb| structures::switch_frame(mb, m))).collect(),
        basin_rim: build_mesh(&mut meshes, structures::basin_pebble_rim),
    });
}

fn update_clock(time: Res<Time>, sim_clock: Option<Res<crate::sim_driver::SimClock>>, mut clock: ResMut<RenderClock>) {
    let (paused, mul) = sim_clock.as_ref().map_or((false, 1.0), |c| (c.paused, c.speed.multiplier().sqrt().clamp(1.0, 2.5)));
    let dt = if paused { 0.0 } else { time.delta_secs().min(0.1) * mul };
    clock.1 = dt;
    clock.0 += dt;
}

fn work_phase(pose: Pose, pt: f32, _id: f32) -> f32 {
    let hz = match pose {
        Pose::Gnaw => 1.0 / 1.5,
        Pose::Buck => 0.5,
        Pose::Work => 0.5,
        Pose::Mend => 0.5,
        Pose::Dig => 0.5,
        Pose::Forage => 0.5,
        _ => return 0.0,
    };
    (pt * hz).rem_euclid(1.0)
}

fn action_burst(pose: Pose, pt: f32, id: f32) -> (u8, Transform) {
    let k = work_phase(pose, pt, id);
    let alt = |n: f32| if n.floor().rem_euclid(2.0) < 1.0 { 1.0 } else { -1.0 };
    let (kind, u, side, z0, dz, vy, y0) = match pose {
        Pose::Gnaw if (0.04..0.85).contains(&k) => (1u8, (k * 9.0).rem_euclid(1.0), if k < 0.47 { -1.0 } else { 1.0 }, 1.02, 0.35, 1.10, 0.38),
        Pose::Buck if (0.04..0.36).contains(&k) || (0.50..0.82).contains(&k) => (1u8, (k * 10.0).rem_euclid(1.0), if k < 0.45 { -1.0 } else { 1.0 }, 1.05, 0.30, 0.90, 0.18),
        Pose::Work if (0.20..0.70).contains(&k) => {
            let n = (k - 0.20) * 8.0;
            (2u8, n.rem_euclid(1.0), alt(n), 0.95, 0.28, 0.85, 0.24)
        }
        Pose::Work if (0.86..0.98).contains(&k) => (2u8, ((k - 0.86) / 0.12).clamp(0.0, 1.0), 0.0, -0.95, -0.30, 0.95, 0.28),
        Pose::Mend if (0.26..0.68).contains(&k) => {
            let n = (k - 0.26) * 10.0;
            (2u8, n.rem_euclid(1.0), alt(n), 0.92, 0.28, 0.82, 0.22)
        }
        Pose::Mend if (0.80..0.95).contains(&k) => (2u8, ((k - 0.80) / 0.15).clamp(0.0, 1.0), 0.0, -0.95, -0.30, 0.95, 0.28),
        Pose::Dig if k <= 0.44 => {
            let n = k * 14.0;
            (2u8, n.rem_euclid(1.0), alt(n), 0.35, -0.85, 1.10, 0.18)
        }
        Pose::Forage if (0.10..0.34).contains(&k) || (0.40..0.84).contains(&k) => {
            let n = k * 9.0;
            (3u8, n.rem_euclid(1.0), alt(n), 0.85, 0.22, 0.78, 0.24)
        }
        _ => return (0, Transform::IDENTITY),
    };
    let tr = Transform::from_xyz(side * (0.16 + 0.52 * u), y0 + vy * u - 1.35 * u * u, z0 + dz * u)
        .with_rotation(Quat::from_rotation_z(side * u * 4.5) * Quat::from_rotation_x(u * 3.0))
        .with_scale(Vec3::splat((0.64 - 0.42 * u * u).max(0.14)));
    (kind, tr)
}

pub(crate) fn shows_wake(pose: Pose, wet: bool) -> bool {
    wet && matches!(pose, Pose::Swim | Pose::Push | Pose::Work | Pose::Mend | Pose::Dig | Pose::Gnaw | Pose::Buck | Pose::Forage)
}

fn season_at_pos(pos: Vec3, phase: f32) -> Season {
    let offset = (pos.x * 0.754_877_7 + pos.z * 0.569_840_3).rem_euclid(1.0) - 0.5;
    Season::at(phase + offset / Season::COUNT as f32)
}

fn masks_subject(eye: Vec3, subject: Vec3, plant: &Transform, tall: bool) -> bool {
    let ray = eye - subject;
    let offset = plant.translation - subject;
    let (width, height) = if tall { (3.2, 7.0) } else { (1.0, 1.6) };
    let radius = width * plant.scale.x.max(plant.scale.z) + 2.5;
    let bottom = offset.y - 1.5;
    let top = offset.y + height * plant.scale.y + 1.5;
    if bottom > ray.y.max(0.0) || top < ray.y.min(0.0) { return false; }
    let mut t = (offset.xz().dot(ray.xz()) / ray.xz().length_squared().max(0.001)).clamp(0.0, 1.0);
    if ray.y.abs() > 0.001 {
        t = (t * ray.y).clamp(bottom, top) / ray.y;
    }
    (offset - ray * t).xz().length_squared() <= radius * radius
}

#[cfg(test)]
#[test]
fn foreground_cutaway_rotates_with_view() {
    for axis in [Vec3::X, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Z] {
        let eye = axis * 14.0 + Vec3::Y * 12.0;
        assert!(masks_subject(eye, Vec3::ZERO, &Transform::from_translation(axis * 8.0), true));
        assert!(!masks_subject(eye, Vec3::ZERO, &Transform::from_translation(axis * -8.0), true));
        let spruce = Transform::from_translation(axis * 11.0).with_scale(Vec3::splat(2.4));
        assert!(masks_subject(eye, axis * -4.0, &spruce, true));
        assert!(masks_subject(Vec3::Y * 22.0, Vec3::ZERO, &Transform::IDENTITY, false));
        assert!(!masks_subject(Vec3::Y * 22.0, Vec3::ZERO, &spruce, true));
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_tree_lod(
    mut commands: Commands, season: Res<crate::terrain_render::Season>, canopy: Res<CanopyView>, models: Option<ResMut<Models>>, mut meshes: ResMut<Assets<Mesh>>,
    cam: Query<&GlobalTransform, With<MainCamera>>,
    mut last: Local<Option<(IVec3, u32, bool)>>,
    mut trees: ParamSet<(Query<(), Changed<TreeLod>>, Query<(Entity, &Transform, &mut TreeLod, &mut Mesh3d)>)>,
) {
    let (Some(mut models), Some(cam)) = (models, cam.iter().next()) else { return; };
    let c = cam.translation();
    let (l0_in, l0_out) = (TREE_LOD0_IN * TREE_LOD0_IN, TREE_LOD0_OUT * TREE_LOD0_OUT);
    let (l1_in, l1_out) = (TREE_LOD1_IN * TREE_LOD1_IN, TREE_LOD1_OUT * TREE_LOD1_OUT);
    let cutaway = canopy.0;
    let sig = ((c * 0.5).floor().as_ivec3(), season.bucket(), cutaway);
    if *last == Some(sig) && trees.p0().is_empty() {
        return;
    }
    *last = Some(sig);
    let mut budget = 192;
    for (e, t, mut lod, mut mesh) in &mut trees.p1() {
        let d2 = t.translation.distance_squared(c);
        let want = match lod.lod {
            0 => if d2 < l0_out { 0 } else if d2 < l1_out { 1 } else { 2 },
            1 => if d2 < l0_in { 0 } else if d2 < l1_out { 1 } else { 2 },
            _ => if d2 < l0_in { 0 } else if d2 < l1_in { 1 } else { 2 },
        };
        let tree_season = season_at_pos(t.translation, season.phase);
        if cutaway && lod.cutaway { continue; }
        if (want, tree_season, cutaway) != (lod.lod, lod.season, lod.cutaway) {
            if cutaway == lod.cutaway {
                if budget == 0 {
                    *last = None;
                    continue;
                }
                budget -= 1;
            }
            if (want == 2) != (lod.lod == 2) {
                if want == 2 { commands.entity(e).insert(bevy::light::NotShadowCaster); }
                else { commands.entity(e).remove::<bevy::light::NotShadowCaster>(); }
            }
            (lod.lod, lod.season, lod.cutaway) = (want, tree_season, cutaway);
            mesh.0 = if cutaway { models.cutaway_trees[lod.species.index()].clone() } else { models.tree(&mut meshes, lod.species, tree_season, want, lod.stage) };
        }
    }
}

#[allow(clippy::type_complexity)]
fn update_structure_lod(
    models: Option<ResMut<Models>>, mut meshes: ResMut<Assets<Mesh>>,
    cam: Query<&GlobalTransform, With<MainCamera>>,
    mut last_cam: Local<Option<IVec3>>,
    mut set: ParamSet<(
        Query<(), Or<(Added<BuildingLod>, Added<DamLod>)>>,
        Query<(&Transform, &mut BuildingLod, &mut Mesh3d), Without<DamLod>>,
        Query<(&Transform, &mut DamLod, &mut Mesh3d), Without<BuildingLod>>,
    )>,
) {
    let (Some(mut models), Some(cam)) = (models, cam.iter().next()) else { return };
    let (c, far_in, far_out) = (cam.translation(), STRUCT_FAR_IN * STRUCT_FAR_IN, STRUCT_FAR_OUT * STRUCT_FAR_OUT);
    let cam_q = (c * 0.5).floor().as_ivec3();
    if *last_cam == Some(cam_q) && set.p0().is_empty() {
        return;
    }
    *last_cam = Some(cam_q);
    for (t, mut lod, mut mesh) in &mut set.p1() {
        if lod.kind.row().exposed { continue; }
        let d2 = t.translation.distance_squared(c);
        let want = if lod.far { d2 >= far_in } else { d2 >= far_out };
        if want != lod.far {
            lod.far = want;
            mesh.0 = models.struct_handle(&mut meshes, lod.kind, lod.stage, lod.look_bits, want);
        }
    }
    for (t, mut lod, mut mesh) in &mut set.p2() {
        let d2 = t.translation.distance_squared(c);
        let want = if lod.far { d2 >= far_in } else { d2 >= far_out };
        if want != lod.far {
            lod.far = want;
            mesh.0 = models.dam_handle(&mut meshes, lod.steps, lod.len, lod.variant, lod.stage, lod.faced, lod.season, want);
        }
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn update_plant_season(
    season: Res<crate::terrain_render::Season>, models: Option<ResMut<Models>>, mut meshes: ResMut<Assets<Mesh>>,
    cam: Query<&GlobalTransform, With<MainCamera>>,
    mut last: Local<Option<(u32, IVec3)>>,
    mut plants: Query<(&Transform, &mut PlantLook, &mut Mesh3d), (Without<FelledLook>, Without<SnagLook>)>,
    mut felled: Query<(&Transform, &mut FelledLook, &mut Mesh3d, Option<&mut FelledHidden>), Without<SnagLook>>,
    mut snags: Query<(&mut SnagLook, &mut Mesh3d), (Without<PlantLook>, Without<FelledLook>)>,
) {
    let bucket = (season.phase * 120.0) as u32;
    let c = cam.iter().next().map_or(Vec3::ZERO, |t| t.translation());
    let cam_q = (c * 0.25).floor().as_ivec3();
    let season_changed = last.is_none_or(|(b, _)| b != bucket);
    if *last == Some((bucket, cam_q)) {
        return;
    }
    let Some(mut models) = models else { return };
    *last = Some((bucket, cam_q));
    let (p_in, p_out) = (PLANT_FAR_IN * PLANT_FAR_IN, PLANT_FAR_OUT * PLANT_FAR_OUT);
    for (t, mut look, mut mesh) in &mut plants {
        let s = if season_changed { season_at_pos(t.translation, season.phase) } else { look.season };
        let far = if grass_asset::supports(look.plant) {
            let d2 = t.translation.distance_squared(c);
            if look.far { d2 >= p_in } else { d2 >= p_out }
        } else {
            false
        };
        if s != look.season || far != look.far {
            look.season = s;
            look.far = far;
            mesh.0 = models.plant(look.plant, s, far);
        }
    }
    if !season_changed {
        return;
    }
    let winter = models::season_band(season.phase) == 2;
    for (t, mut look, mut mesh, hidden) in &mut felled {
        let s = season_at_pos(t.translation, season.phase);
        if s != look.season {
            look.season = s;
            let next = models.felled(&mut meshes, look.species, s, look.logs, look.branches, look.snag);
            match hidden {
                Some(mut h) => h.mesh = next,
                None => mesh.0 = next,
            }
        }
    }
    for (mut look, mut mesh) in &mut snags {
        if look.winter != winter {
            look.winter = winter;
            mesh.0 = models.snags[winter as usize][look.variant].clone();
        }
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn foreground_visibility(
    orbit: Res<crate::camera::OrbitCamera>, sim: Res<crate::state::Sim>, hud: Res<crate::hud::HudState>,
    active: Res<crate::hud::ActiveLens>, selection: Res<crate::flow::Selection>,
    drawn: Res<BeaverDrawn>, wild: Res<WildlifeDrawn>, wolves: Res<WolfDrawn>,
    mut last: Local<Option<(bool, Option<(Vec3, Vec3)>)>>,
    mut q: Query<(Ref<Transform>, Has<TreeLod>, Has<SnagLook>, &mut Visibility), Or<(With<TreeLod>, With<PlantLook>, With<SnagLook>, With<FelledLook>)>>,
) {
    use crate::flow::{Selection, cell_world};
    let hide = active.0 == crate::hud::MapLens::Ecology || hud.tool != crate::hud::Tool::None;
    let subject = match *selection {
        Selection::Site(id) => sim.0.buildings.building(id).map(|b| cell_world(&sim.0.height, b.centre())),
        Selection::Beaver(id) => Some(drawn.at(id).unwrap_or(orbit.target)),
        Selection::Animal(id) => wild.0.get(&id).copied(),
        Selection::Wolf(id) => wolves.at(id),
        _ => None,
    };
    let ray = subject.map(|at| (orbit.eye(), at));
    let changed = *last != Some((hide, ray));
    *last = Some((hide, ray));
    for (tr, tree, snag, mut visibility) in &mut q {
        if !changed && !tr.is_changed() { continue; }
        let masked = hide || ray.is_some_and(|(eye, at)| masks_subject(eye, at, &tr, tree || snag));
        visibility.set_if_neq(if masked { Visibility::Hidden } else { Visibility::Inherited });
    }
}

#[test]
fn foreground_tracks_movement_and_restores_woodland() {
    use crate::{camera::OrbitCamera, flow::Selection, hud::{ActiveLens, HudState, Tool}};
    let mut w = World::new();
    w.insert_resource(crate::state::Sim(crate::terrain_render::test_flat_sim(32)));
    w.insert_resource(OrbitCamera { target: Vec3::ZERO, yaw: 0.0, pitch: 0.6, distance: 14.0 });
    w.init_resource::<HudState>();
    w.init_resource::<ActiveLens>();
    w.init_resource::<BeaverDrawn>();
    w.init_resource::<WildlifeDrawn>();
    w.init_resource::<WolfDrawn>();
    w.insert_resource(Selection::Beaver(sim::colony::BeaverId(7)));
    let tree = TreeLod { stage: sim::forestry::TreeStage::Mature, species: sim::trees::Tree::all().next().unwrap(), lod: 0, season: Season::at(0.3), cutaway: false };
    let id = w.spawn((tree, Transform::from_xyz(0.0, 0.0, 8.0), Visibility::Inherited)).id();
    let system = w.register_system(foreground_visibility);
    let check = |w: &mut World, want| {
        w.run_system(system).unwrap();
        assert_eq!(*w.get::<Visibility>(id).unwrap(), want);
    };
    w.resource_mut::<BeaverDrawn>().0.insert(7, Vec3::ZERO);
    check(&mut w, Visibility::Hidden);
    w.resource_mut::<OrbitCamera>().yaw = std::f32::consts::PI;
    check(&mut w, Visibility::Inherited);
    w.resource_mut::<BeaverDrawn>().0.insert(7, Vec3::Z * 9.0);
    check(&mut w, Visibility::Hidden);
    w.insert_resource(Selection::None);
    check(&mut w, Visibility::Inherited);
    w.resource_mut::<HudState>().tool = Tool::Found(sim::colony::BeaverId(1), sim::colony::BeaverId(2), 0, None);
    check(&mut w, Visibility::Hidden);
    w.resource_mut::<HudState>().tool = Tool::None;
    check(&mut w, Visibility::Inherited);
}

#[derive(Component)]
struct Topple { start: f32, base: Transform }

fn topple_trees(
    mut commands: Commands, clock: Res<RenderClock>,
    mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, mut puff_mesh: ResMut<effects::PuffMesh>,
    mut q: Query<(Entity, &mut Transform, &Topple), Without<FelledHidden>>,
    mut hidden: Query<(Entity, &Transform, &FelledHidden, &mut Mesh3d)>,
) {
    for (e, mut tr, t) in &mut q {
        let u = ((clock.0 - t.start) / TOPPLE_S).max(0.0);
        if u >= 1.0 {
            let hit = t.base.translation + t.base.rotation * Vec3::X * (2.4 * t.base.scale.x) + Vec3::Y * 0.2;
            effects::puff(&mut commands, &mut meshes, &mut materials, &mut puff_mesh, hit, 1.5);
            commands.entity(e).despawn();
            continue;
        }
        let fall = u * u * u;
        tr.rotation = Quat::from_axis_angle(t.base.rotation * Vec3::Z, -fall * std::f32::consts::FRAC_PI_2 * 0.95) * t.base.rotation;
    }
    for (e, tr, h, mut mesh) in &mut hidden {
        if clock.0 >= h.until {
            mesh.0 = h.mesh.clone();
            commands.entity(e).remove::<FelledHidden>().insert(effects::Grow { base: tr.scale, from: Vec3::new(1.06, 0.86, 1.06), since: clock.0, secs: 0.24 });
        }
    }
}

fn sway_plants(
    clock: Res<RenderClock>, wind_res: Res<foliage::Wind>, cam: Query<&GlobalTransform, With<MainCamera>>,
    mut plants: Query<(&mut Transform, &PlantLook), Without<TreeLod>>,
) {
    if clock.1 == 0.0 {
        return;
    }
    let t = wind_res.time;
    let wind = (0.45 + 1.15 * wind_res.strength.clamp(0.0, 2.2)).min(2.6);
    let Some(c) = cam.iter().next().map(|c| c.translation()) else { return };
    let lim2 = 70.0 * 70.0;
    for (mut tr, pl) in &mut plants {
        if !pl.plant.aquatic() && grass_asset::supports(pl.plant) { continue; }
        let d2 = tr.translation.distance_squared(c);
        if d2 > lim2 { continue; }
        let fade = 1.0 - smooth(50.0 * 50.0, lim2, d2);
        let p = tr.translation;
        let ph = p.x * 0.43 + p.z * 0.31;
        if pl.plant.aquatic() {
            tr.translation.y = pl.base_y + 0.014 * fade * (t * 1.6 + ph).sin();
            tr.rotation = Quat::from_rotation_z(0.03 * fade * (t * 1.3 + ph).cos()) * pl.base_rot;
        } else {
            let g = wind * fade;
            tr.rotation = Quat::from_rotation_z(0.05 * g * (t * 1.8 + ph).sin()) * Quat::from_rotation_x(0.025 * g * (t * 1.4 + ph * 1.3).cos()) * pl.base_rot;
        }
    }
}
