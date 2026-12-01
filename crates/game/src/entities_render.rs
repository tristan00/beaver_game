mod deposits;
mod effects;
mod fields;
mod islands;
mod meshgen;
mod models;
mod plants;
pub mod portrait;
pub(crate) mod raft_landing;
mod scene;
pub mod sim_sync;
pub mod sim_view;
mod structures;
mod trees;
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

const BEAVER_NEAR: f32 = 260.0;
const TREE_LOD0: f32 = 220.0;
const TREE_LOD1: f32 = 480.0;
const LOAD_LOOK: f32 = 1.5;
const SNAP_JUMP: f32 = 3.0;
const STRIDE: f32 = 0.42;
const BOUND_FROM: f32 = 1.3;
const BOUND_FULL: f32 = 2.8;
const MAX_STRIDE_HZ: f32 = 5.5;
const TAIL_DOWN: f32 = -0.26;
const HIPS: Vec3 = Vec3::new(0.0, 0.12, -0.42);
const IDLE_LOOP: f32 = 14.0;
const SWIM_DEPTH: f32 = -0.68;
const SLAP_S: f32 = 0.6;
const TOPPLE_S: f32 = 1.1;
pub const ENTITY_GAIN: f32 = 0.55;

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
            .add_plugins((wolf::WolfPlugin, wildlife::WildlifePlugin, portrait::PortraitPlugin))
            .add_systems(Startup, (init_models, raft_landing::init_raft_landing_meshes))
            .add_systems(
                Update,
                (
                    update_clock, raft_landing::sync_locks, raft_landing::animate_locks,
                    sim_sync::sync_sim_beavers, sim_sync::sync_bodies,
                    sim_sync::sync_sim_resources, sim_sync::sync_sim_buildings, sim_sync::sync_sim_dams,
                    sim_sync::sync_dam_ghosts, sim_sync::sync_ground_goods, fields::sync_sim_fields,
                    attach_rigs, animate_beavers, raft_landing::sync_rafts, canopy_key, update_tree_lod, update_structure_lod, sway_trees, topple_trees,
                ).chain().after(crate::terrain_render::update_season),
            )
            .add_systems(Update, (effects::grow, effects::puffs, effects::falls).chain().after(topple_trees))
            .add_systems(Update, (update_plant_season, hide_flora_under_ecology).chain().after(update_tree_lod));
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
    fur: [[[Handle<StandardMaterial>; 5]; 5]; 2],
    tree_tints: [Handle<StandardMaterial>; 4],
    old_tree: Handle<StandardMaterial>,
    blob_mat: Handle<StandardMaterial>,
    wake_mat: Handle<StandardMaterial>,
    wear: [Handle<StandardMaterial>; 3],
    rot: [Handle<StandardMaterial>; 2],
    trees: Vec<Handle<Mesh>>,
    cutaway_trees: Vec<Handle<Mesh>>,
    snags: [[Handle<Mesh>; 2]; 2],
    body: Handle<Mesh>,
    head: Handle<Mesh>,
    ear: Handle<Mesh>,
    tail: Handle<Mesh>,
    upper: [Handle<Mesh>; 2],
    lower: [Handle<Mesh>; 2],
    lids: Handle<Mesh>,
    droop: Handle<Mesh>,
    chips: Handle<Mesh>,
    dig_clods: Handle<Mesh>,
    forage_bits: Handle<Mesh>,
    grey: Handle<Mesh>,
    loads: Vec<Handle<Mesh>>,
    paw_loads: Vec<Handle<Mesh>>,
    heaps: Vec<Handle<Mesh>>,
    felled: HashMap<(sim::trees::Tree, Season, u8, bool, bool), Handle<Mesh>>,
    plants: Vec<Handle<Mesh>>,
    pebble_heaps: Vec<Handle<Mesh>>,
    gravel_bars: Vec<Handle<Mesh>>,
    boulders: Vec<Handle<Mesh>>,
    mud_heaps: [Handle<Mesh>; 3],
    river_mud: Handle<Mesh>,
    wet: Handle<StandardMaterial>,
    damp: Handle<StandardMaterial>,
    far: Handle<Mesh>,
    wake: Handle<Mesh>,
    blob: Handle<Mesh>,
    structs: HashMap<(sim::buildings::BuildingKind, u8, u8, bool), Handle<Mesh>>,
    reinforcements: HashMap<(sim::buildings::BuildingKind, bool), Handle<Mesh>>,
    dams: HashMap<(u8, u32, u32, structures::DamStage, bool, u8, bool), Handle<Mesh>>,
    gate_frame: Handle<Mesh>,
    basin_rim: Handle<Mesh>,
}

impl Models {
    fn fur(&self, l: &sim::looks::Looks, wet: bool) -> Handle<StandardMaterial> {
        let q = |x: f32| (((x.clamp(-1.0, 1.0) + 1.0) * 2.0).round() as usize).min(4);
        self.fur[wet as usize][q(l.shade)][q(l.warmth)].clone()
    }
    fn plant(&self, p: sim::plants::Plant, season: Season) -> Handle<Mesh> { self.plants[p.index() * Season::COUNT + season.index()].clone() }
    fn tree(&self, sp: sim::trees::Tree, season: Season, lod: u8) -> Handle<Mesh> { self.trees[(sp.index() * Season::COUNT + season.index()) * 3 + lod as usize].clone() }
    fn felled(&mut self, meshes: &mut Assets<Mesh>, sp: sim::trees::Tree, season: Season, logs: u8, branches: bool, snag: bool) -> Handle<Mesh> {
        let key = (sp, if logs == 0 && !branches { Season::at(0.0) } else { season }, logs, branches, snag);
        self.felled.entry(key).or_insert_with(|| meshes.add(trees::felled_tree_mesh(sp, key.1, logs, branches, snag))).clone()
    }
}

#[derive(Component)]
struct TreeLod { species: sim::trees::Tree, lod: u8, season: Season, cutaway: bool }

#[derive(Component)]
pub(super) struct BuildingLod { pub kind: sim::buildings::BuildingKind, pub stage: u8, pub look_bits: u8, pub far: bool }

#[derive(Component)]
pub(super) struct DamLod { pub steps: u8, pub len: u32, pub variant: u32, pub stage: structures::DamStage, pub faced: bool, pub season: u8, pub far: bool }

#[derive(Component)]
struct PlantLook { plant: sim::plants::Plant, season: Season, base_rot: Quat, base_y: f32 }

#[derive(Component)]
pub(super) struct SnagLook { pub variant: usize, pub winter: bool }

#[derive(Component)]
struct FelledLook { species: sim::trees::Tree, season: Season, logs: u8, branches: bool, snag: bool }

#[derive(Component)]
struct FelledHidden { until: f32, mesh: Handle<Mesh> }

#[derive(Component)]
struct Sway(Quat);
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

#[derive(Component)]
pub(crate) struct BeaverRig {
    body: Entity, body_mesh: Entity, far: Entity, parts: [Entity; 6], lowers: [Entity; 4], ears: [Entity; 2],
    mouth: Entity, paws: Entity, lids: Entity, chips: Entity, grey: Entity, wake: Entity, blob: Entity,
    from: Rig, last_rig: Rig, cur: Pose, blend: f32, pose_t: f32, near: bool, wet_mat: bool, init: bool, lids_droop: bool,
    shown: (Option<sim::buildings::Good>, Option<sim::buildings::Good>),
    fx_kind: u8,
    stride: f32, speed: f32, last_pos: Option<Vec3>,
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
    let fur: [[[Handle<StandardMaterial>; 5]; 5]; 2] = std::array::from_fn(|wet| {
        let (gain, rough, refl) = if wet == 1 { (0.84, 0.40, 0.26) } else { (1.0, 0.94, 0.06) };
        std::array::from_fn(|si| {
            let shade = si as f32 * 0.5 - 1.0;
            std::array::from_fn(|wi| {
                let warmth = wi as f32 * 0.5 - 1.0;
                let base = fur_tint(&sim::looks::Looks { shade, warmth, ..default() }).to_linear();
                materials.add(StandardMaterial {
                    base_color: Color::linear_rgb(base.red * gain, base.green * gain, base.blue * gain),
                    perceptual_roughness: rough,
                    reflectance: refl,
                    ..default()
                })
            })
        })
    });
    let tree_tints = [[1.0, 1.0, 1.0], [0.86, 0.96, 0.84], [1.05, 0.95, 0.80], [0.80, 0.88, 0.86]].map(|[r, g, b]| tint(&mut materials, r, g, b, 0.90, 0.08));
    let old_tree = tint(&mut materials, 0.86, 0.90, 0.82, 0.90, 0.08);
    let blob_mat = blend(&mut materials, Color::srgba(0.28, 0.24, 0.36, 0.10));
    let wake_mat = blend(&mut materials, Color::srgba(0.88, 0.96, 0.98, 0.34));
    let wear = [[0.86, 0.84, 0.8], [0.72, 0.7, 0.66], [0.58, 0.56, 0.54]].map(|[r, g, b]| tint(&mut materials, r, g, b, 0.90, 0.08));
    let rot = [[0.84, 0.86, 0.66], [0.56, 0.6, 0.42]].map(|[r, g, b]| tint(&mut materials, r, g, b, 0.92, 0.06));
    let wet = materials.add(StandardMaterial { base_color: Color::linear_rgb(ENTITY_GAIN, ENTITY_GAIN, ENTITY_GAIN), perceptual_roughness: 0.36, reflectance: 0.26, ..default() });
    let damp = materials.add(StandardMaterial { base_color: Color::linear_rgb(ENTITY_GAIN, ENTITY_GAIN, ENTITY_GAIN), perceptual_roughness: 0.74, reflectance: 0.10, ..default() });
    let trees = sim::trees::Tree::all().flat_map(|sp| Season::all().flat_map(move |s| (0..3u8).map(move |l| (sp, s, l)))).map(|(sp, s, l)| meshes.add(trees::tree_mesh(sp, s, l))).collect();
    commands.insert_resource(Models {
        white, fur, tree_tints, old_tree, blob_mat, wake_mat, wear, rot, wet, damp, trees,
        cutaway_trees: sim::trees::Tree::all().map(|sp| meshes.add(trees::tree_cutaway_mesh(sp))).collect(),
        snags: [[meshes.add(trees::snag_mesh(0, false)), meshes.add(trees::snag_mesh(1, false))], [meshes.add(trees::snag_mesh(0, true)), meshes.add(trees::snag_mesh(1, true))]],
        body: build_mesh(&mut meshes, models::beaver_body),
        head: build_mesh(&mut meshes, models::beaver_head),
        ear: build_mesh(&mut meshes, models::beaver_ear),
        tail: build_mesh(&mut meshes, models::beaver_tail),
        upper: [build_mesh(&mut meshes, |m| models::beaver_upper(m, true)), build_mesh(&mut meshes, |m| models::beaver_upper(m, false))],
        lower: [build_mesh(&mut meshes, |m| models::beaver_lower(m, true)), build_mesh(&mut meshes, |m| models::beaver_lower(m, false))],
        lids: build_mesh(&mut meshes, models::beaver_lids),
        droop: build_mesh(&mut meshes, models::beaver_droop),
        chips: build_mesh(&mut meshes, models::gnaw_chips),
        dig_clods: build_mesh(&mut meshes, models::dig_clods),
        forage_bits: build_mesh(&mut meshes, models::forage_bits),
        grey: build_mesh(&mut meshes, models::beaver_grey),
        far: build_mesh(&mut meshes, models::beaver_static),
        wake: build_mesh(&mut meshes, models::wake),
        blob: build_mesh(&mut meshes, models::blob_shadow),
        loads: sim::buildings::Good::all().map(|g| meshes.add(models::load_mesh(g))).collect(),
        paw_loads: sim::buildings::Good::all().map(|g| meshes.add(models::paw_load_mesh(g))).collect(),
        heaps: sim::buildings::Good::all().map(|g| meshes.add(models::heap_mesh(g))).collect(),
        felled: HashMap::new(),
        plants: sim::plants::Plant::all().flat_map(|p| Season::all().map(move |s| (p, s))).map(|(p, s)| meshes.add(plants::plant_mesh(p, s))).collect(),
        pebble_heaps: (1..=4).map(|q| meshes.add(deposits::pebble_heap_mesh(q))).collect(),
        gravel_bars: (1..=4).map(|q| meshes.add(deposits::gravel_bar_mesh(q))).collect(),
        boulders: (0..deposits::BOULDER_VARIANTS).map(|v| meshes.add(deposits::boulder_mesh(v))).collect(),
        mud_heaps: [0, 1, 2].map(|v| meshes.add(deposits::mud_heap_mesh(v))),
        river_mud: meshes.add(deposits::river_mud_mesh()),
        structs: HashMap::new(),
        reinforcements: HashMap::new(),
        dams: HashMap::new(),
        gate_frame: build_mesh(&mut meshes, structures::gate_frame),
        basin_rim: build_mesh(&mut meshes, structures::basin_pebble_rim),
    });
}

