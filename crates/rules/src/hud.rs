use crate::agents::{Assignment, Task};
use crate::buildings::{BuildingId, BuildingKind, Good, Producer, Use};
use crate::colony::{BeaverId, Stage};
use crate::jobs::Job;
use crate::resources::ResourceKind;
use crate::society::RequestId;
use crate::water::Cell;
use crate::{Command, SimState};

pub const MAX_PROBLEMS: usize = 6;
pub const FOOD_WARN_DAYS: f32 = 20.0;
pub const FULL_SHARE: f32 = 0.98;
pub const WEAK_DAM: f32 = 0.6;
pub const FIX_BEAVERS: usize = 2;
pub const FOOD_GATHER_RADIUS: usize = 80;

pub fn idle_beavers(sim: &SimState) -> Vec<BeaverId> {
    sim.colony.beavers.iter()
        .filter(|b| b.can_work() && !crate::jobs::is_busy(sim, b.id)
            && sim.agents.get(b.id).is_none_or(|a| matches!(a.task, Task::Idle | Task::Rest)))
        .map(|b| b.id).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Source { Building(BuildingId), Beaver(BeaverId), Cell(Cell), None }

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BreakdownRow { pub label: String, pub value: f32, pub source: Source }

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Breakdown { pub total: f32, pub rows: Vec<BreakdownRow> }

impl Breakdown {
    fn new(total: f32, mut rows: Vec<BreakdownRow>) -> Self {
        rows.sort_by(|a, b| b.value.abs().total_cmp(&a.value.abs()));
        Breakdown { total, rows }
    }
}

fn row(label: impl Into<String>, value: f32, source: Source) -> BreakdownRow { BreakdownRow { label: label.into(), value, source } }
fn building_source(sim: &SimState, b: BuildingId) -> Source { if sim.buildings.building(b).is_some() { Source::Building(b) } else { Source::None } }
fn building_name(sim: &SimState, b: BuildingId) -> String { sim.buildings.building(b).map_or("Gone", |b| b.kind.spec().name.as_str()).to_string() }
fn pos_cell(p: (f32, f32)) -> Cell { (p.0.max(0.0) as usize, p.1.max(0.0) as usize) }

pub fn good_in_breakdown(sim: &SimState, g: Good) -> Breakdown {
    let rows = sim.ledger.in_by(g).into_iter().map(|(p, v)| match p {
        Producer::Building(b) => row(building_name(sim, b), v, building_source(sim, b)),
        Producer::Order => row("By order", v, Source::None),
        Producer::Other => row("Other", v, Source::None),
    }).collect();
    Breakdown::new(sim.ledger.in_per_day(g), rows)
}

pub fn good_out_breakdown(sim: &SimState, g: Good) -> Breakdown {
    let label = |u| match u {
        Use::EatenAdults => "Adults", Use::EatenYearlings => "Yearlings", Use::EatenKits => "Kits",
        Use::Spoiled => "Spoiled", Use::Sites => "Building sites",
        Use::Repairs => "Repairs", Use::Other => "Other",
    };
    let rows = Use::ALL.iter().map(|&u| (u, sim.ledger.out_for(g, u))).filter(|(_, v)| *v > 1e-4).map(|(u, v)| row(label(u), -v, Source::None)).collect();
    Breakdown::new(-sim.ledger.out_per_day(g), rows)
}

pub fn food_spoilage(sim: &SimState, pond: Option<crate::ponds::PondId>) -> f32 {
    stored_decay(sim, pond, Good::food())
}

pub fn stored_decay(sim: &SimState, pond: Option<crate::ponds::PondId>, good: Good) -> f32 {
    if sim.water.sky.at(sim.time_days).ground_frozen() { return 0.0; }
    let (mut total, mut loss) = (0.0, 0.0);
    for b in sim.buildings.buildings.iter().filter(|b| pond.is_none_or(|p| crate::ponds::pond_of_building(sim, b.id) == p)) {
        let amount = sim.buildings.stores.stock_of(b.id, good);
        total += amount;
        loss += amount * crate::stock::decay_rate(good, b.kind.row().exposed, false);
    }
    if total > 0.0 { loss / total } else { 0.0 }
}

pub fn available_good(sim: &SimState, g: Good) -> f32 {
    let piles: f32 = sim.work.piles.items.iter().filter(|p| p.good == g).map(|p| p.amount).sum();
    sim.buildings.stores.amount(g) + piles
}

pub fn pond_food_need_per_day(sim: &SimState, pond: crate::ponds::PondId) -> f32 {
    sim.colony.daily_food_need_pond(&sim.ponds, pond)
}

pub fn pond_food_days_left(sim: &SimState, pond: crate::ponds::PondId) -> f32 {
    let (stock, _) = crate::ponds::pond_stock(sim, pond, Good::food());
    food_runout_days(stock, pond_food_need_per_day(sim, pond), sim.ledger.pond_in_per_day(pond, Good::food()), food_spoilage(sim, Some(pond)))
}

pub fn pond_food_days_breakdown(sim: &SimState, pond: crate::ponds::PondId) -> Breakdown {
    let (stock, _) = crate::ponds::pond_stock(sim, pond, Good::food());
    let (stored, _) = crate::ponds::pond_stored(sim, pond, Good::food());
    let (need, gain, rate) = (pond_food_need_per_day(sim, pond), sim.ledger.pond_in_per_day(pond, Good::food()), food_spoilage(sim, Some(pond)));
    let mut rows = vec![row("Stock", stock, Source::None), row("In / day", gain, Source::None)];
    for (st, label) in [(Stage::Adult, "Adults"), (Stage::Yearling, "Yearlings"), (Stage::Kit, "Kits")] {
        let eat: f32 = sim.colony.beavers.iter()
            .filter(|b| b.stage == st && crate::ponds::pond_of_beaver(sim, b.id) == pond)
            .map(|b| crate::tuning::colony::HUNGER_PER_DAY * crate::growth::hunger_x(b) * b.stage.food_weight())
            .sum();
        if eat > 0.0 { rows.push(row(label, -eat, Source::None)); }
    }
    let spoilage = stored * rate;
    if spoilage > 0.0 { rows.push(row("Spoilage now", -spoilage, Source::None)); }
    Breakdown::new(food_runout_days(stock, need, gain, rate), rows)
}

pub fn food_runout_days(stock: f32, need: f32, gain: f32, spoilage: f32) -> f32 {
    let deficit = need - gain;
    if deficit <= 0.0 { return f32::INFINITY; }
    if stock <= 0.0 { return 0.0; }
    if spoilage <= 0.0 { return stock / deficit; }
    (stock * spoilage / deficit).ln_1p() / spoilage
}

pub fn headcount_breakdown(sim: &SimState) -> Breakdown {
    let c = &sim.colony;
    let housed = c.beavers.iter().filter(|b| b.lodge.is_some()).count();
    let season_start = (sim.time_days / crate::calendar::SEASON_DAYS).floor() * crate::calendar::SEASON_DAYS;
    let (mut born, mut joined, mut died) = (0, 0, 0);
    for e in c.events.iter().filter(|e| e.day >= season_start) {
        match e.event {
            crate::colony::Event::Born { .. } => born += 1,
            crate::colony::Event::Immigrated { .. } => joined += 1,
            crate::colony::Event::Died { .. } | crate::colony::Event::Departed { .. } => died += 1,
            _ => {}
        }
    }
    let mut rows = vec![
        row("Adults", c.count_stage(Stage::Adult) as f32, Source::None),
        row("Yearlings", c.count_stage(Stage::Yearling) as f32, Source::None),
        row("Kits", c.count_stage(Stage::Kit) as f32, Source::None),
        row("Housed", housed as f32, Source::None),
        row("Unhoused", (c.population() - housed) as f32, Source::None),
        row("Born", born as f32, Source::None),
        row("Joined", joined as f32, Source::None),
        row("Lost", -(died as f32), Source::None),
    ];
    rows.retain(|r| r.value != 0.0);
    Breakdown::new(c.population() as f32, rows)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Severity { Urgent, Warning }

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Fix {
    Gather { pond: crate::ponds::PondId, kind: ResourceKind, n: usize },
    Place(BuildingKind),
    OpenBuilding { building: BuildingId },
    RepairBuilding { building: BuildingId },
    PutToWork { pond: crate::ponds::PondId, role: Job, n: usize },
    OpenJobs,
    InspectCandidate(RequestId),
    Accept(RequestId),
    Decline(RequestId),
    Focus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum ProblemKind {
    Food, Idle, NoBuilders, NoStorage, StoreFull, WeakDam, Maintenance, Stranger,
    ForestFalling, HighAndDry, Flooded, CanalDry, CanalSilting, PondDraining, Wolf, NoWork,
    NoFreeLodge, Overcrowded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Subject { Good(Good), Building(BuildingKind), Stage(Stage), Role(Job), Pond(crate::ponds::PondId) }

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Problem {
    pub kind: ProblemKind,
    pub severity: Severity,
    pub value: f32,
    pub cause: Breakdown,
    pub subject: Option<Subject>,
    pub fix: Fix,
    pub alt_fix: Option<Fix>,
    pub focus: Option<Cell>,
}

fn prob(kind: ProblemKind, severity: Severity, value: f32, cause: Breakdown, subject: Option<Subject>, fix: Fix, focus: Option<Cell>) -> Problem {
    Problem { kind, severity, value, cause, subject, fix, alt_fix: None, focus }
}

pub fn food_need_per_day(sim: &SimState) -> f32 { sim.colony.daily_food_need() }
pub fn gathered_good(role: Job) -> Option<Good> { role.strata().map(|s| s.good).or_else(|| crate::jobs::gather_kind(role)?.good()) }
fn pond_store_full(sim: &SimState, pond: crate::ponds::PondId, g: Good) -> bool {
    let (have, cap) = crate::ponds::pond_stored(sim, pond, g);
    cap > 0.0 && have >= cap * FULL_SHARE
}

fn gatherers_in_pond(sim: &SimState, pond: crate::ponds::PondId, n: usize) -> Vec<BeaverId> {
    let home = crate::ponds::pond_focus(sim, pond).or_else(|| crate::agents::colony_home(sim)).unwrap_or((0, 0));
    let mut v: Vec<_> = sim.colony.beavers.iter()
        .filter(|b| b.can_work() && crate::ponds::pond_of_beaver(sim, b.id) == pond)
        .filter_map(|b| sim.agents.get(b.id).map(|a| (crate::jobs::is_busy(sim, b.id), a.cell.0.abs_diff(home.0) + a.cell.1.abs_diff(home.1), b.id)))
        .collect();
    v.sort();
    v.into_iter().take(n).map(|t| t.2).collect()
}

fn food_fix_pond(sim: &SimState, pond: crate::ponds::PondId) -> Fix {
    let workers = sim.colony.beavers.iter().filter(|b| b.can_work() && crate::ponds::pond_of_beaver(sim, b.id) == pond).count();
    let n = gatherers_in_pond(sim, pond, workers.div_ceil(4).max(FIX_BEAVERS)).len();
    if let Some(home) = crate::ponds::pond_focus(sim, pond).filter(|_| n > 0) {
        let r = FOOD_GATHER_RADIUS;
        let area = crate::work::Area { min: (home.0.saturating_sub(r), home.1.saturating_sub(r)), max: (home.0 + r, home.1 + r) };
        if crate::agents::gathering_available(sim, Assignment::Area(ResourceKind::food_plant(false), area)) {
            return Fix::Gather { pond, kind: ResourceKind::food_plant(false), n };
        }
    }
    Fix::Focus
}

fn no_work_problems(sim: &SimState, out: &mut Vec<Problem>) {
    let mend = Job::with_duty(crate::content::Duty::Mend);
    for role in Job::by_priority() {
        if role == mend { continue; }
        let g = gathered_good(role);
        let fit: Vec<_> = sim.colony.beavers.iter()
            .filter(|b| {
                let pid = crate::ponds::pond_of_beaver(sim, b.id);
                b.can_work() && !b.resting && !crate::ponds::auto_assign(sim, pid)
                    && crate::jobs::role_of(sim, b.id) == Some(role)
                    && g.is_none_or(|good| !pond_store_full(sim, pid, good))
            })
            .collect();
        let waits: Vec<_> = fit.iter().filter_map(|b| crate::jobs::waiting(sim, b.id)).collect();
        if fit.is_empty() || waits.len() != fit.len() { continue; }
        let mut counts: Vec<(crate::jobs::Wait, usize)> = Vec::new();
        for w in waits {
            if matches!(w, crate::jobs::Wait::Frozen) { continue; }
            match counts.iter_mut().find(|c| c.0 == w) {
                Some(c) => c.1 += 1,
                None => counts.push((w, 1)),
            }
        }
        if counts.is_empty() { continue; }
        let rows = counts.into_iter().map(|(w, n)| row(w.label(), n as f32, Source::None)).collect();
        out.push(prob(ProblemKind::NoWork, Severity::Warning, fit.len() as f32, Breakdown::new(fit.len() as f32, rows), Some(Subject::Role(role)), Fix::OpenJobs, None));
    }
}

pub fn problems(sim: &SimState) -> Vec<Problem> {
    let mut out = Vec::new();
    if sim.colony.beavers.is_empty() { return out; }
    let idle = idle_beavers(sim);
    let active = crate::ponds::active_ponds(sim);

    for &pid in &active {
        let pop = sim.colony.beavers.iter().filter(|b| crate::ponds::pond_of_beaver(sim, b.id) == pid).count();
        if pop == 0 { continue; }
        let need = pond_food_need_per_day(sim, pid);
        let gain = sim.ledger.pond_in_per_day(pid, Good::food());
        if need > gain {
            let days = pond_food_days_left(sim, pid);
            if days < FOOD_WARN_DAYS {
                out.push(prob(
                    ProblemKind::Food,
                    if days < FOOD_WARN_DAYS / 3.0 { Severity::Urgent } else { Severity::Warning },
                    days.floor(),
                    pond_food_days_breakdown(sim, pid),
                    pid.dam().map(|_| Subject::Pond(pid)),
                    food_fix_pond(sim, pid),
                    crate::ponds::pond_focus(sim, pid),
                ));
            }
        }
    }

    let worst = sim.buildings.buildings.iter().filter_map(|b| Some((b.id, b.dam.as_deref()?)))
        .filter_map(|(id, d)| crate::dams::weakest_cell(sim, d).filter(|&(_, v)| v < WEAK_DAM).map(|(c, v)| (id, c, v)))
        .min_by(|a, b| a.2.total_cmp(&b.2));
    if let Some((id, c, v)) = worst {
        let (age, over) = sim.water.dam_cell_wear(&sim.height, c.1 * sim.height.width() + c.0);
        let mut rows = vec![row("Age", -age, Source::Cell(c))];
        if over > 0.0 { rows.push(row("Overtopping", -over, Source::Cell(c))); }
        out.push(prob(ProblemKind::WeakDam, if v < WEAK_DAM / 2.0 { Severity::Urgent } else { Severity::Warning },
            (v * 100.0).round(), Breakdown::new(v, rows), Some(Subject::Building(BuildingKind::dam())), Fix::OpenBuilding { building: id }, Some(c)));
    }

    canal_problems(sim, &mut out);

    if let Some(b) = sim.buildings.buildings.iter()
        .filter(|b| b.is_complete() && !b.kind.is_waterworks() && b.condition < 0.55
            && !crate::buildings::flooded(b, &sim.water.depth)
            && !sim.maintenance.jobs.contains_key(&b.id)
            && crate::agents::menders_on(sim, b.id) == 0)
        .min_by(|a, b| a.condition.total_cmp(&b.condition))
    {
        let v = b.condition * 100.0;
        out.push(prob(ProblemKind::Maintenance, if b.condition < 0.25 { Severity::Urgent } else { Severity::Warning },
            v, Breakdown::new(v, vec![row("Condition", v, Source::Building(b.id))]), Some(Subject::Building(b.kind)), Fix::RepairBuilding { building: b.id }, Some(b.pos)));
    }

    let dry: Vec<_> = sim.buildings.buildings.iter().filter(|b| sim.buildings.stranded(b, &sim.water.depth)).collect();
    if let Some(first) = dry.iter().find(|b| b.kind.is_home()).or(dry.first()) {
        let rows = dry.iter().map(|b| row("High and dry", 1.0, building_source(sim, b.id))).collect();
        out.push(prob(ProblemKind::HighAndDry, if first.kind.is_home() { Severity::Urgent } else { Severity::Warning },
            dry.len() as f32, Breakdown::new(dry.len() as f32, rows), Some(Subject::Building(first.kind)), Fix::Focus, Some(first.pos)));
    }

    let drowned: Vec<_> = sim.buildings.buildings.iter().filter(|b| crate::buildings::flooded(b, &sim.water.depth)).collect();
    if let Some(first) = drowned.iter().find(|b| b.kind.is_home()).or(drowned.first()) {
        let rows = drowned.iter().map(|b| row("Under water (m)", crate::buildings::flood_depth(b, &sim.water.depth), building_source(sim, b.id))).collect();
        out.push(prob(ProblemKind::Flooded, Severity::Urgent, drowned.len() as f32,
            Breakdown::new(drowned.len() as f32, rows), Some(Subject::Building(first.kind)), Fix::Focus, Some(first.pos)));
    }

    let stalled: Vec<BuildingId> = sim.work.places.iter()
        .filter(|p| {
            let bp = crate::ponds::pond_of_building(sim, p.building);
            let roaming = sim.agents.by_id.values().any(|a| {
                a.assignment == Some(Assignment::Build(None))
                    && (bp == crate::ponds::PondId::NONE || crate::ponds::pond_of_beaver(sim, a.id) == bp)
                    && crate::agents::place_in_lodge_range(sim, a.id, p.building)
            });
            !roaming
                && crate::agents::place_needs_builders(sim, p.building)
                && crate::agents::site_workers(sim, p.building) == 0
                && crate::jobs::place_wait(sim, p, false).is_none()
        })
        .map(|p| p.building).collect();
    if let Some(&first) = stalled.first() {
        let build = Job::with_duty(crate::content::Duty::Build);
        let pond = crate::ponds::pond_of_building(sim, first);
        let can_staff = crate::jobs::role_add_preview_pond(sim, pond, build).is_some();
        let rows = stalled.iter().map(|&b| row(building_name(sim, b), sim.work.progress(b).unwrap_or(0.0), Source::Building(b))).collect();
        let site = sim.buildings.building(first);
        out.push(prob(ProblemKind::NoBuilders, Severity::Warning, stalled.len() as f32, Breakdown::new(stalled.len() as f32, rows),
            Some(Subject::Building(site.map_or(BuildingKind::dam(), |b| b.kind))),
            if can_staff { Fix::PutToWork { pond, role: build, n: (stalled.len() * 2).min(idle.len().max(1)) } } else { Fix::Focus }, site.map(|b| b.pos)));
    }

    if !idle.is_empty() && !out.iter().any(|p| matches!(p.fix, Fix::Gather { .. } | Fix::PutToWork { .. })) {
        let rows = crate::jobs::idle_reasons(sim).into_iter().map(|(id, r)| row(match r {
            crate::jobs::IdleReason::NoOpenSlot => "No open slot",
            crate::jobs::IdleReason::Unreachable => "Unreachable",
            crate::jobs::IdleReason::Resting => "Resting",
            crate::jobs::IdleReason::Paused => "Paused",
            crate::jobs::IdleReason::Free => "Free",
        }, 1.0, Source::Beaver(id))).collect();
        let pond = crate::ponds::pond_of_beaver(sim, idle[0]);
        let open = crate::jobs::jobs_board_pond(sim, Some(pond)).into_iter().find_map(|r| {
            let free_slots = r.slots.saturating_sub(r.filled);
            (free_slots > 0 && crate::jobs::role_add_preview_pond(sim, pond, r.role).is_some()).then_some((r.role, free_slots))
        });
        out.push(prob(ProblemKind::Idle, Severity::Warning, idle.len() as f32, Breakdown::new(idle.len() as f32, rows), None,
            open.map_or(Fix::OpenJobs, |(role, slots)| Fix::PutToWork { pond, role, n: slots.min(idle.len()) }),
            None));
    }

    no_work_problems(sim, &mut out);

    for &pid in &active {
        let pop = sim.colony.beavers.iter().filter(|b| crate::ponds::pond_of_beaver(sim, b.id) == pid).count();
        if pop == 0 { continue; }
        let mut missing_stores = Vec::new();
        for g in [crate::dams::material(), Good::food()] {
            if crate::ponds::pond_stored(sim, pid, g).1 <= crate::work::EPS && let Some(k) = BuildingKind::all().find(|k| k.row().exposed) && !missing_stores.contains(&k) {
                missing_stores.push(k);
            }
        }
        if !missing_stores.is_empty() {
            let mut rows: Vec<BreakdownRow> = missing_stores.iter().map(|k| row(k.name(), 0.0, Source::None)).collect();
            if active.len() > 1 {
                rows.insert(0, row(crate::ponds::pond_label(sim, pid), pop as f32, Source::None));
            }
            let mut p = prob(ProblemKind::NoStorage, Severity::Urgent, missing_stores.len() as f32, Breakdown::new(0.0, rows),
                Some(Subject::Building(missing_stores[0])), place_fix(sim, missing_stores[0]), crate::ponds::pond_focus(sim, pid));
            p.alt_fix = missing_stores.get(1).map(|&k| place_fix(sim, k));
            out.push(p);
        }
    }

    for &pid in &active {
        for g in Good::all() {
            if g == Good::food() { continue; }
            let (have, cap) = crate::ponds::pond_stored(sim, pid, g);
            let held = sim.colony.beavers.iter().any(|b| {
                crate::ponds::pond_of_beaver(sim, b.id) == pid
                    && crate::jobs::waiting(sim, b.id) == Some(crate::jobs::Wait::StoreFull(g))
            });
            if pond_store_full(sim, pid, g) && held {
                let arr = sim.ledger.pond_in_per_day(pid, g);
                let pct = (have / cap * 100.0).round();
                let mut rows = vec![row("Stored", have, Source::None), row("Room", cap, Source::None), row("In / day", arr, Source::None)];
                if active.len() > 1 {
                    rows.insert(0, row(crate::ponds::pond_label(sim, pid), pct, Source::None));
                }
                out.push(prob(ProblemKind::StoreFull, Severity::Warning, pct,
                    Breakdown::new(pct, rows),
                    Some(Subject::Good(g)), BuildingKind::store_for(g).map_or(Fix::Focus, |k| place_fix(sim, k)), crate::ponds::pond_focus(sim, pid)));
            }
        }
    }

    if let Some(p) = no_free_lodge(sim) { out.push(p); }

    if let Some(p) = crate::ponds::list(sim).into_iter()
        .filter(|p| p.crowding >= crate::ponds::OVERCROWD_WARN)
        .max_by(|a, b| a.crowding.total_cmp(&b.crowding))
    {
        let pct = (p.crowding * 100.0).round();
        let sev = if p.crowding >= crate::ponds::OVERCROWD_URGENT { Severity::Urgent } else { Severity::Warning };
        let rows = vec![
            row("Beavers", p.population as f32, Source::None),
            row("Water capacity", p.capacity, Source::None),
            row("Water cells", p.water_cells as f32, Source::None),
        ];
        out.push(prob(ProblemKind::Overcrowded, sev, pct, Breakdown::new(pct, rows), Some(Subject::Pond(p.id)), Fix::Focus, Some(p.center)));
    }

    if let Some((then, now)) = crate::forestry::forest_trend(sim)
        && then > 0 && (now as f32) < then as f32 * (1.0 - crate::forestry::FALLING_SHARE)
    {
        let lost = ((then - now) as f32 / then as f32 * 100.0).round();
        out.push(prob(ProblemKind::ForestFalling, Severity::Warning, lost,
            Breakdown::new(lost, vec![row("Then", then as f32, Source::None), row("Now", now as f32, Source::None)]), None, Fix::Focus, None));
    }

    if let Some(r) = sim.society.pending().first() {
        let mut rows = vec![
            row(if r.adult { "Adult" } else { "Young" }, 1.0, Source::Cell(r.at)),
            row("Joins in (days)", crate::society::Society::days_to_answer(r, sim.time_days) as f32, Source::None),
        ];
        for t in &r.candidate.genetic_traits {
            rows.push(row(t.name(), 1.0, Source::None));
        }
        for e in &r.candidate.epithets {
            rows.push(row(e.word.clone(), e.tier() as f32, Source::None));
        }
        let mut p = prob(ProblemKind::Stranger, Severity::Warning, 1.0,
            Breakdown::new(1.0, rows),
            Some(Subject::Stage(if r.adult { Stage::Adult } else { Stage::Yearling })), Fix::InspectCandidate(r.id), Some(r.at));
        p.alt_fix = Some(Fix::Decline(r.id));
        out.push(p);
    }

    if let Some(seen) = crate::predators::last_seen(sim) {
        out.insert(0, prob(ProblemKind::Wolf, Severity::Urgent, 1.0, Breakdown::new(1.0, Vec::new()), None, Fix::Focus, Some(pos_cell(seen))));
    }

    out.sort_by_key(|p| p.severity);
    out
}

fn no_free_lodge(sim: &SimState) -> Option<Problem> {
    let c = &sim.colony;
    if sim.buildings.buildings.iter().any(|b| b.kind.is_home() && (!b.is_complete() || !c.beavers.iter().any(|x| x.lodge == Some(b.id))))
    { return None; }
    let warn_from = crate::colony::LEAVE_HOME_AGE_YEARS - 0.25;
    let leaving: Vec<_> = c.beavers.iter().filter(|b| b.mate.is_none() && b.age_years() >= warn_from && c.lives_with_parent(b)).collect();
    let homeless: Vec<_> = c.beavers.iter().filter(|b| b.lodge.is_none() && !leaving.iter().any(|l| l.id == b.id)).collect();
    let n = homeless.len() + leaving.len();
    if n == 0 { return None; }
    let rows = leaving.iter().map(|b| {
        let days = ((crate::colony::LEAVE_HOME_AGE_YEARS - b.age_years()) * crate::colony::DAYS_PER_YEAR as f32).ceil().max(1.0) as u32;
        row(format!("Leaves in {days}d"), 1.0, Source::Beaver(b.id))
    }).chain(homeless.iter().map(|b| row("No home", 1.0, Source::Beaver(b.id)))).collect();
    Some(prob(ProblemKind::NoFreeLodge, Severity::Warning, n as f32, Breakdown::new(n as f32, rows),
        Some(Subject::Building(BuildingKind::home())), place_fix(sim, BuildingKind::home()), None))
}

fn place_fix(sim: &SimState, mut kind: BuildingKind) -> Fix {
    while let Err(crate::buildings::BuildError::Locked(need)) = sim.unlocked(kind) {
        if sim.buildings.buildings.iter().any(|b| b.kind == need) { break; }
        kind = need;
    }
    Fix::Place(kind)
}

pub fn apply_fix(sim: &mut SimState, fix: Fix) -> Result<(), String> {
    let err = |e: crate::SimError| e.to_string();
    match fix {
        Fix::Gather { pond, kind, n } => {
            let who = gatherers_in_pond(sim, pond, n.max(1));
            let home = crate::ponds::pond_focus(sim, pond).or_else(|| crate::agents::colony_home(sim)).ok_or("the pond has no home")?;
            if who.is_empty() { return Err("no beaver is free to gather".into()); }
            let r = FOOD_GATHER_RADIUS;
            let area = crate::work::Area { min: (home.0.saturating_sub(r), home.1.saturating_sub(r)), max: (home.0 + r, home.1 + r) };
            sim.apply(Command::Assign { who, to: Some(Assignment::Area(kind, area)), queue: false }).map_err(err)
        }
        Fix::PutToWork { pond, role, n } => sim.apply(Command::AdjustRole { pond, role, delta: n.max(1) as i32 }).map_err(err),
        Fix::RepairBuilding { building } => sim.apply(Command::Refit { building, refit: Some(crate::maintenance::Refit::Repair) }).map_err(err),
        Fix::Accept(id) => sim.apply(Command::AnswerJoin { id, answer: crate::society::Answer::Accept, pond: None }).map_err(err),
        Fix::Decline(id) => sim.apply(Command::AnswerJoin { id, answer: crate::society::Answer::TurnAway, pond: None }).map_err(err),
        Fix::Place(_) | Fix::OpenJobs | Fix::Focus | Fix::OpenBuilding { .. } | Fix::InspectCandidate(_) => Ok(()),
    }
}

fn canal_problems(sim: &SimState, out: &mut Vec<Problem>) {
    for b in &sim.buildings.buildings {
        if let Some(k) = b.canal.as_deref() && let Some(s) = k.status.as_ref() {
            let at = Some(k.gates.first().map_or(b.pos, |g| g.cell));
            if b.kind.excavation().is_some_and(|e| e.shape == crate::content::DigShape::Line) {
                let shut = k.gates.iter().any(|g| g.built && g.setting == crate::gates::GateSetting::Shut);
                let dry = k.history.iter().rev().take(3).filter(|d| d.floatable <= 0.0).count();
                if s.dug * 2 >= s.cells.max(1) && !shut && s.floatable == 0 && dry >= 3 {
                    out.push(prob(ProblemKind::CanalDry, Severity::Warning, 0.0, Breakdown::new(0.0, vec![row("Floats a load", 0.0, Source::Building(b.id))]),
                        Some(Subject::Building(b.kind)), Fix::OpenBuilding { building: b.id }, at));
                }
            }
            if !k.upkeep && s.silted * 4 >= s.cells.max(1) {
                let v = (s.silted as f32 / s.cells.max(1) as f32 * 100.0).round();
                out.push(prob(ProblemKind::CanalSilting, Severity::Warning, v, Breakdown::new(v, vec![row("Silted cells", s.silted as f32, Source::Building(b.id))]),
                    Some(Subject::Building(b.kind)), Fix::OpenBuilding { building: b.id }, at));
            }
        }
        if let Some(d) = b.dam.as_deref() {
            let mut h = d.history.iter().rev();
            if let (Some(today), Some(before)) = (h.next(), h.next())
                && matches!(d.pond.as_ref().map(|p| p.spill), Some(crate::dams::Spill::Gate(_)))
                && before.level - today.level >= 0.2
            {
                let v = ((before.level - today.level) * 100.0).round();
                out.push(prob(ProblemKind::PondDraining, Severity::Warning, v, Breakdown::new(v, vec![row("Fell today (cm)", v, Source::Building(b.id))]),
                    Some(Subject::Building(BuildingKind::dam())), Fix::OpenBuilding { building: b.id }, Some(b.pos)));
            }
        }
    }
}
