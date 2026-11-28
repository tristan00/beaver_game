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
            { let _p = prof::scope("step/colony/beavers"); self.colony.step_with_stores(dt_days, &land, &mut self.buildings, &self.water.depth, &mut self.work.piles, &slot_jobs).map_err(|_| SimError::InvalidDt(dt_days))?; }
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
        { let _p = prof::scope("step/resources"); self.resources.step(dt_days, self.time_days, &self.forestry.planted).expect("dt validated above"); }
        let day = self.time_days.floor();
        let new_day = day > (self.time_days - dt_days as f64).floor();
        if new_day {
            let _p = prof::scope("step/wetland");
            wetland::seed_water_plants(self);
            if self.colony.is_founded() {
                wetland::step(self, day as u64);
            }
        }
        { let _p = prof::scope("step/forestry"); forestry::step(self, dt_days); }
        lap(&mut t.other_s);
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
        { let _p = prof::scope("step/society"); self.society.step(self.seed, &self.resources.flora, dt_days, self.time_days, &mut self.colony, &self.buildings); }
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
            if closes {
                run::close_day(self, census.water);
            }
            self.ledger.record(self.time_days, &self.buildings.stores, move || census);
        }
        drop(whole);
        lap(&mut t.other_s);
        t.steps += 1;
        self.step_timings = t;
        Ok(())
    }

    pub fn beaver_rates(&self, id: colony::BeaverId) -> Option<colony::Rates> {
        self.colony.rates(id, &WorldLand { world: &self.world, depth: &self.water.depth }, &self.buildings.buildings, &self.water.depth)
    }

    pub fn beaver_conception(&self, id: colony::BeaverId) -> Option<Result<f32, &'static str>> {
        self.colony.conception(id, &self.buildings, &self.water.depth)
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
            planted: self.ledger.planted.iter().sum(),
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
        recorder, forestry, predators, fleet, wildlife, lives, run, names,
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
        inv.put(buildings::BuildingId(1), Good::food(), None, 1.0);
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
        sim.work.piles.drop_load(camp, food, 10.0, sim.time_days, false, None);
        assert!((hud::available_good(&sim, food) - (before + 10.0)).abs() < 1e-3);
        let cache = BuildingKind::all().find(|k| k.key() == "FoodCache").unwrap();
        let id = buildings::BuildingId(77);
        let b = buildings::Building::new(id, cache, camp, buildings::Status::Complete);
        sim.buildings.buildings.push(b);
        sim.buildings.step(buildings::Terrain { depth: &sim.water.depth });
        sim.buildings.stores.put_kind_at(id, food, None, 15.0).expect("put");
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
        sim.buildings.stores.put_kind_at(buildings::BuildingId(99), Good::food(), None, 100.0).expect("put");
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
        let bed = BuildingKind::all().find(|k| k.key() == "SeedlingBed").unwrap();
        let lookout = BuildingKind::all().find(|k| k.key() == "Lookout").unwrap();
        assert_eq!(lodge.row().area, Some((201, 201)));
        assert!(lodge.row().round_area);
        assert_eq!(pebble.row().area, None);
        assert_eq!(bed.row().area, None);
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
        assert_ne!(content::BuildCategory::Stores, content::BuildCategory::Yield);
        for k in BuildingKind::all().filter(|k| k.row().menu.is_some()) {
            assert!(k.category().is_some(), "{} missing category", k.key());
            let hk = k.row().hotkey.as_deref().expect("menu building hotkey");
            assert!(seen_keys.insert(hk.to_string()), "duplicate hotkey {hk}");
        }
    }

    #[test]
    fn seedling_bed_zones_priority_and_alert() {
        let (mut sim, camp) = settled_fixture();
        sim.step(STEP_DAYS).expect("step");
        let bed_kind = BuildingKind::of("SeedlingBed");
        let bed_id = buildings::BuildingId(300);
        let bed_pos = (camp.0.saturating_sub(2), camp.1);
        sim.buildings.buildings.push(buildings::Building::new(bed_id, bed_kind, bed_pos, buildings::Status::Complete));
        sim.work.add_complete(sim.buildings.building(bed_id).unwrap()).expect("work");
        sim.buildings.step(buildings::Terrain { depth: &sim.water.depth });
        sim.step(STEP_DAYS).expect("step");

        let land_plant = plants::Plant::all().find(|p| !p.aquatic()).expect("land plant");
        let water_plant = plants::Plant::all().find(|p| p.aquatic()).expect("water plant");
        let tree_sp = trees::Tree::all().next().expect("tree");
        sim.buildings.stores.put_kind_at(bed_id, buildings::Good::seedling(), Some(inventory::Species::Plant(land_plant)), 3.0).expect("put land");
        sim.buildings.stores.put_kind_at(bed_id, buildings::Good::seedling(), Some(inventory::Species::Tree(tree_sp)), 3.0).expect("put tree");
        sim.buildings.stores.put_kind_at(bed_id, buildings::Good::seedling(), Some(inventory::Species::Plant(water_plant)), 2.0).expect("put water");

        let probs = hud::problems(&sim);
        let alert = probs.iter().find(|p| p.kind == hud::ProblemKind::NoPlantArea).expect("missing plant area alert");
        assert_eq!(alert.fix, hud::Fix::OpenBuilding { building: bed_id });

        let adult = sim.colony.beavers.iter().find(|b| b.can_work()).unwrap().id;
        sim.work.assign(bed_id, 0, adult).expect("assign planter");

        let find_cell = |sp: inventory::Species| -> (usize, usize) {
            let n = sim.world.size;
            (camp.1.saturating_sub(25)..=(camp.1 + 25).min(n - 1))
                .flat_map(|y| (camp.0.saturating_sub(25)..=(camp.0 + 25).min(n - 1)).map(move |x| (x, y)))
                .find(|&c| forestry::plantable(&sim, adult, c, Some(sp)) && sim.nav.may_reach_beside(sim.agents.get(adult).unwrap().cell, c))
                .expect("valid plant cell")
        };
        let land_c = find_cell(inventory::Species::Plant(land_plant));
        let tree_c = find_cell(inventory::Species::Tree(tree_sp));
        let water_c = find_cell(inventory::Species::Plant(water_plant));
        let box_around = |c: (usize, usize)| work::Area {
            min: (c.0.saturating_sub(1), c.1.saturating_sub(1)),
            max: ((c.0 + 1).min(sim.world.size - 1), (c.1 + 1).min(sim.world.size - 1)),
        };
        let (la, ta, wa) = (box_around(land_c), box_around(tree_c), box_around(water_c));

        let cmd_prio = script::parse_command(&format!("plant-priority {} land", bed_id.0)).expect("parse prio");
        let cmd_land = script::parse_command(&format!("plant-area {} land {} {} {} {}", bed_id.0, la.min.0, la.min.1, la.max.0, la.max.1)).expect("parse land");
        let cmd_tree = script::parse_command(&format!("plant-area {} tree {} {} {} {}", bed_id.0, ta.min.0, ta.min.1, ta.max.0, ta.max.1)).expect("parse tree");
        let cmd_water = script::parse_command(&format!("plant-area {} water {} {} {} {}", bed_id.0, wa.min.0, wa.min.1, wa.max.0, wa.max.1)).expect("parse water");
        for c in [cmd_prio, cmd_land, cmd_tree, cmd_water] {
            sim.apply(c).expect("apply nursery cmd");
        }
        assert!(!hud::problems(&sim).iter().any(|p| p.kind == hud::ProblemKind::NoPlantArea));

        for _ in 0..16 {
            sim.step(STEP_DAYS).expect("step");
            if let agents::Task::Plant { sort, cell, .. } = sim.agents.get(adult).unwrap().task {
                assert_eq!(sort, inventory::SeedlingSort::Land);
                assert!(la.contains(cell));
                return;
            }
        }
        panic!("planter did not start planting prioritized land seedling in drawn area");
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

        let deepen_cmd = script::parse_command(&format!("deepen-basin {}", bid.0)).expect("parse deepen");
        sim.apply(deepen_cmd).expect("deepen basin");
        assert!(basins::has_work_for(&sim, bid, false));

        sim.apply(Command::SetUpkeep { building: bid, on: false }).expect("upkeep off");
        assert!(!basins::basin(&sim, bid).unwrap().upkeep);
        let base_silt = basins::silt_per_day(&sim, sim.buildings.building(bid).unwrap(), cells[0]);
        sim.buildings.buildings.iter_mut().find(|b| b.id == bid).unwrap().pebbled = true;
        let lined_silt = basins::silt_per_day(&sim, sim.buildings.building(bid).unwrap(), cells[0]);
        assert!(lined_silt < base_silt * 0.5);
    }

    #[test]
    fn unified_four_tier_epithets_independent_mods_and_history_uniqueness() {
        let (mut sim, camp) = settled_fixture();
        sim.step(STEP_DAYS).expect("step");
        let adults: Vec<colony::BeaverId> = sim.colony.beavers.iter().filter(|b| b.can_work()).map(|b| b.id).collect();
        let (a_id, b_id) = (adults[0], adults[1]);
        let planter = jobs::Job::with_duty(content::Duty::Forest);
        let builder = jobs::Job::with_duty(content::Duty::Build);

        {
            let a = sim.colony.beavers.iter_mut().find(|b| b.id == a_id).unwrap();
            a.skills[planter] = 0.95;
            a.skills[builder] = 0.75;
            a.experience = 0.9;
        }
        {
            let r = sim.deeds.of(a_id);
            r.planted = 100;
            r.grown = 45;
        }
        deeds::give_epithets(&mut sim);
        let a = sim.colony.beaver(a_id).unwrap();
        assert_eq!(a.epithets.len(), 4);
        assert_eq!(a.epithets.iter().map(|e| e.tier()).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
        let full = deeds::full_name(&sim, a_id, &a.name);
        assert!(full.ends_with("the Living Forest"), "got {full}");
        let mods = traits::beaver_mods(a, traits::Modifier::ZERO);
        assert!((mods.plant_growth - 1.08).abs() < 1e-4, "expected 1.08 plant_growth, got {}", mods.plant_growth);

        let sp = trees::Tree::all().next().unwrap();
        let t_boost = sim.resources.add_tree((camp.0, camp.1), 0.0, sp);
        let t_plain = sim.resources.add_tree((camp.0 + 1, camp.1), 0.0, sp);
        sim.forestry.planted.insert(t_boost, (a_id, sim.time_days, mods.plant_growth));
        sim.forestry.planted.insert(t_plain, (b_id, sim.time_days, 0.0));
        sim.time_days = 10.0;
        forestry::step(&mut sim, 1.0);
        let age_boost = sim.resources.get(t_boost).unwrap().age_days;
        let age_plain = sim.resources.get(t_plain).unwrap().age_days;
        assert!(age_boost > age_plain * 1.5, "boosted={age_boost} plain={age_plain}");

        sim.colony.beavers.retain(|b| b.id != a_id);
        {
            let b = sim.colony.beavers.iter_mut().find(|x| x.id == b_id).unwrap();
            b.skills[planter] = 0.95;
            b.skills[builder] = 0.75;
            b.experience = 0.9;
        }
        {
            let r = sim.deeds.of(b_id);
            r.planted = 100;
            r.grown = 45;
        }
        deeds::give_epithets(&mut sim);
        let b = sim.colony.beaver(b_id).unwrap();
        assert!(!b.epithets.iter().any(|e| e.kind == traits::EpithetKind::LivingForest));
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
        sim.buildings.stores.put_kind_at(cache_a, food, None, 200.0).expect("put cache_a");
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

        sim.buildings.stores.put_kind_at(dock_a, food, None, 120.0).expect("put dock_a");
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

        let script_text = "seed 7\nsettle designed\nplace Lodge near designed\ndo role Feller +1\ndo role MudDigger +1\nrun 8\ncheck alive\ncheck pop >= 4\ncheck sites >= 1\n";
        let (out, s, _) = script::run_to_state(script_text, &|_| Err("no include".into())).expect("scripted run");
        assert!(out.all_ok(), "script checks failed: {:?}\nlines: {:?}", out.checks, out.lines);
        assert!(out.stats.refused.is_empty(), "script refused: {:?}", out.stats.refused);
        let lodge = s.buildings.buildings.iter().find(|b| b.kind == BuildingKind::home()).map(|b| b.id).expect("scripted lodge");
        let cmd_prio = script::parse_command(&format!("plant-priority {} water", lodge.0)).expect("parse plant-priority");
        let cmd_area = script::parse_command(&format!("plant-area {} tree 10 10 14 14", lodge.0)).expect("parse plant-area");
        let cmd_basin = script::parse_command("basin 10 10 13 13").expect("parse basin");
        let cmd_deep = script::parse_command(&format!("deepen-basin {}", lodge.0)).expect("parse deepen-basin");
        assert_eq!(script::parse_command(&script::to_line(&cmd_prio)), Ok(cmd_prio));
        assert_eq!(script::parse_command(&script::to_line(&cmd_area)), Ok(cmd_area));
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
        let water_cell = (bx, by);
        let land_cell = (bx + 4, by);
        sim.water.dig_basin(&mut sim.height, &[water_cell, (bx + 1, by)], 1.4).expect("dig pool");
        for &(x, y) in &[water_cell, (bx + 1, by)] {
            if let Some(d) = sim.water.depth.get_mut(x, y) { *d = 0.9; }
            if let Some(i) = sim.water.ice.get_mut(x, y) { *i = 0.0; }
        }
        if let Some(d) = sim.water.depth.get_mut(land_cell.0, land_cell.1) { *d = 0.0; }
        sim.step(STEP_DAYS).expect("refresh nav");

        assert!(predators::summon(&mut sim));
        let wolf_pos = (land_cell.0 as f32 + 2.5, land_cell.1 as f32 + 0.5);
        if let Some(w) = sim.predators.wolves.first_mut() {
            w.pos = wolf_pos;
            w.seen = true;
        }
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

        for &(g, a) in &rates {
            let need = supply::missing(&sim, spot, g);
            assert!(need > a * (1.0 - 0.951), "needs headroom above current damage");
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
        assert!(sim.resources.remove_by_id(pid).is_some());
        assert_eq!(sim.resources.nav_revision(), rev0);
        assert!(sim.resources.get(pid).is_none());
        let tid = sim.resources.add_tree(camp, forestry::MATURE_AGE, trees::Tree::all().next().unwrap());
        let rev1 = sim.resources.nav_revision();
        assert_ne!(rev1, rev0);
        assert!(sim.resources.remove_by_id(tid).is_some());
        assert_ne!(sim.resources.nav_revision(), rev1);
    }

    #[test]
    fn problems_returns_full_list_above_cap() {
        assert_eq!(hud::MAX_PROBLEMS, 6);
        let (mut sim, camp) = settled_fixture();
        let bed = BuildingKind::all().find(|k| k.seats(content::Duty::Forest)).unwrap();
        for i in 0..8u64 {
            let id = buildings::BuildingId(800 + i);
            let pos = (camp.0.saturating_sub(4) + (i as usize % 4) * 2, camp.1.saturating_sub(4) + (i as usize / 4) * 2);
            sim.buildings.buildings.push(buildings::Building::new(id, bed, pos, buildings::Status::Complete));
        }
        sim.buildings.step(buildings::Terrain { depth: &sim.water.depth });
        for i in 0..8u64 {
            let _ = sim.buildings.stores.put_kind_at(buildings::BuildingId(800 + i), buildings::Good::seedling(), None, 5.0);
        }
        let probs = hud::problems(&sim);
        assert!(probs.len() > hud::MAX_PROBLEMS);
        assert!(probs.windows(2).all(|w| w[0].severity <= w[1].severity));
    }
}