fn update_clock(time: Res<Time>, sim_clock: Option<Res<crate::sim_driver::SimClock>>, mut clock: ResMut<RenderClock>) {
    let (paused, mul) = sim_clock.as_ref().map_or((false, 1.0), |c| (c.paused, c.speed.multiplier().sqrt().clamp(1.0, 2.5)));
    let dt = if paused { 0.0 } else { time.delta_secs().min(0.1) * mul };
    clock.1 = dt;
    clock.0 += dt;
}

fn attach_rigs(mut commands: Commands, models: Option<Res<Models>>, q: Query<(Entity, &BeaverSprite), Without<BeaverRig>>) {
    let Some(m) = models else { return };
    for (root, sprite) in &q {
        let w = m.fur(&sprite.features, sprite.wet);
        let tail_mat = if sprite.wet { m.wet.clone() } else { m.white.clone() };
        let target = crate::picking::Target::Beaver(sim::colony::BeaverId(sprite.id));
        let body = commands.spawn((Transform::default(), Visibility::Inherited, ChildOf(root))).id();
        let body_mesh = commands.spawn((target, Mesh3d(m.body.clone()), MeshMaterial3d(w.clone()), Transform::default(), ChildOf(body))).id();
        let head = commands.spawn((target, Mesh3d(m.head.clone()), MeshMaterial3d(w.clone()), Transform::from_translation(models::HEAD_PIVOT), ChildOf(body))).id();
        let ears = [-1.0f32, 1.0].map(|s| commands.spawn((target, Mesh3d(m.ear.clone()), MeshMaterial3d(w.clone()), Transform::from_translation(models::EAR_PIVOT * Vec3::new(s, 1.0, 1.0)), ChildOf(head))).id());
        let tail = commands.spawn((target, Mesh3d(m.tail.clone()), MeshMaterial3d(tail_mat), Transform::from_translation(models::TAIL_PIVOT), ChildOf(body))).id();
        let mut uppers = [Entity::PLACEHOLDER; 4];
        let mut lowers = [Entity::PLACEHOLDER; 4];
        for k in 0..4 {
            let (i, len) = if k < 2 { (0, models::FRONT_BONES.0) } else { (1, models::HIND_BONES.0) };
            uppers[k] = commands.spawn((target, Mesh3d(m.upper[i].clone()), MeshMaterial3d(w.clone()), Transform::from_translation(models::LEG_PIVOTS[k]), ChildOf(body))).id();
            lowers[k] = commands.spawn((target, Mesh3d(m.lower[i].clone()), MeshMaterial3d(w.clone()), Transform::from_xyz(0.0, -len, 0.0), ChildOf(uppers[k]))).id();
        }
        let paws = commands.spawn((Mesh3d(m.paw_loads[0].clone()), MeshMaterial3d(m.white.clone()), Transform::from_translation(models::CHEST_HOLD), Visibility::Hidden, ChildOf(body))).id();
        let mouth = commands.spawn((Mesh3d(m.loads[0].clone()), MeshMaterial3d(m.white.clone()), Transform::from_translation(models::MOUTH), Visibility::Hidden, ChildOf(head))).id();
        let lids = commands.spawn((Mesh3d(m.lids.clone()), MeshMaterial3d(w.clone()), Transform::from_translation(models::EYE_PIVOT), Visibility::Hidden, ChildOf(head))).id();
        let chips = commands.spawn((Mesh3d(m.chips.clone()), MeshMaterial3d(m.white.clone()), Transform::default(), Visibility::Hidden, bevy::light::NotShadowCaster, ChildOf(root))).id();
        let grey = commands.spawn((Mesh3d(m.grey.clone()), MeshMaterial3d(m.white.clone()), Transform::default(), Visibility::Hidden, ChildOf(head))).id();
        let far = commands.spawn((target, Mesh3d(m.far.clone()), MeshMaterial3d(w), Transform::default(), Visibility::Hidden, ChildOf(root))).id();
        let wake = commands.spawn((Mesh3d(m.wake.clone()), MeshMaterial3d(m.wake_mat.clone()), Transform::from_xyz(0.0, 0.02, 0.88), Visibility::Hidden, bevy::light::NotShadowCaster, ChildOf(root))).id();
        let blob = commands.spawn((Mesh3d(m.blob.clone()), MeshMaterial3d(m.blob_mat.clone()), Transform::from_xyz(0.0, 0.03, 0.0), bevy::light::NotShadowCaster, ChildOf(root))).id();
        commands.entity(root).insert(BeaverRig {
            body, body_mesh, far, parts: [head, tail, uppers[0], uppers[1], uppers[2], uppers[3]], lowers, ears,
            mouth, paws, lids, chips, grey, wake, blob,
            from: Rig::rest(), last_rig: Rig::rest(), cur: sprite.pose, blend: 1.0, pose_t: 0.0, near: true, wet_mat: sprite.wet, init: false, lids_droop: false, shown: (None, None), fx_kind: 0,
            stride: sprite.id as f32 * 1.7, speed: 0.0, last_pos: None,
        });
    }
}

#[derive(Clone, Copy)]
struct Rig { parts: [(Vec3, Quat); 7], knees: [f32; 4], squash: Vec3, hold: Vec3 }

impl Rig {
    fn rest() -> Rig {
        let mut r = Rig {
            parts: [(Vec3::ZERO, Quat::IDENTITY), (models::HEAD_PIVOT, Quat::IDENTITY), (models::TAIL_PIVOT, Quat::from_rotation_x(TAIL_DOWN)),
                (models::LEG_PIVOTS[0], Quat::IDENTITY), (models::LEG_PIVOTS[1], Quat::IDENTITY), (models::LEG_PIVOTS[2], Quat::IDENTITY), (models::LEG_PIVOTS[3], Quat::IDENTITY)],
            knees: [0.0; 4],
            squash: Vec3::ONE, hold: models::CHEST_HOLD,
        };
        r.apply_ik(rest_feet());
        r
    }
    fn lerp(&self, o: &Rig, w: f32) -> Rig {
        Rig {
            parts: std::array::from_fn(|k| (self.parts[k].0.lerp(o.parts[k].0, w), self.parts[k].1.slerp(o.parts[k].1, w))),
            knees: std::array::from_fn(|k| self.knees[k] + (o.knees[k] - self.knees[k]) * w),
            squash: self.squash.lerp(o.squash, w),
            hold: self.hold.lerp(o.hold, w),
        }
    }
    fn pivot_body(&mut self, pivot: Vec3, rot: Quat) { self.parts[0] = (self.parts[0].0 + pivot - rot * pivot, rot * self.parts[0].1); }
    fn apply_ik(&mut self, feet: [Vec2; 4]) {
        let body = Transform::from_translation(self.parts[0].0).with_rotation(self.parts[0].1);
        for (k, (up, low)) in wolf::quadruped_legs(body, models::LEG_PIVOTS, models::FRONT_BONES, models::HIND_BONES, feet).into_iter().enumerate() {
            self.parts[3 + k].1 = Quat::from_rotation_x(up);
            self.knees[k] = low;
        }
    }
    fn plant_hind(&mut self, feet: [Vec2; 2]) {
        let body = Transform::from_translation(self.parts[0].0).with_rotation(self.parts[0].1);
        let (pitch, _, _) = body.rotation.to_euler(EulerRot::XYZ);
        for k in 0..2 {
            let hip = body.transform_point(models::LEG_PIVOTS[2 + k]);
            let (up, low) = wolf::leg_ik(Vec2::new(hip.y, hip.z), feet[k], models::HIND_BONES, false);
            self.parts[5 + k].1 = Quat::from_rotation_x(up - pitch);
            self.knees[2 + k] = low;
        }
    }
    fn plant_hind_at(&mut self, y: f32, dz: f32) {
        let hz = models::LEG_PIVOTS[2].z + dz;
        self.plant_hind([Vec2::new(y, hz), Vec2::new(y, hz)]);
    }
    fn paw_tip(a: f32, b: f32) -> Vec3 {
        let p = models::LEG_PIVOTS[1];
        Vec3::new(0.0, p.y, p.z)
            + Quat::from_rotation_x(a) * (Vec3::new(0.0, -models::FRONT_BONES.0, 0.0) + Quat::from_rotation_x(b) * Vec3::new(0.0, -models::FRONT_BONES.1, 0.08))
    }
}

