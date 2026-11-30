mod command;
mod construction;

pub use command::{Command, DamGrowth};
pub use canals::CanalGrowth;
pub use gates::GateSetting;

pub mod agents;
pub mod basins;
pub mod buildings;
pub mod calendar;
pub mod content;
pub mod colony;
pub mod canals;
pub mod dams;
pub mod deeds;
pub mod names;
pub mod gates;
pub mod raft_landing;
pub mod locks;
pub mod wildlife;
pub mod lives;
pub mod looks;
pub mod dam_preview;
pub mod fields;
pub mod fog;
pub mod forestry;
pub mod grid;
pub mod growth;
pub mod hud;
pub mod jobs;
pub mod save;
pub mod journal;
pub mod inventory;
pub mod ledger;
pub mod maps;
pub mod maintenance;
pub mod nav;
pub mod ponds;
pub mod predators;
pub mod prof;
pub mod piles;
pub mod plants;
pub mod resources;
pub mod run;
pub mod runtime;
pub mod sandbox;
pub mod script;
pub mod site;
pub mod society;
pub mod starts;
pub mod stock;
pub mod supply;
pub mod trace;
pub mod traits;
pub mod trees;

pub mod tuning;
pub mod water;
pub mod weather;
pub mod wetland;
pub mod work;
pub mod works;
pub mod worldgen;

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

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StepTimings {
    pub steps: u64,
    pub water_s: f64,
    pub ecology_s: f64,
    pub colony_s: f64,
    pub buildings_s: f64,
    pub agents_s: f64,
    pub shipping_s: f64,
    pub fog_s: f64,
    pub other_s: f64,
}

impl StepTimings {
    pub fn total_s(&self) -> f64 {
        self.water_s + self.ecology_s + self.colony_s + self.buildings_s + self.agents_s + self.shipping_s + self.fog_s + self.other_s
    }
}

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
    #[serde(skip)]
    pub recorder: Option<Vec<(u64, Command)>>,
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
    pub sandbox: bool,
    #[serde(skip)]
    pub step_timings: StepTimings,
    #[serde(skip)]
    pub journal: journal::Journal,
    #[serde(skip)]
    pub cached_now: Option<(f64, weather::Now)>,
}

