use std::marker::PhantomData;
use crate::plants::PlantSpec;
use crate::trees::{Mix, TreeSpec};
use serde::Deserialize;
use std::{cell::RefCell, collections::BTreeMap, path::{Path, PathBuf}, sync::OnceLock};

pub type Amount = (Good, f32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Area {
    pub min: crate::water::Cell,
    pub max: crate::water::Cell,
}

impl Area {
    pub fn contains(&self, c: crate::water::Cell) -> bool {
        c.0 >= self.min.0 && c.0 <= self.max.0 && c.1 >= self.min.1 && c.1 <= self.max.1
    }
    pub fn centre(&self) -> crate::water::Cell {
        ((self.min.0 + self.max.0) / 2, (self.min.1 + self.max.1) / 2)
    }
}

impl Good {
    pub fn food() -> Good { content().food }
}

impl ResourceKind {
    pub fn gather_sources(self) -> &'static [ResourceKind] { &self.row().sources }
    pub fn yields(self) -> &'static [Good] { &self.row().yields }
    pub fn behaviour(self) -> Behaviour { self.row().behaviour }
    pub fn is_tree(self) -> bool { self.behaviour() == Behaviour::Tree }
    pub fn is_felled(self) -> bool { self.behaviour() == Behaviour::Felled }
    pub fn is_food_plant(self) -> bool { self.behaviour() == Behaviour::FoodPlant }
    pub fn aquatic(self) -> bool { self.row().aquatic }
    pub fn is_solid(self) -> bool { self.row().solid }
    pub fn tree() -> ResourceKind { Self::all().find(|k| k.is_tree()).expect("validated on load") }
    pub fn felled() -> ResourceKind { Self::all().find(|k| k.is_felled()).expect("validated on load") }
    pub fn food_plant(aquatic: bool) -> ResourceKind { Self::all().find(|k| k.is_food_plant() && k.aquatic() == aquatic).expect("validated on load") }
    pub fn good(self) -> Option<Good> { (if self.is_tree() { Self::felled() } else { self }).yields().first().copied() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Refit { Repair, Reinforce, Facing }

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CanalGrowth { Deepen, Raftable, Widen, Extend, Raise }

static CONTENT: OnceLock<Content> = OnceLock::new();

static EMBEDDED: [(&str, &str); 10] = [
    ("buildings.toml", include_str!("../content/buildings.toml")),
    ("directives.toml", include_str!("../content/directives.toml")),
    ("flora.toml", include_str!("../content/flora.toml")),
    ("predators.toml", include_str!("../content/predators.toml")),
    ("goods.toml", include_str!("../content/goods.toml")),
    ("jobs.toml", include_str!("../content/jobs.toml")),
    ("names.toml", include_str!("../content/names.toml")),
    ("plants.toml", include_str!("../content/plants.toml")),
    ("resources.toml", include_str!("../content/resources.toml")),
    ("trees.toml", include_str!("../content/trees.toml")),
];

pub fn content() -> &'static Content {
    CONTENT.get_or_init(|| {
        let loaded = match default_path() {
            Some(dir) => Content::load(&dir),
            None => Content::load_embedded(),
        };
        loaded.unwrap_or_else(|e| panic!("{e}"))
    })
}

pub fn init(dir: &Path) -> Result<(), String> {
    CONTENT.set(Content::load(dir)?).map_err(|_| "content was already loaded".to_string())
}

pub fn default_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("BEAVER_CONTENT") {
        return Some(PathBuf::from(dir));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent().map(|p| p.join("content")).filter(|p| p.is_dir()) {
            return Some(dir);
        }
    }
    let repo_local = PathBuf::from("crates/world/content");
    if repo_local.is_dir() {
        return Some(repo_local);
    }
    None
}

pub trait Id: Copy + Eq + Ord + 'static {
    const TABLE: &'static str;
    fn index(self) -> usize;
    fn at(index: usize) -> Self;
    fn count() -> usize;
    fn key(self) -> &'static str;
}

thread_local! {
    static LOADING: RefCell<Option<BTreeMap<&'static str, Vec<String>>>> = const { RefCell::new(None) };
}