fn rest_feet() -> [Vec2; 4] {
    models::LEG_PIVOTS.map(|p| Vec2::new(0.0, p.z + if p.z > 0.0 { 0.03 } else { -0.02 }))
}

fn window(x: f32, a: f32, b: f32, ramp: f32) -> f32 { smooth(a, a + ramp, x) * (1.0 - smooth(b - ramp, b, x)) }

pub(crate) fn blinking(t: f32, id: f32) -> bool { (t * 0.29 + id * 0.37).rem_euclid(1.0) < 0.04 }

fn sit_rig(lean: f32, br: f32) -> Rig {
    let rx = Quat::from_rotation_x;
    let mut s = Rig::rest();
    s.pivot_body(HIPS, rx(lean));
    s.parts[0].0.y += -0.02 + 0.01 * br;
    s.parts[2].1 = rx(-lean + TAIL_DOWN + 0.1);
    s.plant_hind_at(0.02, -0.14);
    s.knees[0] = -0.55;
    s.knees[1] = -0.55;
    s.squash = Vec3::new(0.98, 1.03, 0.98);
    s
}

fn idle_rig(t: f32, id: f32) -> Rig {
    let (rx, ry) = (Quat::from_rotation_x, Quat::from_rotation_y);
    let mut r = Rig::rest();
    let br = (t * 1.8 + id).sin();
    r.parts[0].0.y = 0.015 * br;
    r.apply_ik(rest_feet());
    r.squash = Vec3::new(1.0 + 0.012 * br, 1.0 + 0.018 * br, 1.0);
    let k = t * 0.32 + id;
    let dir = |n: f32| ((n * 12.9898 + id).sin() * 43758.547).fract() * 2.0 - 1.0;
    let look = dir(k.floor()) + (dir(k.floor() + 1.0) - dir(k.floor())) * smooth(0.7, 1.0, k.fract());
    r.parts[1].1 = ry(0.55 * look) * rx(0.05 * (t * 1.8).sin() - 0.05);
    r.parts[2].1 = rx(TAIL_DOWN) * ry(0.15 * (t * 0.9 + id).sin());
    let c = (t + id * 3.1).rem_euclid(IDLE_LOOP);
    let sniff = window(c, 3.0, 5.2, 0.35);
    if sniff > 0.0 {
        let mut s = r;
        s.parts[1].1 = ry(0.2 * look) * rx(-0.32 + 0.06 * (t * 24.0).sin());
        s.parts[0].1 = rx(-0.05);
        s.apply_ik(rest_feet());
        r = r.lerp(&s, sniff);
    }
    let sit = window(c, 7.0, 11.8, 0.5);
    if sit > 0.0 {
        let mut s = sit_rig(-0.8, br);
        let g = (t * 11.0 + id).sin();
        s.parts[1].1 = rx(0.55 + 0.08 * g) * ry(0.12 * (t * 3.0).sin());
        (s.parts[3].1, s.parts[4].1) = (rx(-1.6 + 0.22 * g), rx(-1.6 - 0.22 * g));
        (s.knees[0], s.knees[1]) = (-0.75, -0.75);
        r = r.lerp(&s, sit);
    }
    r
}

#[derive(Clone, Copy)]
struct Gait { phase: f32, run: f32, hug: bool }

fn travel_rig(g: Gait, lift_head: f32) -> Rig {
    let (rx, ry, rz) = (Quat::from_rotation_x, Quat::from_rotation_y, Quat::from_rotation_z);
    let (mut r, ph, run) = (Rig::rest(), g.phase, g.run);
    let (s, c2) = (ph.sin(), (2.0 * ph).cos());
    let (trot_bob, bound_bob) = (0.04 * (2.0 * ph).sin().abs(), 0.12 * (ph + 0.9).sin().max(0.0));
    let flex = 0.15 * (ph - 0.6).sin() * run;
    r.parts[0].0.y = trot_bob + (bound_bob - trot_bob) * run;
    r.parts[0].1 = rz(0.07 * s * (1.0 - run)) * rx(0.03 * (2.0 * ph).sin() + flex);
    r.squash = Vec3::new(1.0 + 0.025 * c2, 1.0 - 0.04 * c2, 1.0 + 0.015 * c2 + 0.06 * run * (ph - 0.6).sin());
    r.parts[1].1 = rx(-lift_head + 0.07 * (2.0 * ph + 1.0).sin() - flex) * rz(-0.06 * s * (1.0 - run));
    r.parts[2].1 = rx(TAIL_DOWN + 0.2 * run + 0.05 * (2.0 * ph + 0.8).sin() - flex) * ry(0.12 * s * (1.0 - run));
    let duty = 0.56 - 0.22 * run;
    let stride_len = 0.28 + 0.14 * run;
    let lift_h = 0.10 + 0.08 * run;
    let trot_off = [0.0f32, 0.5, 0.5, 0.0];
    let bound_off = [0.0f32, 0.08, 0.52, 0.60];
    let mut feet = rest_feet();
    let cyc = ph / std::f32::consts::TAU;
    for (k, f) in feet.iter_mut().enumerate() {
        let off = trot_off[k] + (bound_off[k] - trot_off[k]) * run;
        let p = (cyc + off).rem_euclid(1.0);
        if p < duty {
            f.y += stride_len * (0.5 - p / duty);
        } else {
            let u = (p - duty) / (1.0 - duty);
            f.y += stride_len * (smooth(0.0, 1.0, u) - 0.5);
            f.x = lift_h * (std::f32::consts::PI * u).sin().powf(0.8);
        }
    }
    r.apply_ik(feet);
    r
}

fn hug_walk_rig(ph: f32) -> Rig {
    let (rx, ry, rz) = (Quat::from_rotation_x, Quat::from_rotation_y, Quat::from_rotation_z);
    let (lean, s, hug, elbow) = (-0.72, ph.sin(), -0.58, -0.78);
    let mut r = sit_rig(lean, 0.0);
    r.parts[0].0.y += 0.03 * (2.0 * ph).sin().abs();
    r.parts[0].1 = rz(0.09 * s) * r.parts[0].1;
    r.parts[1].1 = rx(0.42 + 0.05 * (2.0 * ph).sin()) * rz(-0.07 * s);
    r.parts[2].1 = rx(-lean + TAIL_DOWN + 0.1) * ry(0.18 * s);
    (r.parts[3].1, r.parts[4].1) = (rx(hug + 0.05 * s) * ry(0.28), rx(hug - 0.05 * s) * ry(-0.28));
    (r.knees[0], r.knees[1]) = (elbow, elbow);
    let hz = models::LEG_PIVOTS[2].z - 0.08;
    let feet = [0.0f32, 0.5].map(|off| {
        let p = (ph / std::f32::consts::TAU + off).rem_euclid(1.0);
        if p < 0.55 {
            Vec2::new(0.01, hz + 0.18 * (0.5 - p / 0.55))
        } else {
            let u = (p - 0.55) / 0.45;
            Vec2::new(0.01 + 0.08 * (std::f32::consts::PI * u).sin(), hz + 0.18 * (smooth(0.0, 1.0, u) - 0.5))
        }
    });
    r.plant_hind(feet);
    r.hold = Rig::paw_tip(hug, elbow) + Vec3::new(0.0, -0.08, -0.02);
    r
}

fn work_phase(pose: Pose, pt: f32, id: f32) -> f32 {
    let hz = match pose {
        Pose::Gnaw => 0.28,
        Pose::Buck => 0.34,
        Pose::Work => 0.28,
        Pose::Mend => 0.30,
        Pose::Dig => 0.32,
        Pose::Forage => 0.26,
        _ => return 0.0,
    };
    let jitter = 0.92 + 0.16 * (id * 0.618_034).fract();
    (pt * hz * jitter).rem_euclid(1.0)
}

