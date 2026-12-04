mod command;
mod construction;

pub use command::{Command, DamGrowth};
pub use canals::CanalGrowth;
pub use gates::GateSetting;
pub use ponds::PondDirective;

pub use world::{calendar, content, env, fauna, fog, grid, maps, plants, trees, tuning, water, weather, worldgen};
pub use agent_state as agents;
pub use predator_state as predators;
pub use wildlife_state as wildlife;

pub mod agent_state;
pub mod buildings;
pub mod canals;
pub mod colony;
pub mod dam_preview;
pub mod dams;
pub mod deeds;
pub mod ecology;
pub mod fields;
pub mod forestry;
pub mod gates;
pub mod growth;
pub mod hud;
pub mod inventory;
pub mod jobs;
pub mod ledger;
pub mod lives;
pub mod locks;
pub mod looks;
pub mod maintenance;
pub mod names;
pub mod nav;
pub mod piles;
pub mod pond_ai;
pub mod ponds;
pub mod predator_state;
pub mod raft_landing;
pub mod resources;
pub mod run;
pub mod society;
pub mod starts;
pub mod stock;
pub mod supply;
pub mod traits;
pub mod wetland;
pub mod wildlife_state;
pub mod work;
pub mod works;

use std::fmt;

pub use grid::Grid;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SimError {
    InvalidDt(f32),
    InvalidCommand(String),
}

impl fmt::Display for SimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SimError::InvalidDt(dt) => write!(f, "invalid dt_days: {dt} (must be finite and >= 0)"),
            SimError::InvalidCommand(m) => write!(f, "invalid command: {m}"),
        }
    }
}
impl std::error::Error for SimError {}

pub const STEP_DAYS: f32 = 1.0 / 96.0;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SimState {
    pub seed: u64,
    pub instance: u64,
    #[serde(skip)]
    pub client_commands: Option<Vec<Command>>,
    pub time_days: f64,
    pub height: grid::HeightGrid,
    pub world: worldgen::World,
    pub water: water::Water,
    pub colony: colony::Colony,
    pub buildings: buildings::Buildings,
    pub nav: nav::NavGrid,
    pub resources: resources::ResourceWorld,
    pub agents: agents::Agents,
    pub work: work::Work,
    pub maintenance: maintenance::Maintenance,
    pub works: works::Works,
    pub society: society::Society,
    pub ledger: ledger::Ledger,
    pub fog: fog::Fog,
    pub steps: u64,
    pub forestry: forestry::Forestry,
    #[serde(default)]
    pub fields: fields::Fields,
    pub predators: predators::Predators,
    pub fleet: raft_landing::Fleet,
    pub wildlife: wildlife::Wildlife,
    pub lives: lives::Lives,
    pub run: run::RunStats,
    pub names: names::Names,
    pub deeds: deeds::Deeds,
    pub supplies: supply::Supplies,
    #[serde(default)]
    pub ponds: ponds::Ponds,
    #[serde(skip)]
    pub cached_now: Option<(f64, weather::Now)>,
}