pub fn by_key<T: Id>(key: &str) -> Option<T> {
    let loading = LOADING.with(|l| l.borrow().as_ref().map(|t| t.get(T::TABLE).and_then(|keys| keys.iter().position(|k| k == key))));
    match loading {
        Some(i) => i.map(T::at),
        None => (0..T::count()).map(T::at).find(|i| i.key() == key),
    }
}

macro_rules! content_id {
    ($(#[$m:meta])* $T:ident, $Row:ty, $field:ident, $table:literal) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $T(u16);
        impl $crate::content::Id for $T {
            const TABLE: &'static str = $table;
            fn index(self) -> usize { self.0 as usize }
            fn at(index: usize) -> Self { Self(index as u16) }
            fn count() -> usize { $crate::content::content().$field.len() }
            fn key(self) -> &'static str { &self.row().key }
        }
        impl $T {
            pub fn all() -> impl DoubleEndedIterator<Item = $T> + ExactSizeIterator + Clone {
                (0..$crate::content::content().$field.len()).map(|i| $T(i as u16))
            }
            pub fn index(self) -> usize { self.0 as usize }
            pub fn key(self) -> &'static str { &self.row().key }
            pub fn name(self) -> &'static str { &self.row().name }
            pub fn row(self) -> &'static $Row { &$crate::content::content().$field[self.0 as usize] }
            pub fn of(key: &str) -> $T { $crate::content::by_key(key).unwrap_or_else(|| panic!("no {} {key}", $table)) }
        }
        impl std::fmt::Debug for $T {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(self.key()) }
        }
        impl serde::Serialize for $T {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(self.key()) }
        }
        impl<'de> serde::Deserialize<'de> for $T {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let key = <std::borrow::Cow<'de, str> as serde::Deserialize>::deserialize(d)?;
                $crate::content::by_key(&key).ok_or_else(|| serde::de::Error::custom(format!("no {} {key}", $table)))
            }
        }
    };
}

content_id!(
    BuildingKind, Spec, buildings, "building"
);
content_id!(
    Good, GoodRow, goods, "good"
);
content_id!(
    ResourceKind, ResourceRow, resources, "resource"
);
content_id!(
    Job, JobRow, jobs, "job"
);
content_id!(
    Tree, TreeRow, trees, "tree"
);
content_id!(
    Plant, PlantRow, plants, "plant"
);

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoodRow {
    pub key: String,
    pub name: String,
    pub load: f32,
    pub pace: f32,
    pub land_pace: f32,
    #[serde(default)] pub floats: bool,
    #[serde(default)] pub edible: bool,
    pub icon: String,
    pub colour: [f32; 3],
    pub model: String,
    #[serde(default)] pub held_in_paws: bool,
    #[serde(default)] pub worked_in_paws: bool,
    #[serde(default)] pub exposed_decay: f32,
}

#[derive(Clone, PartialEq)]
pub struct PerId<K, V> {
    values: Vec<V>,
    _k: PhantomData<fn() -> K>,
}