fn pose_rig(pose: Pose, t: f32, pt: f32, id: f32, g: Gait, look: &Look) -> Rig {
    let (rx, ry, rz) = (Quat::from_rotation_x, Quat::from_rotation_y, Quat::from_rotation_z);
    let mut r = Rig::rest();
    match pose {
        Pose::Idle if g.hug => {
            r = hug_walk_rig(0.0);
            let br = (t * 1.8 + id).sin();
            r.parts[0].0.y += 0.012 * br;
            r.squash = Vec3::new(1.0 + 0.012 * br, 1.0 + 0.018 * br, 1.0);
            r.parts[1].1 = ry(0.4 * (t * 0.35 + id).sin()) * r.parts[1].1;
        }
        Pose::Idle => r = idle_rig(t, id),
        Pose::Walk => r = travel_rig(g, 0.0),
        Pose::Carry if g.hug => r = hug_walk_rig(g.phase),
        Pose::Carry => r = travel_rig(Gait { run: g.run * 0.5, ..g }, 0.25),
        Pose::Run => {
            r = travel_rig(Gait { run: 1.0, ..g }, -0.15);
            r.parts[2].1 = rx(TAIL_DOWN + 0.55 + 0.1 * (g.phase - 0.6).sin());
        }
        Pose::Gnaw => {
            let k = work_phase(pose, pt, id);
            let (left, pry, right, alert) = (window(k, 0.0, 0.42, 0.05), window(k, 0.36, 0.52, 0.04), window(k, 0.50, 0.86, 0.05), window(k, 0.85, 1.0, 0.04));
            let (active, side) = ((left + right).min(1.0), left - right);
            let chomp = (k * 36.0 * std::f32::consts::TAU).sin().max(0.0) * active;
            let lean = -0.60 - 0.18 * alert + 0.14 * chomp;
            r = sit_rig(lean, (t * 2.0 + id).sin());
            r.pivot_body(HIPS, rz(0.14 * side) * ry(-0.14 * pry));
            r.parts[0].0.z += 0.14 * active + 0.09 * chomp - 0.15 * pry;
            r.squash = Vec3::new(1.0 + 0.06 * chomp, 1.0 - 0.06 * chomp + 0.04 * alert, 1.0 + 0.05 * chomp);
            r.parts[1].1 = rx(0.46 + 0.24 * chomp - 0.50 * alert - 0.18 * pry)
                * rz(0.55 * side)
                * ry(-0.28 * pry + 0.25 * alert * (t * 4.0 + id).sin());
            r.parts[2].1 = rx(-lean + TAIL_DOWN + 0.1) * ry(0.10 * side);
            let grip = -1.25 + 0.18 * chomp - 0.18 * alert;
            (r.parts[3].1, r.parts[4].1) = (rx(grip + 0.12 * side) * ry(0.28), rx(grip - 0.12 * side) * ry(-0.28));
            (r.knees[0], r.knees[1]) = (-0.55, -0.55);
        }
        Pose::Buck => {
            let k = work_phase(pose, pt, id);
            let (left, tug1, right, tug2) = (window(k, 0.0, 0.38, 0.05), window(k, 0.34, 0.50, 0.04), window(k, 0.48, 0.84, 0.05), window(k, 0.80, 0.98, 0.04));
            let (active, tug, side) = ((left + right).min(1.0), (tug1 + tug2).min(1.0), left - right);
            let chomp = (k * 34.0 * std::f32::consts::TAU).sin().max(0.0) * active;
            let lean = 0.30 * active + 0.08 * chomp - 0.24 * tug;
            r.pivot_body(HIPS, rx(lean) * rz(0.11 * side) * ry(0.16 * (tug2 - tug1)));
            r.parts[0].0 += Vec3::new(0.04 * side, -0.06 * active - 0.02 * chomp + 0.04 * tug, 0.18 * active + 0.06 * chomp - 0.14 * tug);
            r.squash = Vec3::new(1.0 + 0.07 * chomp, 1.0 - 0.07 * chomp + 0.04 * tug, 1.0 + 0.05 * active);
            r.parts[1].1 = rx(0.60 * active + 0.22 * chomp - 0.20 * tug)
                * rz(0.46 * side)
                * ry(0.26 * (tug2 - tug1));
            r.parts[2].1 = rx(-lean + TAIL_DOWN + 0.18) * ry(0.16 * side);
            let brace = -0.52 * active - 0.15 * chomp - 0.35 * tug;
            (r.parts[3].1, r.parts[4].1) = (rx(brace + 0.14 * side) * ry(0.24), rx(brace - 0.14 * side) * ry(-0.24));
            (r.knees[0], r.knees[1]) = (-0.45, -0.45);
            r.plant_hind_at(0.0, 0.0);
        }
        Pose::Climb => {
            let (s, c2) = (g.phase.sin(), (2.0 * g.phase).cos());
            r.pivot_body(HIPS, rx(-0.38) * rz(0.06 * s));
            r.parts[0].0.y += 0.04 * (2.0 * g.phase).sin().abs();
            r.squash = Vec3::new(1.0, 1.0 - 0.03 * c2, 1.0 + 0.03 * c2);
            r.parts[1].1 = rx(0.2 + 0.08 * s);
            r.parts[2].1 = rx(0.38 + TAIL_DOWN) * ry(0.2 * s);
            let mut feet = rest_feet();
            let cyc = g.phase / std::f32::consts::TAU;
            for (k, f) in feet.iter_mut().enumerate() {
                let p = (cyc + [0.0, 0.5, 0.5, 0.0][k]).rem_euclid(1.0);
                let step = if p < 0.52 { 0.5 - p / 0.52 } else { smooth(0.0, 1.0, (p - 0.52) / 0.48) - 0.5 };
                f.y += 0.24 * step + if k < 2 { 0.14 } else { -0.02 };
                f.x = if k < 2 { 0.16 } else { 0.02 } + if p >= 0.52 { 0.12 * (std::f32::consts::PI * (p - 0.52) / 0.48).sin() } else { 0.0 };
            }
            r.apply_ik(feet);
        }
        Pose::Work => {
            let k = work_phase(pose, pt, id);
            let (rear, shove, pat, check) = (window(k, 0.0, 0.18, 0.05), window(k, 0.14, 0.38, 0.05), window(k, 0.36, 0.70, 0.05), window(k, 0.68, 1.0, 0.06));
            let (tail_lift, tail_slap) = (window(k, 0.74, 0.88, 0.03), window(k, 0.86, 0.97, 0.025));
            let pat_w = (k * 16.0 * std::f32::consts::TAU).sin();
            let lean = -0.52 * rear + 0.26 * shove + 0.14 * pat - 0.44 * check + 0.22 * tail_lift - 0.12 * tail_slap;
            r.pivot_body(HIPS, rx(lean) * rz(0.14 * pat * pat_w) * ry(0.18 * pat * pat_w + 0.22 * check * (k * 6.0 * std::f32::consts::TAU).sin()));
            r.parts[0].0 += Vec3::new(0.0, 0.10 * rear - 0.07 * shove + 0.06 * check + 0.06 * tail_lift - 0.08 * tail_slap, -0.14 * rear + 0.34 * shove + 0.16 * pat - 0.10 * check);
            r.squash = Vec3::new(1.0 + 0.10 * shove + 0.09 * tail_slap, 1.0 - 0.11 * shove + 0.06 * rear - 0.11 * tail_slap, 1.0 + 0.08 * shove);
            r.parts[1].1 = rx(0.35 * rear + 0.48 * shove + 0.42 * pat + 0.28 * check)
                * rz(0.34 * check)
                * ry(0.22 * pat * pat_w + 0.28 * check * (k * 5.0 * std::f32::consts::TAU).sin());
            r.parts[2].1 = rx(-lean + TAIL_DOWN + 0.14 + 0.35 * shove + 1.25 * tail_lift - 0.26 * tail_slap) * ry(0.20 * pat * pat_w);
            let pl = -1.05 * rear - 0.65 * shove + (-1.05 + 0.65 * pat_w.max(0.0)) * pat - 1.15 * check;
            let pr = -1.05 * rear - 0.65 * shove + (-1.05 + 0.65 * (-pat_w).max(0.0)) * pat - 1.15 * check;
            (r.parts[3].1, r.parts[4].1) = (rx(pl), rx(pr));
            (r.knees[0], r.knees[1]) = (-0.55 - 0.2 * pat * pat_w.max(0.0), -0.55 - 0.2 * pat * (-pat_w).max(0.0));
            r.plant_hind_at(0.02, 0.08);
            r.hold = Vec3::new(0.0, 0.42 * rear + 0.26 * shove + 0.30 * pat + 0.36 * check, 0.88 + 0.30 * shove + 0.16 * pat);
        }
        Pose::Dig => {
            let k = work_phase(pose, pt, id);
            let (dig, scoop, pack) = (window(k, 0.0, 0.44, 0.05), window(k, 0.40, 0.76, 0.06), window(k, 0.72, 1.0, 0.06));
            let w = k * 14.0 * std::f32::consts::TAU;
            let (sl, sr) = (w.sin(), (w + std::f32::consts::PI).sin());
            let pull = smooth(0.42, 0.68, k) * scoop;
            let lean = 0.40 * dig - 0.58 * pull - 0.50 * pack;
            r.pivot_body(HIPS, rx(lean) * ry(0.24 * dig * sl) * rz(0.16 * dig * sl));
            r.parts[0].0 += Vec3::new(0.05 * dig * sl, 0.04 * (pull + pack), 0.16 * dig - 0.14 * pull);
            r.squash = Vec3::new(1.0 + 0.06 * dig * sl.abs() + 0.05 * pack, 1.0 - 0.07 * dig * sl.abs() + 0.05 * pull, 1.0 + 0.04 * dig);
            r.parts[1].1 = rx(0.46 * dig + 0.52 * pull + 0.45 * pack) * ry(-0.22 * dig * sl);
            r.parts[2].1 = rx(-lean + TAIL_DOWN + 0.12 + 0.58 * dig) * ry(0.48 * dig * sl);
            let pat = (k * 20.0 * std::f32::consts::TAU).sin() * pack;
            let pl = (-0.45 + 1.0 * sl) * dig + (-0.35 - 1.05 * pull) * scoop + (-1.3 + 0.22 * pat) * pack;
            let pr = (-0.45 + 1.0 * sr) * dig + (-0.35 - 1.05 * pull) * scoop + (-1.3 - 0.22 * pat) * pack;
            (r.parts[3].1, r.parts[4].1) = (rx(pl), rx(pr));
            (r.knees[0], r.knees[1]) = (-0.55 - 0.35 * dig * sl.max(0.0), -0.55 - 0.35 * dig * sr.max(0.0));
            r.plant_hind_at(0.02, 0.08);
            r.hold = Vec3::new(0.0, 0.22 + 0.36 * pull + 0.34 * pack, 0.98 - 0.08 * pull - 0.06 * pack);
        }
        Pose::Forage => {
            let k = work_phase(pose, pt, id);
            let reach = window(k, 0.0, 0.36, 0.06);
            let scoop = window(k, 0.30, 0.56, 0.06);
            let bundle = window(k, 0.48, 0.90, 0.07);
            let rake = (k * 10.0 * std::f32::consts::TAU).sin() * reach;
            let clip = (k * 20.0 * std::f32::consts::TAU).sin().max(0.0) * reach;
            let turn = (k * 14.0 * std::f32::consts::TAU).sin() * bundle;
            let nib = (k * 26.0 * std::f32::consts::TAU).sin() * bundle;
            let sit_w = (scoop * 0.65 + bundle).min(1.0);
            let lean = 0.34 * reach - 0.68 * sit_w;
            r = sit_rig(lean, (t * 2.2 + id).sin());
            r.pivot_body(HIPS, ry(0.14 * rake + 0.10 * turn) * rz(0.08 * rake));
            r.parts[0].0 += Vec3::new(0.0, -0.06 * reach + 0.03 * sit_w, 0.24 * reach - 0.10 * sit_w);
            r.squash = Vec3::new(1.0 + 0.05 * clip + 0.03 * nib.abs(), 1.0 - 0.06 * clip + 0.04 * sit_w, 1.0 + 0.06 * reach);
            r.parts[1].1 = rx(0.54 * reach + 0.16 * clip + 0.46 * sit_w + 0.14 * nib)
                * ry(0.22 * rake + 0.24 * turn)
                * rz(0.14 * rake + 0.16 * bundle * (k * 4.0 * std::f32::consts::TAU).sin());
            r.parts[2].1 = rx(-lean + TAIL_DOWN + 0.14 + 0.36 * reach) * ry(0.20 * rake + 0.12 * turn);
            let pl = (-0.52 + 0.52 * rake) * reach + (-0.92 - 0.38 * scoop) * scoop * (1.0 - bundle) + (-1.18 + 0.18 * turn) * bundle;
            let pr = (-0.52 - 0.52 * rake) * reach + (-0.92 - 0.38 * scoop) * scoop * (1.0 - bundle) + (-1.18 - 0.18 * turn) * bundle;
            let tuck = 0.16 * reach + 0.32 * sit_w;
            (r.parts[3].1, r.parts[4].1) = (rx(pl) * ry(tuck), rx(pr) * ry(-tuck));
            (r.knees[0], r.knees[1]) = (-0.42 * reach - 0.78 * sit_w, -0.42 * reach - 0.78 * sit_w);
            let rise = smooth(0.30, 0.52, k);
            r.hold = Vec3::new(0.08 * turn, 0.14 + 0.24 * rise + 0.03 * nib, 1.04 - 0.20 * rise);
        }
        Pose::Rest => {
            let b = (t * 1.5 + id).sin();
            (r.parts[0].0.y, r.parts[0].1) = (-0.2 + 0.012 * b, rz(0.04));
            r.squash = Vec3::new(1.0 + 0.025 * b, 1.0 + 0.035 * b, 1.0);
            r.parts[1].0.y -= 0.08;
            r.parts[1].1 = rx(0.6) * ry(0.5 + 0.05 * b);
            r.parts[2].1 = rx(0.2 + TAIL_DOWN) * ry(1.1);
            for leg in 3..7 { r.parts[leg].1 = rx(-0.6); }
            r.knees = [-1.1, -1.1, 1.25, 1.25];
        }
        Pose::Handle => {
            let k = (pt * 1.8).rem_euclid(1.0);
            let bow = smooth(0.0, 0.30, k) * (1.0 - smooth(0.55, 0.95, k));
            let nudge = (k * 4.0 * std::f32::consts::TAU).sin() * bow;
            r.pivot_body(HIPS, rx(0.42 * bow) * ry(0.16 * nudge));
            r.parts[0].0.z += 0.22 * bow;
            r.parts[1].1 = rx(0.45 * bow) * ry(0.2 * nudge);
            let (a, b) = (-0.30 - 0.85 * bow, -0.45 - 0.35 * bow);
            (r.parts[3].1, r.parts[4].1) = (rx(a + 0.18 * nudge), rx(a - 0.18 * nudge));
            (r.knees[0], r.knees[1]) = (b, b);
            r.plant_hind_at(0.0, 0.0);
            r.parts[2].1 = rx(-0.42 * bow + TAIL_DOWN + 0.45 * bow) * ry(0.22 * nudge);
            r.hold = Rig::paw_tip(a, b) + Vec3::new(0.0, 0.04, 0.14);
        }
        Pose::Mend => {
            let k = work_phase(pose, pt, id);
            let (sniff, daub, lift, slap) = (window(k, 0.0, 0.24, 0.05), window(k, 0.22, 0.68, 0.05), window(k, 0.66, 0.82, 0.04), window(k, 0.80, 0.94, 0.03));
            let dw = (k * 16.0 * std::f32::consts::TAU).sin();
            let lean = 0.18 * sniff + 0.14 * daub + 0.24 * lift - 0.14 * slap;
            r.pivot_body(HIPS, rx(lean) * rz(0.14 * daub * dw) * ry(0.16 * daub * dw));
            r.parts[0].0 += Vec3::new(0.0, 0.08 * lift - 0.08 * slap, 0.14 * sniff + 0.16 * daub);
            r.squash = Vec3::new(1.0 + 0.10 * slap, 1.0 - 0.12 * slap, 1.0 + 0.06 * daub);
            r.parts[1].1 = rx(0.42 * sniff + 0.38 * daub + 0.22 * lift) * ry(0.32 * sniff * (k * 18.0 * std::f32::consts::TAU).sin() + 0.20 * daub * dw);
            (r.parts[3].1, r.parts[4].1) = (
                rx(-0.75 * sniff + (-1.10 + 0.70 * dw.max(0.0)) * daub - 0.50 * (lift + slap)),
                rx(-0.75 * sniff + (-1.10 + 0.70 * (-dw).max(0.0)) * daub - 0.50 * (lift + slap)),
            );
            (r.knees[0], r.knees[1]) = (-0.55, -0.55);
            r.plant_hind_at(0.0, 0.0);
            r.parts[2].1 = rx(-lean + TAIL_DOWN + 0.15 + 1.25 * lift - 0.28 * slap) * ry(0.22 * daub * dw);
            r.hold = Vec3::new(0.0, 0.28, 0.94 + 0.14 * daub);
        }
        Pose::Watch => {
            r = sit_rig(-1.05, (t * 1.6 + id).sin());
            let sniff = window((t * 0.13 + id).rem_euclid(1.0), 0.6, 0.75, 0.04);
            r.parts[1].1 = ry(0.85 * (t * 0.45 + id).sin()) * rx(0.85 - 0.35 * sniff + 0.05 * (t * 14.0).sin() * sniff);
            (r.parts[3].1, r.parts[4].1) = (rx(-1.25), rx(-1.25));
            (r.knees[0], r.knees[1]) = (-0.75, -0.75);
        }
        Pose::Court => {
            let (br, up, nuzzle) = ((t * 1.6 + id).sin(), window((t * 0.25).rem_euclid(1.0), 0.45, 0.85, 0.08), (t * 2.4).sin());
            let side = if (id.round() as i32) % 2 == 0 { 1.0 } else { -1.0 };
            r.pivot_body(HIPS, rx(0.12 * (1.0 - up)));
            r.parts[0].0 += Vec3::new(0.0, 0.01 * br, -0.14);
            r.apply_ik(rest_feet());
            r.parts[1].1 = ry(0.12 * side) * rx(0.18 + 0.1 * nuzzle) * rz(0.16 * side + 0.1 * (t * 1.2 + id).sin());
            r.parts[2].1 = rx(TAIL_DOWN) * ry(0.35 * (t * 2.0 + id).sin());
            if up > 0.0 {
                let mut s = sit_rig(-0.85, br);
                s.parts[0].0.z -= 0.12;
                s.parts[1].1 = ry(0.10 * side) * rx(0.36 + 0.08 * nuzzle) * rz(0.12 * side);
                (s.parts[3].1, s.parts[4].1) = (rx(-1.25 + 0.12 * nuzzle), rx(-1.25 - 0.12 * nuzzle));
                (s.knees[0], s.knees[1]) = (-0.75, -0.75);
                r = r.lerp(&s, up);
            }
        }
        Pose::Groom => {
            r = sit_rig(-0.6, (t * 1.6 + id).sin());
            let comb = (t * 5.5 + id).sin();
            r.parts[1].1 = rx(0.55 + 0.1 * comb) * ry(0.1 * (t * 0.7).sin());
            (r.parts[3].1, r.parts[4].1) = (rx(-1.2 + 0.3 * comb), rx(-1.2 - 0.3 * comb));
            (r.knees[0], r.knees[1]) = (-0.8, -0.8);
        }
        Pose::Caught => {
            let w = t * 24.0 + id;
            r.pivot_body(Vec3::new(0.0, 0.50, 0.0), rz(1.25 + 0.12 * (t * 9.0).sin()));
            r.parts[0].0.y += -0.14 + 0.03 * (t * 13.0).sin();
            r.parts[1].1 = rx(-0.15 + 0.3 * (t * 11.0).sin()) * ry(0.35 * (t * 7.0).sin());
            r.parts[2].1 = rx(TAIL_DOWN + 0.6 * (t * 10.0).sin());
            for (k, ph) in [(0usize, 0.0f32), (1, 1.6), (2, 3.1), (3, 4.7)] {
                r.parts[3 + k].1 = rx(0.8 * (w + ph).sin());
                r.knees[k] = if k < 2 { -0.5 } else { 0.5 } * (1.0 + 0.5 * (w + ph + 1.0).cos());
            }
        }
        Pose::Dead => {
            let (since, curled) = look.dead.unwrap_or((t - 10.0, false));
            let bounce = 0.04 * (smooth(0.55, 0.7, t - since) * (1.0 - smooth(0.7, 0.95, t - since)));
            let mut d = Rig::rest();
            if curled {
                d.pivot_body(Vec3::new(0.0, 0.48, 0.0), rz(0.55) * ry(0.25));
                d.parts[0].0.y += -0.18 + bounce;
                (d.parts[1].1, d.parts[2].1) = (ry(-0.85) * rx(0.45), rx(TAIL_DOWN) * ry(1.2));
                for leg in 3..7 { d.parts[leg].1 = rx(-0.8); }
                d.knees = [-1.1, -1.1, 1.2, 1.2];
            } else {
                d.pivot_body(Vec3::new(0.0, 0.50, 0.0), rz(1.42));
                d.parts[0].0.y += -0.10 + bounce;
                (d.parts[1].1, d.parts[2].1) = (rx(0.18) * ry(-0.2), rx(TAIL_DOWN) * ry(0.3));
                for (leg, a) in [(3usize, 0.4f32), (4, 0.15), (5, -0.35), (6, -0.1)] { d.parts[leg].1 = rx(a); }
                d.knees = [-0.35, -0.25, 0.45, 0.3];
            }
            d.squash = Vec3::new(1.03, 0.94, 1.0);
            r = Rig::rest().lerp(&d, smooth(0.0, 0.8, t - since));
            r.parts[0].0.y -= 0.5 * look.fade;
        }
        Pose::Swim => {
            let move_w = (0.35 + 0.65 * g.run).max(0.35);
            let p2 = g.phase + t * (1.4 + 1.6 * g.run);
            (r.parts[0].0.y, r.parts[0].1) = (SWIM_DEPTH + 0.02 * (t * 2.5 + id).sin(), rx(-0.1 + 0.025 * (2.0 * p2).sin()));
            r.squash = Vec3::new(1.0, 1.0, 1.0 + 0.025 * (2.0 * p2).sin());
            r.parts[1].0 += Vec3::new(0.0, 0.18, -0.06);
            r.parts[1].1 = rx(-0.3 + 0.04 * (2.0 * p2 + 0.6).sin());
            r.parts[2].1 = rx(0.12 + 0.2 * move_w * (p2 - 1.2).sin()) * ry(0.3 * move_w * (t * 1.4 + id).sin());
            (r.parts[3].1, r.parts[4].1, r.parts[5].1, r.parts[6].1) = (rx(0.7), rx(0.7), rx(0.85 * move_w * p2.sin()), rx(-0.85 * move_w * p2.sin()));
            r.knees = [-0.7, -0.7, 0.5 + 0.3 * move_w * p2.cos(), 0.5 - 0.3 * move_w * p2.cos()];
        }
        Pose::Push => {
            let p2 = g.phase + t * 3.4;
            (r.parts[0].0.y, r.parts[0].1) = (SWIM_DEPTH + 0.14 + 0.025 * (2.0 * p2).sin(), rx(-0.18 + 0.03 * (2.0 * p2).sin()));
            r.squash = Vec3::new(1.0, 1.0, 1.02 + 0.03 * (2.0 * p2).sin());
            r.parts[1].0 += Vec3::new(0.0, 0.20, -0.04);
            r.parts[1].1 = rx(-0.22 + 0.04 * (2.0 * p2 + 0.4).sin());
            r.parts[2].1 = rx(0.18 + 0.24 * (p2 - 1.0).sin()) * ry(0.28 * (t * 1.6 + id).sin());
            (r.parts[3].1, r.parts[4].1, r.parts[5].1, r.parts[6].1) = (rx(-1.25 + 0.12 * p2.sin()), rx(-1.25 - 0.12 * p2.sin()), rx(0.95 * p2.sin()), rx(-0.95 * p2.sin()));
            r.knees = [-0.35 - 0.08 * p2.sin(), -0.35 + 0.08 * p2.sin(), 0.55 + 0.35 * p2.cos(), 0.55 - 0.35 * p2.cos()];
        }
    }
    r
}