pub fn next_instance() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl SimState {
    pub fn from_world_with_flora(seed: u64, mut world: worldgen::World, flora: &str) -> Self {
        let height = world.height.clone();
        let size = world.size;
        let water = water::Water::from_world(&world);
        world.initial_env = None;
        let mut resources = resources::ResourceWorld::seeded(seed, &world);
        resources.flora = flora.to_string();
        let mut sim = Self {
            seed,
            instance: next_instance(),
            client_commands: None,
            time_days: 0.0,
            height,
            world,
            water,
            colony: Default::default(),
            buildings: Default::default(),
            nav: nav::NavGrid::new(size, size),
            resources,
            agents: agents::Agents::default(),
            work: work::Work::default(),
            maintenance: Default::default(),
            works: Default::default(),
            society: society::Society::default(),
            ledger: ledger::Ledger::default(),
            fog: fog::Fog::unseen(size),
            steps: 0,
            forestry: forestry::Forestry::new(seed, size),
            fields: fields::Fields::default(),
            predators: predators::Predators::new(seed),
            fleet: raft_landing::Fleet::default(),
            wildlife: wildlife::Wildlife::new(seed),
            lives: lives::Lives::default(),
            run: run::RunStats::default(),
            names: names::Names::default(),
            deeds: deeds::Deeds::default(),
            supplies: supply::Supplies::default(),
            ponds: ponds::Ponds::default(),
            cached_now: None,
        };
        sim.colony.sky = sim.water.sky;
        forestry::clear_drowned(&mut sim);
        forestry::init(&mut sim);
        wetland::assign_plants(&mut sim);
        sim.water.refresh(&sim.height);
        sim.water.time_days = 0.0;
        sim
    }

    pub fn guess_ahead(&mut self) {
        self.resources.guess_ahead();
    }

    pub fn weather_now(&self) -> weather::Now {
        match self.cached_now {
            Some((t, now)) if t == self.time_days => now,
            _ => self.water.sky.at(self.time_days),
        }
    }

    pub fn step_before_agents(&mut self, dt_days: f32) -> Result<bool, SimError> {
        if !dt_days.is_finite() || dt_days < 0.0 {
            return Err(SimError::InvalidDt(dt_days));
        }
        self.time_days += dt_days as f64;
        self.cached_now = Some((self.time_days, self.water.sky.at(self.time_days)));
        self.steps += 1;
        gates::sync(self);
        self.water.step(&self.height, dt_days);
        self.water.sync_env_to_height(&mut self.height);
        self.forestry.step_flood_days(dt_days, &self.water.depth)?;
        ponds::step(self);
        let slot_jobs = jobs::slot_jobs(self);
        let auras: Vec<_> = self.colony.beavers.iter().map(|b| (ponds::leader_aura_of(self, b.id), ponds::crowding_of(self, b.id))).collect();
        for (b, (aura, crowd)) in self.colony.beavers.iter_mut().zip(auras) {
            if let Some(a) = self.agents.get(b.id) {
                b.pos = (a.cell.0 as f32 + 0.5, a.cell.1 as f32 + 0.5);
                b.in_lodge = a.inside;
            }
            b.pond_aura = aura;
            b.pond_crowd = crowd;
        }
        { let mut nav = std::mem::replace(&mut self.nav, nav::NavGrid::new(1, 1)); nav.refresh(self); self.nav = nav; }
        let food_access = stock::food_access(self);
        let land = WorldLand { world: &self.world, depth: &self.water.depth };
        self.colony.step_with_stores(dt_days, &land, &mut self.buildings, &self.water.depth, &mut self.work.piles, &self.ponds, &slot_jobs, &food_access).map_err(|_| SimError::InvalidDt(dt_days))?;
        names::step(self);
        let terrain = buildings::Terrain { depth: &self.water.depth };
        self.buildings.step(terrain);
        maintenance::step(self, dt_days);
        let day = self.time_days.floor();
        let new_day = day > (self.time_days - dt_days as f64).floor();
        fields::step(self, dt_days);
        let habitat = ecology::HabitatMap::new(&self.water, &self.forestry.vegetation);
        self.resources.step(dt_days, self.time_days, &self.fields, habitat).expect("dt validated above");
        forestry::step(self, dt_days);
        if new_day {
            wetland::seed_water_plants(self);
            wetland::step(self, day as u64);
        }
        { let mut nav = std::mem::replace(&mut self.nav, nav::NavGrid::new(1, 1)); nav.refresh(self); self.nav = nav; }
        raft_landing::step(self);
        Ok(new_day)
    }

    pub fn step_after_agents(&mut self, dt_days: f32, new_day: bool) {
        wildlife::note_tracks(self);
        lives::step(self);
        dams::step(self);
        canals::step(self);
        if new_day {
            pond_ai::step(self);
        }
        self.explore();
        self.society.step_expired(self.time_days, &mut self.colony, &self.buildings);
        if self.society.should_ask(dt_days, self.time_days, &self.colony) {
            let fph = self.best_pond_food_per_head();
            self.society.try_raise(self.seed, &self.resources.flora, self.time_days, &mut self.colony, &self.buildings, fph);
        }
        deeds::step(self, dt_days, new_day);
        names::step(self);
        let closes = self.ledger.closes_day(self.time_days);
        let census = if closes { self.census() } else { ledger::Census::default() };
        let pstocks = if closes { self.pond_stocks_snapshot() } else { Default::default() };
        if closes {
            run::close_day(self, census.water);
        }
        self.ledger.record(self.time_days, &self.buildings.stores, move || census, move || pstocks);
    }

    pub fn best_pond_food_per_head(&self) -> f32 {
        let mut best = 0.0f32;
        for pid in ponds::active_ponds(self) {
            let pop = self.colony.beavers.iter().filter(|b| ponds::pond_of_beaver(self, b.id) == pid).count();
            if pop > 0 {
                let (food, _) = ponds::pond_stored(self, pid, buildings::Good::food());
                best = best.max(food / pop as f32);
            }
        }
        best
    }

    fn pond_stocks_snapshot(&self) -> std::collections::BTreeMap<ponds::PondId, buildings::PerId<buildings::Good, f32>> {
        ponds::active_ponds(self).into_iter().map(|pid| {
            (pid, buildings::PerId::from_fn(|g| ponds::pond_stored(self, pid, g).0))
        }).collect()
    }

    pub fn beaver_rates(&self, id: colony::BeaverId) -> Option<colony::Rates> {
        self.colony.rates(id, &WorldLand { world: &self.world, depth: &self.water.depth }, &self.buildings.buildings, &self.water.depth)
    }

    pub fn beaver_conception(&self, id: colony::BeaverId) -> Option<Result<f32, &'static str>> {
        self.colony.conception(id, &self.buildings, &self.water.depth, &self.ponds)
    }

    pub fn census(&self) -> ledger::Census {
        let cell_area = self.water.cell_m * self.water.cell_m;
        ledger::Census {
            beavers: self.colony.beavers.len() as u16,
            young: self.colony.beavers.iter().filter(|b| b.is_young()).count() as u16,
            water: self.buildings.buildings.iter().map(|b| {
                let d = b.dam.as_deref().and_then(|x| x.pond.as_ref()).map_or(0.0, |p| p.volume);
                let k = if b.kind.is_pond_excavation() { b.canal.as_deref().and_then(|x| x.status.as_ref()).map_or(0.0, |s| s.volume) } else { 0.0 };
                (d + k) * cell_area
            }).sum(),
            trees: self.resources.items().iter().filter(|r| r.kind.is_tree() && !r.snag).count() as u32,
        }
    }

    pub fn explore(&mut self) {
        let sights: Vec<_> = self.agents.by_id.values().filter(|a| !a.inside)
            .map(|a| (a.id, a.cell, predators::beaver_sight(self, a.id))).collect();
        for (id, cell, r) in sights {
            self.fog.sight_key(id.0, cell, r);
        }
        let lookouts: Vec<_> = self.buildings.buildings.iter().filter(|b| predators::on_watch(self, b))
            .map(|b| (b.id, predators::lookout_centre(b), predators::lookout_sight(self, b))).collect();
        for (id, at, r) in lookouts {
            self.fog.sight_lookout_key(id.0, at, r);
        }
    }
}