pub fn next_instance() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl SimState {
    pub fn new(seed: u64) -> Self {
        let world = worldgen::fixture(seed);
        Self::from_world(seed, world)
    }

    pub fn from_world(seed: u64, world: worldgen::World) -> Self {
        let height = world.height.clone();
        let size = world.size;
        let water = water::Water::from_world(&world);
        let resources = resources::ResourceWorld::seeded(seed, &world);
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
            fog: fog::Fog::clear(size),
            steps: 0,
            recorder: None,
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
            sandbox: false,
            step_timings: StepTimings::default(),
            journal: journal::Journal::default(),
            cached_now: None,
        };
        sim.colony.sky = sim.water.sky;
        forestry::clear_drowned(&mut sim);
        forestry::init(&mut sim);
        wetland::assign_plants(&mut sim);
        sim.resources.log_changes = true;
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

    pub fn step(&mut self, dt_days: f32) -> Result<(), SimError> {
        if !dt_days.is_finite() || dt_days < 0.0 {
            return Err(SimError::InvalidDt(dt_days));
        }
        if self.sandbox {
            let clock = std::time::Instant::now();
            self.time_days += dt_days as f64;
            self.cached_now = Some((self.time_days, self.water.sky.at(self.time_days)));
            self.steps += 1;
            self.water.take_ground(&self.height);
            self.water.step(&self.height, dt_days);
            self.step_timings.water_s += clock.elapsed().as_secs_f64();
            self.step_timings.steps += 1;
            return Ok(());
        }
        let mut clock = std::time::Instant::now();
        let mut lap = |slot: &mut f64| {
            let now = std::time::Instant::now();
            *slot += (now - clock).as_secs_f64();
            clock = now;
        };
        let mut t = self.step_timings;
        let whole = prof::scope("step");
        { let _p = prof::scope("step/journal"); journal::begin_step(self); }
        self.time_days += dt_days as f64;
        self.cached_now = Some((self.time_days, self.water.sky.at(self.time_days)));
        self.steps += 1;
        trace::set_clock(self.time_days, self.steps);
        lap(&mut t.other_s);
        { let _p = prof::scope("step/water"); self.water.step(&self.height, dt_days); }
        lap(&mut t.water_s);
        { let _p = prof::scope("step/ecology"); self.forestry.step_flood_days(dt_days, &self.water.depth)?; }
        lap(&mut t.ecology_s);
        {
            let _p = prof::scope("step/colony");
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
            let land = WorldLand { world: &self.world, depth: &self.water.depth };
            { let _p = prof::scope("step/colony/beavers"); self.colony.step_with_stores(dt_days, &land, &mut self.buildings, &self.water.depth, &mut self.work.piles, &self.ponds, &slot_jobs).map_err(|_| SimError::InvalidDt(dt_days))?; }
            { let _p = prof::scope("step/colony/names"); names::step(self); }
            let _p = prof::scope("step/journal");
            journal::scan(self, "colony");
        }
        lap(&mut t.colony_s);
        {
            let _p = prof::scope("step/buildings");
            let terrain = buildings::Terrain { depth: &self.water.depth };
            { let _p = prof::scope("step/buildings/step"); self.buildings.step(terrain); }
            let _p = prof::scope("step/buildings/maintenance");
            maintenance::step(self, dt_days);
        }
        lap(&mut t.buildings_s);
        let day = self.time_days.floor();
        let new_day = day > (self.time_days - dt_days as f64).floor();
        { let _p = prof::scope("step/fields"); fields::step(self, dt_days, new_day); }
        {
            let _p = prof::scope("step/resources");
            let growth = self.water.sky.vegetation_growth(self.time_days - dt_days as f64 * 0.5);
            self.resources.step(dt_days, growth, &self.fields).expect("dt validated above");
        }
        { let _p = prof::scope("step/forestry"); forestry::step(self, dt_days); }
        if new_day {
            let _p = prof::scope("step/wetland");
            wetland::seed_water_plants(self);
            wetland::step(self, day as u64);
        }
        lap(&mut t.other_s);
        { let mut nav = std::mem::replace(&mut self.nav, nav::NavGrid::new(1, 1)); nav.refresh(self); self.nav = nav; }
        { let _p = prof::scope("step/agents"); agents::step(self, dt_days); }
        { let _p = prof::scope("step/predators"); predators::step(self, dt_days, new_day); }
        { let _p = prof::scope("step/wildlife"); wildlife::step(self, dt_days, new_day); }
        wildlife::note_tracks(self);
        { let _p = prof::scope("step/lives"); lives::step(self); }
        lap(&mut t.agents_s);
        { let _p = prof::scope("step/dams"); dams::step(self); }
        { let _p = prof::scope("step/canals"); canals::step(self, dt_days); }
        { let _p = prof::scope("step/basins"); basins::step(self, dt_days); }
        { let _p = prof::scope("step/raft_landing"); raft_landing::step(self); }
        lap(&mut t.shipping_s);
        { let _p = prof::scope("step/fog"); self.explore(); }
        lap(&mut t.fog_s);
        {
            let _p = prof::scope("step/society");
            let fph = self.best_pond_food_per_head();
            self.society.step(self.seed, &self.resources.flora, dt_days, self.time_days, &mut self.colony, &self.buildings, fph);
        }
        { let _p = prof::scope("step/deeds"); deeds::step(self, dt_days, new_day); names::step(self); }
        {
            let _p = prof::scope("step/journal");
            journal::scan(self, "agents");
            journal::poll(self);
        }

        {
            let _p = prof::scope("step/ledger");
            let closes = self.ledger.closes_day(self.time_days);
            let census = if closes { self.census() } else { ledger::Census::default() };
            let pstocks = if closes { self.pond_stocks_snapshot() } else { Default::default() };
            if closes {
                run::close_day(self, census.water);
            }
            self.ledger.record(self.time_days, &self.buildings.stores, move || census, move || pstocks);
        }
        drop(whole);
        lap(&mut t.other_s);
        t.steps += 1;
        self.step_timings = t;
        Ok(())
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
                let k = b.basin.as_deref().and_then(|x| x.status.as_ref()).map_or(0.0, |s| s.volume);
                (d + k) * cell_area
            }).sum(),
            trees: self.resources.items().iter().filter(|r| r.kind.is_tree() && !r.snag).count() as u32,
        }
    }

    fn explore(&mut self) {
        let sights: Vec<_> = self.agents.by_id.values().filter(|a| !a.inside)
            .map(|a| (a.id, a.cell, predators::beaver_sight(self, a.id))).collect();
        for (id, cell, r) in sights {
            self.fog.sight(id, cell, r);
        }
        let lookouts: Vec<_> = self.buildings.buildings.iter().filter(|b| predators::on_watch(self, b))
            .map(|b| (b.id, predators::lookout_centre(b), predators::lookout_sight(self, b))).collect();
        for (id, at, r) in lookouts {
            self.fog.sight_lookout(id, at, r);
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

fn invalid(e: water::WaterError) -> SimError { SimError::InvalidCommand(e.to_string()) }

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
    copy: [seed, instance, time_days, steps, sandbox, step_timings, cached_now],
    clone: [
        client_commands, height, world, water, colony, buildings, nav,
        resources, agents, work, maintenance, works, society, ledger, fog,
        recorder, forestry, fields, predators, fleet, wildlife, lives, run, names,
        deeds, supplies, ponds, journal
    ]
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buildings::{BuildingKind, Good};

    fn settled_fixture() -> (SimState, water::Cell) {
        let (mut sim, camp) = starts::new_game(1).expect("fixture start");
        sim.apply(Command::Settle { cell: camp }).expect("settle");
        (sim, camp)
    }

    #[test]
    fn mend_rates_no_duplicates_and_positive_zero() {
        let mut b = buildings::Building::new(buildings::BuildingId(1), BuildingKind::all().find(|k| k.key() == "Lodge").unwrap(), (5, 5), buildings::Status::Complete);
        b.reinforced = true;
        let (rates, _) = maintenance::mend_rates(&b);
        let unique: std::collections::HashSet<_> = rates.iter().map(|&(g, _)| g).collect();
        assert_eq!(unique.len(), rates.len());
        let mut inv = inventory::Inventory::default();
        inv.put(buildings::BuildingId(1), Good::food(), 1.0);
        let _ = inv.take(buildings::BuildingId(1), Good::food(), 1.0);
        let rem = inv.at(buildings::BuildingId(1), Good::food());
        assert_eq!(rem, 0.0);
        assert!(!rem.is_sign_negative());
    }

    #[test]
    fn preset_camps_cover_all_shipped_maps() {
        for id in maps::ids() {
            assert!(starts::preset_camp(id).is_some(), "missing start camp for {id}");
        }
    }

    #[test]
    fn available_good_includes_ground_piles_and_demolish_drops_goods() {
        let (mut sim, camp) = settled_fixture();
        let food = Good::food();
        let before = hud::available_good(&sim, food);
        sim.work.piles.drop_load(camp, food, 10.0, sim.time_days, false);
        assert!((hud::available_good(&sim, food) - (before + 10.0)).abs() < 1e-3);
        let cache = BuildingKind::all().find(|k| k.key() == "FoodCache").unwrap();
        let id = buildings::BuildingId(77);
        let b = buildings::Building::new(id, cache, camp, buildings::Status::Complete);
        sim.buildings.buildings.push(b);
        sim.buildings.step(buildings::Terrain { depth: &sim.water.depth });
        sim.buildings.stores.put_at(id, food, 15.0).expect("put");
        let piles_before = sim.work.piles.items.len();
        sim.apply(Command::CancelSite { building: id }).expect("demolish complete building");
        assert!(sim.buildings.building(id).is_none());
        assert!(sim.work.piles.items.len() > piles_before);
    }

    #[test]
    fn food_spoilage_pauses_when_frozen() {
        let (mut sim, _) = settled_fixture();
        let cache = BuildingKind::all().find(|k| k.key() == "FoodCache").unwrap();
        let b = buildings::Building::new(buildings::BuildingId(99), cache, (10, 10), buildings::Status::Complete);
        sim.buildings.buildings.push(b);
        sim.buildings.step(buildings::Terrain { depth: &sim.water.depth });
        sim.buildings.stores.put_at(buildings::BuildingId(99), Good::food(), 100.0).expect("put");
        sim.time_days = 320.0;
        sim.colony.sky = sim.water.sky.clone();
        while !sim.colony.sky.at(sim.time_days).ground_frozen() && sim.time_days < 360.0 {
            sim.time_days += 1.0;
        }
        sim.colony.time_days = sim.time_days;
        assert!(sim.colony.sky.at(sim.colony.time_days).ground_frozen());
        let spoiled_before = sim.buildings.stores.consumed_by[buildings::Use::Spoiled.index()][Good::food()];
        sim.step(STEP_DAYS).expect("frozen step");
        let spoiled_after = sim.buildings.stores.consumed_by[buildings::Use::Spoiled.index()][Good::food()];
        assert_eq!(spoiled_before, spoiled_after);
    }

    #[test]
    fn player_view_redacts_unexplored_and_save_roundtrip_steps() {
        let (sim, camp) = settled_fixture();
        let unseen = (0..sim.world.size)
            .flat_map(|y| (0..sim.world.size).map(move |x| (x, y)))
            .find(|&c| !sim.fog.explored(c) && sim.height.get(c.0, c.1).copied().unwrap_or(0.0) > 0.0)
            .expect("unexplored cell");
        let view = sim.player_view();
        assert_eq!(view.seed, 0);
        assert_eq!(view.height.get(unseen.0, unseen.1).copied(), Some(0.0));
        assert_eq!(view.world.height.get(unseen.0, unseen.1).copied(), Some(0.0));
        assert_eq!(view.nav.surface_at(unseen), Some(nav::Surface::Solid));
        assert!(view.height.get(camp.0, camp.1).copied().unwrap_or(0.0) > 0.0);
        assert!(view.resources.items().iter().all(|r| view.fog.explored(r.cell)));
        let bytes = save::encode(&sim, "fixture").expect("encode");
        let (_, mut loaded) = save::decode(&bytes).expect("decode");
        loaded.step(STEP_DAYS).expect("step after load");
    }

    #[test]
    fn lodge_radius_enforced_and_other_building_radii_removed() {
        let lodge = BuildingKind::all().find(|k| k.key() == "Lodge").unwrap();
        let pebble = BuildingKind::all().find(|k| k.key() == "PebbleHeap").unwrap();
        let lookout = BuildingKind::all().find(|k| k.key() == "Lookout").unwrap();
        assert_eq!(lodge.row().area, Some((201, 201)));
        assert!(lodge.row().round_area);
        assert_eq!(pebble.row().area, None);
        assert!(lookout.row().area.is_none());

        let (mut sim, camp) = settled_fixture();
        sim.step(STEP_DAYS).expect("step");
        let who = sim.colony.beavers[0].id;
        let n = sim.world.size;
        let far = if camp.0 + 105 < n { (camp.0 + 105, camp.1) } else { (camp.0.saturating_sub(105), camp.1) };
        if camp.0.abs_diff(far.0) > colony::LODGE_RADIUS {
            let err = sim.apply(Command::Assign { who: vec![who], to: Some(agents::Assignment::Go(far)), queue: false });
            assert!(err.is_err());
        }
        assert!(agents::in_lodge_range(&sim, who, camp));
    }

    #[test]
    fn pond_overcrowding_leaders_and_pond_jobs() {
        let (mut sim, camp) = settled_fixture();
        sim.step(STEP_DAYS).expect("step");
        assert!(ponds::list(&sim).is_empty());

        let role = jobs::Job::all().find(|j| j.row().shore_limit).unwrap();
        sim.apply(Command::SetShoreLimit { pond: ponds::PondId::HOME, role, cells: Some(10) }).expect("shore");
        assert_eq!(ponds::shore_limit(&sim, ponds::PondId::HOME, role), Some(10));
        sim.apply(Command::AdjustRole { pond: ponds::PondId::HOME, role, delta: 1 }).expect("adjust role");
        let row = jobs::jobs_board_pond(&sim, Some(ponds::PondId::HOME)).into_iter().find(|r| r.role == role).unwrap();
        assert_eq!(row.filled, 1);

        let dam_id = buildings::BuildingId(500);
        let mut dam_b = buildings::Building::new(dam_id, BuildingKind::dam(), camp, buildings::Status::Complete);
        let mut flooded = Vec::new();
        for dy in 0..10 {
            for dx in 0..10 {
                flooded.push((camp.0 + dx, camp.1 + dy));
            }
        }
        dam_b.dam = Some(Box::new(dams::Dam::for_test(camp, dams::Pond {
            area: flooded.len(),
            volume: 50.0,
            level: 1.0,
            bottom: 0.0,
            full_level: 1.0,
            max_depth: 1.0,
            inflow: 0.0,
            outflow: 0.0,
            spill: dams::Spill::None,
            days_to_full: 0.0,
            flooded,
        })));
        sim.buildings.buildings.push(dam_b);
        let lodge_id = buildings::BuildingId(501);
        sim.buildings.buildings.push(buildings::Building::new(lodge_id, BuildingKind::home(), camp, buildings::Status::Complete));
        for b in &mut sim.colony.beavers {
            b.lodge = Some(lodge_id);
        }
        ponds::invalidate(&mut sim);
        ponds::step(&mut sim);

        let ponds_after = ponds::list(&sim);
        assert_eq!(ponds_after.len(), 1);
        let pid = ponds_after[0].id;
        assert_eq!(pid, ponds::PondId::of_dam(dam_id));
        assert!(ponds_after[0].leader.is_some());

        let adult = sim.colony.beavers.iter().find(|b| b.stage == colony::Stage::Adult).unwrap().id;
        sim.apply(Command::SetPondLeader { pond: pid, beaver: Some(adult) }).expect("set leader");
        assert_eq!(sim.ponds.leaders.get(&pid), Some(&adult));

        let fid = sim.colony.families[0].id;
        for i in 0..40u64 {
            let mut b = sim.colony.beavers[0].clone();
            b.id = colony::BeaverId(1000 + i);
            b.family = fid;
            b.lodge = Some(lodge_id);
            b.mate = None;
            sim.colony.beavers.push(b);
        }
        ponds::invalidate(&mut sim);
        ponds::step(&mut sim);
        let p = ponds::list(&sim).into_iter().find(|p| p.id == pid).unwrap();
        assert!(p.crowding >= ponds::OVERCROWD_WARN);
        assert!(hud::problems(&sim).iter().any(|pr| pr.kind == hud::ProblemKind::Overcrowded && pr.subject == Some(hud::Subject::Pond(pid))));
    }

    #[test]
    fn traits_candidates_pairing_migration_exile_and_raft_routes() {
        let (mut sim, camp) = settled_fixture();
        sim.step(STEP_DAYS).expect("step");

        let lodge_kind = BuildingKind::home();
        let l2 = buildings::BuildingId(200);
        let l3 = buildings::BuildingId(201);
        sim.buildings.buildings.push(buildings::Building::new(l2, lodge_kind, (camp.0 + 3, camp.1), buildings::Status::Complete));
        sim.buildings.buildings.push(buildings::Building::new(l3, lodge_kind, (camp.0 + 6, camp.1), buildings::Status::Complete));
        sim.buildings.step(buildings::Terrain { depth: &sim.water.depth });

        let fid = sim.colony.families[0].id;
        sim.apply(Command::MigrateFamily { family: fid, lodge: l2 }).expect("migrate");
        assert!(sim.colony.beavers.iter().filter(|b| b.family == fid).all(|b| b.lodge == Some(l2)));

        let l4 = buildings::BuildingId(202);
        sim.buildings.buildings.push(buildings::Building::new(l4, lodge_kind, (camp.0 + 9, camp.1), buildings::Status::Complete));
        sim.buildings.step(buildings::Terrain { depth: &sim.water.depth });
        let cand_m = sim.colony.roll_candidate(true, "Alder".into());
        let mut cand_f = sim.colony.roll_candidate(true, "Birch".into());
        cand_f.sex = if cand_m.sex == colony::Sex::Male { colony::Sex::Female } else { colony::Sex::Male };
        let id_m = sim.colony.admit_candidate(cand_m, &sim.buildings.buildings, None).expect("admit m");
        let id_f = sim.colony.admit_candidate(cand_f, &sim.buildings.buildings, None).expect("admit f");
        assert!(sim.colony.can_pair(id_m, id_f));
        sim.apply(Command::PairBeavers { a: id_m, b: id_f, lodge: l3 }).expect("pair");
        assert_eq!(sim.colony.beaver(id_m).unwrap().mate, Some(id_f));
        assert_eq!(sim.colony.beaver(id_m).unwrap().lodge, Some(l3));

        let b_m = sim.colony.beavers.iter_mut().find(|b| b.id == id_m).unwrap();
        let base_work = growth::work_x(b_m);
        b_m.epithets.push(traits::Epithet { kind: traits::EpithetKind::Damwright, word: "the Damwright".into(), day: 0.0 });
        assert!(growth::work_x(b_m) > base_work);

        let before_pop = sim.colony.population();
        sim.apply(Command::ExileBeaver { beaver: id_m }).expect("exile");
        assert_eq!(sim.colony.population(), before_pop - 1);
        assert_eq!(sim.colony.beaver(id_f).unwrap().mate, None);

        let req_id = sim.society.raise(sim.seed, &sim.resources.flora, &mut sim.colony, &sim.buildings.buildings, true, sim.time_days).expect("raise");
        let req = sim.society.get(req_id).expect("inspectable candidate");
        assert!(!req.candidate.name.is_empty());
        sim.apply(Command::AnswerJoin { id: req_id, answer: society::Answer::TurnAway, pond: None }).expect("decline");
        assert!(sim.society.get(req_id).is_none());

        let _ = raft_landing::water_class(&sim, camp);
        let _ = raft_landing::potential_routes(&sim);
    }

    #[test]
    fn partial_dam_without_pond_never_produces_non_finite_pond() {
        let (mut sim, _) = settled_fixture();
        let river: Vec<_> = (0..sim.world.size).flat_map(|y| (0..sim.world.size).map(move |x| (x, y)))
            .filter(|&(x, y)| sim.world.river.get(x, y).copied().unwrap_or(false))
            .collect();
        let (rx, ry) = river[river.len() / 2];
        let cells: Vec<_> = (rx.saturating_sub(2)..=(rx + 2).min(sim.world.size - 1)).map(|x| (x, ry)).collect();
        sim.apply(Command::PlaceDam { cells: cells.clone() }).expect("place dam");
        let id = sim.buildings.buildings.last().unwrap().id;
        sim.water.build_dam(&[cells[0]], 0.3).expect("partial cell");
        sim.step(STEP_DAYS).expect("step");
        if let Some(p) = dams::dam(&sim, id).and_then(|d| d.pond.as_ref()) {
            assert!(p.level.is_finite() && p.bottom.is_finite() && p.full_level.is_finite());
        }
    }

    #[test]
    fn build_categories_cover_all_buildings() {
        let mut seen_keys = std::collections::BTreeSet::new();
        for cat in content::BuildCategory::ALL {
            let count = BuildingKind::all().filter(|k| k.category() == Some(cat)).count();
            assert!(count >= 2, "category {cat:?} should contain at least 2 buildings");
        }
        for k in BuildingKind::all().filter(|k| k.row().menu.is_some()) {
            assert!(k.category().is_some(), "{} missing category", k.key());
            let hk = k.row().hotkey.as_deref().expect("menu building hotkey");
            assert!(seen_keys.insert(hk.to_string()), "duplicate hotkey {hk}");
        }
    }

    #[test]
    fn dug_pond_prerequisites_excavation_canal_fill_and_upkeep() {
        let (mut sim, camp) = settled_fixture();
        sim.step(STEP_DAYS).expect("step");
        let pond_kind = BuildingKind::basin();
        assert!(sim.unlocked(pond_kind).is_err());

        for (i, key) in ["PebbleHeap", "RaftLanding"].into_iter().enumerate() {
            let b = buildings::Building::new(buildings::BuildingId(400 + i as u64), BuildingKind::of(key), (camp.0 + i * 4, camp.1), buildings::Status::Complete);
            sim.buildings.buildings.push(b);
        }
        let n = sim.world.size;
        let bank = (10..n - 10).flat_map(|y| (10..n - 10).map(move |x| (x, y)))
            .find(|&(x, y)| canals::plan(&sim, &[(x, y), (x + 1, y)]).and_then(|p| canals::check(&p)).is_ok())
            .expect("canal bank");
        let canal_id = canals::place(&mut sim, &[bank, (bank.0 + 1, bank.1)]).expect("place canal");
        for c in canals::canal(&sim, canal_id).unwrap().cells.iter().map(|c| c.cell).collect::<Vec<_>>() {
            for _ in 0..8 {
                if !canals::cell_needs_work(&sim, canal_id, c, false) { break; }
                canals::dig(&mut sim, canal_id, c).expect("dig canal");
            }
        }
        assert_eq!(sim.unlocked(pond_kind), Err(buildings::BuildError::LockedPop(basins::UNLOCK_POPULATION)));

        let fam = sim.colony.families[0].id;
        let template = sim.colony.beavers[0].clone();
        while sim.colony.population() < basins::UNLOCK_POPULATION {
            let mut b = template.clone();
            b.id = colony::BeaverId(10_000 + sim.colony.beavers.len() as u64);
            b.family = fam;
            sim.colony.beavers.push(b);
        }
        assert!(sim.unlocked(pond_kind).is_ok());

        let river_bank = (10..n - 10).flat_map(|y| (10..n - 10).map(move |x| (x, y)))
            .find(|&(x, y)| {
                sim.water.depth.get(x, y).copied().unwrap_or(0.0) >= buildings::WET_DEPTH
                    && x + 8 < n - 4 && y >= 4 && y + 4 < n - 4
                    && basins::plan(&sim, work::Area { min: (x + 2, y - 2), max: (x + 6, y + 2) })
                        .and_then(|p| basins::check(&p)).is_ok()
            });
        let (area, feed_cells) = match river_bank {
            Some((rx, ry)) => (
                work::Area { min: (rx + 2, ry - 2), max: (rx + 6, ry + 2) },
                Some(vec![(rx, ry), (rx + 1, ry), (rx + 2, ry)]),
            ),
            None => {
                let dry = (10..n - 10).flat_map(|y| (10..n - 10).map(move |x| (x, y)))
                    .find(|&(x, y)| basins::plan(&sim, work::Area { min: (x, y), max: (x + 4, y + 4) }).and_then(|p| basins::check(&p)).is_ok())
                    .expect("dry 5x5 patch");
                (work::Area { min: dry, max: (dry.0 + 4, dry.1 + 4) }, None)
            }
        };
        let cmd = script::parse_command(&format!("basin {} {} {} {}", area.min.0, area.min.1, area.max.0, area.max.1)).expect("parse basin");
        sim.apply(cmd).expect("place basin");
        let bid = sim.buildings.buildings.last().unwrap().id;
        let inside = (area.min.0 + 1, area.min.1 + 1);
        assert_eq!(sim.check_site(BuildingKind::home(), inside), Err(buildings::BuildError::Blocked));
        let cells: Vec<_> = basins::basin(&sim, bid).unwrap().cells.iter().map(|c| c.cell).collect();
        for c in &cells {
            for _ in 0..8 {
                if !basins::cell_needs_work(&sim, bid, *c, false) { break; }
                basins::dig(&mut sim, bid, *c).expect("dig basin");
            }
            assert!(!sim.water.canal.get(c.0, c.1).copied().unwrap_or(false));
        }
        assert!(sim.finished(sim.buildings.building(bid).unwrap()));

        if let Some(feed) = feed_cells {
            let river_lvl = sim.height.get(feed[0].0, feed[0].1).copied().unwrap_or(0.0)
                + sim.water.depth.get(feed[0].0, feed[0].1).copied().unwrap_or(0.0);
            for &c in &feed[1..] {
                let g = sim.height.get(c.0, c.1).copied().unwrap_or(0.0);
                let cut = (g - (river_lvl - 0.8)).max(0.25);
                sim.water.dig_canal(&mut sim.height, &[c], cut).expect("dig feed canal");
            }
            for &c in &cells {
                let g = sim.height.get(c.0, c.1).copied().unwrap_or(0.0);
                if g > river_lvl - 0.6 {
                    sim.water.dig_basin(&mut sim.height, &[c], g - (river_lvl - 0.6)).expect("lower basin");
                }
            }
            for _ in 0..16 {
                sim.step(STEP_DAYS).expect("fill step");
            }
            sim.time_days += 1.0;
            basins::step(&mut sim, STEP_DAYS);
            ponds::invalidate(&mut sim);
            ponds::step(&mut sim);
            let wet = basins::flooded_cells(&sim, basins::basin(&sim, bid).unwrap());
            assert!(wet.len() >= 4, "canal should fill dug pond, got {} wet cells", wet.len());
            assert!(ponds::list(&sim).iter().any(|p| p.id == ponds::PondId::of_dam(bid)));
        }

        for c in &cells {
            if sim.water.depth.get(c.0, c.1).copied().unwrap_or(0.0) < buildings::WET_DEPTH {
                *sim.water.depth.get_mut(c.0, c.1).unwrap() = 0.5;
            }
        }
        sim.apply(Command::PlaceSite { kind: BuildingKind::home(), pos: inside }).expect("build lodge inside dug pond");
        let lodge_in_basin = sim.buildings.buildings.last().unwrap().id;
        let lodge_cells: Vec<_> = sim.buildings.building(lodge_in_basin).unwrap().cells().collect();

        let deepen_cmd = script::parse_command(&format!("deepen-basin {}", bid.0)).expect("parse deepen");
        sim.apply(deepen_cmd).expect("deepen basin");
        assert!(basins::has_work_for(&sim, bid, false));
        assert!(lodge_cells.iter().all(|&c| !basins::cell_needs_work(&sim, bid, c, false)));

        sim.apply(Command::SetUpkeep { building: bid, on: false }).expect("upkeep off");
        assert!(!basins::basin(&sim, bid).unwrap().upkeep);
        let base_silt = basins::silt_per_day(&sim, sim.buildings.building(bid).unwrap(), cells[0]);
        sim.buildings.buildings.iter_mut().find(|b| b.id == bid).unwrap().pebbled = true;
        let lined_silt = basins::silt_per_day(&sim, sim.buildings.building(bid).unwrap(), cells[0]);
        assert!(lined_silt < base_silt * 0.5);
    }

    #[test]
    fn unified_four_tier_epithets_independent_mods_and_history_uniqueness() {
        let (mut sim, _) = settled_fixture();
        sim.step(STEP_DAYS).expect("step");
        let adults: Vec<colony::BeaverId> = sim.colony.beavers.iter().filter(|b| b.can_work()).map(|b| b.id).collect();
        let (a_id, b_id) = (adults[0], adults[1]);
        let builder = jobs::Job::with_duty(content::Duty::Build);
        let hauler = jobs::Job::with_duty(content::Duty::Haul);

        {
            let a = sim.colony.beavers.iter_mut().find(|b| b.id == a_id).unwrap();
            a.skills[builder] = 0.95;
            a.skills[hauler] = 0.75;
            a.experience = 0.9;
        }
        {
            let r = sim.deeds.of(a_id);
            r.dam_loads = 1200;
            r.built.insert(BuildingKind::home(), 6);
            r.leaks = 40;
            r.work(buildings::BuildingId(1), Some(BuildingKind::dam())).labour = 100.0;
        }
        deeds::give_epithets(&mut sim);
        let a = sim.colony.beaver(a_id).unwrap();
        assert_eq!(a.epithets.len(), 4);
        assert_eq!(a.epithets.iter().map(|e| e.tier()).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
        let full = deeds::full_name(&sim, a_id, &a.name);
        assert!(full.ends_with("the Great Builder"), "got {full}");
        let mods = traits::beaver_mods(a, traits::Modifier::ZERO);
        assert!(mods.work >= 0.50, "expected >= 0.50 work, got {}", mods.work);

        sim.colony.beavers.retain(|b| b.id != a_id);
        {
            let b = sim.colony.beavers.iter_mut().find(|x| x.id == b_id).unwrap();
            b.skills[builder] = 0.95;
            b.skills[hauler] = 0.75;
            b.experience = 0.9;
        }
        {
            let r = sim.deeds.of(b_id);
            r.dam_loads = 1200;
            r.built.insert(BuildingKind::home(), 6);
            r.leaks = 40;
            r.work(buildings::BuildingId(1), Some(BuildingKind::dam())).labour = 100.0;
        }
        deeds::give_epithets(&mut sim);
        let b = sim.colony.beaver(b_id).unwrap();
        assert!(!b.epithets.iter().any(|e| e.kind == traits::EpithetKind::GreatBuilder));
        assert!(b.epithets.iter().any(|e| e.tier() == 1) && b.epithets.iter().any(|e| e.tier() == 2) && b.epithets.iter().any(|e| e.tier() == 3));
    }

    #[test]
    fn docks_intra_pond_haulers_and_inter_pond_rafters() {
        let (mut sim, camp) = settled_fixture();
        sim.step(STEP_DAYS).expect("step");

        let dock_kind = BuildingKind::of("RaftLanding");
        assert!(dock_kind.docks_rafts());
        assert!(dock_kind.balances_rafts());
        assert!(agents::accepts(dock_kind, buildings::Good::food()));
        assert!(agents::accepts(dock_kind, dams::material()));
        assert!(dock_kind.spec().slots.iter().all(|j| j.duty() == content::Duty::Raft));
        assert_eq!(BuildingKind::of("HaulMound").spec().slots.len(), 1);

        let bx = camp.0.clamp(12, sim.world.size - 24);
        let by = camp.1.clamp(12, sim.world.size - 16);
        let mut channel = Vec::new();
        for y in by..=by + 1 {
            for x in bx..=bx + 13 {
                channel.push((x, y));
            }
        }
        sim.water.dig_basin(&mut sim.height, &channel, 1.4).expect("dig channel");
        for &(x, y) in &channel {
            if let Some(d) = sim.water.depth.get_mut(x, y) { *d = 0.9; }
            if let Some(i) = sim.water.ice.get_mut(x, y) { *i = 0.0; }
        }
        let pos_a = (bx, by - 2);
        let pos_b = (bx + 11, by - 2);
        let c_a = (bx, by);
        let c_b = (bx + 11, by);

        let dam_a = buildings::BuildingId(500);
        let dam_b = buildings::BuildingId(501);
        for (id, c, p) in [(dam_a, c_a, pos_a), (dam_b, c_b, pos_b)] {
            let mut db = buildings::Building::new(id, BuildingKind::dam(), (p.0, p.1.saturating_sub(4)), buildings::Status::Complete);
            let mut flooded = vec![c, p, (p.0 + 1, p.1 + 1)];
            flooded.sort();
            flooded.dedup();
            db.dam = Some(Box::new(dams::Dam::for_test((p.0, p.1.saturating_sub(4)), dams::Pond {
                level: 1.0, bottom: 0.0, full_level: 1.0, area: 20, volume: 10.0,
                max_depth: 1.0, inflow: 1.0, outflow: 1.0, days_to_full: 0.0,
                spill: dams::Spill::None, flooded,
            })));
            sim.buildings.buildings.push(db);
        }

        let cache_a = buildings::BuildingId(510);
        let dock_a = buildings::BuildingId(511);
        let mound_a = buildings::BuildingId(512);
        let cache_b = buildings::BuildingId(520);
        let dock_b = buildings::BuildingId(521);
        for (id, kind, pos) in [
            (cache_a, BuildingKind::of("FoodCache"), (pos_a.0.saturating_sub(4), pos_a.1)),
            (dock_a, dock_kind, pos_a),
            (mound_a, BuildingKind::of("HaulMound"), (pos_a.0.saturating_sub(4), pos_a.1.saturating_sub(3))),
            (cache_b, BuildingKind::of("FoodCache"), (pos_b.0 + 4, pos_b.1)),
            (dock_b, dock_kind, pos_b),
        ] {
            let b = buildings::Building::new(id, kind, pos, buildings::Status::Complete);
            sim.work.add_complete(&b).expect("work");
            sim.buildings.buildings.push(b);
        }
        sim.buildings.step(buildings::Terrain { depth: &sim.water.depth });
        sim.step(STEP_DAYS).expect("step");
        ponds::invalidate(&mut sim);
        ponds::step(&mut sim);
        raft_landing::step(&mut sim);

        let pa = ponds::pond_of_building(&sim, dock_a);
        let pb = ponds::pond_of_building(&sim, dock_b);
        assert_ne!(pa, pb);
        assert_eq!(ponds::pond_of_building(&sim, cache_a), pa);
        assert_eq!(ponds::pond_of_building(&sim, mound_a), pa);

        let food = buildings::Good::food();
        sim.buildings.stores.put_at(cache_a, food, 200.0).expect("put cache_a");
        let mv = stock::balance_move(&sim, pa, Some(mound_a), |_, _| true).expect("intra-pond move");
        assert_eq!(mv, (cache_a, dock_a, food));

        let adults: Vec<colony::BeaverId> = sim.colony.beavers.iter().filter(|b| b.can_work()).map(|b| b.id).collect();
        jobs::place_by_hand(&mut sim, mound_a, 0, adults[0]).expect("assign hauler");
        for _ in 0..8 {
            sim.step(STEP_DAYS).expect("hauler step");
            let t = &sim.agents.get(adults[0]).unwrap().task;
            assert!(!matches!(t, agents::Task::Raft { .. }), "hauler must not use rafts");
            if matches!(t, agents::Task::Move { haul: true, .. }) { break; }
        }

        sim.buildings.stores.put_at(dock_a, food, 120.0).expect("put dock_a");
        assert!(sim.buildings.store_space(dock_a, food) <= work::EPS);
        assert!(raft_landing::joined(&sim, dock_a, dock_b), "docks should be water-joined");
        let rmv = stock::raft_balance_move(&sim, dock_a, |_| true).expect("inter-pond raft move");
        assert_eq!(rmv, (dock_a, dock_b, food));

        jobs::place_by_hand(&mut sim, dock_a, 0, adults[1]).expect("assign rafter");
        let mut started_raft = false;
        for _ in 0..24 {
            sim.step(STEP_DAYS).expect("rafter step");
            if let agents::Task::Raft { from, to, good, .. } = sim.agents.get(adults[1]).unwrap().task {
                assert_eq!((from, to, good), (dock_a, dock_b, food));
                started_raft = true;
                break;
            }
        }
        assert!(
            started_raft,
            "rafter should start inter-pond raft trip; task={:?} resting={} rafts={:?} slot={:?}",
            sim.agents.get(adults[1]).map(|a| &a.task),
            sim.colony.beaver(adults[1]).unwrap().resting,
            sim.fleet.rafts,
            sim.work.slot_of(adults[1]),
        );
        assert!(!raft_landing::connected_routes(&sim).is_empty());
        sim.fleet.record_flow(sim.time_days, dock_a, dock_b, pa, pb, food, 18.0);
        let edges = raft_landing::flow_edges(&sim);
        assert!(edges.iter().any(|e| e.from_pond == pa && e.to_pond == pb && e.good == food && e.amount >= 18.0));
        let encoded = save::encode(&sim, "test").expect("encode format 21");
        let (_, decoded) = save::decode(&encoded).expect("decode format 21");
        assert_eq!(decoded.fleet.flows.len(), sim.fleet.flows.len());

        let script_text = "seed 7\nsettle designed\nplace Lodge near designed\ndo role Feller +1\ndo role MudDigger +1\nrun 8\ncheck alive\ncheck pop >= 4\ncheck sites >= 1\n";
        let (out, s, _) = script::run_to_state(script_text, &|_| Err("no include".into())).expect("scripted run");
        assert!(out.all_ok(), "script checks failed: {:?}\nlines: {:?}", out.checks, out.lines);
        assert!(out.stats.refused.is_empty(), "script refused: {:?}", out.stats.refused);
        let lodge = s.buildings.buildings.iter().find(|b| b.kind == BuildingKind::home()).map(|b| b.id).expect("scripted lodge");
        let cmd_basin = script::parse_command("basin 10 10 13 13").expect("parse basin");
        let cmd_deep = script::parse_command(&format!("deepen-basin {}", lodge.0)).expect("parse deepen-basin");
        assert_eq!(script::parse_command(&script::to_line(&cmd_basin)), Ok(cmd_basin));
        assert_eq!(script::parse_command(&script::to_line(&cmd_deep)), Ok(cmd_deep));
    }

    #[test]
    fn wolf_water_safety_and_binary_traits() {
        let (mut sim, camp) = settled_fixture();
        sim.step(STEP_DAYS).expect("step");

        let mut s_rng = 12345u32;
        let mut next_u = || {
            s_rng = s_rng.wrapping_mul(1664525).wrapping_add(1013904223);
            (s_rng >> 8) as f32 / (1u32 << 24) as f32
        };
        for _ in 0..40 {
            let g = traits::GeneticTrait::roll(&mut next_u);
            assert!(g.len() <= 2);
            for &t in &g {
                if let Some(op) = t.opposes() { assert!(!g.contains(&op)); }
            }
            let kid = traits::GeneticTrait::inherit(&g, &[traits::GeneticTrait::Keen], &mut next_u);
            assert!(kid.len() <= 2);
            for &t in &kid {
                if let Some(op) = t.opposes() { assert!(!kid.contains(&op)); }
            }
        }

        let mut cand = sim.colony.roll_candidate(true, "Alder".into());
        cand.epithets = vec![traits::Epithet { kind: traits::EpithetKind::Surefoot, word: "the Surefoot".into(), day: 0.0 }];
        assert_eq!(deeds::beaver_full_name(&cand), "Alder the Surefoot");
        assert!(growth::load_ease(&cand) > 0.05);
        cand.epithets.push(traits::Epithet { kind: traits::EpithetKind::Lodgebuilder, word: "the Lodgebuilder".into(), day: 0.0 });
        assert!(growth::steady_ease(&cand) > 0.10);

        let bx = camp.0.clamp(12, sim.world.size - 18);
        let by = camp.1.clamp(12, sim.world.size - 18);
        let puddle = (bx + 2, by + 4);
        let tiny_deep = [(bx + 4, by + 4), (bx + 5, by + 4)];
        let pool: Vec<_> = (0..3).flat_map(|dx| (0..2).map(move |dy| (bx + dx, by + dy))).collect();
        let water_cell = pool[0];
        let land_cell = (bx + 4, by);
        sim.water.dig_basin(&mut sim.height, &pool, 1.4).expect("dig pool");
        sim.water.dig_basin(&mut sim.height, &tiny_deep, 1.4).expect("dig tiny");
        for &(x, y) in pool.iter().chain(&tiny_deep) {
            if let Some(d) = sim.water.depth.get_mut(x, y) { *d = 0.9; }
            if let Some(i) = sim.water.ice.get_mut(x, y) { *i = 0.0; }
        }
        if let Some(d) = sim.water.depth.get_mut(puddle.0, puddle.1) { *d = 0.1; }
        if let Some(i) = sim.water.ice.get_mut(puddle.0, puddle.1) { *i = 0.0; }
        if let Some(d) = sim.water.depth.get_mut(land_cell.0, land_cell.1) { *d = 0.0; }
        sim.step(STEP_DAYS).expect("refresh nav");

        assert!(predators::summon(&mut sim));
        let wolf_pos = (land_cell.0 as f32 + 2.5, land_cell.1 as f32 + 0.5);
        if let Some(w) = sim.predators.wolves.first_mut() {
            w.pos = wolf_pos;
            w.seen = true;
        }
        assert!(predators::is_refuge(&sim, water_cell), "deep connected pool must be refuge");
        assert!(!predators::is_refuge(&sim, puddle), "shallow puddle must not be refuge");
        assert!(!predators::is_refuge(&sim, tiny_deep[0]), "isolated 2-cell deep puddle must not be refuge");
        assert!(!predators::in_view(&sim, water_cell), "water cell must stay eligible near seen wolf");
        assert!(predators::in_view(&sim, land_cell), "land cell near seen wolf must be ineligible");

        let adults: Vec<colony::BeaverId> = sim.colony.beavers.iter().filter(|b| b.can_work()).map(|b| b.id).collect();
        let (water_beaver, land_beaver) = (adults[0], adults[1]);
        {
            let mut ag = sim.agents.by_id.remove(&water_beaver).unwrap();
            ag.cell = water_cell;
            ag.inside = false;
            ag.task = agents::Task::Move { from: None, to: agents::Dest::Store(buildings::BuildingId(0)), good: buildings::Good::food(), haul: false };
            assert!(!predators::flee(&mut sim, &mut ag, STEP_DAYS), "beaver in water must not flee");
            assert!(!sim.agents.fleeing.contains(&water_beaver), "beaver in water must not be marked fleeing");
            assert!(matches!(ag.task, agents::Task::Move { .. }), "beaver in water must keep active task");
            sim.agents.by_id.insert(water_beaver, ag);
        }
        {
            let mut ag = sim.agents.by_id.remove(&land_beaver).unwrap();
            ag.cell = land_cell;
            ag.inside = false;
            ag.task = agents::Task::Idle;
            let fled = predators::flee(&mut sim, &mut ag, STEP_DAYS);
            assert!(fled || sim.agents.fleeing.contains(&land_beaver), "beaver on land seeing wolf should flee");
            if let Some(dest) = ag.path.as_ref().and_then(|p| p.steps.last()).map(|s| s.0) {
                assert!(predators::is_refuge(&sim, dest), "fleeing beaver must target a deep connected refuge, not {dest:?}");
                assert_ne!(dest, puddle);
                assert!(!tiny_deep.contains(&dest));
            }
            sim.agents.by_id.insert(land_beaver, ag);
        }
    }

    #[test]
    fn mender_finishes_near_full_condition_without_fetch_loop() {
        let (mut sim, camp) = settled_fixture();
        let lodge_id = buildings::BuildingId(600);
        let mut lodge = buildings::Building::new(lodge_id, BuildingKind::home(), camp, buildings::Status::Complete);
        lodge.condition = 0.951;
        sim.buildings.buildings.push(lodge);
        sim.maintenance.mending.insert(lodge_id);
        let spot = supply::mend_spot(&sim, lodge_id).expect("spot");
        let (rates, _) = maintenance::mend_rates(sim.buildings.building(lodge_id).unwrap());
        let sticks = Good::of("Sticks");
        let mud = Good::of("Mud");
        let stick_need = supply::missing(&sim, spot, sticks);
        assert!(stick_need > 0.0);
        supply::deposit(&mut sim, spot, sticks, stick_need);
        sim.buildings.buildings.iter_mut().find(|b| b.id == lodge_id).unwrap().condition -= 0.002;
        let have_mud = sim.buildings.stores.stock_of(agents::SUPPLIES, mud);
        sim.buildings.stores.take_from(agents::SUPPLIES, mud, have_mud);
        let _ = sim.buildings.stores.put_at(agents::SUPPLIES, sticks, 50.0);
        let mender = sim.colony.beavers.iter().find(|b| b.can_work()).unwrap().id;
        sim.agents.by_id.get_mut(&mender).unwrap().assignment = Some(agents::Assignment::Mend(Some(lodge_id)));
        sim.agents.by_id.get_mut(&mender).unwrap().task = agents::Task::Idle;
        for _ in 0..10 { sim.step(1.0 / 96.0).unwrap(); }
        assert!(!matches!(sim.agents.get(mender).unwrap().task, agents::Task::Move { good, .. } if good == sticks));

        for &(g, a) in &rates {
            let need = supply::missing(&sim, spot, g);
            if g == mud { assert!(need > a * (1.0 - 0.951), "needs headroom above current damage"); }
            supply::deposit(&mut sim, spot, g, need);
            sim.buildings.buildings.iter_mut().find(|b| b.id == lodge_id).unwrap().condition -= 0.003;
        }
        assert!(maintenance::mend_ready(&sim, lodge_id));
        assert!(maintenance::mend(&mut sim, lodge_id, 5.0));
        let b = sim.buildings.building(lodge_id).unwrap();
        assert_eq!(b.condition, 1.0);
        assert_eq!(sim.maintenance.repairs_completed, 1);
        assert!(!sim.maintenance.mending.contains(&lodge_id));
    }

    #[test]
    fn gate_finishes_after_partial_material_work() {
        let (mut sim, camp) = settled_fixture();
        let bid = buildings::BuildingId(700);
        let cell = camp;
        let pond = dams::Pond { level: 1.0, full_level: 1.0, bottom: 0.0, area: 1, volume: 1.0, max_depth: 1.0, inflow: 0.0, outflow: 0.0, days_to_full: 0.0, spill: dams::Spill::None, flooded: vec![cell] };
        let mut dam = dams::Dam::for_test(cell, pond);
        dam.gates.push(gates::Gate::new(cell, 0.0, 1.0));
        let mut b = buildings::Building::new(bid, BuildingKind::dam(), cell, buildings::Status::Complete);
        b.dam = Some(Box::new(dam));
        sim.buildings.buildings.push(b);
        let spot = supply::Spot { building: bid, cell };
        let (mats, _) = gates::cost(gates::Piece::Build);
        for &(g, a) in mats {
            supply::deposit(&mut sim, spot, g, a - 0.02);
        }
        assert!(gates::work(&mut sim, bid, cell, 1.0).unwrap().is_none());
        for &(g, _) in mats {
            supply::deposit(&mut sim, spot, g, 0.05);
        }
        let g = gates::gate_of(&sim, bid, cell).unwrap();
        assert!(gates::visit_ready(&sim, bid, &g));
        assert_eq!(gates::work(&mut sim, bid, cell, 0.01).unwrap(), Some(gates::Piece::Build));
        assert!(gates::gate_of(&sim, bid, cell).unwrap().built);
    }

    #[test]
    fn non_solid_resource_removal_keeps_nav_revision() {
        let (mut sim, camp) = settled_fixture();
        sim.resources.rebuild_index();
        let rev0 = sim.resources.nav_revision();
        let pid = sim.resources.add(resources::ResourceKind::food_plant(false), camp, 4.0);
        assert_eq!(sim.resources.nav_revision(), rev0);
        assert!(sim.resources.get(pid).is_some());
        sim.resources.keep(|r| r.id != pid);
        assert_eq!(sim.resources.nav_revision(), rev0);
        assert!(sim.resources.get(pid).is_none());
        let tid = sim.resources.add_tree(camp, forestry::MATURE_AGE, trees::Tree::all().next().unwrap());
        let rev1 = sim.resources.nav_revision();
        assert_ne!(rev1, rev0);
        sim.resources.keep(|r| r.id != tid);
        assert_ne!(sim.resources.nav_revision(), rev1);
    }

    #[test]
    fn problems_returns_full_list_above_cap() {
        assert_eq!(hud::MAX_PROBLEMS, 6);
        let (mut sim, camp) = settled_fixture();
        for i in 0..8u64 {
            let id = buildings::BuildingId(800 + i);
            let pos = (camp.0.saturating_sub(4) + (i as usize % 4) * 2, camp.1.saturating_sub(4) + (i as usize / 4) * 2);
            let mut b = buildings::Building::new(id, BuildingKind::dam(), pos, buildings::Status::Complete);
            let mut d = dams::Dam::for_test(pos, dams::Pond {
                level: 1.0, full_level: 1.0, bottom: 0.0, area: 1, volume: 1.0, max_depth: 1.0,
                inflow: 0.0, outflow: 0.0, days_to_full: 0.0, spill: dams::Spill::Gate(pos), flooded: Vec::new(),
            });
            d.history.push_back(dams::DamDay { level: 1.0, ..Default::default() });
            d.history.push_back(dams::DamDay { level: 0.5, ..Default::default() });
            b.dam = Some(Box::new(d));
            sim.buildings.buildings.push(b);
        }
        let probs = hud::problems(&sim);
        assert!(probs.len() > hud::MAX_PROBLEMS);
        assert!(probs.windows(2).all(|w| w[0].severity <= w[1].severity));
    }

    #[test]
    fn beaver_free_ecology_moisture_climate_and_turnover() {
        let (mut sim, _) = starts::new_game(1).expect("fixture start");
        assert!(!sim.colony.is_founded());
        for _ in 0..8 {
            sim.step(0.5).unwrap();
        }
        assert!(!sim.wildlife.animals.is_empty());
        assert!(sim.resources.items().iter().any(|r| r.kind.is_tree() && r.stage() == Some(forestry::TreeStage::Seedling)));
        assert!(sim.resources.items().iter().filter(|r| r.kind.is_food_plant()).all(|r| r.plant.is_some()));

        let n = sim.world.size;
        let dry = (2..n - 2)
            .flat_map(|y| (2..n - 2).map(move |x| (x, y)))
            .find(|&c| forestry::moisture_at(&sim, c) < resources::WET_MOISTURE - 0.1
                && sim.water.depth.get(c.0, c.1).copied().unwrap_or(0.0) < buildings::WET_DEPTH
                && sim.forestry.vegetation.get(c.0, c.1).copied().unwrap_or(1.0) == 0.0)
            .expect("dry open cell");
        let meadow = plants::Plant::all().find(|p| p.spec().habitat == plants::Habitat::Meadow).expect("meadow plant");
        let before_m = forestry::moisture_at(&sim, dry);
        let before_g = forestry::ground_growth(&sim, dry);
        assert!(!wetland::suits(&sim, meadow, dry));
        let next = (dry.0 + 1, dry.1);
        *sim.water.depth.get_mut(next.0, next.1).unwrap() = 0.5;
        forestry::refresh_moisture(&mut sim);
        assert!(forestry::moisture_at(&sim, dry) > before_m);
        assert!(forestry::ground_growth(&sim, dry) > before_g);
        assert!(wetland::suits(&sim, meadow, dry));

        let pid = sim.resources.add(resources::ResourceKind::food_plant(false), dry, 5.0);
        sim.resources.get_mut(pid).unwrap().plant = Some(meadow);
        *sim.water.depth.get_mut(dry.0, dry.1).unwrap() = 1.5;
        *sim.forestry.flood_days.get_mut(dry.0, dry.1).unwrap() = wetland::PLANT_DROWN_DAYS - 1.0;
        wetland::step(&mut sim, 10);
        assert!(sim.resources.get(pid).is_some());
        *sim.forestry.flood_days.get_mut(dry.0, dry.1).unwrap() = wetland::PLANT_DROWN_DAYS;
        wetland::step(&mut sim, 11);
        assert!(sim.resources.get(pid).is_none());

        let uid = sim.resources.add(resources::ResourceKind::food_plant(false), dry, 0.2);
        sim.resources.get_mut(uid).unwrap().wet = false;
        sim.resources.step(60.0, 1.0, &fields::Fields::default()).unwrap();
        assert!(sim.resources.get(uid).is_none());

        let infos = maps::infos();
        let voy = infos.iter().find(|m| m.id == "voyageurs").unwrap().seed();
        let bav = infos.iter().find(|m| m.id == "bavarian").unwrap().seed();
        let (sv, sb) = (weather::Sky::for_seed(voy), weather::Sky::for_seed(bav));
        assert!(sv.vegetation_growth(100.0) > 0.9 && sb.vegetation_growth(100.0) > 0.9);
        assert_eq!(sv.vegetation_growth(280.0), 0.0);
        assert_eq!(sb.vegetation_growth(280.0), 0.0);
        assert!((0..360).any(|d| (sb.vegetation_growth(d as f64) - sv.vegetation_growth(d as f64)).abs() > 0.1));
    }

    #[test]
    fn clearcut_chunk_reestablishes_trees_and_plants_without_beavers() {
        let (mut sim, camp) = starts::new_game(1).expect("fixture start");
        let n = sim.world.size;
        let (cx, cy) = (camp.0.clamp(24, n - 24), camp.1.clamp(24, n - 24));
        let in_box = |c: water::Cell| c.0 >= cx - 20 && c.0 < cx + 20 && c.1 >= cy - 20 && c.1 < cy + 20;
        let before_t = sim.resources.items().iter().filter(|r| r.kind.is_tree() && in_box(r.cell)).count();
        let before_p = sim.resources.items().iter().filter(|r| r.kind.is_food_plant() && in_box(r.cell)).count();
        assert!(before_t > 10 && before_p > 10);
        sim.resources.keep(|r| !((r.kind.is_tree() || r.kind.is_food_plant()) && in_box(r.cell)));
        forestry::init(&mut sim);
        assert_eq!(sim.resources.items().iter().filter(|r| (r.kind.is_tree() || r.kind.is_food_plant()) && in_box(r.cell)).count(), 0);
        for _ in 0..720 {
            sim.time_days += 1.0;
            let day = sim.time_days.floor() as u64;
            let g = sim.water.sky.vegetation_growth(sim.time_days - 0.5);
            sim.resources.step(1.0, g, &fields::Fields::default()).unwrap();
            forestry::step(&mut sim, 1.0);
            wetland::step(&mut sim, day);
        }
        let after_t = sim.resources.items().iter().filter(|r| r.kind.is_tree() && in_box(r.cell)).count();
        let after_p = sim.resources.items().iter().filter(|r| r.kind.is_food_plant() && in_box(r.cell)).count();
        assert!(after_t >= 5, "expected cleared chunk trees to re-establish, got {after_t}");
        assert!(after_p >= 10, "expected cleared chunk plants to re-establish, got {after_p}");
    }

    #[test]
    fn seedbed_fields_planter_irrigation_loam_and_weeding() {
        assert!(Good::all().all(|g| g.key() != "Seedlings"));
        let (mut sim, camp) = settled_fixture();
        sim.time_days = 100.0;
        sim.step(STEP_DAYS).expect("step");

        let sb_kind = BuildingKind::all().find(|k| k.is_seedbed()).expect("Seedbed kind");
        assert!(sb_kind.spec().slots.is_empty(), "seedbed should have no worker slots");
        let planter_role = jobs::Job::with_duty(content::Duty::Farm);
        assert!(jobs::role_add_check_pond(&sim, None, planter_role).is_err(), "planter should require a seedbed");
        let sb_id = buildings::BuildingId(901);
        let sb_pos = (camp.0.saturating_sub(2), camp.1.saturating_sub(2));
        sim.buildings.buildings.push(buildings::Building::new(sb_id, sb_kind, sb_pos, buildings::Status::Complete));
        sim.work.add_site(sb_id, sb_kind, &[], 0.0).expect("site");
        sim.work.finish_site(sb_id, &sb_kind.spec().slots, None).expect("finish");
        let stick_kind = BuildingKind::of("StickPile");
        let store_id = buildings::BuildingId(902);
        sim.buildings.buildings.push(buildings::Building::new(store_id, stick_kind, (sb_pos.0 + 4, sb_pos.1), buildings::Status::Complete));
        sim.buildings.step(buildings::Terrain { depth: &sim.water.depth });
        let mud = Good::of("Mud");
        sim.buildings.stores.put_at(store_id, mud, 20.0).expect("mud stock");

        let sp_tree = trees::Tree::all().next().expect("tree");
        let species = fields::Species::Tree(sp_tree);
        let mut dry_patch = None;
        'outer: for y in camp.1.saturating_sub(14)..(camp.1 + 14).min(sim.world.size - 4) {
            for x in camp.0.saturating_sub(14)..(camp.0 + 14).min(sim.world.size - 4) {
                let cells = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)];
                if cells.iter().all(|&c| fields::cell_fit(&sim, sb_id, species, c) != fields::CellFit::Invalid) {
                    dry_patch = Some(cells);
                    break 'outer;
                }
            }
        }
        let patch = dry_patch.expect("4-cell dry patch near seedbed");
        sim.resources.keep(|r| !patch.contains(&r.cell));

        assert!(sim.apply(Command::PlaceField { seedbed: sb_id, species, cells: patch[..2].to_vec() }).is_err());
        let place_cmd = Command::PlaceField { seedbed: sb_id, species, cells: patch.to_vec() };
        let line = script::to_line(&place_cmd);
        assert_eq!(script::parse_command(&line).expect("parse field"), place_cmd);
        sim.apply(place_cmd).expect("place field");
        let fid = sim.fields.items.last().expect("field created").id;

        let wild_cell = (patch[0].0.saturating_sub(2), patch[0].1);
        sim.resources.keep(|r| r.cell != wild_cell && !(r.kind.is_tree() && r.species == Some(sp_tree) && r.stage() == Some(forestry::TreeStage::Seedling)));
        let wild_id = sim.resources.add_tree(wild_cell, 10.0, sp_tree);
        let weed_plant = plants::Plant::all().find(|p| !p.aquatic()).expect("land plant");
        let weed_id = wetland::add_sprout(&mut sim, patch[3], weed_plant);

        assert!(sim.apply(Command::StaffBuilding { building: sb_id, delta: 1 }).is_err());
        sim.apply(Command::AdjustRole { pond: ponds::PondId::HOME, role: planter_role, delta: 3 }).expect("assign slotless planters");
        let planters: Vec<_> = sim.colony.beavers.iter().filter(|b| jobs::role_of(&sim, b.id) == Some(planter_role)).map(|b| b.id).collect();
        assert_eq!(planters.len(), 3, "planter should allow arbitrary count with one seedbed");
        sim.apply(Command::AdjustRole { pond: ponds::PondId::HOME, role: planter_role, delta: -2 }).expect("free extra planters");
        let planter = sim.colony.beavers.iter().find(|b| jobs::role_of(&sim, b.id) == Some(planter_role)).map(|b| b.id).expect("planter");
        if let Some(ag) = sim.agents.by_id.get_mut(&planter) {
            ag.cell = patch[0];
        }
        let mud_before = sim.buildings.stores.amount(mud);
        for _ in 0..600 {
            sim.step(STEP_DAYS).expect("sim step");
            if sim.resources.get(wild_id).is_none()
                && sim.resources.get(weed_id).is_none()
                && fields::planted_count(&sim, sim.fields.get(fid).unwrap()) >= 1
            {
                break;
            }
        }
        assert!(sim.resources.get(wild_id).is_none(), "planter should dig real wild seedling");
        assert!(sim.resources.get(weed_id).is_none(), "planter should weed wrong-species intruder");
        assert!(fields::planted_count(&sim, sim.fields.get(fid).unwrap()) >= 1, "planter should plant field");
        assert!(sim.fields.get(fid).unwrap().avg_loam() > 0.0, "planter should enrich soil with mud");
        assert!(sim.buildings.stores.amount(mud) < mud_before, "colony mud should be spent for mixed soil");

        let canal_cell = (patch[0].0.saturating_sub(1), patch[0].1);
        *sim.water.depth.get_mut(canal_cell.0, canal_cell.1).unwrap() = 0.4;
        fields::step(&mut sim, 0.0, true);
        let f = sim.fields.get(fid).unwrap();
        assert!(f.irrigated, "water touching field perimeter must irrigate it");
        let gb = fields::growth_breakdown(&sim, f);
        assert!(gb.total > fields::IRRIGATED_GROWTH, "irrigated + loam + tended boost should exceed base irrigation");

        let rm_cmd = Command::RemoveField { field: fid };
        assert_eq!(script::parse_command(&script::to_line(&rm_cmd)).expect("parse remove"), rm_cmd);
        let planted_before = patch.iter().filter(|&&c| sim.resources.at(c).any(|r| species.matches_resource(r))).count();
        sim.apply(rm_cmd).expect("remove field");
        assert!(sim.fields.get(fid).is_none());
        let planted_after = patch.iter().filter(|&&c| sim.resources.at(c).any(|r| species.matches_resource(r))).count();
        assert_eq!(planted_after, planted_before, "removing a field must leave planted trees standing");
    }

    #[test]
    fn gatherers_prioritize_ground_piles_and_winter_jobs_rest() {
        let (mut sim, camp) = settled_fixture();
        sim.time_days = 100.0;
        let lodge_id = buildings::BuildingId(950);
        sim.buildings.buildings.push(buildings::Building::new(lodge_id, BuildingKind::home(), camp, buildings::Status::Complete));
        let store_id = buildings::BuildingId(951);
        let store_pos = (camp.0 + 4, camp.1);
        sim.buildings.buildings.push(buildings::Building::new(store_id, BuildingKind::of("StickPile"), store_pos, buildings::Status::Complete));
        sim.buildings.step(buildings::Terrain { depth: &sim.water.depth });
        sim.colony.house_homeless(&sim.buildings.buildings);
        sim.step(STEP_DAYS).expect("step");

        let sticks = Good::of("Sticks");
        let pile_cell = (camp.0 + 2, camp.1);
        sim.work.piles.drop_load(pile_cell, sticks, 8.0, sim.time_days, false);
        let feller_id = sim.colony.beavers.iter().find(|b| b.can_work()).unwrap().id;
        let area = agents::lodge_area(&sim, feller_id).unwrap();
        let tree_id = sim.resources.items().iter().find(|r| r.kind.is_tree() && forestry::cuttable(r, forestry::MATURE_AGE) && area.contains(r.cell)).map(|r| r.id);
        sim.agents.assign(feller_id, Some(agents::Assignment::Area(resources::ResourceKind::tree(), area)));
        if let Some(ag) = sim.agents.by_id.get_mut(&feller_id) {
            ag.cell = (camp.0 + 1, camp.1);
            ag.source = tree_id;
        }
        sim.step(STEP_DAYS).expect("feller pick pile");
        let task = &sim.agents.get(feller_id).unwrap().task;
        assert!(matches!(task, agents::Task::Move { from: Some(agents::Source::Pile(_)), to: agents::Dest::Store(_), good, haul: false } if *good == sticks), "feller should prioritize sticks on ground, got {task:?}");

        let mut frozen_day = 250.0;
        while !sim.water.sky.at(frozen_day).ground_frozen() && frozen_day < 360.0 {
            frozen_day += 1.0;
        }
        assert!(sim.water.sky.at(frozen_day).ground_frozen());
        sim.time_days = frozen_day;
        sim.colony.time_days = frozen_day;
        let digger_id = sim.colony.beavers.iter().filter(|b| b.can_work()).nth(1).unwrap().id;
        sim.agents.assign(digger_id, Some(agents::Assignment::Area(resources::ResourceKind::of("MudBank"), area)));
        let dock_a = buildings::BuildingId(952);
        let dock_b = buildings::BuildingId(953);
        let rafter_id = sim.colony.beavers.iter().filter(|b| b.can_work()).nth(2).unwrap().id;
        let dock_kind = BuildingKind::of("RaftLanding");
        sim.buildings.buildings.push(buildings::Building::new(dock_a, dock_kind, (camp.0, camp.1 + 4), buildings::Status::Complete));
        sim.buildings.buildings.push(buildings::Building::new(dock_b, dock_kind, (camp.0 + 10, camp.1 + 4), buildings::Status::Complete));
        sim.work.add_complete(sim.buildings.building(dock_a).unwrap()).unwrap();
        sim.work.add_complete(sim.buildings.building(dock_b).unwrap()).unwrap();
        sim.buildings.step(buildings::Terrain { depth: &sim.water.depth });
        sim.buildings.stores.put_at(dock_a, sticks, 60.0).unwrap();
        jobs::place_by_hand(&mut sim, dock_a, 0, rafter_id).unwrap();
        for _ in 0..8 {
            sim.step(STEP_DAYS).expect("winter step");
        }
        assert!(matches!(sim.agents.get(digger_id).unwrap().task, agents::Task::Rest | agents::Task::Idle));
        assert!(matches!(sim.agents.get(rafter_id).unwrap().task, agents::Task::Rest | agents::Task::Idle));
    }

    #[test]
    fn wild_count_respects_fog_and_planter_requires_seedbed_stock() {
        let (mut sim, camp) = settled_fixture();
        sim.time_days = 100.0;
        sim.step(STEP_DAYS).expect("step");

        let sp_tree = trees::Tree::all().next().unwrap();
        let species = fields::Species::Tree(sp_tree);
        let unseen = (0..sim.world.size)
            .flat_map(|y| (0..sim.world.size).map(move |x| (x, y)))
            .find(|&c| !sim.fog.explored(c))
            .expect("unexplored cell");
        let before = fields::wild_count(&sim, species);
        sim.resources.add_tree(unseen, 10.0, sp_tree);
        assert_eq!(fields::wild_count(&sim, species), before, "unexplored seedlings must not leak into wild_count");
        sim.fog.reveal((unseen.0 as f32 + 0.5, unseen.1 as f32 + 0.5), 2.0);
        assert_eq!(fields::wild_count(&sim, species), before + 1);

        let sb_kind = BuildingKind::all().find(|k| k.is_seedbed()).unwrap();
        let sb_id = buildings::BuildingId(960);
        let sb_pos = (camp.0.saturating_sub(2), camp.1.saturating_sub(2));
        sim.buildings.buildings.push(buildings::Building::new(sb_id, sb_kind, sb_pos, buildings::Status::Complete));
        sim.work.add_complete(sim.buildings.building(sb_id).unwrap()).unwrap();
        let mut patch = None;
        'outer: for y in camp.1.saturating_sub(14)..(camp.1 + 14).min(sim.world.size - 4) {
            for x in camp.0.saturating_sub(14)..(camp.0 + 14).min(sim.world.size - 4) {
                let cells = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)];
                if cells.iter().all(|&c| fields::cell_fit(&sim, sb_id, species, c) != fields::CellFit::Invalid) {
                    patch = Some(cells);
                    break 'outer;
                }
            }
        }
        let patch = patch.expect("field patch");
        sim.resources.keep(|r| !patch.contains(&r.cell) && !(r.kind.is_tree() && r.species == Some(sp_tree) && r.stage() == Some(forestry::TreeStage::Seedling)));
        assert_eq!(fields::check_box(&sim, species, patch[0], patch[0]), Err("Too small"));
        assert_eq!(fields::check_box(&sim, species, patch[0], patch[3]).map(|(sb, cs)| (sb, cs.len())), Ok((sb_id, 4)));
        sim.apply(Command::PlaceField { seedbed: sb_id, species, cells: patch.to_vec() }).unwrap();
        let fid = sim.fields.items.last().unwrap().id;
        assert_eq!(sim.fields.seedbed_species(sb_id), vec![(species, 0)]);

        let planter_role = jobs::Job::with_duty(content::Duty::Farm);
        sim.apply(Command::AdjustRole { pond: ponds::PondId::HOME, role: planter_role, delta: 1 }).unwrap();
        let planter = sim.colony.beavers.iter().find(|b| jobs::role_of(&sim, b.id) == Some(planter_role)).map(|b| b.id).unwrap();
        for _ in 0..16 {
            sim.step(STEP_DAYS).expect("step no stock");
            assert!(!matches!(sim.agents.get(planter).unwrap().task, agents::Task::Farm { job: agents::FarmJob::Plant { .. }, .. }));
        }
        assert_eq!(fields::planted_count(&sim, sim.fields.get(fid).unwrap()), 0);

        sim.fields.add_stock(sb_id, species, 1);
        assert_eq!(sim.fields.seedbed_species(sb_id), vec![(species, 1)]);
        if let Some(ag) = sim.agents.by_id.get_mut(&planter) {
            ag.cell = patch[0];
            ag.next_work_probe = 0.0;
        }
        let mut saw_fetch = false;
        for _ in 0..400 {
            sim.step(STEP_DAYS).expect("step with stock");
            if matches!(sim.agents.get(planter).unwrap().task, agents::Task::Farm { job: agents::FarmJob::Plant { from: Some(src), .. }, .. } if src == sb_id) {
                saw_fetch = true;
            }
            if fields::planted_count(&sim, sim.fields.get(fid).unwrap()) >= 1 {
                break;
            }
        }
        assert!(saw_fetch, "planter must fetch seedling from in-range seedbed before planting");
        assert_eq!(fields::planted_count(&sim, sim.fields.get(fid).unwrap()), 1);
        assert_eq!(sim.fields.stock(sb_id, species), 0);
        let planted = patch.iter().copied().find_map(|c| sim.resources.at(c).find(|r| species.matches_resource(r))).expect("planted tree");
        assert_eq!(planted.stage(), Some(forestry::TreeStage::Seedling));
        assert!(planted.age_days < 5.0);
        assert!(fields::cell_breakdown(&sim, planted.cell, species).is_some_and(|(id, gb)| id == fid && gb.total > 0.0));

        sim.predators.wolves.clear();
        let mut wild_spots: Vec<_> = (camp.1.saturating_sub(10)..(camp.1 + 10).min(sim.world.size))
            .flat_map(|y| (camp.0.saturating_sub(10)..(camp.0 + 10).min(sim.world.size)).map(move |x| (x, y)))
            .filter(|&c| fields::cell_fit(&sim, sb_id, species, c) != fields::CellFit::Invalid && sim.resources.at(c).next().is_none() && sim.nav.may_reach_beside(patch[0], c))
            .collect();
        wild_spots.sort_by_key(|c| c.0.abs_diff(sb_pos.0) + c.1.abs_diff(sb_pos.1));
        wild_spots.truncate(2);
        assert_eq!(wild_spots.len(), 2);
        for &c in &wild_spots {
            sim.resources.add_tree(c, 10.0, sp_tree);
        }
        let mut peak_stock = 0u16;
        for _ in 0..800 {
            sim.predators.wolves.clear();
            sim.step(STEP_DAYS).expect("step gather before plant");
            peak_stock = peak_stock.max(sim.fields.stock(sb_id, species));
            if peak_stock >= 2 { break; }
        }
        assert!(peak_stock >= 2, "planter should stock seedbed before planting");
    }

    #[test]
    fn diagonal_dam_detects_pond_and_recovers_on_load() {
        let (mut sim, _camp) = starts::new_game_on_map("voyageurs_twin").expect("map");
        sim.apply(Command::Settle { cell: (54, 291) }).expect("settle");
        let cells = vec![(58, 261), (58, 262), (59, 263), (59, 264)];
        let preview = dam_preview::preview(&sim, &cells, 0.9).expect("preview");
        assert!(!preview.flooded.is_empty());

        let dam_id = dams::place(&mut sim, &cells).expect("place dam");
        assert_eq!(dams::dam(&sim, dam_id).unwrap().downstream, (1, 0));
        let pairs: Vec<_> = dams::dam(&sim, dam_id).unwrap().cells.iter().map(|c| (c.cell, c.target)).collect();
        sim.water.raise_dam(&pairs).expect("raise");
        for _ in 0..100 {
            sim.step(STEP_DAYS).expect("step");
        }
        let pond = dams::dam(&sim, dam_id).unwrap().pond.as_ref().expect("dam pond");
        assert!(pond.area > 50);
        let listed = ponds::list(&sim);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, ponds::PondId::of_dam(dam_id));

        {
            let d = sim.buildings.buildings.iter_mut().find(|b| b.id == dam_id).unwrap().dam.as_deref_mut().unwrap();
            d.downstream = (-1, 0);
            d.pond = None;
        }
        let bytes = save::encode(&sim, "voyageurs_twin").expect("encode");
        let (_, loaded) = save::decode(&bytes).expect("decode");
        let ld = dams::dam(&loaded, dam_id).unwrap();
        assert_eq!(ld.downstream, (1, 0));
        assert!(ld.pond.is_some());
        assert_eq!(ponds::list(&loaded).len(), 1);
    }

    #[test]
    fn field_harvest_maturity_planter_loam_canal_linking_raft_depth_and_unique_pond_names() {
        let (mut sim, camp) = settled_fixture();
        sim.time_days = 100.0;
        let sb_kind = BuildingKind::all().find(|k| k.is_seedbed()).unwrap();
        let sb_id = buildings::BuildingId(970);
        let store_id = buildings::BuildingId(971);
        let sb_pos = (camp.0.saturating_sub(2), camp.1.saturating_sub(2));
        sim.buildings.buildings.push(buildings::Building::new(sb_id, sb_kind, sb_pos, buildings::Status::Complete));
        sim.buildings.buildings.push(buildings::Building::new(store_id, BuildingKind::of("StickPile"), (sb_pos.0 + 4, sb_pos.1), buildings::Status::Complete));
        sim.work.add_complete(sim.buildings.building(sb_id).unwrap()).unwrap();
        sim.buildings.step(buildings::Terrain { depth: &sim.water.depth });
        let mud = Good::of("Mud");
        sim.buildings.stores.put_at(store_id, mud, 60.0).unwrap();
        sim.step(STEP_DAYS).unwrap();

        let sp_tree = trees::Tree::all().next().unwrap();
        let sp_plant = plants::Plant::all().find(|p| !p.aquatic()).unwrap();
        let mut patches = Vec::new();
        for y in (camp.1.saturating_sub(14)..(camp.1 + 14).min(sim.world.size - 4)).step_by(3) {
            for x in (camp.0.saturating_sub(14)..(camp.0 + 14).min(sim.world.size - 4)).step_by(3) {
                let cells = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)];
                if cells.iter().all(|&c| fields::cell_fit(&sim, sb_id, fields::Species::Tree(sp_tree), c) != fields::CellFit::Invalid) {
                    patches.push(cells);
                    if patches.len() == 2 { break; }
                }
            }
            if patches.len() == 2 { break; }
        }
        assert_eq!(patches.len(), 2);
        sim.resources.keep(|r| !patches[0].contains(&r.cell) && !patches[1].contains(&r.cell));

        sim.apply(Command::PlaceField { seedbed: sb_id, species: fields::Species::Tree(sp_tree), cells: patches[0].to_vec() }).unwrap();
        let tfid = sim.fields.items.last().unwrap().id;
        sim.apply(Command::PlaceField { seedbed: sb_id, species: fields::Species::Plant(sp_plant), cells: patches[1].to_vec() }).unwrap();
        let pfid = sim.fields.items.last().unwrap().id;

        let t_young = sim.resources.add_tree(patches[0][0], forestry::YOUNG_AGE + 10.0, sp_tree);
        let t_mature = sim.resources.add_tree(patches[0][1], forestry::MATURE_AGE + 10.0, sp_tree);
        let t_old = sim.resources.add_tree(patches[0][2], forestry::OLD_AGE + 10.0, sp_tree);
        assert!(!sim.fields.allows_gather(sim.resources.get(t_young).unwrap(), false));
        assert!(sim.fields.allows_gather(sim.resources.get(t_mature).unwrap(), false));

        let cmd = Command::SetFieldHarvest { field: tfid, harvest: fields::HarvestAt::Early };
        assert_eq!(script::parse_command(&script::to_line(&cmd)).unwrap(), cmd);
        sim.apply(cmd).unwrap();
        assert!(sim.fields.allows_gather(sim.resources.get(t_young).unwrap(), false));
        sim.apply(Command::SetFieldHarvest { field: tfid, harvest: fields::HarvestAt::Full }).unwrap();
        assert!(!sim.fields.allows_gather(sim.resources.get(t_mature).unwrap(), false));
        assert!(sim.fields.allows_gather(sim.resources.get(t_old).unwrap(), false));
        sim.apply(Command::SetFieldHarvest { field: tfid, harvest: fields::HarvestAt::Never }).unwrap();
        assert!(!sim.fields.allows_gather(sim.resources.get(t_old).unwrap(), false));

        let pid = wetland::add_sprout(&mut sim, patches[1][0], sp_plant);
        {
            let r = sim.resources.get_mut(pid).unwrap();
            r.seedling = false;
            r.amount = 0.6 * r.max_amount;
        }
        assert!(!sim.fields.allows_gather(sim.resources.get(pid).unwrap(), false));
        assert!(sim.fields.allows_gather(sim.resources.get(pid).unwrap(), true));
        sim.apply(Command::SetFieldHarvest { field: pfid, harvest: fields::HarvestAt::Early }).unwrap();
        assert!(sim.fields.allows_gather(sim.resources.get(pid).unwrap(), false));
        sim.apply(Command::SetFieldHarvest { field: pfid, harvest: fields::HarvestAt::Never }).unwrap();
        assert!(!sim.fields.allows_gather(sim.resources.get(pid).unwrap(), true));

        sim.fields.add_stock(sb_id, fields::Species::Tree(sp_tree), 1);
        let planter_role = jobs::Job::with_duty(content::Duty::Farm);
        sim.apply(Command::AdjustRole { pond: ponds::PondId::HOME, role: planter_role, delta: 1 }).unwrap();
        let planter = sim.colony.beavers.iter().find(|b| jobs::role_of(&sim, b.id) == Some(planter_role)).map(|b| b.id).unwrap();
        if let Some(ag) = sim.agents.by_id.get_mut(&planter) { ag.cell = patches[0][0]; }
        for _ in 0..2000 {
            sim.predators.wolves.clear();
            sim.step(STEP_DAYS).unwrap();
            let f = sim.fields.get(tfid).unwrap();
            if f.tended >= 0.8 && f.cells.iter().filter(|c| c.loam >= 0.7).count() >= 3 {
                break;
            }
        }
        let f = sim.fields.get(tfid).unwrap();
        assert!(f.tended >= 0.75, "planter should tend field promptly, got {}", f.tended);
        let loamed = f.cells.iter().filter(|c| c.loam >= 0.7).count();
        assert!(loamed >= 3, "planter should enrich multiple cells without mud-load jam, got {loamed}");

        let n = sim.world.size;
        let (cx, cy) = (camp.0.clamp(12, n - 12), camp.1.clamp(12, n - 12));
        for y in cy - 4..=cy + 4 {
            for x in cx - 4..=cx + 8 {
                *sim.height.get_mut(x, y).unwrap() = 10.0;
                *sim.water.depth.get_mut(x, y).unwrap() = 0.0;
                *sim.world.river.get_mut(x, y).unwrap() = false;
                *sim.world.lake.get_mut(x, y).unwrap() = false;
                sim.fog.reveal((x as f32 + 0.5, y as f32 + 0.5), 3.0);
            }
        }
        *sim.height.get_mut(cx - 2, cy).unwrap() = 9.0;
        *sim.water.depth.get_mut(cx - 2, cy).unwrap() = 1.0;
        *sim.height.get_mut(cx - 2, cy + 3).unwrap() = 9.0;
        *sim.water.depth.get_mut(cx - 2, cy + 3).unwrap() = 1.0;
        sim.work.supplies = None;
        sim.resources.boulders.retain(|b| b.cell.0.abs_diff(cx) > 8 || b.cell.1.abs_diff(cy) > 6);
        sim.buildings.buildings.retain(|b| b.cells().all(|c| c.0.abs_diff(cx) > 6 || c.1.abs_diff(cy) > 5));

        let c1 = canals::place(&mut sim, &[(cx - 2, cy), (cx - 1, cy), (cx, cy), (cx + 1, cy)]).expect("canal 1");
        let c2 = canals::place(&mut sim, &[(cx - 2, cy + 3), (cx - 1, cy + 3), (cx, cy + 3), (cx + 1, cy + 3)]).expect("canal 2");
        let link = canals::place(&mut sim, &[(cx, cy), (cx, cy + 1), (cx, cy + 2), (cx, cy + 3)]).expect("link two canals");
        let lk = canals::canal(&sim, link).unwrap();
        assert!(lk.through);
        assert_eq!(lk.cells.len(), 2);
        assert!(lk.cells.iter().all(|c| c.cell == (cx, cy + 1) || c.cell == (cx, cy + 2)));
        assert_ne!(c1, c2);

        let c1_cells: Vec<_> = canals::canal(&sim, c1).unwrap().cells.iter().map(|c| c.cell).collect();
        for c in &mut canals::canal_mut(&mut sim, c1).unwrap().cells {
            c.target = 9.9;
            c.done = true;
        }
        for c in c1_cells {
            *sim.height.get_mut(c.0, c.1).unwrap() = 9.9;
            *sim.water.depth.get_mut(c.0, c.1).unwrap() = 0.08;
        }
        let grow_cmd = Command::GrowCanal { canal: c1, growth: CanalGrowth::Raftable, cells: Vec::new() };
        assert_eq!(script::parse_command(&script::to_line(&grow_cmd)).unwrap(), grow_cmd);
        sim.apply(grow_cmd).expect("deepen until raftable");
        assert!(canals::canal(&sim, c1).unwrap().cells.iter().all(|c| c.target <= 9.65 + 1e-3 && !c.done));
        assert!(canals::plan_growth(&sim, c1, CanalGrowth::Raftable, &[]).is_err());

        let d1 = buildings::BuildingId(980);
        let d2 = buildings::BuildingId(981);
        sim.buildings.buildings.push(buildings::Building::new(d1, BuildingKind::dam(), (cx, cy), buildings::Status::Complete));
        sim.buildings.buildings.push(buildings::Building::new(d2, BuildingKind::dam(), (cx + 1, cy), buildings::Status::Complete));
        sim.names.ponds.push(names::Pond { dam: Some(d1), name: "Canary Creek".into(), cells: vec![(cx, cy)] });
        sim.names.ponds.push(names::Pond { dam: Some(d2), name: "Canary Creek".into(), cells: vec![(cx + 1, cy)] });
        names::step(&mut sim);
        let n1 = names::pond_name(&sim, d1).unwrap();
        let n2 = names::pond_name(&sim, d2).unwrap();
        assert_ne!(n1, n2, "standing ponds must never share a name");
    }

    #[test]
    fn canal_gate_avoids_shore_bypass_and_seals_on_load() {
        let (mut sim, _) = settled_fixture();
        sim.sandbox = true;
        sim.work.supplies = None;
        sim.buildings.buildings.clear();
        sim.resources.boulders.clear();
        let (ox, oy) = (16usize, 16usize);
        for y in oy..oy + 20 {
            for x in ox..ox + 24 {
                *sim.height.get_mut(x, y).unwrap() = 20.0;
                *sim.water.depth.get_mut(x, y).unwrap() = 0.0;
                *sim.world.river.get_mut(x, y).unwrap() = false;
                *sim.world.lake.get_mut(x, y).unwrap() = false;
            }
        }
        for y in oy + 3..oy + 9 {
            for x in ox + 3..ox + 9 {
                *sim.height.get_mut(x, y).unwrap() = 18.0;
                *sim.water.depth.get_mut(x, y).unwrap() = 1.2;
                *sim.world.lake.get_mut(x, y).unwrap() = true;
            }
        }
        for y in oy + 12..oy + 18 {
            for x in ox + 12..ox + 18 {
                *sim.height.get_mut(x, y).unwrap() = 17.0;
                *sim.world.river.get_mut(x, y).unwrap() = true;
            }
        }
        let drawn: Vec<_> = [(ox + 8, oy + 5), (ox + 9, oy + 5)]
            .into_iter()
            .chain((9..=20).map(|dx| (ox + dx, oy + 6)))
            .collect();
        let plan = canals::plan(&sim, &drawn).expect("curved shore canal plan");
        assert_eq!(plan.gate, (ox + 9, oy + 6), "gate must be placed past shoreline bypass cell");

        let cid = canals::place(&mut sim, &drawn).expect("place canal");
        for &(x, y) in &drawn[1..] {
            *sim.height.get_mut(x, y).unwrap() = 18.5;
        }
        for c in &mut canals::canal_mut(&mut sim, cid).unwrap().cells {
            c.target = 18.5;
            c.done = true;
        }
        {
            let k = canals::canal_mut(&mut sim, cid).unwrap();
            let mut g = gates::Gate::new((ox + 9, oy + 5), 18.5, 20.0);
            g.built = true;
            g.setting = GateSetting::Shut;
            k.gates.push(g);
        }
        sim.water.set_gate((ox + 9, oy + 5), 1.5).unwrap();
        let bytes = save::encode(&sim, "test").expect("encode");
        let (_, mut loaded) = save::decode(&bytes).expect("decode");
        let gk = canals::canal(&loaded, cid).unwrap();
        assert_eq!(gk.gates[0].cell, (ox + 9, oy + 6), "loading a save with a bypassed canal gate must reseal at throat cell");
        assert!(loaded.water.dam_height.get(ox + 9, oy + 5).copied().unwrap_or(0.0) <= 1e-4);
        assert!(loaded.water.dam_height.get(ox + 9, oy + 6).copied().unwrap_or(0.0) > 1.0);
        loaded.water.refresh(&loaded.height);
        for _ in 0..40 {
            loaded.water.step(&loaded.height, STEP_DAYS);
        }
        let downstream = loaded.water.depth.get(ox + 11, oy + 6).copied().unwrap_or(0.0);
        assert!(downstream < buildings::WET_DEPTH, "shut canal gate must stop water downstream, got {downstream}");

        let works = content::content();
        if let Some(need) = works.works.gate_needs {
            loaded.buildings.buildings.push(buildings::Building::new(buildings::BuildingId(901), need, (ox + 2, oy + 2), buildings::Status::Complete));
        }
        if let Some(need) = works.works.lock_needs {
            loaded.buildings.buildings.push(buildings::Building::new(buildings::BuildingId(902), need, (ox + 3, oy + 2), buildings::Status::Complete));
        }
        locks::order(&mut loaded, cid, (ox + 10, oy + 6)).expect("first canal lock");
        assert!(locks::order(&mut loaded, cid, (ox + 11, oy + 6)).is_err(), "overlapping lock on same canal must be rejected");
        locks::order(&mut loaded, cid, (ox + 18, oy + 6)).expect("second canal lock");
        assert_eq!(canals::canal(&loaded, cid).unwrap().gates.len(), 3);
        assert_eq!(locks::all(&loaded).filter(|l| l.building == cid).count(), 2);
    }

    #[test]
    fn cascading_dams_shared_lake_canal_and_save_recovery_keep_pond_names_clean() {
        let (mut sim, _) = settled_fixture();
        sim.sandbox = true;
        sim.work.supplies = None;
        sim.buildings.buildings.clear();
        sim.resources.boulders.clear();
        sim.names.ponds.clear();
        let (ox, oy) = (12usize, 12usize);
        for y in oy..oy + 18 {
            for x in ox..ox + 34 {
                *sim.height.get_mut(x, y).unwrap() = 20.0;
                *sim.water.depth.get_mut(x, y).unwrap() = 0.0;
                *sim.world.river.get_mut(x, y).unwrap() = false;
                *sim.world.lake.get_mut(x, y).unwrap() = false;
                *sim.water.canal.get_mut(x, y).unwrap() = false;
            }
        }
        for y in oy + 4..oy + 10 {
            for x in ox + 2..ox + 10 {
                *sim.height.get_mut(x, y).unwrap() = 14.0;
                *sim.water.depth.get_mut(x, y).unwrap() = 1.0;
            }
        }
        for x in ox + 10..ox + 16 {
            let g = 14.5 - (x - (ox + 10)) as f32 * 0.45;
            *sim.height.get_mut(x, oy + 7).unwrap() = g;
            *sim.water.depth.get_mut(x, oy + 7).unwrap() = 0.25;
        }
        for y in oy + 4..oy + 10 {
            for x in ox + 16..ox + 26 {
                *sim.height.get_mut(x, y).unwrap() = 11.0;
                *sim.water.depth.get_mut(x, y).unwrap() = 1.0;
            }
        }
        let d_up_cells: Vec<_> = (oy + 5..=oy + 9).map(|y| (ox + 10, y)).collect();
        let d_dn_cells: Vec<_> = (oy + 5..=oy + 9).map(|y| (ox + 26, y)).collect();
        let d_up = dams::place(&mut sim, &d_up_cells).expect("upper dam");
        let d_dn = dams::place(&mut sim, &d_dn_cells).expect("lower dam");
        let raise_up: Vec<_> = d_up_cells.iter().map(|&c| (c, 1.2)).collect();
        let raise_dn: Vec<_> = d_dn_cells.iter().map(|&c| (c, 1.2)).collect();
        sim.water.raise_dam(&raise_up).unwrap();
        sim.water.raise_dam(&raise_dn).unwrap();
        *sim.water.depth.get_mut(ox + 10, oy + 7).unwrap() = 0.25;
        for b in &mut sim.buildings.buildings {
            if let Some(d) = b.dam.as_deref_mut() {
                d.downstream = (1, 0);
            }
        }
        dams::refresh_all(&mut sim);
        names::name_ponds(&mut sim);
        ponds::invalidate(&mut sim);
        ponds::step(&mut sim);

        let p_up = dams::dam(&sim, d_up).unwrap().pond.as_ref().expect("upper pond");
        let p_dn = dams::dam(&sim, d_dn).unwrap().pond.as_ref().expect("lower pond");
        assert!(p_up.flooded.iter().all(|&(x, _)| x < ox + 10), "upper pond leaked east");
        assert!(p_dn.flooded.iter().all(|&(x, _)| x >= ox + 16 && x < ox + 26), "lower pond climbed uphill into upper pond");
        let n_up = names::pond_name(&sim, d_up).expect("upper named").to_string();
        let n_dn = names::pond_name(&sim, d_dn).expect("lower named").to_string();
        assert_ne!(n_up, n_dn);

        for c in (oy + 10..oy + 12).map(|y| (ox + 20, y)) {
            *sim.height.get_mut(c.0, c.1).unwrap() = 11.0;
            *sim.water.depth.get_mut(c.0, c.1).unwrap() = 1.0;
            *sim.water.canal.get_mut(c.0, c.1).unwrap() = true;
        }
        for y in oy + 12..oy + 16 {
            for x in ox + 18..ox + 23 {
                *sim.height.get_mut(x, y).unwrap() = 11.0;
                *sim.water.depth.get_mut(x, y).unwrap() = 1.0;
            }
        }
        dams::refresh_all(&mut sim);
        let p_dn_canal = dams::dam(&sim, d_dn).unwrap().pond.as_ref().expect("lower pond with canal");
        assert!(p_dn_canal.flooded.iter().all(|&(_, y)| y < oy + 10), "dam pond must not cross a canal into another basin");

        let d_sib_cells: Vec<_> = (oy + 5..=oy + 9).map(|y| (ox + 1, y)).collect();
        let d_sib = dams::place(&mut sim, &d_sib_cells).expect("sibling dam on same lake");
        let raise_sib: Vec<_> = d_sib_cells.iter().map(|&c| (c, 1.2)).collect();
        sim.water.raise_dam(&raise_sib).unwrap();
        if let Some(d) = sim.buildings.buildings.iter_mut().find(|b| b.id == d_sib).and_then(|b| b.dam.as_deref_mut()) {
            d.downstream = (-1, 0);
        }
        dams::refresh_all(&mut sim);
        names::name_ponds(&mut sim);
        ponds::invalidate(&mut sim);
        ponds::step(&mut sim);
        assert_eq!(ponds::list(&sim).len(), 2, "two dams on the same lake must be one pond");
        assert!(names::pond_name(&sim, d_sib).is_none(), "shared lake must not get a second name");

        if let Some(p) = sim.names.ponds.iter_mut().find(|p| p.dam == Some(d_dn)) {
            p.name = n_up.clone();
            p.cells = vec![(ox + 5, oy + 6)];
        }
        if let Some(d) = sim.buildings.buildings.iter_mut().find(|b| b.id == d_dn).and_then(|b| b.dam.as_deref_mut()) {
            d.pond.as_mut().unwrap().flooded = vec![(ox + 5, oy + 6)];
        }
        let bytes = save::encode(&sim, "test").expect("encode");
        let (_, mut loaded) = save::decode(&bytes).expect("decode");
        let p_dn_loaded = dams::dam(&loaded, d_dn).unwrap().pond.as_ref().unwrap();
        assert!(p_dn_loaded.flooded.iter().all(|&(x, _)| x >= ox + 16), "save load must repair bloated dam pond");
        let pn_dn = loaded.names.ponds.iter().find(|p| p.dam == Some(d_dn)).unwrap();
        assert_ne!(pn_dn.name, n_up, "save load must deduplicate pond names");
        assert!(pn_dn.cells().iter().all(|&(x, _)| x >= ox + 16), "save load must refresh stale pond cells");

        loaded.buildings.buildings.retain(|b| b.id != d_up);
        names::step(&mut loaded);
        assert_eq!(names::pond_name(&loaded, d_sib), Some(n_up.as_str()), "sibling dam must inherit name immediately on demolish");
    }

    #[test]
    fn auto_assign_per_pond_picks_lowest_available_role() {
        let (mut sim, camp) = settled_fixture();
        sim.step(STEP_DAYS).expect("step");

        let dam_a = buildings::BuildingId(600);
        let lodge_a = buildings::BuildingId(601);
        let lookout_a = buildings::BuildingId(602);
        let dam_b = buildings::BuildingId(610);
        let lodge_b = buildings::BuildingId(611);
        let pos_b = (camp.0.saturating_add(40).min(sim.world.size - 12), camp.1);
        let mk_dam = |id, at: water::Cell| {
            let mut b = buildings::Building::new(id, BuildingKind::dam(), at, buildings::Status::Complete);
            let flooded: Vec<_> = (0..6).flat_map(|dy| (0..6).map(move |dx| (at.0 + dx, at.1 + dy))).collect();
            b.dam = Some(Box::new(dams::Dam::for_test(at, dams::Pond {
                area: flooded.len(), volume: 30.0, level: 1.0, bottom: 0.0, full_level: 1.0, max_depth: 1.0,
                inflow: 0.0, outflow: 0.0, spill: dams::Spill::None, days_to_full: 0.0, flooded,
            })));
            b
        };
        sim.buildings.buildings.push(mk_dam(dam_a, camp));
        sim.buildings.buildings.push(buildings::Building::new(lodge_a, BuildingKind::home(), camp, buildings::Status::Complete));
        let lookout_b = buildings::Building::new(lookout_a, BuildingKind::of("Lookout"), camp, buildings::Status::Complete);
        sim.work.add_complete(&lookout_b).expect("workplace");
        sim.buildings.buildings.push(lookout_b);
        sim.buildings.buildings.push(mk_dam(dam_b, pos_b));
        sim.buildings.buildings.push(buildings::Building::new(lodge_b, BuildingKind::home(), pos_b, buildings::Status::Complete));

        let template = sim.colony.beavers.iter().find(|b| b.can_work()).unwrap().clone();
        for b in &mut sim.colony.beavers {
            b.lodge = Some(lodge_a);
            sim.work.vacate(b.id);
            sim.agents.assign(b.id, None);
        }
        while sim.colony.beavers.iter().filter(|b| b.can_work()).count() < 8 {
            let mut extra = template.clone();
            extra.id = colony::BeaverId(2000 + sim.colony.beavers.len() as u64);
            extra.lodge = Some(lodge_a);
            extra.mate = None;
            sim.colony.beavers.push(extra);
        }
        let mut b_pond = template.clone();
        b_pond.id = colony::BeaverId(3000);
        b_pond.lodge = Some(lodge_b);
        b_pond.mate = None;
        sim.colony.beavers.push(b_pond);

        ponds::invalidate(&mut sim);
        ponds::step(&mut sim);
        sim.step(STEP_DAYS).expect("sync agents");

        let pid_a = ponds::PondId::of_dam(dam_a);
        let pid_b = ponds::PondId::of_dam(dam_b);
        assert!(!ponds::auto_assign(&sim, pid_a));
        assert!(!ponds::auto_assign(&sim, pid_b));
        assert_eq!(jobs::headcount_pond(&sim, Some(pid_a)).working, 0);
        assert_eq!(jobs::headcount_pond(&sim, Some(pid_b)).working, 0);

        let builder = jobs::Job::with_duty(content::Duty::Build);
        sim.apply(Command::AdjustRole { pond: pid_a, role: builder, delta: 2 }).expect("pre-assign 2 builders");
        let pre_builders: Vec<_> = jobs::jobs_board_pond(&sim, Some(pid_a))
            .into_iter().find(|r| r.role == builder).unwrap().beavers;
        assert_eq!(pre_builders.len(), 2);

        let cmd = Command::SetAutoAssign { pond: pid_a, on: true };
        assert_eq!(script::parse_command(&script::to_line(&cmd)).unwrap(), cmd);
        sim.apply(cmd).expect("enable auto assign on pond a");

        assert!(ponds::auto_assign(&sim, pid_a));
        assert!(!ponds::auto_assign(&sim, pid_b));
        assert_eq!(jobs::headcount_pond(&sim, Some(pid_a)).free, 0);
        assert_eq!(jobs::headcount_pond(&sim, Some(pid_b)).working, 0);
        assert_eq!(jobs::headcount_pond(&sim, Some(pid_b)).free, 1);
        for &id in &pre_builders {
            assert_eq!(jobs::role_of(&sim, id), Some(builder), "auto-assign must not change already assigned roles");
        }

        let board = jobs::jobs_board_pond(&sim, Some(pid_a));
        let sentry = jobs::Job::with_duty(content::Duty::Watch);
        assert_eq!(board.iter().find(|r| r.role == sentry).unwrap().filled, 1);

        sim.apply(Command::AdjustRole { pond: pid_a, role: builder, delta: -1 }).expect("manual free one builder");
        sim.step(STEP_DAYS).expect("step after manual free");
        assert_eq!(jobs::headcount_pond(&sim, Some(pid_a)).free, 1, "manually freed beaver stays free when auto-assign is on");
        let forager = jobs::Job::of("Forager");
        let before_foragers = jobs::jobs_board_pond(&sim, Some(pid_a)).into_iter().find(|r| r.role == forager).unwrap().filled;
        sim.apply(Command::AdjustRole { pond: pid_a, role: forager, delta: 1 }).expect("reassign manually freed beaver");
        assert_eq!(jobs::jobs_board_pond(&sim, Some(pid_a)).into_iter().find(|r| r.role == forager).unwrap().filled, before_foragers + 1);
        assert_eq!(jobs::headcount_pond(&sim, Some(pid_a)).free, 0);

        let mut newcomer = template.clone();
        newcomer.id = colony::BeaverId(2500);
        newcomer.lodge = Some(lodge_a);
        newcomer.mate = None;
        sim.colony.beavers.push(newcomer);
        ponds::invalidate(&mut sim);
        sim.step(STEP_DAYS).expect("auto assign newcomer on step");
        assert_eq!(jobs::headcount_pond(&sim, Some(pid_a)).free, 0);
        assert_eq!(jobs::headcount_pond(&sim, Some(pid_b)).working, 0);

        let bytes = save::encode(&sim, "fixture").expect("encode");
        let (_, loaded) = save::decode(&bytes).expect("decode");
        assert!(ponds::auto_assign(&loaded, pid_a));
        assert!(!ponds::auto_assign(&loaded, pid_b));
    }

    #[test]
    fn beavers_stay_in_water_without_edge_bounce_when_wolf_near() {
        let (mut sim, camp) = settled_fixture();
        sim.step(STEP_DAYS).expect("step");

        let bx = camp.0.clamp(16, sim.world.size - 24);
        let by = camp.1.clamp(16, sim.world.size - 24);
        for dy in 0..14 {
            for dx in 0..18 {
                let (x, y) = (bx + dx, by + dy);
                if let Some(d) = sim.water.depth.get_mut(x, y) { *d = 0.0; }
                if let Some(i) = sim.water.ice.get_mut(x, y) { *i = 0.0; }
                if let Some(r) = sim.world.river.get_mut(x, y) { *r = false; }
                if let Some(l) = sim.world.lake.get_mut(x, y) { *l = false; }
            }
        }
        let pond_a: Vec<_> = (2..6).flat_map(|dx| (2..6).map(move |dy| (bx + dx, by + dy))).collect();
        let pond_b: Vec<_> = (12..15).flat_map(|dx| (2..4).map(move |dy| (bx + dx, by + dy))).collect();
        sim.water.dig_basin(&mut sim.height, &pond_a, 1.4).expect("pond a");
        sim.water.dig_basin(&mut sim.height, &pond_b, 1.4).expect("pond b");
        for &(x, y) in pond_a.iter().chain(&pond_b) {
            if let Some(d) = sim.water.depth.get_mut(x, y) { *d = 0.9; }
        }
        let land_lodge_pos = (bx + 8, by + 2);
        let land_lodge = buildings::BuildingId(700);
        sim.buildings.buildings.push(buildings::Building::new(land_lodge, BuildingKind::home(), land_lodge_pos, buildings::Status::Complete));
        let shore_tree_cell = (bx + 6, by + 3);
        let other_pond_tree_cell = (bx + 11, by + 2);
        let inland_tree_cell = (bx + 9, by + 8);
        let sp = trees::Tree::all().next().unwrap();
        sim.resources.add_tree(shore_tree_cell, 500.0, sp);
        sim.resources.add_tree(other_pond_tree_cell, 500.0, sp);
        sim.resources.add_tree(inland_tree_cell, 500.0, sp);
        sim.step(STEP_DAYS).expect("refresh nav");

        for &(x, y) in pond_a.iter().chain(&pond_b) {
            if let Some(d) = sim.water.depth.get_mut(x, y) { *d = 0.9; }
        }
        let mut nav = std::mem::replace(&mut sim.nav, nav::NavGrid::new(1, 1));
        nav.rebuild(&sim);
        sim.nav = nav;

        assert!(predators::summon(&mut sim));
        let wolf_pos = ((bx + 9) as f32 + 0.5, (by + 4) as f32 + 0.5);
        if let Some(w) = sim.predators.wolves.first_mut() {
            w.pos = wolf_pos;
            w.seen = true;
            w.leave_by = sim.time_days + 30.0;
        }

        let area = work::Area { min: (bx, by), max: (bx + 17, by + 13) };
        let template = sim.colony.beavers.iter().find(|b| b.can_work()).unwrap().clone();
        while sim.colony.beavers.iter().filter(|b| b.can_work()).count() < 40 {
            let mut extra = template.clone();
            extra.id = colony::BeaverId(4000 + sim.colony.beavers.len() as u64);
            extra.lodge = Some(land_lodge);
            extra.mate = None;
            sim.colony.beavers.push(extra);
        }
        sim.step(STEP_DAYS).expect("spawn extra agents");
        let workers: Vec<_> = sim.colony.beavers.iter().filter(|b| b.can_work()).map(|b| b.id).collect();
        for (i, &id) in workers.iter().enumerate() {
            if let Some(b) = sim.colony.beavers.iter_mut().find(|b| b.id == id) {
                b.lodge = Some(land_lodge);
                if i == 0 { b.genetic_traits = vec![traits::GeneticTrait::Keen]; }
            }
            sim.work.vacate(id);
            if let Some(ag) = sim.agents.by_id.get_mut(&id) {
                ag.cell = if i % 4 == 0 { (bx + 6, by + 4) } else { (bx + 2, by + 2) };
                ag.inside = false;
                ag.path = None;
                ag.task = agents::Task::Idle;
                ag.load = (i == 1).then_some(agents::Load::new(Good::food(), 1.0, false));
                ag.assignment = match i % 3 {
                    0 => Some(agents::Assignment::Area(resources::ResourceKind::tree(), area)),
                    1 => Some(agents::Assignment::Go(inland_tree_cell)),
                    _ => None,
                };
            }
        }

        let mut reached_refuge = vec![false; workers.len()];
        for _ in 0..80 {
            if let Some(w) = sim.predators.wolves.first_mut() {
                w.pos = wolf_pos;
                w.seen = true;
            }
            sim.step(STEP_DAYS).expect("step");
            for (i, &id) in workers.iter().enumerate() {
                let ag = sim.agents.get(id).expect("beaver alive");
                let safe = predators::is_refuge(&sim, ag.cell);
                if reached_refuge[i] {
                    assert!(safe, "beaver {id:?} left refuge onto {:?} while wolf near", ag.cell);
                } else if safe {
                    reached_refuge[i] = true;
                }
                assert!(ag.cell.0 < bx + 10, "beaver {id:?} crossed land toward other pond: {:?}", ag.cell);
            }
        }
        assert!(reached_refuge.iter().all(|&r| r), "all beavers must reach refuge");
        assert_eq!(sim.predators.kills, 0, "wolf must not kill any beaver");
    }

    #[test]
    fn per_pond_food_spoilage_work_storage_alerts_cross_pond_pairing_and_cap() {
        assert_eq!(ponds::BASE_POND_CAP, 12.0);
        assert_eq!(ponds::CELLS_PER_BEAVER, 30.0);

        let (mut sim, camp) = settled_fixture();
        sim.time_days = 150.0;
        sim.colony.time_days = 150.0;
        sim.step(STEP_DAYS).expect("init step");

        let food = Good::food();
        let sticks = Good::of("Sticks");
        let bx = camp.0.clamp(16, sim.world.size - 36);
        let by = camp.1.clamp(16, sim.world.size - 20);
        let pos_a = (bx, by);
        let pos_b = (bx + 20, by);

        let dam_a = buildings::BuildingId(800);
        let dam_b = buildings::BuildingId(801);
        for (id, p) in [(dam_a, pos_a), (dam_b, pos_b)] {
            let mut db = buildings::Building::new(id, BuildingKind::dam(), (p.0, p.1.saturating_sub(2)), buildings::Status::Complete);
            let flooded: Vec<_> = (0..6).flat_map(|dy| (0..10).map(move |dx| (p.0 + dx, p.1 + dy))).collect();
            db.dam = Some(Box::new(dams::Dam::for_test((p.0, p.1.saturating_sub(2)), dams::Pond {
                level: 1.0, bottom: 0.0, full_level: 1.0, area: flooded.len(), volume: 30.0,
                max_depth: 1.0, inflow: 1.0, outflow: 1.0, days_to_full: 0.0,
                spill: dams::Spill::None, flooded,
            })));
            sim.buildings.buildings.push(db);
        }

        let lodge_a = buildings::BuildingId(810);
        let cache_a = buildings::BuildingId(811);
        let pile_a = buildings::BuildingId(812);
        let lodge_a2 = buildings::BuildingId(813);
        let lodge_b = buildings::BuildingId(820);
        let cache_b = buildings::BuildingId(821);
        let pile_b = buildings::BuildingId(822);
        let site_b = buildings::BuildingId(823);
        let lodge_b2 = buildings::BuildingId(824);
        let lodge_c = buildings::BuildingId(825);
        for (id, kind, pos, status) in [
            (lodge_a, BuildingKind::home(), pos_a, buildings::Status::Complete),
            (cache_a, BuildingKind::of("FoodCache"), (pos_a.0 + 4, pos_a.1), buildings::Status::Complete),
            (pile_a, BuildingKind::of("StickPile"), (pos_a.0 + 4, pos_a.1 + 4), buildings::Status::Complete),
            (lodge_a2, BuildingKind::home(), (pos_a.0, pos_a.1 + 4), buildings::Status::Complete),
            (lodge_b, BuildingKind::home(), pos_b, buildings::Status::Complete),
            (cache_b, BuildingKind::of("FoodCache"), (pos_b.0 + 4, pos_b.1), buildings::Status::Complete),
            (pile_b, BuildingKind::of("StickPile"), (pos_b.0 + 4, pos_b.1 + 4), buildings::Status::Complete),
            (site_b, BuildingKind::of("Lookout"), (pos_b.0, pos_b.1 + 4), buildings::Status::Site),
            (lodge_b2, BuildingKind::home(), (pos_b.0 + 8, pos_b.1), buildings::Status::Complete),
            (lodge_c, BuildingKind::home(), (pos_b.0 + 8, pos_b.1 + 4), buildings::Status::Complete),
        ] {
            let b = buildings::Building::new(id, kind, pos, status);
            if status == buildings::Status::Site {
                sim.work.add_site(id, kind, &kind.spec().cost, kind.spec().work).expect("site");
            } else {
                sim.work.add_complete(&b).expect("complete");
            }
            sim.buildings.buildings.push(b);
        }

        let adults: Vec<colony::BeaverId> = sim.colony.beavers.iter().filter(|b| b.can_work()).map(|b| b.id).collect();
        let bev_a = adults[0];
        let bev_b = adults[1];
        for b in &mut sim.colony.beavers {
            b.lodge = Some(if b.id == bev_b { lodge_b } else { lodge_a });
            if b.id == bev_a { b.pos = (pos_a.0 as f32 + 0.5, pos_a.1 as f32 + 0.5); }
            if b.id == bev_b { b.pos = (pos_b.0 as f32 + 0.5, pos_b.1 as f32 + 0.5); }
        }
        sim.buildings.step(buildings::Terrain { depth: &sim.water.depth });
        ponds::invalidate(&mut sim);
        ponds::step(&mut sim);

        let pa = ponds::PondId::of_dam(dam_a);
        let pb = ponds::PondId::of_dam(dam_b);
        assert_eq!(ponds::pond_of_beaver(&sim, bev_a), pa);
        assert_eq!(ponds::pond_of_beaver(&sim, bev_b), pb);
        let info_a = ponds::list(&sim).into_iter().find(|p| p.id == pa).unwrap();
        assert!((info_a.capacity - 14.0).abs() < 1e-3, "expected 12 + 60/30 = 14, got {}", info_a.capacity);

        let cand_m = sim.colony.roll_candidate(true, "Cedar".into());
        let mut cand_f = sim.colony.roll_candidate(true, "Maple".into());
        cand_f.sex = if cand_m.sex == colony::Sex::Male { colony::Sex::Female } else { colony::Sex::Male };
        let id_m = sim.colony.admit_candidate(cand_m, &sim.buildings.buildings, Some(&[lodge_a2])).unwrap();
        let id_f = sim.colony.admit_candidate(cand_f, &sim.buildings.buildings, Some(&[lodge_b2])).unwrap();
        ponds::invalidate(&mut sim);
        ponds::step(&mut sim);
        assert_eq!(ponds::pond_of_beaver(&sim, id_m), pa);
        assert_eq!(ponds::pond_of_beaver(&sim, id_f), pb);
        sim.apply(Command::PairBeavers { a: id_m, b: id_f, lodge: lodge_c }).expect("cross-pond pairing must work");
        assert_eq!(sim.colony.beaver(id_m).unwrap().mate, Some(id_f));

        sim.buildings.stores.put_at(cache_a, food, 100.0).unwrap();
        sim.work.piles.drop_load(pos_a, food, 20.0, sim.time_days, false);
        sim.buildings.stores.put_at(pile_a, sticks, 300.0).unwrap();
        sim.colony.beavers.iter_mut().find(|b| b.id == bev_a).unwrap().needs.food = 0.2;
        sim.colony.beavers.iter_mut().find(|b| b.id == bev_b).unwrap().needs.food = 0.2;

        assert!(!agents::worth_fetching(&sim, pa, sticks));
        assert!(agents::worth_fetching(&sim, pb, sticks));
        assert!(agents::has_good_source(&sim, pa, sticks));
        assert!(!agents::has_good_source(&sim, pb, sticks));

        sim.agents.assign(bev_b, Some(agents::Assignment::Build(Some(site_b))));
        if let Some(ag) = sim.agents.by_id.get_mut(&bev_b) { ag.cell = pos_b; }
        sim.step(STEP_DAYS).expect("step isolation");

        assert!(sim.colony.beaver(bev_a).unwrap().needs.food > 0.9, "Pond A beaver should eat from Pond A");
        assert!(sim.colony.beaver(bev_b).unwrap().needs.food < 0.25, "Pond B beaver must not eat from Pond A");
        assert!(!matches!(sim.agents.get(bev_b).unwrap().task, agents::Task::Move { from: Some(agents::Source::Store(s)), .. } if s == pile_a),
            "Pond B builder must not fetch sticks from Pond A");

        let probs = hud::problems(&sim);
        assert!(probs.iter().any(|p| p.kind == hud::ProblemKind::Food && p.subject == Some(hud::Subject::Pond(pb))));
        assert!(!probs.iter().any(|p| p.kind == hud::ProblemKind::Food && p.subject == Some(hud::Subject::Pond(pa))));

        let cur_a = sim.buildings.stores.stock_of(cache_a, food);
        sim.buildings.stores.take_from(cache_a, food, cur_a);
        sim.buildings.stores.put_at(cache_a, food, 100.0).unwrap();
        sim.buildings.stores.put_at(cache_b, food, 200.0).unwrap();
        for b in &mut sim.colony.beavers { b.needs.food = 1.0; }
        sim.step(0.25).expect("warm spoilage step");
        let lost_a = 100.0 - sim.buildings.stores.stock_of(cache_a, food);
        let lost_b = 200.0 - sim.buildings.stores.stock_of(cache_b, food);
        assert!(lost_a > 0.01 && lost_b > lost_a * 1.5, "spoilage should apply proportionally per store: lost_a={lost_a}, lost_b={lost_b}");

        let bytes = save::encode(&sim, "fixture").expect("encode v20");
        let (_, loaded) = save::decode(&bytes).expect("decode v20");
        assert_eq!(loaded.buildings.stores.pond_in, sim.buildings.stores.pond_in);
        assert_eq!(loaded.buildings.stores.pond_out, sim.buildings.stores.pond_out);
    }
}