fn apply_look(r: &mut Rig, look: &Look, pose: Pose, t: f32, id: f32, g: Gait) {
    if pose == Pose::Dead { return; }
    let (rx, rz) = (Quat::from_rotation_x, Quat::from_rotation_z);
    let travel = matches!(pose, Pose::Walk | Pose::Carry | Pose::Run | Pose::Climb);
    r.parts[1].1 = rx(0.18 * look.thin + 0.22 * look.tired + 0.25 * look.sad + 0.1 * look.old) * r.parts[1].1;
    r.parts[2].1 = rx(-0.15 * look.sad - 0.08 * look.tired) * r.parts[2].1;
    r.squash *= Vec3::new(1.0 - 0.2 * look.thin + 0.16 * look.belly, 1.0 - 0.13 * look.thin - 0.05 * look.cold + 0.08 * look.belly, 1.0 - 0.06 * look.thin);
    if look.cold > 0.0 {
        r.pivot_body(HIPS, rz(0.035 * look.cold * (t * 42.0 + id).sin()) * rx(0.06 * look.cold));
        r.parts[1].0 -= Vec3::new(0.0, 0.04 * look.cold, 0.06 * look.cold);
    }
    if look.old > 0.0 { r.pivot_body(HIPS, rx(0.07 * look.old)); }
    if look.hurt > 0.0 {
        let limb = (id.round().abs() as usize) % 4;
        r.parts[3 + limb].1 = r.parts[3 + limb].1.slerp(rx(-0.75), (if travel { 0.85 } else { 0.5 }) * look.hurt);
        r.knees[limb] += (if limb < 2 { -0.95 } else { 1.1 } - r.knees[limb]) * 0.6 * look.hurt;
        if travel {
            r.parts[0].1 = rz(0.09 * look.hurt * g.phase.sin()) * r.parts[0].1;
            r.parts[0].0.y += 0.03 * look.hurt * g.phase.sin().abs();
        }
    }
    let since = t - look.slap;
    if (0.0..SLAP_S).contains(&since) {
        let up = smooth(0.0, 0.18, since) * (1.0 - smooth(0.22, 0.3, since));
        let hit = smooth(0.24, 0.3, since) * (1.0 - smooth(0.4, SLAP_S, since));
        r.parts[2].1 = rx(1.4 * up - 0.45 * hit) * r.parts[2].1;
        r.parts[0].0.y += 0.06 * up - 0.05 * hit;
        r.parts[0].1 = rx(0.12 * up) * r.parts[0].1;
    }
    r.parts[0].0.y -= 1.3 * look.sink;
}

