pub use crate::tuning::wildlife::*;

use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg32;

use crate::predators::{dist, walkable};
use crate::water::Cell;
use crate::SimState;

pub use crate::fauna::Species as Kind;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Doing {
    Wander,
    Feed { food: Food, until: f64 },
    Rest { until: f64 },
    Flee,
    Leave,
    Caught,
    Digest { food: Food, until: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Food {
    Wild(Cell),
    Plant(crate::resources::ResourceId),
    Seedling(crate::resources::ResourceId),
    Pile(u64),
    Stockpile(crate::buildings::BuildingId),
}

#[derive(Clone, Debug, Default)]
pub struct Track(pub std::collections::VecDeque<(f64, (f32, f32))>);

impl Track {
    const KEEP: usize = 64;

    pub fn note(&mut self, t: f64, p: (f32, f32)) {
        if self.0.back().is_some_and(|b| b.1 == p) {
            return;
        }
        self.0.push_back((t, p));
        while self.0.len() > Self::KEEP {
            self.0.pop_front();
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Animal {
    pub id: u32,
    pub kind: Kind,
    pub pos: (f32, f32),
    pub heading: f32,
    pub pace: f32,
    pub doing: Doing,
    pub leave_by: f64,
    pub path: Vec<Cell>,
    pub next_look: f64,
    #[serde(skip)]
    pub track: Track,
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Carcass {
    pub kind: Kind,
    pub pos: (f32, f32),
    pub heading: f32,
    pub died: f64,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Wildlife {
    pub rng: Pcg32,
    pub animals: Vec<Animal>,
    pub carcasses: Vec<Carcass>,
    pub next_id: u32,
    pub eaten: f32,
    pub seedlings_eaten: u32,
    #[serde(skip)]
    pub food: FoodIndex,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct FoodIndex {
    day: Option<i64>,
    pub across: usize,
    pub buckets: Vec<Vec<(Cell, crate::resources::ResourceId, bool)>>,
}

pub const FOOD_BUCKET: usize = 16;

impl FoodIndex {
    pub fn refresh(&mut self, sim: &SimState) {

        let day = sim.time_days.floor() as i64;
        if self.day == Some(day) {
            return;
        }
        self.day = Some(day);
        let n = sim.nav.surface.width().max(1);
        self.across = n.div_ceil(FOOD_BUCKET);
        self.buckets.iter_mut().for_each(Vec::clear);
        self.buckets.resize(self.across * self.across, Vec::new());
        for r in sim.resources.items() {
            let Some(seedling) = browse_kind(r) else { continue };
            let b = (r.cell.1 / FOOD_BUCKET).min(self.across - 1) * self.across + (r.cell.0 / FOOD_BUCKET).min(self.across - 1);
            self.buckets[b].push((r.cell, r.id, seedling));
        }
    }
}

pub fn browse_kind(r: &crate::resources::Resource) -> Option<bool> {
    if r.kind.is_food_plant() && !r.is_seedling() { Some(false) }
    else if r.kind.is_tree() && r.is_seedling() { Some(true) }
    else { None }
}

impl Default for Wildlife {
    fn default() -> Self {
        Self::new(0)
    }
}

impl Wildlife {
    pub fn new(seed: u64) -> Self {
        Wildlife { rng: Pcg32::seed_from_u64(seed ^ 0x51D_D33F), animals: Vec::new(), carcasses: Vec::new(), next_id: 1, eaten: 0.0, seedlings_eaten: 0, food: FoodIndex::default() }
    }
    pub fn unit(&mut self) -> f32 {
        (self.rng.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }
    pub fn get(&self, id: u32) -> Option<&Animal> {
        self.animals.iter().find(|a| a.id == id)
    }
}


pub fn cell_of(p: (f32, f32)) -> Cell {
    (p.0.max(0.0) as usize, p.1.max(0.0) as usize)
}

pub fn prey_for_wolf(sim: &SimState, predator: Kind, at: (f32, f32), sight: f32, skip: &[u32]) -> Option<u32> {
    sim.wildlife
        .animals
        .iter()
        .filter(|a| predator.hunts(a.kind) && !skip.contains(&a.id) && !matches!(a.doing, Doing::Leave | Doing::Caught) && dist(a.pos, at) <= sight && walkable(sim, cell_of(a.pos)))
        .min_by(|x, y| dist(x.pos, at).total_cmp(&dist(y.pos, at)).then(x.id.cmp(&y.id)))
        .map(|a| a.id)
}

pub fn catch(sim: &mut SimState, id: u32) {
    if let Some(a) = sim.wildlife.animals.iter_mut().find(|a| a.id == id) {
        a.doing = Doing::Caught;
        a.path.clear();
        a.pace = 0.0;
    }
}

pub fn kill(sim: &mut SimState, id: u32) {
    let now = sim.time_days;
    if let Some(i) = sim.wildlife.animals.iter().position(|a| a.id == id) {
        let a = sim.wildlife.animals.remove(i);
        sim.wildlife.carcasses.push(Carcass { kind: a.kind, pos: a.pos, heading: a.heading, died: now });
    }
}

pub fn note_tracks(sim: &mut SimState) {
    let now = sim.time_days;
    for a in &mut sim.wildlife.animals {
        a.track.note(now, a.pos);
    }
    for w in &mut sim.predators.wolves {
        w.track.note(now, w.pos);
    }
}


pub fn habitat(sim: &SimState, kind: Kind, cell: Cell) -> bool {
    use crate::fauna::Habitat;
    if !walkable(sim,cell) { return false; }
    let mut trees=0; let mut wet=false; let mut stream=false;
    for dy in -3i32..=3 { for dx in -3i32..=3 {
        let (x,y)=(cell.0 as i32+dx,cell.1 as i32+dy);
        if x<0 || y<0 {continue;}
        let c=(x as usize,y as usize);
        trees+=sim.world.forest.get(c.0,c.1).is_some_and(|t|t.is_some()) as usize;
        let depth=sim.water.depth.get(c.0,c.1).copied().unwrap_or(0.0);
        wet|=depth>0.05;
        stream|=depth>0.03 && depth<0.6 && sim.world.river.get(c.0,c.1)==Some(&true);
    }}
    match kind.habitat() {
        Habitat::Woodland=>trees>=2,
        Habitat::Open=>trees<=12,
        Habitat::Wetland=>wet && trees>0,
        Habitat::Shore=>wet,
        Habitat::Stream=>stream,
    }
}

pub fn wild_food(sim: &SimState, kind: Kind, cell: Cell) -> bool {
    use crate::fauna::Diet;
    let depth=sim.water.depth.get(cell.0,cell.1).copied().unwrap_or(0.0);
    let ice=sim.water.ice.get(cell.0,cell.1).copied().unwrap_or(0.0);
    match kind.diet() {
        Diet::Fish=>depth>0.15 && depth<3.0 && ice<0.01,
        Diet::StreamPrey=>depth>0.03 && depth<0.45 && ice<0.01 && sim.world.river.get(cell.0,cell.1)==Some(&true),
        Diet::Insects | Diet::Omnivore=>crate::calendar::Season::at(sim.time_days)!=crate::calendar::Season::Winter && habitat(sim,kind,cell),
        _=>false,
    }
}
