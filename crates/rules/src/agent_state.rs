pub use crate::tuning::agents::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::buildings::{Building, BuildingId, BuildingKind, Good, PerId, Producer};
use crate::colony::{Beaver, BeaverId, DeathCause, Event};
use crate::content::Duty as JobDuty;
use crate::jobs::Job;
use crate::nav::{Gait, Goal, NavGrid, Path, Surface};
use crate::resources::{Behaviour, Resource, ResourceId, ResourceKind};
use crate::supply::Spot;
use crate::water::Cell;
use crate::work::{Area, Workplace, EPS as WORK_EPS, LABOUR_PER_DAY};
use crate::works::Spend;
use crate::SimState;

pub const EPS: f32 = 1e-3;
pub const NO_STORE: BuildingId = BuildingId(0);
pub const ORDER_REACH: usize = 24;
pub const WORK_PROBE_DAYS: f64 = 0.125;
const HISTORY_CELLS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Load {
    pub good: Good,
    pub amount: f32,
    pub booked: bool,
}

pub fn load_size(good: Good) -> f32 { good.row().load }
pub fn load_cap(sim: &SimState, who: BeaverId, good: Good) -> f32 {
    load_size(good) * sim.colony.beaver(who).map_or(1.0, crate::growth::load_x)
}

impl Load {
    pub fn new(good: Good, amount: f32, booked: bool) -> Self { Self { good, amount, booked } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Source { Store(BuildingId), Pile(u64) }

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Dest { Store(BuildingId), Work(Spot), Carry(Option<BuildingId>) }

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum WorkKind { Build, Mend, Dam, Dig, Gate }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum CollectTarget { Resource(ResourceId), Strata(Cell, Job) }

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Assignment { Resource(ResourceId, ResourceKind), Area(ResourceKind, Area), Strata(Job, Area), Work(BuildingId), Go(Cell), Mend(Option<BuildingId>), Build(Option<BuildingId>), Farm }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MoveState { #[default] None, Moving, Arrived, Blocked }

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FarmJob {
    Gather { target: ResourceId, species: crate::fields::Species },
    Deposit { species: crate::fields::Species },
    Plant { field: crate::fields::FieldId, cell: Cell, species: crate::fields::Species, from: Option<BuildingId> },
    Tend { field: crate::fields::FieldId, cell: Cell, weed: Option<ResourceId> },
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Task {
    Idle,
    Rest,
    Move { from: Option<Source>, to: Dest, good: Good, haul: bool },
    Work { site: BuildingId, cell: Option<Cell>, kind: WorkKind, progress: f32 },
    Collect { target: CollectTarget, progress: f32 },
    Watch { lookout: BuildingId },
    Raft { raft: u32, from: BuildingId, to: BuildingId, good: Good, leg: u8 },
    Farm { seedbed: BuildingId, job: FarmJob, progress: f32 },
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Agent {
    pub id: BeaverId,
    pub cell: Cell,
    pub step_frac: f32,
    pub gait: Gait,
    pub task: Task,
    pub assignment: Option<Assignment>,
    pub move_state: MoveState,
    pub load: Option<Load>,
    pub path: Option<Path>,
    pub inside: bool,
    pub stuck_ticks: u32,
    #[serde(default)] pub load_ease: f32,
    pub speed: f32,
    #[serde(default = "one")] pub swim_speed: f32,
    pub trail: Vec<(Cell, Gait)>,
    #[serde(skip)] pub history: VecDeque<(f64, Cell, Gait)>,
    pub next_work_probe: f64,
    pub next_home_probe: f64,
    pub source: Option<CollectTarget>,
    #[serde(default)] pub queue: VecDeque<Assignment>,
    #[serde(skip)] pub sight: f32,
    #[serde(skip)] pub watch_days: f32,
    #[serde(skip)] pub retarget: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Courtship { pub partner: BeaverId, pub started: f64, pub met: Option<f64> }

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Body { pub id: BeaverId, pub cell: Cell, pub cause: DeathCause, pub age_days: f32, pub died: f64 }

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Remains { pub bodies: Vec<Body>, pub leaving: Vec<(Agent, f32)> }

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Agents {
    pub by_id: BTreeMap<BeaverId, Agent>,
    pub unreachable: BTreeMap<ResourceId, f64>,
    #[serde(default)] pub unreachable_cells: BTreeMap<Cell, f64>,
    #[serde(skip)] pub shore: (f64, Vec<u16>),
    #[serde(skip)] pub shore_key: Option<(u64, u64)>,
    pub remains: Remains,
    #[serde(skip)] pub ages: BTreeMap<BeaverId, f32>,
    #[serde(skip)] pub courting: BTreeMap<BeaverId, Courtship>,
    #[serde(skip)] pub paired_upto: f64,
    #[serde(skip)] pub fleeing: BTreeSet<BeaverId>,
}

fn one() -> f32 { 1.0 }

pub fn carry_task(load: Option<Load>) -> Task {
    load.map_or(Task::Idle, |l| Task::Move { from: None, to: Dest::Store(NO_STORE), good: l.good, haul: false })
}

impl Agents {
    pub fn get(&self, id: BeaverId) -> Option<&Agent> { self.by_id.get(&id) }
    pub fn spawn(&mut self, id: BeaverId, cell: Cell) {
        self.by_id.insert(id, Agent {
            id, cell, step_frac: 0.0, gait: Gait::Walk, task: Task::Idle, assignment: None,
            move_state: MoveState::None, load: None, path: None, inside: false, stuck_ticks: 0,
            load_ease: 0.0, speed: 1.0, swim_speed: 1.0, trail: Vec::new(), history: VecDeque::new(),
            next_work_probe: 0.0, next_home_probe: 0.0,
            source: None, queue: VecDeque::new(), sight: 0.0, watch_days: 0.0, retarget: false,
        });
    }
    pub fn assign(&mut self, id: BeaverId, a: Option<Assignment>) -> bool {
        let Some(ag) = self.by_id.get_mut(&id) else { return false };
        ag.reset_for(a);
        if a.is_none() { ag.queue.clear(); }
        true
    }
}

impl Agent {
    pub fn is_mender(&self) -> bool { matches!(self.assignment, Some(Assignment::Mend(_))) }
    pub fn work_target(&self) -> Option<BuildingId> {
        match self.assignment { Some(Assignment::Build(b) | Assignment::Mend(b)) => b, _ => None }
    }
    pub fn clear_target(&mut self, b: BuildingId) -> bool {
        match self.assignment {
            Some(Assignment::Build(Some(t))) if t == b => { self.assignment = Some(Assignment::Build(None)); true }
            Some(Assignment::Mend(Some(t))) if t == b => { self.assignment = Some(Assignment::Mend(None)); true }
            _ => false,
        }
    }
    pub fn reset_for(&mut self, a: Option<Assignment>) {
        (self.next_work_probe, self.next_home_probe, self.step_frac, self.stuck_ticks) = (0.0, 0.0, 0.0, 0);
        self.assignment = a;
        self.watch_days = 0.0;
        self.retarget = false;
        self.path = None;
        self.trail.clear();
        self.move_state = if matches!(a, Some(Assignment::Go(_))) { MoveState::Moving } else { MoveState::None };
        self.task = carry_task(self.load);
    }

    pub fn keep_history(&mut self, now: f64) {
        if self.trail.is_empty() && self.path.as_ref().is_none_or(|p| p.steps.is_empty()) {
            let n = self.history.len();
            if n >= 2 && self.history[n - 1].1 == self.cell && self.history[n - 2].1 == self.cell {
                if let Some(back) = self.history.back_mut() { (back.0, back.2) = (now, self.gait); }
            } else if self.history.back().is_none_or(|h| h.1 != self.cell || (now - h.0).abs() > 1e-9) {
                self.history.push_back((now, self.cell, self.gait));
            }
        }
        while self.history.len() > HISTORY_CELLS { self.history.pop_front(); }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SpawnError { NoSuchBeaver, AlreadySpawned, CellUnavailable }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkFactors { pub skill: f32, pub skill_x: f32, pub age_x: f32, pub mood_x: f32, pub health_x: f32, pub rest_x: f32, pub trait_x: f32 }
impl WorkFactors { pub fn total(&self) -> f32 { self.age_x * self.mood_x * self.health_x * self.rest_x * self.skill_x * self.trait_x } }

pub fn skill_pace(skill: f32) -> f32 { WORK_SKILL_BASE + WORK_SKILL_SCALE * skill }

pub fn work_factors(b: &Beaver, job: Job) -> WorkFactors {
    let skill = b.skills[job];
    WorkFactors {
        skill,
        skill_x: skill_pace(skill),
        age_x: b.work_weight(),
        mood_x: crate::society::work_speed(b.mood),
        health_x: WORK_HEALTH_BASE + WORK_HEALTH_SCALE * b.health,
        rest_x: crate::growth::rest_x(b, WORK_REST_BASE + WORK_REST_SCALE * b.needs.rest),
        trait_x: crate::growth::work_x(b),
    }
}

pub fn beaver_effort(sim: &SimState, ag: &Agent, job: Job) -> f32 {
    sim.colony.beaver(ag.id).map_or(0.0, |b| work_factors(b, job).total())
}

pub fn site_crew(sim: &SimState, site: BuildingId) -> (usize, f32) {
    let build = Job::with_duty(JobDuty::Build);
    sim.agents.by_id.values()
        .filter(|a| matches!(a.task, Task::Work { site: s, kind: WorkKind::Build, .. } if s == site))
        .fold((0, 0.0), |(n, rate), a| (n + 1, rate + LABOUR_PER_DAY * beaver_effort(sim, a, build)))
}

pub fn is_store(kind: BuildingKind) -> bool { !kind.spec().stores.is_empty() }
pub fn accepts(kind: BuildingKind, good: Good) -> bool { kind.spec().stores.contains(&good) }
pub fn frozen(sim: &SimState) -> bool { sim.weather_now().ground_frozen() }
pub fn tools_at_hand(sim: &SimState, kind: ResourceKind) -> bool {
    kind.row().needs.is_none_or(|n| sim.buildings.buildings.iter().any(|b| b.kind == n && b.is_complete()))
}
pub fn has_lodge(sim: &SimState) -> bool { sim.buildings.buildings.iter().any(|b| b.kind.is_home() && b.is_complete()) }

pub fn lodge_anchor(sim: &SimState, who: BeaverId) -> Option<Cell> {
    home_of(sim, who).map(|b| {
        let (w, h) = b.kind.spec().footprint;
        (b.pos.0 + w / 2, b.pos.1 + h / 2)
    })
}

pub fn in_lodge_range(sim: &SimState, who: BeaverId, c: Cell) -> bool {
    let Some(a) = lodge_anchor(sim, who) else { return true };
    let r = crate::colony::LODGE_RADIUS;
    dist2(a, c) <= r * r
}

pub fn place_in_lodge_range(sim: &SimState, who: BeaverId, b: BuildingId) -> bool {
    let Some(a) = lodge_anchor(sim, who) else {
        return sim.buildings.building(b).is_some();
    };
    let r2 = crate::colony::LODGE_RADIUS * crate::colony::LODGE_RADIUS;
    sim.buildings.building(b).is_some_and(|bd| bd.cells().any(|c| dist2(a, c) <= r2))
}

pub fn lodge_area(sim: &SimState, who: BeaverId) -> Option<Area> {
    let a = lodge_anchor(sim, who)?;
    let r = crate::colony::LODGE_RADIUS;
    let max = sim.world.size.saturating_sub(1);
    Some(Area { min: (a.0.saturating_sub(r), a.1.saturating_sub(r)), max: ((a.0 + r).min(max), (a.1 + r).min(max)) })
}

pub fn within_shore(sim: &SimState, who: BeaverId, role: Job, c: Cell) -> bool {
    let pond = crate::ponds::pond_of_beaver(sim, who);
    let Some(max) = crate::ponds::shore_limit(sim, pond, role) else { return true };
    sim.agents.shore.1.get(c.1 * sim.nav.surface.width() + c.0).is_none_or(|&d| d <= max)
}

pub fn colony_home(sim: &SimState) -> Option<Cell> {
    let built = |k: BuildingKind| sim.buildings.buildings.iter().find(|b| b.kind == k && b.is_complete()).map(|b| (b.pos.0 + 1, b.pos.1 + 1));
    BuildingKind::store_for(crate::dams::material()).and_then(built)
        .or_else(|| built(BuildingKind::home()))
}

pub fn wake(sim: &mut SimState, who: BeaverId) {
    if let Some(ag) = sim.agents.by_id.get_mut(&who) { ag.next_work_probe = 0.0; }
}

pub fn wake_idle(sim: &mut SimState) {
    for ag in sim.agents.by_id.values_mut() {
        if matches!(ag.task, Task::Idle | Task::Rest) || matches!(ag.assignment, Some(Assignment::Build(_) | Assignment::Mend(_))) {
            ag.next_work_probe = 0.0;
        }
    }
}

pub fn has_good_source(sim: &SimState, pond: crate::ponds::PondId, good: Good) -> bool {
    open_stores_in_pond(sim, pond, good).any(|b| sim.buildings.stores.stock_of(b.id, good) > WORK_EPS)
        || sim.work.piles.items.iter().any(|p| p.good == good && p.amount > WORK_EPS && crate::stock::pile_open(sim, pond, p))
}

pub fn is_site(sim: &SimState, p: &Workplace) -> bool {
    p.is_open_site() && sim.buildings.building(p.building).is_some_and(|b| {
        !b.is_complete() || sim.maintenance.jobs.get(&b.id).is_some_and(|&r| r != crate::maintenance::Refit::Repair)
    })
}

pub fn place_open(sim: &SimState, p: &Workplace) -> bool {
    !p.paused && sim.buildings.building(p.building).is_some_and(|b| {
        (b.operational() || is_site(sim, p)) && !sim.buildings.unusable(b, &sim.water.depth)
    })
}

pub fn place_needs_builders(sim: &SimState, b: BuildingId) -> bool {
    crate::work::needs_work(sim, b, false)
}

pub fn place_needs_menders(sim: &SimState, b: BuildingId) -> bool {
    crate::work::needs_work(sim, b, true)
}

pub fn mark_mending(sim: &mut SimState, b: BuildingId) {
    if sim.buildings.building(b).is_some_and(|x| crate::maintenance::needs_mending(sim, x)) {
        sim.maintenance.mending.insert(b);
    }
}

pub fn builders_on(sim: &SimState, b: BuildingId) -> usize {
    sim.agents.by_id.values().filter(|a| a.assignment == Some(Assignment::Build(Some(b)))).count()
}
pub fn menders_on(sim: &SimState, b: BuildingId) -> usize {
    sim.agents.by_id.values().filter(|a| a.assignment == Some(Assignment::Mend(Some(b)))).count()
}
pub fn site_workers(sim: &SimState, b: BuildingId) -> usize {
    builders_on(sim, b) + if sim.maintenance.jobs.contains_key(&b) { menders_on(sim, b) } else { 0 }
}

pub fn site_stalled(sim: &SimState, p: &Workplace) -> bool {
    let pond = crate::ponds::pond_of_building(sim, p.building);
    p.site.as_ref().is_some_and(|s| !s.labour_open() && s.needed.iter().all(|n| {
        s.missing(n.0) <= WORK_EPS
            || (promised(sim, Dest::Work(Spot::building(p.building)), n.0, None) <= WORK_EPS && !has_good_source(sim, pond, n.0))
    }))
}
pub fn site_waits_on(sim: &SimState, p: &Workplace) -> Option<Good> {
    let s = p.site.as_ref()?;
    site_stalled(sim, p).then(|| s.needed.iter().map(|n| n.0).find(|&g| s.missing(g) > WORK_EPS)).flatten()
}
pub fn gathering_available(sim: &SimState, a: Assignment) -> bool {
    let from = match a {
        Assignment::Area(_, area) | Assignment::Strata(_, area) => area.centre(),
        Assignment::Resource(id, _) => sim.resources.get(id).map_or((0, 0), |r| r.cell),
        _ => (0, 0),
    };
    Gather::resolve(sim, None, a).is_some_and(|j| j.pick(sim, from).is_some())
}

pub fn go_cell(sim: &SimState, from: Cell, target: Cell, radius: usize, taken: &BTreeSet<Cell>) -> Option<Cell> {
    let ok = |c: Cell| !taken.contains(&c)
        && matches!(sim.nav.surface_at(c), Some(Surface::Land | Surface::Water | Surface::Canal | Surface::Dam | Surface::Thicket | Surface::LodgeEntrance | Surface::Lock))
        && (c == from || sim.nav.may_reach(from, [c]));
    if ok(target) { return Some(target); }
    for r in 1..=radius {
        let best = (target.1.saturating_sub(r)..=target.1 + r)
            .flat_map(|y| (target.0.saturating_sub(r)..=target.0 + r).map(move |x| (x, y)))
            .filter(|&(x, y)| x.abs_diff(target.0).max(y.abs_diff(target.1)) == r && ok((x, y)))
            .min_by_key(|&c| (dist2(c, target), c));
        if best.is_some() { return best; }
    }
    None
}

pub fn start_order(sim: &mut SimState, ag: &mut Agent, order: Assignment) -> bool {
    match order {
        Assignment::Go(target) => {
            let Some(cell) = go_cell(sim, ag.cell, target, 8, &BTreeSet::new()) else { return false };
            sim.work.vacate(ag.id);
            ag.reset_for(Some(Assignment::Go(cell)));
            true
        }
        Assignment::Work(b) => {
            if ag.is_mender() && place_needs_menders(sim, b) {
                mark_mending(sim, b);
                sim.work.vacate(ag.id);
                ag.reset_for(Some(Assignment::Mend(Some(b))));
                return true;
            }
            if place_needs_builders(sim, b) {
                sim.work.vacate(ag.id);
                ag.reset_for(Some(Assignment::Build(Some(b))));
                return true;
            }
            if let Some((slot, _, _)) = crate::jobs::empty_slot(sim, b, None)
                && crate::jobs::seat_in_workplace(sim, b, slot, ag.id).is_ok()
            {
                ag.reset_for(None);
                return true;
            }
            if place_needs_menders(sim, b) {
                mark_mending(sim, b);
                sim.work.vacate(ag.id);
                ag.reset_for(Some(Assignment::Mend(Some(b))));
                return true;
            }
            false
        }
        a => {
            if matches!(a, Assignment::Resource(id, _) if sim.resources.get(id).is_none_or(|r| !gatherable(r) || !tools_at_hand(sim, r.kind))) { return false; }
            if matches!(a, Assignment::Area(k, _) if !tools_at_hand(sim, k)) { return false; }
            if matches!(a, Assignment::Strata(r, _) if r.strata().is_none()) { return false; }
            if let Assignment::Mend(Some(b)) = a { mark_mending(sim, b); }
            sim.work.vacate(ag.id);
            ag.reset_for(Some(a));
            true
        }
    }
}

pub fn advance_queue(sim: &mut SimState, ag: &mut Agent) -> bool {
    while let Some(order) = ag.queue.pop_front() {
        if start_order(sim, ag, order) { return true; }
    }
    false
}

pub fn pace(nav: &NavGrid, ag: &Agent) -> f32 {
    let surface = nav.surface_at(ag.cell);
    let dry = !matches!(surface, Some(Surface::Water | Surface::LodgeEntrance | Surface::Canal | Surface::Lock));
    let base = (if dry { ag.speed } else { ag.swim_speed }).max(0.1);
    let Some(load) = ag.load.as_ref() else { return base };
    let good = load.good.row();
    if good.floats && surface == Some(Surface::Canal) && nav.floats(ag.cell) { return base; }
    let raw = if dry { good.land_pace } else { good.pace };
    base * (raw + (1.0 - raw.min(1.0)) * ag.load_ease)
}

pub fn travel_pace(nav: &NavGrid, ag: &Agent) -> f32 {
    match ag.task {
        Task::Raft { leg: 1 | 3 | 5, .. } => crate::raft_landing::RAFT_PACE * ag.swim_speed.max(0.1),
        _ => pace(nav, ag),
    }
}

pub fn follow(nav: &mut NavGrid, ag: &mut Agent, now: f64, dt_days: f32) -> bool {
    let p = travel_pace(nav, ag);
    let added = dt_days * MOVE_COST_PER_DAY * p;
    let mut budget = ag.step_frac + added;
    let mut moved = false;
    let mut consumed = 0usize;
    ag.trail.clear();
    loop {
        let Some(path) = ag.path.as_mut() else { break };
        let Some(&(next, gait)) = path.steps.get(consumed) else { ag.path = None; break };
        let cost = nav.move_cost(ag.cell, next, p).unwrap_or_else(|| crate::nav::step_length(ag.cell, next));
        ag.gait = gait;
        if budget < cost {
            if consumed > 0 { path.steps.drain(..consumed); }
            ag.step_frac = budget;
            return moved;
        }
        if nav.advance(ag.id, ag.cell, next).is_err() { ag.path = None; break; }
        budget -= cost;
        let rem = if added > 0.0 { (budget / added).clamp(0.0, 1.0) } else { 0.0 };
        ag.cell = next;
        ag.trail.push((next, gait));
        ag.history.push_back((now - dt_days as f64 * rem as f64, next, gait));
        consumed += 1;
        ag.inside = nav.surface_at(next) == Some(Surface::LodgeInside);
        moved = true;
    }
    ag.step_frac = 0.0;
    moved
}

pub fn note(ag: &mut Agent, progressed: bool) {
    ag.stuck_ticks = if progressed { 0 } else { ag.stuck_ticks.saturating_add(1) };
}

pub fn safe_path(sim: &SimState, who: BeaverId, sight: f32, from: Cell, goal: Goal) -> Option<Path> {
    let ok = match goal {
        Goal::Cell(c) => crate::predators::may_reach_safe(sim, from, &[c]),
        Goal::Beside(c) => crate::predators::may_reach_safe_beside(sim, from, &[c]),
    };
    if !ok { return None; }
    match crate::predators::SafeFilter::for_beaver(sim, who, sight, from) {
        Some(f) => sim.nav.find_path_where(who, from, goal, |c| f.allow(sim, c)),
        None => sim.nav.find_path(who, from, goal),
    }
}

pub fn safe_path_beside(sim: &SimState, who: BeaverId, sight: f32, from: Cell, targets: &[Cell]) -> Option<Path> {
    if !crate::predators::may_reach_safe_beside(sim, from, targets) { return None; }
    match crate::predators::SafeFilter::for_beaver(sim, who, sight, from) {
        Some(f) => sim.nav.find_path_beside_any_where(who, from, targets, |c| f.allow(sim, c)),
        None => sim.nav.find_path_beside_any(who, from, targets),
    }
}

pub fn safe_path_onto(sim: &SimState, who: BeaverId, sight: f32, from: Cell, cells: &[Cell]) -> Option<Path> {
    if !crate::predators::may_reach_safe(sim, from, cells) { return None; }
    match crate::predators::SafeFilter::for_beaver(sim, who, sight, from) {
        Some(f) => sim.nav.find_path_onto_any_where(who, from, cells, |c| f.allow(sim, c)),
        None => sim.nav.find_path_onto_any(who, from, cells),
    }
}

pub fn can_reach_beside(sim: &SimState, who: Option<BeaverId>, from: Cell, cells: &[Cell]) -> bool {
    if who.is_some() && !sim.predators.wolves.is_empty() {
        return crate::predators::may_reach_safe_beside(sim, from, cells);
    }
    cells.iter().any(|&c| sim.nav.may_reach_beside(from, c))
}

pub fn walk_raw(sim: &mut SimState, ag: &mut Agent, dt: f32, find: impl FnOnce(&SimState, &Agent) -> Option<Path>) -> Option<bool> {
    if ag.path.is_none() {
        ag.path = find(sim, ag);
        if ag.path.is_none() {
            note(ag, false);
            return None;
        }
    }
    let moved = follow(&mut sim.nav, ag, sim.time_days, dt);
    note(ag, moved || ag.path.is_some());
    Some(moved)
}

pub fn walk(sim: &mut SimState, ag: &mut Agent, dt: f32, find: impl FnOnce(&SimState, &Agent) -> Option<Path>) -> Option<bool> {
    if ag.path.is_some()
        && let Some(f) = crate::predators::SafeFilter::for_beaver(sim, ag.id, ag.sight, ag.cell)
        && ag.path.as_ref().is_some_and(|p| p.steps.iter().any(|s| !f.allow(sim, s.0)))
    {
        ag.path = None;
    }
    walk_raw(sim, ag, dt, find)
}

pub fn walk_beside(sim: &mut SimState, ag: &mut Agent, dt: f32, cells: &[Cell]) -> Option<bool> {
    if cells.is_empty() { ag.path = None; note(ag, false); return None; }
    if cells.iter().any(|c| c.0.abs_diff(ag.cell.0) + c.1.abs_diff(ag.cell.1) <= 1) {
        ag.path = None;
        return Some(true);
    }
    walk(sim, ag, dt, |sim, ag| safe_path_beside(sim, ag.id, ag.sight, ag.cell, cells)).map(|_| false)
}

pub fn abandon(ag: &mut Agent) {
    ag.path = None;
    ag.task = carry_task(ag.load);
}

pub fn dist2(a: Cell, b: Cell) -> usize { a.0.abs_diff(b.0).pow(2) + a.1.abs_diff(b.1).pow(2) }
pub fn cell_dist(a: Cell, b: Cell) -> f32 { (dist2(a, b) as f32).sqrt() }
pub fn place_dist(sim: &SimState, from: Cell, b: BuildingId) -> usize { place_cells(sim, b).into_iter().map(|c| dist2(c, from)).min().unwrap_or(usize::MAX) }
pub fn place_cells(sim: &SimState, id: BuildingId) -> Vec<Cell> {
    sim.buildings.building(id).map(|b| b.cells().collect()).unwrap_or_default()
}
pub fn spend_of(sim: &SimState, ag: &Agent, at: BuildingId) -> Spend {
    if ag.is_mender() || sim.maintenance.jobs.contains_key(&at) { Spend::Upkeep } else { Spend::Build }
}
pub use crate::stock::{open_stores, open_stores_in_pond};

pub fn route_beside(sim: &SimState, who: BeaverId, sight: f32, from: Cell, cells: &[Cell]) -> Option<(f32, Cell, Path)> {
    if cells.iter().any(|c| c.0.abs_diff(from.0) + c.1.abs_diff(from.1) == 1) {
        return Some((0.0, from, Path { steps: Vec::new(), cost: 0.0 }));
    }
    let path = safe_path_beside(sim, who, sight, from, cells)?;
    let end = path.steps.last().map_or(from, |s| s.0);
    Some((path.cost, end, path))
}

pub fn nearest_by_route<K: Copy + Ord>(sim: &SimState, ag: &Agent, to: &[Cell], places: impl Iterator<Item = (K, Vec<Cell>)>) -> Option<(K, Path)> {
    let steps = |a: &[Cell], b: &[Cell]| a.iter().flat_map(|p| b.iter().map(move |q| p.0.abs_diff(q.0).max(p.1.abs_diff(q.1)))).min().unwrap_or(0).saturating_sub(1);
    let mut ranked: Vec<(f32, K, Vec<Cell>)> = places.map(|(k, cells)| {
        let on = if to.is_empty() { 0.0 } else { sim.nav.minimum_cost(steps(&cells, to)) };
        (sim.nav.minimum_cost(steps(&[ag.cell], &cells)) + on, k, cells)
    }).collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut best: Option<(f32, K, Path)> = None;
    for (bound, k, cells) in ranked {
        if best.as_ref().is_some_and(|(cost, _, _)| bound > *cost) { break; }
        let Some((there, at, path)) = route_beside(sim, ag.id, ag.sight, ag.cell, &cells) else { continue };
        let on = if to.is_empty() { 0.0 } else { let Some((c, _, _)) = route_beside(sim, ag.id, ag.sight, at, to) else { continue }; c };
        let cost = there + on;
        if best.as_ref().is_none_or(|(c, b, _)| cost.total_cmp(c).then(k.cmp(b)).is_lt()) { best = Some((cost, k, path)); }
    }
    best.map(|(_, k, p)| (k, p))
}

pub fn find_source_min(sim: &SimState, ag: &Agent, to: &[Cell], good: Good, want: f32, min: f32) -> Option<Source> {
    let pond = crate::ponds::pond_of_beaver(sim, ag.id);
    let mut sources: Vec<(Source, f32, Vec<Cell>)> = open_stores_in_pond(sim, pond, good)
        .filter(|b| place_in_lodge_range(sim, ag.id, b.id))
        .filter_map(|b| {
            let id = b.id;
            let amt = sim.buildings.stores.stock_of(id, good);
            if amt < min || amt <= WORK_EPS { return None; }
            let c = place_cells(sim, id);
            (c.iter().any(|&cell| sim.nav.may_reach_beside(ag.cell, cell))).then_some((Source::Store(id), amt, c))
        })
        .collect();
    sources.extend(sim.work.piles.items.iter()
        .filter(|p| p.good == good && p.amount >= min && p.amount > WORK_EPS && crate::stock::pile_open(sim, pond, p) && in_lodge_range(sim, ag.id, p.cell) && !crate::predators::in_view(sim, p.cell) && sim.nav.may_reach_beside(ag.cell, p.cell))
        .map(|p| (Source::Pile(p.id), p.amount, vec![p.cell])));
    if sources.is_empty() { return None; }
    let pick = |floor: f32| nearest_by_route(sim, ag, to, sources.iter().filter(|s| s.1 >= floor.max(min)).map(|s| (s.0, s.2.clone()))).map(|(s, _)| s);
    pick(want).or_else(|| pick(min))
}

pub fn find_source(sim: &SimState, ag: &Agent, to: &[Cell], good: Good, want: f32) -> Option<Source> {
    find_source_min(sim, ag, to, good, want, WORK_EPS)
}

pub fn home_of(sim: &SimState, who: BeaverId) -> Option<&Building> {
    let id = sim.colony.beaver(who)?.lodge?;
    sim.buildings.building(id).filter(|b| b.is_complete())
}

pub fn route_home(sim: &SimState, who: BeaverId, sight: f32, from: Cell) -> Option<Path> {
    let cells = |b: &Building| b.cells().collect::<Vec<_>>();
    match home_of(sim, who) {
        Some(b) => safe_path_onto(sim, who, sight, from, &cells(b)),
        None => sim.buildings.buildings.iter().filter(|b| b.is_home_ready())
            .filter_map(|b| safe_path_onto(sim, who, sight, from, &cells(b)))
            .min_by(|a, b| a.cost.total_cmp(&b.cost)),
    }
}

pub fn producer(sim: &SimState, ag: &Agent) -> Producer {
    match (sim.work.slot_of(ag.id), ag.assignment) {
        (Some((b, _, _)), _) => Producer::Building(b),
        (None, Some(_)) => Producer::Order,
        (None, None) => Producer::Other,
    }
}

pub fn stow(sim: &mut SimState, owner: BuildingId, load: Load, who: Producer) -> Result<f32, crate::buildings::StoresError> {
    let amt = load.amount.min(sim.buildings.store_space(owner, load.good));
    if load.booked { sim.buildings.stores.put_at(owner, load.good, amt) }
    else { sim.buildings.stores.produce_at(owner, crate::ponds::pond_of_building(sim, owner), load.good, amt, who) }
}

pub fn load_pond(sim: &SimState, who: BeaverId) -> crate::ponds::PondId {
    sim.ponds.load_owners.get(&who).copied().unwrap_or_else(|| crate::ponds::pond_of_beaver(sim, who))
}

pub fn set_load(sim: &mut SimState, ag: &mut Agent, load: Load, owner: crate::ponds::PondId) {
    sim.ponds.load_owners.insert(ag.id, owner);
    ag.load = Some(load);
}

pub fn drop_owned(sim: &mut SimState, cell: Cell, load: Load, owner: crate::ponds::PondId) {
    let id = sim.work.piles.drop_load(cell, load.good, load.amount, sim.time_days, load.booked);
    if let Some(id) = id {
        sim.ponds.pile_owners.insert(id, owner);
    }
}

pub fn drop_load(sim: &mut SimState, ag: &mut Agent) {
    if let Some(load) = ag.load.take() {
        drop_owned(sim, ag.cell, load, load_pond(sim, ag.id));
        sim.ponds.load_owners.remove(&ag.id);
    }
    ag.path = None;
    ag.task = Task::Idle;
    note(ag, true);
}

pub fn record_carry_deeds(sim: &mut SimState, ag: &Agent, at: BuildingId, good: Good, amount: f32, booked: bool) {
    if amount <= 0.0 { return; }
    let kind = sim.buildings.building(at).map_or(BuildingKind::dam(), |b| b.kind);
    let rec = sim.deeds.of(ag.id);
    *rec.carried.entry((good, kind)).or_default() += amount;
    if booked { rec.hauled += amount; }
}

pub fn promised(sim: &SimState, to: Dest, good: Good, except: Option<BeaverId>) -> f32 {
    sim.agents.by_id.values().filter(|a| except != Some(a.id)).map(|a| match (&a.task, a.load) {
        (Task::Move { to: t, .. }, Some(l)) if *t == to && l.good == good => l.amount,
        (Task::Move { from: Some(Source::Pile(pid)), to: t, good: g, .. }, None) if *t == to && *g == good => {
            sim.work.piles.get(*pid).filter(|p| p.good == good).map_or(0.0, |p| p.amount.min(load_cap(sim, a.id, good)))
        }
        (Task::Move { to: t, good: g, .. }, None) if *t == to && *g == good => load_cap(sim, a.id, good),
        _ => 0.0,
    }).sum()
}


pub fn gatherable(r: &Resource) -> bool {
    match r.kind.behaviour() {
        Behaviour::Tree => crate::forestry::fellable(r),
        Behaviour::Felled => r.amount > 0.0 || r.branches > 0.0,
        Behaviour::FoodPlant => !r.seedling && r.amount >= crate::resources::PLANT_BARE,
    }
}

pub fn worth_fetching(sim: &SimState, pond: crate::ponds::PondId, good: Good) -> bool {
    crate::ponds::pond_store_space(sim, pond, good) > EPS
}

pub fn drop_spots(sim: &SimState, pond: crate::ponds::PondId, good: Good, from: Cell) -> Vec<Cell> {
    let stores: Vec<Cell> = open_stores_in_pond(sim, pond, good).map(|b| { let (w, h) = b.kind.spec().footprint; (b.pos.0 + w / 2, b.pos.1 + h / 2) }).collect();
    if !stores.is_empty() { return stores; }
    let lodges: Vec<Cell> = sim.buildings.buildings.iter().filter(|b| b.is_home_ready() && crate::ponds::pond_of_building(sim, b.id) == pond).map(|b| b.pos).collect();
    if lodges.is_empty() { vec![from] } else { lodges }
}

pub fn strata_harvest_limit(sim: &SimState, cell: Cell, role: Job) -> f32 {
    let Some(st) = role.strata() else { return 0.0 };
    let n = sim.world.size;
    if cell.0 >= n || cell.1 >= n { return 0.0; }
    let i = cell.1 * n + cell.0;
    let active = sim.water.env.strata.active[st.material.idx()][i];
    if active < st.min_active { return 0.0; }
    let ds = sim.water.depth.as_slice();
    let depth = ds[i];
    if depth > st.max_water || sim.water.canal.as_slice()[i] { return 0.0; }
    if !st.wet_only {
        return active;
    }
    let hs = sim.height.as_slice();
    let mut adj_wse = f32::NEG_INFINITY;
    for j in crate::water::neighbours4(n, i) {
        if ds[j] > 0.01 {
            adj_wse = adj_wse.max(hs[j] + ds[j]);
        }
    }
    let wet_nb = adj_wse.is_finite();
    if depth <= 0.01 && sim.water.env.groundwater.moisture[i] < crate::resources::MUD_MIN_MOISTURE && !wet_nb {
        return 0.0;
    }
    let z0 = sim.world.height.as_slice()[i];
    let z = hs[i];
    let mut floor = z0 - if depth <= 0.01 { crate::resources::MUD_MAX_BANK_CUT } else { crate::resources::MUD_MAX_BANK_CUT * 2.0 };
    if depth <= 0.01 && wet_nb && z0 > adj_wse {
        floor = floor.max(adj_wse + crate::resources::MUD_BANK_FREEBOARD);
    }
    let room = (z - floor).max(0.0);
    if room <= 1.0e-4 { 0.0 } else { active.min(room) }
}

pub fn strata_raw_amount(sim: &SimState, cell: Cell, role: Job) -> f32 {
    let Some(st) = role.strata() else { return 0.0 };
    let dz = strata_harvest_limit(sim, cell, role);
    if dz <= 0.0 { return 0.0; }
    let area = sim.water.cell_m * sim.water.cell_m;
    dz * area / st.m3_per_unit
}

pub fn strata_cell_clear(sim: &SimState, cell: Cell) -> bool {
    let n = sim.world.size;
    if cell.0 >= n || cell.1 >= n { return false; }
    let r = crate::resources::DAM_PROTECT_RADIUS;
    let x0 = cell.0.saturating_sub(r);
    let x1 = (cell.0 + r).min(n - 1);
    let y0 = cell.1.saturating_sub(r);
    let y1 = (cell.1 + r).min(n - 1);
    let dh = sim.water.dam_height.as_slice();
    for y in y0..=y1 {
        let row = y * n;
        for x in x0..=x1 {
            if dh[row + x] > 0.0 { return false; }
        }
    }
    if sim.fields.field_at(cell).is_some() || sim.resources.boulder_at(cell) { return false; }
    if sim.resources.at(cell).any(|res| res.is_solid()) { return false; }
    for b in &sim.buildings.buildings {
        if let Some(d) = b.dam.as_deref() {
            if d.cells.iter().any(|dc| dc.cell.0.abs_diff(cell.0) <= r && dc.cell.1.abs_diff(cell.1) <= r) {
                return false;
            }
        } else if let Some(k) = b.canal.as_deref() {
            if k.cells.iter().any(|cc| cc.cell == cell) { return false; }
        } else {
            let (w, h) = b.kind.spec().footprint;
            if cell.0 >= b.pos.0 && cell.0 < b.pos.0 + w && cell.1 >= b.pos.1 && cell.1 < b.pos.1 + h {
                return false;
            }
        }
    }
    true
}

pub fn strata_amount(sim: &SimState, cell: Cell, role: Job) -> f32 {
    let raw = strata_raw_amount(sim, cell, role);
    if raw > 0.0 && strata_cell_clear(sim, cell) { raw } else { 0.0 }
}

pub struct Gather { pub kinds: &'static [ResourceKind], pub strata: Option<Job>, pub area: Option<Area>, pub only: Option<ResourceId>, pub role: Option<Job>, pub who: Option<BeaverId>, pub frozen: bool }

impl Gather {
    pub fn resolve(sim: &SimState, who: Option<BeaverId>, a: Assignment) -> Option<Self> {
        let f = frozen(sim);
        match a {
            Assignment::Resource(id, _) => sim.resources.get(id).filter(|r| gatherable(r) && tools_at_hand(sim, r.kind))
                .map(|_| Self { kinds: &[], strata: None, area: None, only: Some(id), role: None, who, frozen: f }),
            Assignment::Area(kind, area) if tools_at_hand(sim, kind) => Some(Self {
                kinds: kind.gather_sources(), strata: None, area: Some(area), only: None, role: Some(crate::jobs::gather_role(kind)), who, frozen: f,
            }),
            Assignment::Strata(role, area) if role.strata().is_some() => Some(Self {
                kinds: &[], strata: Some(role), area: Some(area), only: None, role: Some(role), who, frozen: f,
            }),
            _ => None,
        }
    }
    pub fn for_slot(sim: &SimState, who: BeaverId, b: BuildingId, slot: usize) -> Option<Self> {
        let p = sim.work.place(b).filter(|p| !p.paused)?;
        let role = p.slots.get(slot)?.role;
        if role.strata().is_some() {
            return Some(Self { kinds: &[], strata: Some(role), area: lodge_area(sim, who), only: None, role: Some(role), who: Some(who), frozen: frozen(sim) });
        }
        let kind = crate::jobs::gather_kind(role).filter(|&k| tools_at_hand(sim, k))?;
        Some(Self { kinds: kind.gather_sources(), strata: None, area: lodge_area(sim, who), only: None, role: Some(crate::jobs::gather_role(kind)), who: Some(who), frozen: frozen(sim) })
    }
    pub fn forages(&self) -> bool { self.kinds.iter().any(|k| k.is_food_plant()) }
    pub fn ground_good(&self) -> Option<Good> {
        if let Some(role) = self.strata { return role.strata().map(|s| s.good); }
        if self.forages() { Some(Good::food()) } else { self.kinds.first().and_then(|k| k.good()) }
    }
    pub fn good_of(&self, r: &Resource) -> Good { if r.kind.is_felled() && self.forages() { Good::food() } else { r.kind.good().expect("gathered yields good") } }
    pub fn permits(&self, fields: &crate::fields::Fields, r: &Resource, continuing: bool) -> bool {
        if self.strata.is_some() || self.only.is_some_and(|id| id != r.id) || self.area.is_some_and(|a| !a.contains(r.cell)) || (self.frozen && r.kind.row().freezes) {
            return false;
        }
        let wanted = if self.forages() && r.kind.is_felled() { r.bark > 0.0 } else { gatherable(r) };
        wanted && (self.only.is_some() || self.kinds.contains(&r.kind))
            && (self.only.is_some() || fields.allows_gather(r, continuing))
    }
    pub fn permits_strata(&self, sim: &SimState, cell: Cell, role: Job) -> bool {
        self.strata == Some(role)
            && !(self.frozen && role.freezes())
            && self.area.is_none_or(|a| a.contains(cell))
            && strata_amount(sim, cell, role) > 0.0
    }
    pub fn open(&self, sim: &SimState, r: &Resource, claimed: usize) -> bool {
        self.permits(&sim.fields, r, false)
            && self.who.is_none_or(|w| in_lodge_range(sim, w, r.cell))
            && (self.only.is_some() || claimed < r.kind.row().gatherers)
            && !crate::predators::in_view(sim, r.cell)
            && match (self.who, self.role) { (Some(w), Some(role)) => within_shore(sim, w, role, r.cell), _ => true }
            && sim.agents.unreachable.get(&r.id).is_none_or(|&until| sim.time_days >= until)
    }
    pub fn open_target(&self, sim: &SimState, target: CollectTarget, except: BeaverId) -> bool {
        let claimed = sim.agents.by_id.values()
            .filter(|a| a.id != except && matches!(a.task, Task::Collect { target: t, .. } if t == target))
            .count();
        let pond = self.who.map_or(crate::ponds::PondId::NONE, |w| crate::ponds::pond_of_beaver(sim, w));
        match target {
            CollectTarget::Resource(id) => sim.resources.get(id).is_some_and(|r| {
                self.open(sim, r, claimed) && ((self.only.is_some() && r.kind.is_tree()) || worth_fetching(sim, pond, self.good_of(r)))
            }),
            CollectTarget::Strata(cell, role) => {
                let Some(st) = role.strata() else { return false };
                self.permits_strata(sim, cell, role)
                    && self.who.is_none_or(|w| in_lodge_range(sim, w, cell))
                    && claimed < crate::resources::CELL_GATHERERS
                    && !crate::predators::in_view(sim, cell)
                    && self.who.is_none_or(|w| within_shore(sim, w, role, cell))
                    && sim.agents.unreachable_cells.get(&cell).is_none_or(|&until| sim.time_days >= until)
                    && worth_fetching(sim, pond, st.good)
            }
        }
    }
    fn pick_strata(&self, sim: &SimState, from: Cell, role: Job) -> Option<Cell> {
        let st = role.strata()?;
        if self.frozen && role.freezes() { return None; }
        let pond = self.who.map_or_else(|| crate::ponds::pond_of_cell(sim, from), |w| crate::ponds::pond_of_beaver(sim, w));
        if !worth_fetching(sim, pond, st.good) { return None; }
        let n = sim.world.size;
        if n == 0 { return None; }
        let max_c = n - 1;
        let area = self.area.unwrap_or(Area { min: (0, 0), max: (max_c, max_c) });
        let (x0, x1) = (area.min.0.min(max_c), area.max.0.min(max_c));
        let (y0, y1) = (area.min.1.min(max_c), area.max.1.min(max_c));
        let mut claims: std::collections::HashMap<Cell, usize> = std::collections::HashMap::new();
        for a in sim.agents.by_id.values() {
            if let Task::Collect { target: CollectTarget::Strata(c, _), .. } = a.task {
                *claims.entry(c).or_insert(0) += 1;
            }
        }
        let anchor = self.who.and_then(|w| lodge_anchor(sim, w));
        let r2 = crate::colony::LODGE_RADIUS * crate::colony::LODGE_RADIUS;
        let shore_max = self.who.and_then(|w| crate::ponds::shore_limit(sim, crate::ponds::pond_of_beaver(sim, w), role));
        let nav_w = sim.nav.surface.width();
        let has_wolf = crate::predators::has_threat(sim, self.who, from);
        let drops = drop_spots(sim, pond, st.good, from);
        let cx = from.0.clamp(x0, x1);
        let cy = from.1.clamp(y0, y1);
        let max_r = cx.abs_diff(x0).max(cx.abs_diff(x1)).max(cy.abs_diff(y0)).max(cy.abs_diff(y1));
        let mut best: Option<((u32, std::cmp::Reverse<u32>, Cell), Cell)> = None;
        for rad in 0..=max_r {
            if best.as_ref().is_some_and(|((c, _, _), _)| (rad as f32 * 16.0) as u32 > *c) { break; }
            let rx0 = cx.saturating_sub(rad).max(x0);
            let rx1 = (cx + rad).min(x1);
            let ry0 = cy.saturating_sub(rad).max(y0);
            let ry1 = (cy + rad).min(y1);
            for y in ry0..=ry1 {
                for x in rx0..=rx1 {
                    if rad > 0 && x != rx0 && x != rx1 && y != ry0 && y != ry1 { continue; }
                    let cell = (x, y);
                    if let Some(an) = anchor && dist2(an, cell) > r2 { continue; }
                    if let Some(max) = shore_max && sim.agents.shore.1.get(y * nav_w + x).is_some_and(|&d| d > max) { continue; }
                    let raw = strata_raw_amount(sim, cell, role);
                    if raw <= 0.0 { continue; }
                    let walk = cell_dist(from, cell);
                    if best.as_ref().is_some_and(|((c, _, _), _)| (walk * 16.0) as u32 > *c) { continue; }
                    if claims.get(&cell).copied().unwrap_or(0) >= crate::resources::CELL_GATHERERS { continue; }
                    if has_wolf && crate::predators::in_view(sim, cell) { continue; }
                    if sim.agents.unreachable_cells.get(&cell).is_some_and(|&until| sim.time_days < until) { continue; }
                    if !strata_cell_clear(sim, cell) { continue; }
                    if !can_reach_beside(sim, self.who, from, &[cell]) { continue; }
                    let haul = drops.iter().map(|&d| cell_dist(cell, d)).fold(f32::INFINITY, f32::min);
                    let key = (((walk + if haul.is_finite() { haul } else { 0.0 }) * 16.0) as u32, std::cmp::Reverse((raw * 16.0) as u32), cell);
                    if best.as_ref().is_none_or(|(cur, _)| key < *cur) {
                        best = Some((key, cell));
                    }
                }
            }
        }
        best.map(|(_, c)| c)
    }
    pub fn pick(&self, sim: &SimState, from: Cell) -> Option<CollectTarget> {
        if let Some(role) = self.strata {
            return self.pick_strata(sim, from, role).map(|c| CollectTarget::Strata(c, role));
        }
        let pond = self.who.map_or_else(|| crate::ponds::pond_of_cell(sim, from), |w| crate::ponds::pond_of_beaver(sim, w));
        if self.only.is_none() {
            if self.frozen && self.kinds.iter().all(|k| k.row().freezes) { return None; }
            let mut any_wanted = false;
            for &k in self.kinds {
                let g = if k.is_felled() && self.forages() { Good::food() } else if let Some(g) = k.good() { g } else { continue };
                if worth_fetching(sim, pond, g) { any_wanted = true; break; }
            }
            if !any_wanted { return None; }
        }
        let mut claims: std::collections::HashMap<ResourceId, usize> = std::collections::HashMap::new();
        if self.only.is_none() {
            for a in sim.agents.by_id.values() {
                if let Task::Collect { target: CollectTarget::Resource(target), .. } = a.task {
                    *claims.entry(target).or_insert(0) += 1;
                }
            }
        }
        let anchor = self.who.and_then(|w| lodge_anchor(sim, w));
        let r2 = crate::colony::LODGE_RADIUS * crate::colony::LODGE_RADIUS;
        let shore_max = match (self.who, self.role) {
            (Some(w), Some(role)) => crate::ponds::shore_limit(sim, crate::ponds::pond_of_beaver(sim, w), role),
            _ => None,
        };
        let nav_w = sim.nav.surface.width();
        let has_wolf = crate::predators::has_threat(sim, self.who, from);
        let rank = |r: &Resource| self.kinds.iter().position(|&k| k == r.kind.row().alike.unwrap_or(r.kind)).unwrap_or(0);
        let min_dense_rk = self.kinds.iter().enumerate()
            .filter(|(_, k)| k.is_tree() || k.is_food_plant())
            .map(|(i, _)| i).min();
        let has_sparse = self.kinds.iter().any(|k| !k.is_tree() && !k.is_food_plant());
        let mut drops: PerId<Good, Option<Vec<Cell>>> = PerId::default();
        let mut wanted: PerId<Good, Option<bool>> = PerId::default();
        let mut best: Option<((usize, u32, ResourceId), ResourceId)> = None;
        let mut consider = |r: &Resource| -> Option<f32> {
            if !self.permits(&sim.fields, r, false) { return None; }
            if let Some(a) = anchor && dist2(a, r.cell) > r2 { return None; }
            if let Some(max) = shore_max && sim.agents.shore.1.get(r.cell.1 * nav_w + r.cell.0).is_some_and(|&d| d > max) { return None; }
            let walk = cell_dist(from, r.cell);
            let rk = rank(r);
            if best.as_ref().is_some_and(|((k, c, _), _)| (rk, (walk * 16.0) as u32) > (*k, *c)) { return None; }
            if self.only.is_none() && claims.get(&r.id).copied().unwrap_or(0) >= r.kind.row().gatherers { return None; }
            if has_wolf && crate::predators::in_view(sim, r.cell) { return None; }
            if sim.agents.unreachable.get(&r.id).is_some_and(|&until| sim.time_days < until) { return None; }
            if !can_reach_beside(sim, self.who, from, &[r.cell]) { return None; }
            let good = self.good_of(r);
            if !(self.only.is_some() && r.kind.is_tree()) && !*wanted[good].get_or_insert_with(|| worth_fetching(sim, pond, good)) { return None; }
            let haul = drops[good].get_or_insert_with(|| drop_spots(sim, pond, good, from)).iter().map(|&d| cell_dist(r.cell, d)).fold(f32::INFINITY, f32::min);
            let key = (rk, ((walk + if haul.is_finite() { haul } else { 0.0 }) * 16.0) as u32, r.id);
            if best.as_ref().is_none_or(|(cur, _)| key < *cur)
            {
                best = Some((key, r.id));
                if let Some(mr) = min_dense_rk {
                    if rk < mr { return Some(-1.0); }
                    if rk == mr { return Some(key.1 as f32 / 16.0); }
                }
            }
            None
        };
        if let Some(id) = self.only {
            if let Some(r) = sim.resources.get(id) { consider(r); }
        } else if let Some(a) = self.area {
            let mut sparse_wins = false;
            if has_sparse {
                for r in sim.resources.sparse_in(a.min, a.max) {
                    if consider(r).is_some_and(|b| b < 0.0) { sparse_wins = true; }
                }
            }
            if min_dense_rk.is_some() && !sparse_wins {
                sim.resources.visit_rings(from, a.min, a.max, consider);
            }
        } else {
            for r in sim.resources.items() { consider(r); }
        }
        best.map(|(_, id)| CollectTarget::Resource(id))
    }
}

pub fn next_resource(sim: &SimState, who: Option<BeaverId>, kind: ResourceKind, from: Cell, reach: usize) -> Option<ResourceId> {
    let area = Area { min: (from.0.saturating_sub(reach), from.1.saturating_sub(reach)), max: (from.0 + reach, from.1 + reach) };
    match Gather::resolve(sim, who, Assignment::Area(kind, area))?.pick(sim, from)? {
        CollectTarget::Resource(id) => Some(id),
        CollectTarget::Strata(..) => None,
    }
}

pub fn usable_building(sim: &SimState, b: &Building) -> bool {
    b.is_complete()
        && !sim.buildings.unusable(b, &sim.water.depth)
        && b.operational()
        && sim.work.place(b.id).is_none_or(|p| !p.paused && p.site.is_none())
}

pub enum Duty { None, Collect(Gather), Build(BuildingId), Haul(BuildingId), Raft(BuildingId), Mend(BuildingId), Sentry(BuildingId), Farm }

pub fn duty_at(sim: &SimState, who: BeaverId, b: BuildingId, slot: usize, role: JobDuty) -> Duty {
    if matches!(role, JobDuty::Gather | JobDuty::Haul | JobDuty::Raft | JobDuty::Watch)
        && sim.work.place(b).is_some_and(|p| p.site.is_some())
    { return Duty::None; }
    let worker = crate::ponds::pond_of_beaver(sim, who);
    let site = crate::ponds::pond_of_building(sim, b);
    let construction = matches!(role, JobDuty::Build | JobDuty::Mend);
    if !place_in_lodge_range(sim, who, b) || !(site == worker || construction && crate::ponds::can_work_site(sim, worker, site)) {
        return Duty::None;
    }
    match role {
        JobDuty::Build if place_needs_builders(sim, b) => Duty::Build(b),
        JobDuty::Mend if place_needs_menders(sim, b) => Duty::Mend(b),
        JobDuty::Gather => Gather::for_slot(sim, who, b, slot).map_or(Duty::None, Duty::Collect),
        JobDuty::Haul => Duty::Haul(b),
        JobDuty::Raft if sim.buildings.building(b).is_some_and(|x| x.is_complete()) => Duty::Raft(b),
        JobDuty::Watch if sim.buildings.building(b).is_some_and(|x| x.is_complete()) => Duty::Sentry(b),
        _ => Duty::None,
    }
}

pub fn place_of(sim: &SimState, ag: &Agent) -> Option<(BuildingId, usize, JobDuty)> {
    if let Some((b, slot, r)) = sim.work.slot_of(ag.id) { return Some((b, slot, r.duty())); }
    match ag.assignment {
        Some(Assignment::Build(Some(b))) => Some((b, 0, JobDuty::Build)),
        Some(Assignment::Mend(Some(b))) => Some((b, 0, JobDuty::Mend)),
        _ => None,
    }
}

pub fn duty_of(sim: &SimState, ag: &Agent, can_work: bool) -> Duty {
    if !can_work { return Duty::None; }
    match place_of(sim, ag) {
        Some((b, slot, role)) => duty_at(sim, ag.id, b, slot, role),
        None if ag.assignment == Some(Assignment::Farm) => Duty::Farm,
        None => ag.assignment.and_then(|a| Gather::resolve(sim, Some(ag.id), a)).map_or(Duty::None, Duty::Collect),
    }
}


pub fn spawn_on(sim: &mut SimState, id: BeaverId, cell: Cell) -> Result<(), SpawnError> {
    if sim.colony.beaver(id).is_none() { return Err(SpawnError::NoSuchBeaver); }
    if sim.agents.by_id.contains_key(&id) { return Err(SpawnError::AlreadySpawned); }
    if matches!(sim.nav.surface_at(cell), None | Some(Surface::Solid)) { return Err(SpawnError::CellUnavailable); }
    sim.agents.spawn(id, cell);
    Ok(())
}

pub fn place_beavers(sim: &mut SimState) {
    let mut nav = std::mem::replace(&mut sim.nav, NavGrid::new(1, 1));
    nav.rebuild(sim);
    sim.nav = nav;
    sync_agents(sim);
}

pub fn outside_near(sim: &SimState, from: Cell) -> Cell {
    for want in [&[Surface::Land][..], &[Surface::Water, Surface::Canal][..]] {
        for r in 0..=4usize {
            if let Some(c) = (from.1.saturating_sub(r)..=from.1 + r)
                .flat_map(|y| (from.0.saturating_sub(r)..=from.0 + r).map(move |x| (x, y)))
                .find(|&c| sim.nav.surface_at(c).is_some_and(|s| want.contains(&s)))
            { return c; }
        }
    }
    from
}

pub fn edge_cells(sim: &SimState, from: Cell) -> Vec<Cell> {
    let n = sim.nav.surface.width().min(sim.nav.surface.height());
    let mut out: Vec<Cell> = (0..n).flat_map(|i| [(i, 0), (i, n - 1), (0, i), (n - 1, i)])
        .filter(|&c| matches!(sim.nav.surface_at(c), Some(Surface::Land | Surface::Water | Surface::Canal))).collect();
    out.sort_by_key(|&c| (dist2(c, from), c));
    out.dedup();
    out
}

pub fn sync_agents(sim: &mut SimState) {
    let mut alive = std::collections::HashSet::with_capacity(sim.colony.beavers.len());
    for b in &sim.colony.beavers {
        sim.agents.ages.insert(b.id, b.age_days);
        alive.insert(b.id);
    }
    let since = sim.agents.paired_upto;
    let pairs: Vec<_> = sim.colony.events.iter().rev().take(256).filter_map(|e| match e.event {
        Event::NewFamily { a, b, .. } if e.day > since => Some((e.day, a, b)),
        _ => None,
    }).collect();
    for (day, a, b) in pairs {
        sim.agents.paired_upto = sim.agents.paired_upto.max(day);
        for (who, partner) in [(a, b), (b, a)] { sim.agents.courting.insert(who, Courtship { partner, started: sim.time_days, met: None }); }
    }
    let latest = |sim: &SimState, id: BeaverId| sim.colony.events.iter().rev().take(256).map(|e| &e.event)
        .find(|e| matches!(e, Event::Died { id: x, .. } | Event::Departed { id: x } | Event::Dispersed { id: x } | Event::Immigrated { id: x } if *x == id)).cloned();
    let gone: Vec<BeaverId> = sim.agents.by_id.keys().copied().filter(|id| !alive.contains(id)).collect();
    for id in gone {
        sim.work.vacate(id);
        let Some(mut ag) = sim.agents.by_id.remove(&id) else { continue };
        let age = sim.agents.ages.remove(&id).unwrap_or(crate::colony::ADULT_DAYS);
        match latest(sim, id) {
            Some(Event::Died { cause, .. }) => {
                let cell = if ag.inside { outside_near(sim, ag.cell) } else { ag.cell };
                sim.agents.remains.bodies.push(Body { id, cell, cause, age_days: age, died: sim.time_days });
            }
            Some(Event::Departed { .. } | Event::Dispersed { .. }) => {
                if let Some(e) = edge_cells(sim, ag.cell).into_iter().take(12).find(|&e| sim.nav.may_reach(ag.cell, [e])) {
                    (ag.inside, ag.load) = (false, None);
                    ag.reset_for(Some(Assignment::Go(e)));
                    sim.agents.remains.leaving.push((ag, age));
                }
            }
            _ => {}
        }
    }
    let missing: Vec<_> = sim.colony.beavers.iter().filter(|b| !sim.agents.by_id.contains_key(&b.id)).map(|b| (b.id, b.pos)).collect();
    for (id, pos) in missing {
        let (cx, cy) = (pos.0.max(0.0) as usize, pos.1.max(0.0) as usize);
        if matches!(latest(sim, id), Some(Event::Immigrated { .. })) {
            let home = outside_near(sim, (cx, cy));
            if let Some(e) = edge_cells(sim, home).into_iter().take(12).find(|&e| !sim.agents.by_id.values().any(|a| a.cell == e) && sim.nav.may_reach(e, [home])) {
                if spawn_on(sim, id, e).is_ok() {
                    if let Some(a) = sim.agents.by_id.get_mut(&id) { (a.assignment, a.move_state) = (Some(Assignment::Go(home)), MoveState::Moving); }
                    continue;
                }
            }
        }
        let free = (0..=SPAWN_RADIUS).flat_map(|r| (cy.saturating_sub(r)..=cy + r)
            .flat_map(move |y| (cx.saturating_sub(r)..=cx + r).map(move |x| (x, y)))
            .filter(move |&(x, y)| x.abs_diff(cx).max(y.abs_diff(cy)) == r))
            .find(|&c| matches!(sim.nav.surface_at(c), Some(Surface::Land | Surface::Water | Surface::Canal)) && !sim.agents.by_id.values().any(|a| a.cell == c));
        if let Some(cell) = free { let _ = spawn_on(sim, id, cell); }
    }
}