fn action_burst(pose: Pose, pt: f32, id: f32) -> (u8, Transform) {
    let k = work_phase(pose, pt, id);
    let alt = |n: f32| if n.floor().rem_euclid(2.0) < 1.0 { 1.0 } else { -1.0 };
    let (kind, u, side, z0, dz, vy, y0) = match pose {
        Pose::Gnaw if (0.04..0.85).contains(&k) => (1u8, (k * 9.0).rem_euclid(1.0), if k < 0.47 { -1.0 } else { 1.0 }, 0.95, 0.45, 1.35, 0.48),
        Pose::Buck if (0.04..0.36).contains(&k) || (0.50..0.82).contains(&k) => (1u8, (k * 10.0).rem_euclid(1.0), if k < 0.45 { -1.0 } else { 1.0 }, 1.05, 0.35, 1.05, 0.22),
        Pose::Work if (0.20..0.70).contains(&k) => {
            let n = (k - 0.20) * 8.0;
            (2u8, n.rem_euclid(1.0), alt(n), 1.10, 0.35, 1.15, 0.48)
        }
        Pose::Work if (0.86..0.98).contains(&k) => (2u8, ((k - 0.86) / 0.12).clamp(0.0, 1.0), 0.0, -0.95, -0.35, 1.25, 0.48),
        Pose::Mend if (0.26..0.68).contains(&k) => {
            let n = (k - 0.26) * 10.0;
            (2u8, n.rem_euclid(1.0), alt(n), 1.05, 0.35, 1.10, 0.48)
        }
        Pose::Mend if (0.80..0.95).contains(&k) => (2u8, ((k - 0.80) / 0.15).clamp(0.0, 1.0), 0.0, -0.95, -0.35, 1.25, 0.48),
        Pose::Dig if k <= 0.44 => {
            let n = k * 14.0;
            (2u8, n.rem_euclid(1.0), alt(n), 0.35, -1.05, 1.45, 0.48)
        }
        Pose::Forage if (0.10..0.34).contains(&k) || (0.40..0.84).contains(&k) => {
            let n = k * 9.0;
            (3u8, n.rem_euclid(1.0), alt(n), 0.90, 0.28, 1.12, 0.48)
        }
        _ => return (0, Transform::IDENTITY),
    };
    let tr = Transform::from_xyz(side * (0.22 + 0.68 * u), y0 + vy * u - 1.35 * u * u, z0 + dz * u)
        .with_rotation(Quat::from_rotation_z(side * u * 4.5) * Quat::from_rotation_x(u * 3.0))
        .with_scale(Vec3::splat((1.10 - 0.75 * u * u).max(0.2)));
    (kind, tr)
}

pub(crate) fn shows_wake(pose: Pose, wet: bool) -> bool {
    wet && matches!(pose, Pose::Swim | Pose::Push | Pose::Work | Pose::Mend | Pose::Dig | Pose::Gnaw | Pose::Buck | Pose::Forage)
}