pub struct WorldLand<'a> {
    pub world: &'a worldgen::World,
    pub depth: &'a grid::Grid<f32>,
}

impl colony::Landscape for WorldLand<'_> {
    fn is_water(&self, x: f32, y: f32) -> bool {
        if !(x >= 0.0 && y >= 0.0) { return false; }
        let (cx, cy) = (x as usize, y as usize);
        self.world.river.get(cx, cy).copied().unwrap_or(false)
            || self.world.lake.get(cx, cy).copied().unwrap_or(false)
            || self.depth.get(cx, cy).is_some_and(|d| *d > 0.05)
    }
}

macro_rules! impl_sim_clone {
    (copy: [$($c:ident),*], clone: [$($f:ident),*]) => {
        impl Clone for SimState {
            fn clone(&self) -> Self {
                Self { $($c: self.$c,)* $($f: self.$f.clone(),)* }
            }
            fn clone_from(&mut self, src: &Self) {
                let Self { $($c,)* $($f,)* } = src;
                $(self.$c = *$c;)*
                $(self.$f.clone_from($f);)*
            }
        }
    };
}

impl_sim_clone!(
    copy: [seed, instance, time_days, steps, cached_now],
    clone: [
        client_commands, height, world, water, colony, buildings, nav,
        resources, agents, work, maintenance, works, society, ledger, fog,
        forestry, fields, predators, fleet, wildlife, lives, run, names,
        deeds, supplies, ponds
    ]
);