impl<K: Id, V> PerId<K, V> {
    pub fn from_fn(f: impl FnMut(K) -> V) -> Self {
        Self { values: (0..K::count()).map(K::at).map(f).collect(), _k: PhantomData }
    }
    pub fn iter(&self) -> impl Iterator<Item = (K, &V)> {
        self.values.iter().enumerate().map(|(i, v)| (K::at(i), v))
    }
    pub fn values(&self) -> std::slice::Iter<'_, V> { self.values.iter() }
    pub fn values_mut(&mut self) -> std::slice::IterMut<'_, V> { self.values.iter_mut() }
}
impl<K: Id, V: Clone> PerId<K, V> {
    pub fn filled(v: V) -> Self { Self::from_fn(|_| v.clone()) }
}
impl<K: Id, V: Default> Default for PerId<K, V> {
    fn default() -> Self { Self::from_fn(|_| V::default()) }
}
impl<K: Id, V> std::ops::Index<K> for PerId<K, V> {
    type Output = V;
    fn index(&self, k: K) -> &V { &self.values[k.index()] }
}
impl<K: Id, V> std::ops::IndexMut<K> for PerId<K, V> {
    fn index_mut(&mut self, k: K) -> &mut V { &mut self.values[k.index()] }
}
impl<K: Id + std::fmt::Debug, V: std::fmt::Debug> std::fmt::Debug for PerId<K, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_map().entries(self.iter()).finish() }
}
impl<K: Id, V: serde::Serialize> serde::Serialize for PerId<K, V> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.iter().map(|(k, v)| (k.key(), v)))
    }
}
impl<'de, K: Id, V: serde::Deserialize<'de> + Default> serde::Deserialize<'de> for PerId<K, V> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut out = Self::default();
        for (key, v) in <Vec<(String, V)> as serde::Deserialize>::deserialize(d)? {
            out[by_key::<K>(&key).ok_or_else(|| serde::de::Error::custom(format!("no {} {key}", K::TABLE)))?] = v;
        }
        Ok(out)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeRow {
    pub key: String,
    pub name: String,
    pub spec: TreeSpec,
    #[serde(default)] pub pale: bool,
    pub look: TreeLook,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeLook {
    pub model: String,
    pub bark: u32,
    pub foot: u32,
    pub trunk_r: f32,
    pub fork: f32,
    pub centre: f32,
    pub radius: [f32; 3],
    pub tips: usize,
    pub clump: f32,
    pub flat: f32,
    pub droop: f32,
    pub limb: f32,
    pub seed: u32,
    pub leaves: [(u32, u32); 4],
    #[serde(default)] pub evergreen: bool,
    #[serde(default)] pub keeps_leaves: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlantLook {
    pub model: String,
    #[serde(default)] pub height: f32,
    #[serde(default)] pub stem: u32,
    #[serde(default)] pub leaf: (u32, u32),
    #[serde(default)] pub flower: u32,
    #[serde(default)] pub variant: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlantRow {
    pub key: String,
    pub name: String,
    pub spec: PlantSpec,
    #[serde(default = "one")] pub flow: f32,
    pub look: PlantLook,
}

fn one() -> f32 { 1.0 }
fn missing_work() -> f32 { f32::NAN }

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub key: String,
    pub name: String,
    #[serde(default)] pub summary: String,
    pub footprint: (usize, usize),
    #[serde(default)] pub cost: Vec<Amount>,
    #[serde(default = "missing_work")] pub work: f32,
    #[serde(default)] pub slots: Vec<Job>,
    #[serde(default)] pub area: Option<(usize, usize)>,
    #[serde(default)] pub capacity: f32,
    #[serde(default)] pub requires: Option<BuildingKind>,
    #[serde(default)] pub requires_all: Vec<BuildingKind>,
    #[serde(default)] pub requires_storage: bool,
    #[serde(default)] pub requires_pop: usize,
    #[serde(default)] pub stores: Vec<Good>,
    #[serde(default)] pub stores_all: bool,
    #[serde(default)] pub exposed: bool,
    #[serde(default)] pub refits: BTreeMap<Refit, RefitRow>,
    #[serde(default)] pub reinforced_repair: Vec<Amount>,
    #[serde(default)] pub built_as: BuiltAs,
    #[serde(default)] pub excavation: Option<Excavation>,
    #[serde(default)] pub home: bool,
    #[serde(default)] pub docks_rafts: bool,
    #[serde(default)] pub seedbed: bool,
    pub wear: f32,
    pub model: String,
    #[serde(default)] pub footing: Option<String>,
    #[serde(default)] pub footing_size: (f32, f32),
    pub icon: String,
    #[serde(default)] pub hotkey: Option<String>,
    #[serde(default)] pub menu: Option<u32>,
    #[serde(default)] pub category: Option<BuildCategory>,
    #[serde(default)] pub round_area: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum DigShape { Line, Rect }

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Excavation {
    pub shape: DigShape,
    #[serde(default)] pub min_cells: usize,
    #[serde(default)] pub min_side: usize,
    pub default_depth: f32,
    #[serde(default)] pub mark_canal: bool,
    #[serde(default)] pub gates: bool,
    #[serde(default)] pub pond: bool,
    #[serde(default)] pub allow_buildings: bool,
    #[serde(default)] pub allow_water: bool,
    #[serde(default)] pub raise: bool,
    #[serde(default)] pub max_cut: f32,
    #[serde(default)] pub max_cells: usize,
    #[serde(default)] pub grow: Vec<CanalGrowth>,
}

impl Excavation {
    pub fn cut_limit(&self) -> f32 { if self.max_cut > 0.0 { self.max_cut } else { crate::tuning::canals::MAX_CUT } }
    pub fn cell_limit(&self) -> usize { if self.max_cells > 0 { self.max_cells } else { crate::tuning::canals::MAX_CELLS } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
pub enum BuildCategory {
    Waterworks,
    Colony,
    Stores,
    Logistics,
}

impl BuildCategory {
    pub const ALL: [BuildCategory; 4] = [
        BuildCategory::Waterworks,
        BuildCategory::Colony,
        BuildCategory::Stores,
        BuildCategory::Logistics,
    ];
    pub fn name(self) -> &'static str {
        match self {
            BuildCategory::Waterworks => "Waterworks",
            BuildCategory::Colony => "Colony",
            BuildCategory::Stores => "Stores",
            BuildCategory::Logistics => "Logistics",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum BuiltAs { #[default] Site, Dam, Canal, Field }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement { Site, Line, Rect, Field }

impl BuildingKind {
    pub fn spec(self) -> &'static Spec { self.row() }
    pub fn category(self) -> Option<BuildCategory> { self.row().category }
    pub fn excavation(self) -> Option<&'static Excavation> { self.row().excavation.as_ref() }
    pub fn placement(self) -> Placement {
        match self.row().built_as {
            BuiltAs::Site => Placement::Site,
            BuiltAs::Dam => Placement::Line,
            BuiltAs::Field => Placement::Field,
            BuiltAs::Canal => match self.excavation().map(|e| e.shape) {
                Some(DigShape::Rect) => Placement::Rect,
                _ => Placement::Line,
            },
        }
    }
    fn one(f: impl Fn(&Spec) -> bool) -> BuildingKind { Self::all().find(|k| f(k.row())).expect("validated on load") }
    pub fn dam() -> BuildingKind { Self::one(|r| r.built_as == BuiltAs::Dam) }
    pub fn canal() -> BuildingKind { Self::one(|r| r.excavation.as_ref().is_some_and(|e| e.shape == DigShape::Line)) }
    pub fn field() -> BuildingKind { Self::one(|r| r.built_as == BuiltAs::Field) }
    pub fn home() -> BuildingKind { Self::one(|r| r.home) }
    pub fn seedbed() -> BuildingKind { Self::one(|r| r.seedbed) }
    pub fn is_dam(self) -> bool { self.row().built_as == BuiltAs::Dam }
    pub fn is_canal(self) -> bool { self.row().built_as == BuiltAs::Canal }
    pub fn is_field(self) -> bool { self.row().built_as == BuiltAs::Field }
    pub fn is_home(self) -> bool { self.row().home }
    pub fn is_pond_excavation(self) -> bool { self.excavation().is_some_and(|e| e.pond) }
    pub fn allows_buildings_inside(self) -> bool { self.excavation().is_some_and(|e| e.allow_buildings) }
    pub fn docks_rafts(self) -> bool { self.row().docks_rafts }
    pub fn seats(self, d: Duty) -> bool { self.row().slots.iter().any(|j| j.duty() == d) }
    pub fn watches(self) -> bool { self.seats(Duty::Watch) }
    pub fn is_seedbed(self) -> bool { self.row().seedbed }
    pub fn balances(self) -> bool { self.seats(Duty::Haul) }
    pub fn balances_rafts(self) -> bool { self.seats(Duty::Raft) }
    pub fn store_for(g: Good) -> Option<BuildingKind> { Self::all().find(|k| !k.docks_rafts() && !k.row().exposed && k.row().stores.contains(&g)) }
    pub fn needs_water(self) -> bool { !self.is_waterworks() && !self.row().exposed }
    pub fn is_waterworks(self) -> bool { self.is_dam() || self.is_canal() }
    pub fn work_area_at(self, c: (usize, usize)) -> Option<Area> {
        self.spec().area.map(|(w, h)| Area {
            min: (c.0.saturating_sub(w / 2), c.1.saturating_sub(h / 2)),
            max: (c.0 + w / 2, c.1 + h / 2),
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Works {
    pub gate: Vec<Amount>,
    pub lock: Vec<Amount>,
    #[serde(default)] pub switch: Vec<Amount>,
    #[serde(default)] pub gate_needs: Option<BuildingKind>,
    #[serde(default)] pub lock_needs: Option<BuildingKind>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefitRow {
    #[serde(default)] pub cost: Vec<Amount>,
    #[serde(default)] pub per_cell: Vec<Amount>,
    #[serde(default)] pub labour: f32,
    #[serde(default)] pub labour_per_cell: f32,
    #[serde(default)] pub min_labour: f32,
    #[serde(default = "one")] pub lasts: f32,
}

impl RefitRow {
    pub fn quote(&self, cells: f32) -> (Vec<Amount>, f32) {
        let mut materials: Vec<Amount> = self.cost.clone();
        for &(g, a) in &self.per_cell {
            match materials.iter_mut().find(|m| m.0 == g) {
                Some(m) => m.1 += cells * a,
                None => materials.push((g, cells * a)),
            }
        }
        materials.iter_mut().for_each(|m| m.1 = m.1.ceil());
        (materials, (self.labour + self.labour_per_cell * cells).max(self.min_labour))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Behaviour {
    Tree,
    Felled,
    FoodPlant,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceRow {
    pub key: String,
    pub name: String,
    pub behaviour: Behaviour,
    #[serde(default)] pub yields: Vec<Good>,
    #[serde(default)] pub aquatic: bool,
    #[serde(default)] pub freezes: bool,
    pub group: String,
    pub role: Job,
    pub gatherers: usize,
    pub gather_rate: f32,
    #[serde(default)] pub needs: Option<BuildingKind>,
    #[serde(default)] pub solid: bool,
    pub fill_steps: u8,
    pub doing: String,
    pub icon: String,
    pub lens_colour: [f32; 3],
    pub model: String,
    pub pose: String,
    #[serde(skip)] pub sources: Vec<ResourceKind>,
    #[serde(skip)] pub alike: Option<ResourceKind>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Duty {
    Gather,
    Build,
    Haul,
    Raft,
    Watch,
    Mend,
    Farm,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrataGather {
    pub material: env::Material,
    pub good: Good,
    pub rate: f32,
    pub m3_per_unit: f32,
    pub min_active: f32,
    pub max_water: f32,
    #[serde(default)] pub wet_only: bool,
    pub doing: String,
    pub lens_colour: [f32; 3],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobRow {
    pub key: String,
    pub name: String,
    pub plural: String,
    pub skill: String,
    pub duty: Duty,
    pub priority: u32,
    #[serde(default)] pub requires: Option<BuildingKind>,
    #[serde(default)] pub freezes: bool,
    pub icon: String,
    pub path_colour: [f32; 3],
    #[serde(default)] pub strata: Option<StrataGather>,
    #[serde(skip)] pub seated_at: Option<BuildingKind>,
}

impl Job {
    pub fn duty(self) -> Duty { self.row().duty }
    pub fn seated_at(self) -> Option<BuildingKind> { self.row().seated_at }
    pub fn is_seated(self) -> bool { self.seated_at().is_some() }
    pub fn requires(self) -> Option<BuildingKind> { self.row().requires }
    pub fn freezes(self) -> bool { self.row().freezes }
    pub fn strata(self) -> Option<&'static StrataGather> { self.row().strata.as_ref() }
    pub fn building_kind(self) -> Option<BuildingKind> { self.seated_at().or(self.requires()) }
    pub fn with_duty(d: Duty) -> Job {
        Job::all().find(|j| j.duty() == d).unwrap_or_else(|| panic!("no job does {d:?}"))
    }
    pub fn gathering(k: ResourceKind) -> Job { k.row().role }
    pub fn by_priority() -> Vec<Job> {
        static ORDER: std::sync::OnceLock<Vec<Job>> = std::sync::OnceLock::new();
        ORDER.get_or_init(|| {
            let mut v: Vec<Job> = Job::all().collect();
            v.sort_by_key(|j| j.row().priority);
            v
        }).clone()
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectiveBuilding {
    pub building: BuildingKind,
    pub weight: u32,
    pub maximum: usize,
    pub disable_overcrowded: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectiveRow {
    pub key: String,
    pub name: String,
    #[serde(default)] pub good: Option<Good>,
    pub jobs: BTreeMap<Job, u32>,
    pub buildings: Vec<DirectiveBuilding>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Flora {
    #[serde(default)] trees: BTreeMap<Tree, Mix>,
    #[serde(default)] plants: BTreeMap<Plant, f32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct File {
    predator: Vec<crate::fauna::PredatorSpec>,
    good: Vec<GoodRow>,
    repair_fallback: Vec<Amount>,
    works: Option<Works>,
    building: Vec<Spec>,
    resource: Vec<ResourceRow>,
    groups: BTreeMap<String, Vec<Vec<ResourceKind>>>,
    job: Vec<JobRow>,
    directive: Vec<DirectiveRow>,
    tree: Vec<TreeRow>,
    plant: Vec<PlantRow>,
    flora: BTreeMap<String, Flora>,
    names: BTreeMap<String, Vec<String>>,
}

#[derive(Debug)]
pub struct Content {
    pub predators: Vec<crate::fauna::PredatorSpec>,
    pub goods: Vec<GoodRow>,
    pub food: Good,
    pub repair_fallback: Vec<Amount>,
    pub works: Works,
    pub buildings: Vec<Spec>,
    pub resources: Vec<ResourceRow>,
    pub jobs: Vec<JobRow>,
    pub directives: Vec<DirectiveRow>,
    pub trees: Vec<TreeRow>,
    pub plants: Vec<PlantRow>,
    pub tree_flora: BTreeMap<String, Vec<Mix>>,
    pub plant_flora: BTreeMap<String, Vec<f32>>,
    pub names: BTreeMap<String, Vec<&'static str>>,
}

fn check(ok: bool, what: impl FnOnce() -> String) -> Result<(), String> {
    if ok { Ok(()) } else { Err(format!("content: {}", what())) }
}

impl Content {
    pub fn load(dir: &Path) -> Result<Content, String> {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(dir).map_err(|e| format!("content: {}: {e}", dir.display()))?
            .flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml")).collect();
        paths.sort();
        let mut texts = Vec::new();
        for p in paths {
            let text = std::fs::read_to_string(&p).map_err(|e| format!("content: {}: {e}", p.display()))?;
            texts.push((text, p.display().to_string()));
        }
        Self::load_texts(&texts)
    }

    pub fn load_embedded() -> Result<Content, String> {
        let texts: Vec<(String, String)> = EMBEDDED.iter().map(|(name, body)| ((*body).to_string(), (*name).to_string())).collect();
        Self::load_texts(&texts)
    }

    fn load_texts(texts: &[(String, String)]) -> Result<Content, String> {
        let mut keys: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
        for (text, label) in texts {
            let table: toml::Table = text.parse().map_err(|e| format!("content: {label}: {e}"))?;
            for t in [BuildingKind::TABLE, Good::TABLE, ResourceKind::TABLE, Job::TABLE, Tree::TABLE, Plant::TABLE] {
                for row in table.get(t).and_then(|r| r.as_array()).into_iter().flatten() {
                    keys.entry(t).or_default().push(row.get("key").and_then(|k| k.as_str()).unwrap_or_default().to_string());
                }
            }
        }
        for (t, ks) in &keys {
            check(ks.iter().enumerate().all(|(i, k)| !ks[..i].contains(k)), || format!("{t}: keys must be unique"))?;
        }
        LOADING.with(|l| *l.borrow_mut() = Some(keys));
        let parsed: Result<Vec<File>, String> = texts.iter().map(|(t, label)| toml::from_str(t).map_err(|e| format!("content: {label}: {e}"))).collect();
        LOADING.with(|l| *l.borrow_mut() = None);
        let mut c = File::default();
        for f in parsed? {
            c.predator.extend(f.predator);
            c.good.extend(f.good);
            c.repair_fallback.extend(f.repair_fallback);
            c.works = c.works.or(f.works);
            c.building.extend(f.building);
            c.resource.extend(f.resource);
            c.groups.extend(f.groups);
            c.job.extend(f.job);
            c.directive.extend(f.directive);
            c.tree.extend(f.tree);
            c.plant.extend(f.plant);
            c.names.extend(f.names);
            for (map, fl) in f.flora {
                let e = c.flora.entry(map).or_default();
                e.trees.extend(fl.trees);
                e.plants.extend(fl.plants);
            }
        }

        let one = |f: fn(&GoodRow) -> bool, what: &str| -> Result<Good, String> {
            let found: Vec<usize> = c.good.iter().enumerate().filter(|(_, g)| f(g)).map(|(i, _)| i).collect();
            check(found.len() == 1, || format!("good: exactly one good must be {what}"))?;
            Ok(Good(found[0] as u16))
        };
        let food = one(|g| g.edible, "edible")?;
        for w in [BuiltAs::Dam, BuiltAs::Field] {
            check(c.building.iter().filter(|b| b.built_as == w).count() == 1, || format!("building: exactly one must be built as a {w:?}"))?;
        }
        check(c.building.iter().any(|b| b.excavation.as_ref().is_some_and(|e| e.shape == DigShape::Line)), || "building: needs a line excavation".into())?;
        for b in &mut c.building {
            check((b.built_as == BuiltAs::Canal) == b.excavation.is_some(), || format!("building {}: excavation config must match built_as = Canal", b.key))?;
            if b.excavation.is_some() {
                check(b.work.is_nan(), || format!("building {}: excavations use DIG_WORK", b.key))?;
                b.work = crate::tuning::canals::DIG_WORK;
            }
            check(b.work.is_finite() && b.work >= 0.0, || format!("building {}: missing or invalid work", b.key))?;
        }
        check(c.building.iter().any(|b| b.home), || "building: some building must be a home".into())?;
        for b in &mut c.building {
            if b.stores_all {
                b.stores = (0..c.good.len()).map(|i| Good(i as u16)).collect();
            }
        }
        for b in &c.building {
            check((1..=64).contains(&b.footprint.0) && (1..=64).contains(&b.footprint.1), || format!("building {}: footprint must be 1 to 64 cells a side", b.key))?;
            check(b.area.is_none_or(|a| (1..=1024).contains(&a.0) && a.0 == a.1), || format!("building {}: area must be square, 1 to 1024", b.key))?;
            check(b.requires.is_none_or(|r| c.building[r.index()].key != b.key), || format!("building {}: cannot require itself", b.key))?;
        }
        for b in [Behaviour::Tree, Behaviour::Felled] {
            check(c.resource.iter().filter(|r| r.behaviour == b).count() == 1, || format!("resource: exactly one must be a {b:?}"))?;
        }
        for aquatic in [false, true] {
            check(c.resource.iter().any(|r| r.behaviour == Behaviour::FoodPlant && r.aquatic == aquatic), || "resource: needs a food plant on land and one in water".into())?;
        }
        for i in 0..c.resource.len() {
            let tiers = c.groups.get(&c.resource[i].group).ok_or_else(|| format!("content: resource {}: no group {}", c.resource[i].key, c.resource[i].group))?;
            let me = ResourceKind(i as u16);
            c.resource[i].sources = tiers.iter().flatten().copied().collect();
            c.resource[i].alike = tiers.iter().find(|t| t.contains(&me)).and_then(|t| t.first().copied());
            check(c.resource[i].alike.is_some(), || format!("resource {}: not in its group", c.resource[i].key))?;
        }
        for d in [Duty::Build, Duty::Haul, Duty::Raft, Duty::Watch, Duty::Mend, Duty::Farm] {
            check(c.job.iter().filter(|j| j.duty == d).count() == 1, || format!("job: exactly one must have duty {d:?}"))?;
        }
        for i in 0..c.job.len() {
            let job = Job(i as u16);
            c.job[i].seated_at = c.building.iter().enumerate().find(|(_, b)| b.slots.contains(&job)).map(|(bi, _)| BuildingKind(bi as u16));
            check(c.job[i].seated_at.is_none() || c.job[i].requires.is_none(), || format!("job {}: cannot both sit in building slots and require a separate building", c.job[i].key))?;
            if let Some(st) = &c.job[i].strata {
                check(c.job[i].duty == Duty::Gather, || format!("job {}: strata gather requires duty Gather", c.job[i].key))?;
                check(st.rate > 0.0 && st.m3_per_unit > 0.0 && st.min_active > 0.0, || format!("job {}: strata parameters must be positive", c.job[i].key))?;
            }
        }
        for r in &c.resource {
            check(c.job[r.role.index()].duty == Duty::Gather, || format!("resource {}: its role must be a gathering job", r.key))?;
        }
        for t in &c.tree {
            let s = &t.spec;
            check(s.growth > 0.0 && s.fell_work > 0.0 && s.flood > 0.0 && s.max_depth > 0.0, || format!("tree {}: needs positive growth, felling work, flood tolerance and water depth", t.key))?;
        }
        for p in &c.plant {
            let s = &p.spec;
            check(s.food > 0.0 && s.keep < 1.0 && s.max_depth >= s.min_depth, || format!("plant {}: needs food, a winter share below 1 and a depth range", p.key))?;
        }

        let maps: Vec<&str> = crate::maps::ids().chain(["default"]).collect();
        let (mut tree_flora, mut plant_flora) = (BTreeMap::new(), BTreeMap::new());
        for (map, f) in &c.flora {
            check(maps.contains(&map.as_str()), || format!("flora {map}: names no map"))?;
            let mut trees = vec![Mix { dry: 0.0, wet: 0.0, upland: 0.0, open: 0.0 }; c.tree.len()];
            f.trees.iter().for_each(|(t, m)| trees[t.index()] = *m);
            check(trees.iter().any(|w| w.dry > 0.0) && trees.iter().any(|w| w.wet > 0.0), || format!("flora {map}: needs dry and wet trees"))?;
            let mut plants = vec![0.0; c.plant.len()];
            f.plants.iter().for_each(|(p, w)| plants[p.index()] = *w);
            for h in crate::plants::Habitat::ALL {
                check(plants.iter().zip(&c.plant).any(|(w, p)| *w > 0.0 && p.spec.habitat == h), || format!("flora {map}: needs a {h:?} plant"))?;
            }
            tree_flora.insert(map.clone(), trees);
            plant_flora.insert(map.clone(), plants);
        }
        for m in &maps {
            check(tree_flora.contains_key(*m), || format!("flora {m}: missing"))?;
        }
        for (i, d) in c.directive.iter().enumerate() {
            check(!c.directive[..i].iter().any(|other| other.key == d.key), || format!("directive {}: duplicate key", d.key))?;
            check(d.jobs.len() == c.job.len() && d.jobs.values().any(|&w| w > 0), || format!("directive {}: specify every job weight", d.key))?;
            check(matches!(d.key.as_str(), "Balanced" | "Projects") || d.good.is_some(), || format!("directive {}: resource focus needs a good", d.key))?;
            for (j, b) in d.buildings.iter().enumerate() {
                check(!d.buildings[..j].iter().any(|other| other.building == b.building), || format!("directive {}: duplicate building", d.key))?;
            }
        }
        check(c.directive.iter().any(|d| d.key == "Balanced") && c.directive.iter().any(|d| d.key == "Projects"), || "directives: Balanced and Projects required".into())?;
        crate::fauna::validate_predators(&c.predator)?;
        Ok(Content {
            predators: c.predator,
            goods: c.good, food, repair_fallback: c.repair_fallback, works: c.works.ok_or("content: buildings: no `works`")?, buildings: c.building, resources: c.resource, jobs: c.job, trees: c.tree, plants: c.plant, tree_flora, plant_flora,
            directives: c.directive,
            names: c.names.into_iter().map(|(k, v)| (k, v.into_iter().map(|w| &*Box::leak(w.into_boxed_str())).collect())).collect(),
        })
    }
}