#[allow(clippy::too_many_arguments)]
fn animate_beavers(
    clock: Res<RenderClock>, sim_clock: Option<Res<crate::sim_driver::SimClock>>,
    models: Option<Res<Models>>, cam: Query<&GlobalTransform, With<MainCamera>>, focus: Res<portrait::PortraitFocus>,
    mut roots: Query<(&mut Transform, &mut BeaverRig, &BeaverSprite, Option<&SetDown>)>,
    mut parts: Query<&mut Transform, Without<BeaverRig>>, mut vis: Query<&mut Visibility, Without<BeaverRig>>,
    mut meshes: Query<&mut Mesh3d, Without<BeaverRig>>, mut mats: Query<&mut MeshMaterial3d<StandardMaterial>, Without<BeaverRig>>,
) {
    let Some(models) = models else { return; };
    let (cam_pos, anim_dt, t) = (cam.iter().next().map(|c| c.translation()), clock.1, clock.0);
    let smoothing = sim_clock.as_ref().map_or(1.0, |c| c.speed.smoothing());
    let (turn, ease) = (crate::sim_driver::ease_k(anim_dt, 8.0, smoothing), 1.0 - (-anim_dt * 6.0).exp());
    let show = |v: &mut Query<&mut Visibility, Without<BeaverRig>>, e: Entity, on: bool| {
        if let Ok(mut v) = v.get_mut(e) { v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden }); }
    };
    for (mut tr, mut rig, sprite, set_down) in &mut roots {
        let pose = if set_down.is_some_and(|d| t < d.until) { Pose::Handle } else { sprite.pose };
        let on_slope = !sprite.wet && matches!(pose, Pose::Walk | Pose::Carry | Pose::Run | Pose::Climb);
        let slope_q = if on_slope { Quat::from_rotation_x(sprite.slope.x) * Quat::from_rotation_z(sprite.slope.y) } else { Quat::IDENTITY };
        let target_rot = Quat::from_rotation_y(sprite.yaw) * slope_q;
        if !rig.init { tr.rotation = target_rot; } else if anim_dt > 0.0 { tr.rotation = tr.rotation.slerp(target_rot, turn); }
        let (size, id) = ((tr.scale.x / sim_sync::BEAVER_SIZE).max(0.1), sprite.id as f32 * 1.7);
        if anim_dt > 0.0 {
            let moved = rig.last_pos.map_or(0.0, |p| (tr.translation - p).xz().length());
            rig.last_pos = Some(tr.translation);
            let moved = if moved < SNAP_JUMP { moved } else { 0.0 };
            rig.speed += (moved / anim_dt - rig.speed) * ease;
            let run = smooth(BOUND_FROM, BOUND_FULL, rig.speed / size);
            let stride = STRIDE * size * (1.0 + 1.2 * run);
            rig.stride += (moved / stride * std::f32::consts::TAU).min(MAX_STRIDE_HZ * std::f32::consts::TAU * anim_dt);
        } else if rig.last_pos.is_none() {
            rig.last_pos = Some(tr.translation);
        }
        let run = smooth(BOUND_FROM, BOUND_FULL, rig.speed / size);
        let near = focus.0 == Some(sprite.id) || cam_pos.is_none_or(|c| c.distance(tr.translation) < BEAVER_NEAR);
        let wet = shows_wake(pose, sprite.wet);
        if near != rig.near || !rig.init { rig.near = near; show(&mut vis, rig.body, near); show(&mut vis, rig.far, !near); }
        if sprite.wet != rig.wet_mat {
            rig.wet_mat = sprite.wet;
            let fmat = models.fur(&sprite.features, sprite.wet);
            for e in [rig.body_mesh, rig.parts[0], rig.parts[2], rig.parts[3], rig.parts[4], rig.parts[5], rig.lowers[0], rig.lowers[1], rig.lowers[2], rig.lowers[3], rig.ears[0], rig.ears[1], rig.lids, rig.far] {
                if let Ok(mut m) = mats.get_mut(e) { m.0 = fmat.clone(); }
            }
            if let Ok(mut m) = mats.get_mut(rig.parts[1]) { m.0 = if sprite.wet { models.wet.clone() } else { models.white.clone() }; }
        }
        if !near {
            if let Ok(mut pt) = parts.get_mut(rig.far) {
                pt.translation.y = if matches!(pose, Pose::Swim | Pose::Push) { SWIM_DEPTH } else if rig.speed > 0.2 { 0.08 * rig.stride.sin().abs() } else { 0.0 };
                pt.rotation = if pose == Pose::Dead { Quat::from_rotation_z(1.4) } else { Quat::IDENTITY };
            }
        }
        if pose != rig.cur {
            rig.from = rig.last_rig;
            rig.cur = pose;
            rig.pose_t = 0.0;
            rig.blend = if rig.init && smoothing > 0.0 && anim_dt > 0.0 { 0.0 } else { 1.0 };
        }
        rig.pose_t += anim_dt;
        rig.blend = if smoothing > 0.0 { (rig.blend + anim_dt * 5.0 / smoothing).min(1.0) } else { 1.0 };
        show(&mut vis, rig.wake, wet);
        show(&mut vis, rig.blob, !wet);
        if wet {
            if let Ok(mut wt) = parts.get_mut(rig.wake) {
                let len = 0.3 + 0.7 * (rig.speed / (2.5 * size)).clamp(0.0, 1.0);
                let pulse = 1.0 + 0.06 * (t * 3.0 + id).sin();
                wt.scale = Vec3::new(pulse, 1.0, len * pulse);
            }
        }
        let good = sprite.load.map(|l| l.0);
        let hug = !matches!(pose, Pose::Swim | Pose::Push | Pose::Climb) && good.is_some_and(|g| g.row().held_in_paws);
        let load_scale = sprite.load.map_or(1.0, |(g, amount)| LOAD_LOOK * (0.75 + 0.5 * (amount / sim::agents::load_size(g)).clamp(0.0, 1.0)));
        rig.init = true;
        if !near { continue; }
        let g = Gait { phase: rig.stride, run, hug };
        let a = pose_rig(rig.cur, t, rig.pose_t, id, g, &sprite.look);
        let blend = rig.blend * rig.blend * (3.0 - 2.0 * rig.blend);
        let mut r = if blend < 1.0 { rig.from.lerp(&a, blend) } else { a };
        rig.last_rig = r;
        if sprite.wet && !matches!(rig.cur, Pose::Swim | Pose::Push) && matches!(rig.cur, Pose::Work | Pose::Mend | Pose::Dig | Pose::Gnaw | Pose::Buck | Pose::Forage) {
            r.parts[0].0.y -= 0.22;
        }
        apply_look(&mut r, &sprite.look, rig.cur, t, id, g);
        let ents = [rig.body, rig.parts[0], rig.parts[1], rig.parts[2], rig.parts[3], rig.parts[4], rig.parts[5]];
        for (&e, &(pos, rot)) in ents.iter().zip(r.parts.iter()) {
            if let Ok(mut pt) = parts.get_mut(e) { (pt.translation, pt.rotation) = (pos, rot); }
        }
        for (&e, &knee) in rig.lowers.iter().zip(r.knees.iter()) {
            if let Ok(mut pt) = parts.get_mut(e) { pt.rotation = Quat::from_rotation_x(knee); }
        }
        let (build, head, tail) = looks_shape(&sprite.features);
        let kit = sprite.kit;
        if let Ok(mut pt) = parts.get_mut(rig.body_mesh) { pt.scale = r.squash * build * Vec3::new(1.0 + 0.06 * kit, 1.0 + 0.04 * kit, 1.0 - 0.04 * kit); }
        if let Ok(mut pt) = parts.get_mut(rig.parts[0]) { pt.scale = head * (1.0 + 0.22 * kit); }
        if let Ok(mut pt) = parts.get_mut(rig.parts[1]) { pt.scale = tail * Vec3::new(1.0 - 0.14 * kit, 1.0, 1.0 - 0.22 * kit); }
        use sim::buildings::Good;
        let k = work_phase(rig.cur, rig.pose_t, id);
        let mud = Good::all().find(|g| g.row().worked_in_paws);
        let mouth_good = good.filter(|_| !hug);
        let paw_carry = (load_scale * 0.56).min(0.95);
        let (paws_good, paw_scale) = if hug {
            (good, paw_carry)
        } else if rig.cur == Pose::Forage && (0.28..0.96).contains(&k) {
            (Some(Good::food()), 0.25 + 0.73 * smooth(0.28, 0.48, k) * (1.0 - smooth(0.88, 0.96, k)))
        } else if rig.cur == Pose::Dig && k >= 0.42 {
            (mud, 0.45 + 0.55 * smooth(0.42, 0.74, k))
        } else if mouth_good.is_none() && ((rig.cur == Pose::Work && k < 0.70) || (rig.cur == Pose::Mend && (0.20..0.70).contains(&k))) {
            (mud, 0.9)
        } else {
            (None, paw_carry)
        };
        if rig.shown != (mouth_good, paws_good) {
            rig.shown = (mouth_good, paws_good);
            for (e, g, set) in [(rig.mouth, mouth_good, &models.loads), (rig.paws, paws_good, &models.paw_loads)] {
                show(&mut vis, e, g.is_some());
                if let (Some(g), Ok(mut m)) = (g, meshes.get_mut(e)) { m.0 = set[g.index()].clone(); }
            }
        }
        if let Ok(mut pt) = parts.get_mut(rig.mouth) { pt.scale = Vec3::splat(load_scale); }
        if let Ok(mut pt) = parts.get_mut(rig.paws) {
            pt.translation = r.hold - Vec3::Y * 0.14 * (paw_scale - 1.0).max(0.0);
            pt.scale = Vec3::splat(paw_scale);
        }
        let closed = matches!(rig.cur, Pose::Rest | Pose::Dead) || blinking(t, id);
        let droop = sprite.look.tired.max(sprite.look.sad * 0.8).max(sprite.look.old * 0.6);
        let half = !closed && droop > 0.45;
        let show_lids = closed || half;
        show(&mut vis, rig.lids, show_lids);
        if show_lids {
            if half != rig.lids_droop {
                rig.lids_droop = half;
                if let Ok(mut m) = meshes.get_mut(rig.lids) { m.0 = if half { models.droop.clone() } else { models.lids.clone() }; }
            }
            if let Ok(mut lt) = parts.get_mut(rig.lids) {
                let rot = if half { Quat::from_rotation_x(-0.26 * (1.0 - smooth(0.45, 0.9, droop))) } else { Quat::IDENTITY };
                *lt = Transform::from_translation(models::EYE_PIVOT).with_rotation(rot);
            }
        }
        let pin = match rig.cur {
            Pose::Run | Pose::Caught => -0.55,
            Pose::Swim | Pose::Push => -0.35,
            Pose::Watch | Pose::Court => 0.16,
            _ => -0.22 * sprite.look.sad - 0.18 * sprite.look.cold,
        };
        for (k, &e) in rig.ears.iter().enumerate() {
            let s = if k == 0 { -1.0 } else { 1.0 };
            let flick = smooth(0.92, 0.98, ((t * 0.65 + id + k as f32 * 2.1).sin() * 0.5 + 0.5).powi(3));
            if let Ok(mut et) = parts.get_mut(e) {
                et.rotation = Quat::from_rotation_x(pin) * Quat::from_rotation_z(s * (-0.35 * flick + pin * 0.35));
            }
        }
        show(&mut vis, rig.grey, sprite.look.old > 0.4);
        let (fx_kind, fx_tr) = action_burst(rig.cur, rig.pose_t, id);
        if fx_kind != rig.fx_kind {
            rig.fx_kind = fx_kind;
            show(&mut vis, rig.chips, fx_kind > 0);
            if fx_kind > 0 {
                if let Ok(mut m) = meshes.get_mut(rig.chips) {
                    m.0 = match fx_kind {
                        2 => models.dig_clods.clone(),
                        3 => models.forage_bits.clone(),
                        _ => models.chips.clone(),
                    };
                }
            }
        }
        if fx_kind > 0 {
            if let Ok(mut pt) = parts.get_mut(rig.chips) { *pt = fx_tr; }
        }
    }
}

fn season_at_pos(pos: Vec3, phase: f32) -> Season {
    let offset = (pos.x * 0.754_877_7 + pos.z * 0.569_840_3).rem_euclid(1.0) - 0.5;
    Season::at(phase + offset / Season::COUNT as f32)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_tree_lod(
    season: Res<crate::terrain_render::Season>, canopy: Res<CanopyView>, models: Option<Res<Models>>,
    cam: Query<&GlobalTransform, With<MainCamera>>, sim: Res<crate::state::Sim>, hud: Option<Res<crate::hud::HudState>>,
    hover: Option<Res<crate::hud::Hover>>, selection: Option<Res<crate::flow::Selection>>,
    mut last: Local<Option<(IVec3, u32, bool, Option<IVec3>, Option<IVec3>)>>,
    mut trees: ParamSet<(Query<(), Added<TreeLod>>, Query<(&Transform, &mut TreeLod, &mut Mesh3d)>)>,
) {
    let (Some(models), Some(cam)) = (models, cam.iter().next()) else { return; };
    let (c, l0, l1) = (cam.translation(), TREE_LOD0 * TREE_LOD0, TREE_LOD1 * TREE_LOD1);
    let mut clear = Vec::new();
    let mut clear0 = None;
    let mut clear1 = None;
    if let Some(crate::flow::Selection::Site(id)) = selection.as_deref().copied() {
        if let Some(b) = sim.0.buildings.building(id) {
            let p = crate::flow::cell_world(&sim.0.height, (b.pos.0 as f32 + 0.5, b.pos.1 as f32 + 0.5));
            clear.push(p);
            clear0 = Some((p * 2.0).as_ivec3());
        }
    }
    if hud.as_ref().is_some_and(|h| h.tool != crate::hud::Tool::None) {
        if let Some(cell) = hover.and_then(|h| h.cell()) {
            let p = crate::flow::cell_world(&sim.0.height, (cell.0 as f32 + 0.5, cell.1 as f32 + 0.5));
            clear.push(p);
            clear1 = Some((p * 2.0).as_ivec3());
        }
    }
    let sig = ((c * 0.5).floor().as_ivec3(), (season.phase * 120.0) as u32, canopy.0, clear0, clear1);
    if *last == Some(sig) && trees.p0().is_empty() {
        return;
    }
    *last = Some(sig);
    for (t, mut lod, mut mesh) in &mut trees.p1() {
        let d2 = t.translation.distance_squared(c);
        let want = if d2 < l0 { 0 } else if d2 < l1 { 1 } else { 2 };
        let tree_season = season_at_pos(t.translation, season.phase);
        let cutaway = canopy.0 || (!clear.is_empty() && {
            let (crown, r2) = (t.translation + Vec3::Y * 3.0 * t.scale.y, (1.4 * t.scale.x.max(t.scale.z)).powi(2));
            clear.iter().any(|p| {
                let ray = c - *p;
                crown.distance_squared(*p + ray * ((crown - *p).dot(ray) / ray.length_squared().max(0.01)).clamp(0.0, 1.0)) < r2
            })
        });
        if (want, tree_season, cutaway) != (lod.lod, lod.season, lod.cutaway) {
            (lod.lod, lod.season, lod.cutaway) = (want, tree_season, cutaway);
            mesh.0 = if cutaway { models.cutaway_trees[lod.species.index()].clone() } else { models.tree(lod.species, tree_season, want) };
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
    let (c, d2_lim) = (cam.translation(), BEAVER_NEAR * BEAVER_NEAR);
    let cam_q = (c * 0.5).floor().as_ivec3();
    if *last_cam == Some(cam_q) && set.p0().is_empty() {
        return;
    }
    *last_cam = Some(cam_q);
    for (t, mut lod, mut mesh) in &mut set.p1() {
        let want = t.translation.distance_squared(c) >= d2_lim;
        if want != lod.far {
            lod.far = want;
            mesh.0 = models.structs.entry((lod.kind, lod.stage, lod.look_bits, want))
                .or_insert_with(|| meshes.add(models::struct_mesh(lod.kind, lod.stage, lod.look_bits, want)))
                .clone();
        }
    }
    for (t, mut lod, mut mesh) in &mut set.p2() {
        let want = t.translation.distance_squared(c) >= d2_lim;
        if want != lod.far {
            lod.far = want;
            mesh.0 = models.dams.entry((lod.steps, lod.len, lod.variant, lod.stage, lod.faced, lod.season, want))
                .or_insert_with(|| meshes.add(structures::dam_cell_mesh(lod.steps, lod.len as f32 / 4.0, lod.variant, lod.stage, lod.faced, lod.season, want)))
                .clone();
        }
    }
}

#[allow(clippy::type_complexity)]
fn update_plant_season(
    season: Res<crate::terrain_render::Season>, models: Option<ResMut<Models>>, mut meshes: ResMut<Assets<Mesh>>,
    mut last_phase: Local<Option<u32>>,
    mut plants: Query<(&Transform, &mut PlantLook, &mut Mesh3d), (Without<FelledLook>, Without<SnagLook>)>,
    mut felled: Query<(&Transform, &mut FelledLook, &mut Mesh3d, Option<&mut FelledHidden>), Without<SnagLook>>,
    mut snags: Query<(&mut SnagLook, &mut Mesh3d), (Without<PlantLook>, Without<FelledLook>)>,
) {
    let bucket = (season.phase * 120.0) as u32;
    if *last_phase == Some(bucket) {
        return;
    }
    let Some(mut models) = models else { return };
    *last_phase = Some(bucket);
    let winter = models::season_band(season.phase) == 2;
    for (t, mut look, mut mesh) in &mut plants {
        let s = season_at_pos(t.translation, season.phase);
        if s != look.season { look.season = s; mesh.0 = models.plant(look.plant, s); }
    }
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

#[allow(clippy::type_complexity)]
fn hide_flora_under_ecology(
    active: Option<Res<crate::hud::ActiveLens>>,
    added: Query<(), Or<(Added<TreeLod>, Added<PlantLook>, Added<SnagLook>, Added<FelledLook>)>>,
    mut last: Local<Option<bool>>,
    mut q: Query<&mut Visibility, Or<(With<TreeLod>, With<PlantLook>, With<SnagLook>, With<FelledLook>)>>,
) {
    let hide = active.is_some_and(|l| l.0 == crate::hud::MapLens::Ecology);
    if *last == Some(hide) && added.is_empty() {
        return;
    }
    *last = Some(hide);
    let want = if hide { Visibility::Hidden } else { Visibility::Inherited };
    for mut v in &mut q {
        v.set_if_neq(want);
    }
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

fn sway_trees(
    clock: Res<RenderClock>, sim: Res<crate::state::Sim>, cam: Query<&GlobalTransform, With<MainCamera>>,
    mut trees: Query<(&mut Transform, &TreeLod, &Sway), Without<PlantLook>>,
    mut plants: Query<(&mut Transform, &PlantLook), Without<TreeLod>>,
) {
    if clock.1 == 0.0 {
        return;
    }
    let t = clock.0;
    let wind = (0.45 + 1.15 * sim.0.weather_now().wind.clamp(0.0, 2.2)).min(2.6);
    let Some(c) = cam.iter().next().map(|c| c.translation()) else { return };
    const SWAY_RADIUS: f32 = 95.0;
    let sway_lim2 = SWAY_RADIUS * SWAY_RADIUS;
    let sway_fade0 = (SWAY_RADIUS * 0.72) * (SWAY_RADIUS * 0.72);
    for (mut tr, lod, base) in &mut trees {
        let d2 = tr.translation.distance_squared(c);
        if d2 >= sway_lim2 || lod.lod != 0 || lod.cutaway {
            if tr.rotation != base.0 { tr.rotation = base.0; }
            continue;
        }
        let fade = 1.0 - smooth(sway_fade0, sway_lim2, d2);
        let p = tr.translation;
        let ph = p.x * 0.21 + p.z * 0.13;
        let gust = wind * fade * (1.0 + 0.65 * (t * 0.45 - p.x * 0.04 - p.z * 0.025).sin().max(-0.5));
        tr.rotation = Quat::from_rotation_z(0.022 * gust * ((t * 1.1 + ph).sin() + 0.35 * (t * 2.6 + ph * 1.7).sin()))
            * Quat::from_rotation_x(0.011 * gust * (t * 0.9 + ph * 1.3).cos()) * base.0;
    }
    let lim2 = 70.0 * 70.0;
    for (mut tr, pl) in &mut plants {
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
