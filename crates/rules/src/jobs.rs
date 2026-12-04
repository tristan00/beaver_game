use crate::agents::Assignment;
use crate::buildings::{BuildingId, Good};
use crate::colony::BeaverId;
pub use crate::content::{Duty, Job};
use crate::gates::invalid;
use crate::ponds::PondId;
use crate::resources::ResourceKind;
use crate::water::Cell;
use crate::{SimError, SimState};

pub fn gather_role(k: ResourceKind) -> Job { k.row().role }
pub fn gather_kind(role: Job) -> Option<ResourceKind> { ResourceKind::all().find(|k| k.row().role == role) }
pub fn frozen_out(job: Job) -> bool { job.freezes() }

pub fn assignment_role(a: Assignment) -> Option<Job> {
    match a {
        Assignment::Resource(_, k) | Assignment::Area(k, _) => Some(gather_role(k)),
        Assignment::Strata(role, _) => Some(role),
        Assignment::Mend(_) => Some(Job::with_duty(Duty::Mend)),
        Assignment::Build(_) => Some(Job::with_duty(Duty::Build)),
        Assignment::Farm => Some(Job::with_duty(Duty::Farm)),
        Assignment::Go(_) | Assignment::Work(_) => None,
    }
}

pub fn role_of(sim: &SimState, who: BeaverId) -> Option<Job> {
    sim.work.slot_of(who).map(|(_, _, r)| r)
        .or_else(|| sim.agents.get(who)?.assignment.and_then(assignment_role))
}
pub fn is_busy(sim: &SimState, who: BeaverId) -> bool {
    sim.work.slot_of(who).is_some() || sim.agents.get(who).is_some_and(|a| a.assignment.is_some())
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RoleRow { pub role: Job, pub filled: usize, pub slots: usize, pub output_per_day: Vec<(Good, f32)>, pub beavers: Vec<BeaverId> }

fn working_places(sim: &SimState, pond: Option<PondId>) -> impl Iterator<Item = &crate::work::Workplace> {
    sim.work.places.iter().filter(move |p| crate::agents::place_open(sim, p) && pond.is_none_or(|pid| crate::ponds::pond_of_building(sim, p.building) == pid))
}

fn roaming_in_role(sim: &SimState, pond: Option<PondId>, role: Job) -> Vec<BeaverId> {
    sim.colony.beavers.iter()
        .filter(|b| pond.is_none_or(|pid| crate::ponds::pond_of_beaver(sim, b.id) == pid)
            && sim.work.slot_of(b.id).is_none()
            && sim.agents.get(b.id).and_then(|a| a.assignment).and_then(assignment_role) == Some(role))
        .map(|b| b.id).collect()
}

pub fn jobs_board_pond(sim: &SimState, pond: Option<PondId>) -> Vec<RoleRow> {
    Job::by_priority().into_iter().map(|role| {
        let (mut filled, mut slots, mut out, mut beavers) = (0, 0, Vec::<(Good, f32)>::new(), Vec::new());
        for p in working_places(sim, pond) {
            if p.site.is_some() { continue; }
            let mine = p.slots.iter().filter(|s| s.role == role);
            let n = mine.clone().count();
            if n == 0 { continue; }
            slots += n;
            filled += mine.clone().filter(|s| s.beaver.is_some()).count();
            beavers.extend(mine.filter_map(|s| s.beaver));
            for (g, r) in sim.ledger.building_rates(p.building) {
                match out.iter_mut().find(|e| e.0 == g) { Some(e) => e.1 += r, None => out.push((g, r)) }
            }
        }
        let on_orders = roaming_in_role(sim, pond, role);
        let ordered = on_orders.len();
        beavers.extend(on_orders);
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        RoleRow { role, filled: filled + ordered, slots: slots + ordered, output_per_day: out, beavers }
    }).filter(|r| {
        r.slots > 0 || r.filled > 0 || (!r.role.is_seated() && match r.role.requires() {
            Some(req) => sim.buildings.buildings.iter().any(|b| b.kind == req && b.is_complete() && pond.is_none_or(|pid| crate::ponds::pond_of_building(sim, b.id) == pid)),
            None => gather_kind(r.role).is_none_or(|k| crate::agents::tools_at_hand(sim, k)),
        })
    }).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Headcount { pub working: usize, pub free: usize, pub kits: usize, pub total: usize }

pub fn headcount(sim: &SimState) -> Headcount { headcount_pond(sim, None) }

pub fn headcount_pond(sim: &SimState, pond: Option<PondId>) -> Headcount {
    let mut h = Headcount { working: 0, free: 0, kits: 0, total: 0 };
    for b in sim.colony.beavers.iter().filter(|b| pond.is_none_or(|pid| crate::ponds::pond_of_beaver(sim, b.id) == pid)) {
        h.total += 1;
        if !b.can_work() { h.kits += 1; } else if is_busy(sim, b.id) { h.working += 1; } else { h.free += 1; }
    }
    h
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum IdleReason { NoOpenSlot, Unreachable, Resting, Paused, Free }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait { Good(Good), Frozen, NoStorage, StoreFull(Good), Paused, NoWork }

impl Wait {
    pub fn label(self) -> String {
        match self {
            Wait::Good(g) => format!("Waiting for {}", g.name().to_lowercase()),
            Wait::Frozen => "Ground frozen".into(),
            Wait::NoStorage => "Mark a ground stockpile (U)".into(),
            Wait::StoreFull(_) => "Stores full".into(),
            Wait::Paused => "Job paused".into(),
            Wait::NoWork => "No work".into(),
        }
    }
}

pub fn place_wait(sim: &SimState, p: &crate::work::Workplace, is_upkeep: bool) -> Option<Wait> {
    crate::work::wait_reason(sim, p, is_upkeep)
}

pub fn waiting(sim: &SimState, id: BeaverId) -> Option<Wait> {
    let b = sim.colony.beaver(id)?;
    if !b.can_work() || b.resting { return None; }
    let a = sim.agents.get(id)?;
    if !matches!(a.task, crate::agents::Task::Idle | crate::agents::Task::Rest) || a.load.is_some() { return None; }
    let role = role_of(sim, id)?;
    let is_upkeep = a.is_mender();
    if let Some(p) = crate::agents::place_of(sim, a).and_then(|(bid, _, _)| sim.work.place(bid)) {
        if let Some(w) = place_wait(sim, p, is_upkeep) { return Some(w); }
    } else if matches!(a.assignment, Some(Assignment::Build(None) | Assignment::Mend(None))) {
        let mut paused = false;
        for p in &sim.work.places {
            if !crate::agents::place_in_lodge_range(sim, id, p.building) { continue; }
            let relevant = if is_upkeep { crate::agents::place_needs_menders(sim, p.building) } else { crate::agents::place_needs_builders(sim, p.building) };
            if relevant && let Some(w) = place_wait(sim, p, is_upkeep) { return Some(w); }
            paused |= p.paused && p.is_open_site();
        }
        if paused { return Some(Wait::Paused); }
    }
    if crate::agents::frozen(sim) && frozen_out(role) { return Some(Wait::Frozen); }
    let pond = crate::ponds::pond_of_beaver(sim, id);
    if let Some(g) = crate::hud::gathered_good(role)
        .filter(|&g| !crate::agents::worth_fetching(sim, pond, g))
    {
        return Some(if crate::ponds::pond_stored(sim, pond, g).1 > crate::work::EPS { Wait::StoreFull(g) } else { Wait::NoStorage });
    }
    (a.task == crate::agents::Task::Rest || !crate::agents::has_lodge(sim)).then_some(Wait::NoWork)
}

pub fn idle_reasons(sim: &SimState) -> Vec<(BeaverId, IdleReason)> {
    crate::hud::idle_beavers(sim).into_iter().filter_map(|id| {
        let b = sim.colony.beaver(id)?;
        if b.resting { return Some((id, IdleReason::Resting)); }
        let open: Vec<BuildingId> = working_places(sim, None)
            .filter(|p| b.can_work() && crate::agents::place_in_lodge_range(sim, id, p.building)
                && (empty_slot(sim, p.building, None).is_some() || crate::agents::place_needs_builders(sim, p.building)))
            .map(|p| p.building).collect();
        if open.is_empty() {
            let paused = sim.work.places.iter().any(|p| p.paused && b.can_work() && crate::agents::place_in_lodge_range(sim, id, p.building)
                && (p.is_open_site() || p.slots.iter().any(|s| s.beaver.is_none())));
            return Some((id, if paused { IdleReason::Paused } else { IdleReason::NoOpenSlot }));
        }
        let reachable = sim.agents.get(id).is_none_or(|a| open.iter().take(4).filter_map(|&bid| sim.buildings.building(bid))
            .any(|bd| bd.cells().any(|c| a.cell.0.abs_diff(c.0) + a.cell.1.abs_diff(c.1) <= 1 || sim.nav.may_reach_beside(a.cell, c))));
        Some((id, if reachable { IdleReason::Free } else { IdleReason::Unreachable }))
    }).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AddPreview { pub who: BeaverId }

fn d2(a: Cell, b: Cell) -> usize { a.0.abs_diff(b.0).pow(2) + a.1.abs_diff(b.1).pow(2) }

fn pond_center(sim: &SimState, pond: Option<PondId>) -> Cell {
    if let Some(pid) = pond {
        if let Some(info) = crate::ponds::list(sim).into_iter().find(|p| p.id == pid) {
            return info.center;
        }
    }
    crate::agents::colony_home(sim).unwrap_or((0, 0))
}

fn available(sim: &SimState, who: BeaverId) -> bool {
    sim.agents.get(who).is_some_and(|a| a.queue.is_empty() && a.load.is_none()
        && !matches!(a.task, crate::agents::Task::Raft { .. }))
}

fn free_workers(sim: &SimState, pond: Option<PondId>) -> impl Iterator<Item = BeaverId> + '_ {
    sim.colony.beavers.iter().filter(move |b| b.can_work()
        && pond.is_none_or(|pid| crate::ponds::pond_of_beaver(sim, b.id) == pid)
        && !is_busy(sim, b.id) && available(sim, b.id)).map(|b| b.id)
}

fn pick_pond(sim: &SimState, pond: Option<PondId>, at: Cell, require_range: bool, only: Option<BeaverId>) -> Option<(AddPreview, usize)> {
    free_workers(sim, pond)
        .filter(|&id| only.is_none_or(|who| who == id))
        .filter(|&id| !require_range || crate::agents::in_lodge_range(sim, id, at))
        .filter_map(|id| sim.agents.get(id).map(|a| (id, d2(a.cell, at))))
        .min_by_key(|&(id, d)| (d, id)).map(|(who, d)| (AddPreview { who }, d))
}

pub fn empty_slot(sim: &SimState, b: BuildingId, role: Option<Job>) -> Option<(usize, Job, Cell)> {
    let (p, bd) = (sim.work.place(b)?, sim.buildings.building(b)?);
    if !crate::agents::place_open(sim, p) || p.site.is_some() { return None; }
    let (i, r) = p.open_seat(|r| role.is_none_or(|want| r == want))?;
    Some((i, r, bd.pos))
}

pub fn add_beaver_check(sim: &SimState, b: BuildingId) -> Result<AddPreview, String> {
    let (_, _, at) = empty_slot(sim, b, None).ok_or_else(|| workplace_error_reason(sim, b))?;
    pick_pond(sim, Some(crate::ponds::pond_of_building(sim, b)), at, true, None).map(|p| p.0).ok_or_else(|| {
        if free_workers(sim, None).next().is_some() { "No free beaver within lodge range".into() } else { "No free beavers".into() }
    })
}

fn role_target_pond(sim: &SimState, pond: Option<PondId>, role: Job, only: Option<BeaverId>) -> Option<(BuildingId, usize, AddPreview)> {
    sim.work.places.iter()
        .filter(|p| pond.is_none_or(|pid| crate::ponds::pond_of_building(sim, p.building) == pid))
        .filter_map(|p| {
            let (i, _, at) = empty_slot(sim, p.building, Some(role))?;
            let (pv, d) = pick_pond(sim, pond, at, true, only)?;
            Some((d, p.building, i, pv))
        }).min_by_key(|t| (t.0, t.1)).map(|t| (t.1, t.2, t.3))
}

fn building_problem(sim: &SimState, pond: Option<PondId>, role: Job) -> String {
    let kind = role.building_kind();
    let bs: Vec<_> = sim.buildings.buildings.iter()
        .filter(|b| (if role.is_seated() { b.kind.spec().slots.contains(&role) } else { Some(b.kind) == role.requires() })
            && pond.is_none_or(|pid| crate::ponds::pond_of_building(sim, b.id) == pid))
        .collect();
    if bs.is_empty() { return kind.map_or_else(|| "No workplace in pond".into(), |k| format!("Build a {}", k.name().to_lowercase())); }
    let done: Vec<_> = bs.iter().copied().filter(|b| b.is_complete()).collect();
    if done.is_empty() { return format!("{} still being built", bs[0].kind.name()); }
    if let Some(b) = done.iter().find(|b| sim.work.place(b.id).is_some_and(|p| p.paused)) { return format!("{} paused", b.kind.name()); }
    if let Some(b) = done.iter().find(|b| sim.work.place(b.id).is_some_and(|p| p.site.is_some())) { return format!("{} under refit", b.kind.name()); }
    if let Some(b) = done.iter().find(|b| crate::buildings::flooded(b, &sim.water.depth)) { return format!("{} flooded", b.kind.name()); }
    if let Some(b) = done.iter().find(|b| sim.buildings.stranded(b, &sim.water.depth)) { return format!("{} high and dry", b.kind.name()); }
    if let Some(b) = done.iter().find(|b| !b.operational()) { return format!("{} ruined", b.kind.name()); }
    if !role.is_seated() || done.iter().any(|b| empty_slot(sim, b.id, Some(role)).is_some()) { return "Outside lodge range".into(); }
    kind.map_or_else(|| "All seats full".into(), |k| format!("All seats full — build another {}", k.name().to_lowercase()))
}

pub fn role_add_check_pond(sim: &SimState, pond: Option<PondId>, role: Job) -> Result<AddPreview, String> {
    if free_workers(sim, pond).next().is_none() { return Err("No free beavers in pond".into()); }
    if role.is_seated() {
        return role_target_pond(sim, pond, role, None)
            .map(|(_, _, pv)| pv)
            .ok_or_else(|| building_problem(sim, pond, role));
    }
    if let Some(kind) = gather_kind(role) && let Some(need) = kind.row().needs && !crate::agents::tools_at_hand(sim, kind) {
        return Err(format!("Needs a {}", need.name().to_lowercase()));
    }
    if let Some((who, _)) = send_out_who_pond(sim, pond, role, None) {
        return Ok(AddPreview { who });
    }
    if role.requires().is_some() {
        return Err(building_problem(sim, pond, role));
    }
    Err("No free beavers in pond".into())
}

pub fn role_add_preview_pond(sim: &SimState, pond: PondId, role: Job) -> Option<AddPreview> { role_add_check_pond(sim, Some(pond), role).ok() }

pub fn workplace_error_reason(sim: &SimState, b: BuildingId) -> String {
    let Some(bd) = sim.buildings.building(b) else { return "Building gone".into() };
    let Some(p) = sim.work.place(b) else { return "No worker slots".into() };
    if p.paused { "Workplace paused" }
    else if p.site.is_some() { if bd.is_complete() { "Under refit" } else { "Under construction" } }
    else if crate::buildings::flooded(bd, &sim.water.depth) { "Building flooded" }
    else if sim.buildings.stranded(bd, &sim.water.depth) { "High and dry" }
    else if bd.is_complete() && !bd.operational() { "Building ruined" }
    else if p.slots.is_empty() { "No worker slots" }
    else if p.filled() >= p.slots.len() { "All seats full" }
    else { "Takes no beavers now" }.into()
}

pub fn seat_in_workplace(sim: &mut SimState, b: BuildingId, slot: usize, who: BeaverId) -> Result<(), SimError> {
    let able = sim.colony.beaver(who).map(|x| x.can_work()).ok_or_else(|| invalid("NoSuchBeaver"))?;
    if !able { return Err(invalid("NotAdult")); }
    if crate::ponds::pond_of_building(sim, b) != crate::ponds::pond_of_beaver(sim, who) {
        return Err(invalid("Worker belongs to another pond"));
    }
    if !crate::agents::place_in_lodge_range(sim, who, b) { return Err(invalid("Outside lodge range")); }
    let p = sim.work.place(b).ok_or_else(|| invalid(workplace_error_reason(sim, b)))?;
    if !crate::agents::place_open(sim, p) || p.site.is_some() { return Err(invalid(workplace_error_reason(sim, b))); }
    match p.slots.get(slot) {
        None => return Err(invalid("SlotOutOfRange")),
        Some(s) if s.beaver.is_some() => return Err(invalid("SlotTaken")),
        Some(_) => {}
    }
    sim.work.assign(b, slot, who).map_err(|e| invalid(format!("{e:?}")))
}

pub fn place_by_hand(sim: &mut SimState, b: BuildingId, slot: usize, who: BeaverId) -> Result<(), SimError> {
    if !sim.agents.by_id.contains_key(&who) { return Err(invalid("no agent")); }
    seat_in_workplace(sim, b, slot, who)?;
    sim.agents.assign(who, None);
    Ok(())
}

pub fn staff_building(sim: &mut SimState, b: BuildingId, delta: i32) -> Result<(), SimError> {
    for n in 0..delta.unsigned_abs() {
        let step = if delta > 0 {
            let (slot, _, at) = empty_slot(sim, b, None).ok_or_else(|| invalid(workplace_error_reason(sim, b)))?;
            let (pv, _) = pick_pond(sim, Some(crate::ponds::pond_of_building(sim, b)), at, true, None).ok_or_else(|| invalid(if free_workers(sim, None).next().is_some() { "No free beaver within lodge range" } else { "No free beavers" }))?;
            place_by_hand(sim, b, slot, pv.who)
        } else {
            free_last(sim, b, None).map(|_| ())
        };
        if let Err(e) = step { return if n == 0 { Err(e) } else { Ok(()) }; }
    }
    Ok(())
}

fn free_last(sim: &mut SimState, b: BuildingId, role: Option<Job>) -> Result<BeaverId, SimError> {
    let p = sim.work.place(b).ok_or_else(|| invalid("No worker slots"))?;
    let i = p.slots.iter().rposition(|s| s.beaver.is_some() && role.is_none_or(|r| s.role == r)).ok_or_else(|| invalid("No beaver to free"))?;
    let who = p.slots[i].beaver.expect("filled");
    sim.work.unassign(b, i).map_err(|e| invalid(format!("{e:?}")))?;
    sim.agents.assign(who, None);
    Ok(who)
}

pub fn set_paused(sim: &mut SimState, b: BuildingId, paused: bool) -> Result<(), SimError> {
    let p = sim.work.place_mut(b).map_err(|_| invalid(format!("building {} has no beaver slots", b.0)))?;
    p.paused = paused;
    if paused {
        let mut freed: Vec<BeaverId> = p.slots.iter_mut().filter_map(|s| s.beaver.take()).collect();
        for ag in sim.agents.by_id.values_mut() {
            if ag.clear_target(b) { freed.push(ag.id); }
        }
        for w in freed { crate::agents::wake(sim, w); }
    }
    Ok(())
}

fn assign_one_role(sim: &mut SimState, pond: PondId, role: Job) -> Result<(), SimError> {
    assign_role(sim, pond, role, None)
}

fn assign_role(sim: &mut SimState, pond: PondId, role: Job, only: Option<BeaverId>) -> Result<(), SimError> {
    match role_target_pond(sim, Some(pond), role, only) {
        Some((b, slot, pv)) => place_by_hand(sim, b, slot, pv.who),
        None => match send_out_who_pond(sim, Some(pond), role, only) {
            Some((who, a)) => {
                sim.work.vacate(who);
                if let Assignment::Mend(Some(b)) = a { crate::agents::mark_mending(sim, b); }
                sim.agents.assign(who, Some(a));
                Ok(())
            }
            None => Err(invalid(role_add_check_pond(sim, Some(pond), role).err().unwrap_or_else(|| "Cannot assign job".into()))),
        },
    }
}

pub fn adjust_role(sim: &mut SimState, pond: PondId, role: Job, delta: i32) -> Result<(), SimError> {
    for n in 0..delta.unsigned_abs() {
        let step = if delta > 0 {
            assign_one_role(sim, pond, role)
        } else {
            let from = sim.work.places.iter()
                .filter(|p| crate::ponds::pond_of_building(sim, p.building) == pond && p.slots.iter().any(|s| s.beaver.is_some() && s.role == role))
                .min_by_key(|p| std::cmp::Reverse(p.building)).map(|p| p.building);
            match from {
                Some(b) => free_last(sim, b, Some(role)).map(|_| ()),
                None => match roaming_in_role(sim, Some(pond), role).into_iter().last() {
                    Some(who) => {
                        sim.agents.assign(who, None);
                        Ok(())
                    }
                    None => Err(invalid(format!("No {} to free", role.row().plural))),
                },
            }
        };
        if let Err(e) = step { return if n == 0 { Err(e) } else { Ok(()) }; }
    }
    Ok(())
}

pub fn food_reserve_days(sim: &SimState, pond: PondId) -> f32 {
    let need = crate::hud::pond_food_need_per_day(sim, pond);
    crate::stock::totals(sim, Some(pond), Good::food()).usable / need.max(crate::work::EPS)
}

pub fn food_target_days(sim: &SimState, _pond: PondId) -> f32 {
    use crate::calendar::Season;
    let baseline = crate::colony::BIRTH_MIN_FOOD_DAYS;
    let season_days = crate::calendar::SEASON_DAYS as f32;
    let date = crate::calendar::Date::at(sim.time_days);
    let remaining = season_days - date.day as f32 + 1.0;
    let buffer = baseline * 2.0;
    match date.season {
        Season::Autumn => (buffer + season_days) * (crate::colony::FOOD_SPOILAGE * remaining).exp(),
        Season::Winter => buffer + remaining,
        _ => buffer,
    }
}

fn pond_project(sim: &SimState, pond: PondId, id: BuildingId) -> bool {
    let owner = crate::ponds::pond_of_building(sim, id);
    owner == pond || (crate::ponds::can_work_site(sim, pond, owner) && sim.colony.beavers.iter().any(|b| b.can_work()
        && crate::ponds::pond_of_beaver(sim, b.id) == pond && crate::agents::place_in_lodge_range(sim, b.id, id)))
}

pub fn project_need(sim: &SimState, pond: PondId, good: Good) -> f32 {
    sim.work.places.iter().filter(|p| crate::agents::place_open(sim, p)
        && crate::ponds::pond_of_building(sim, p.building) == pond)
        .map(|p| {
            let building = crate::supply::Spot::building(p.building);
            let Some(b) = sim.buildings.building(p.building) else { return 0.0 };
            let mut amount = crate::supply::missing(sim, building, good) + b.gates().iter().map(|g|
                crate::supply::missing(sim, crate::supply::Spot::cell(p.building, g.cell), good)).sum::<f32>();
            if b.dam.is_some() && good == crate::dams::material() {
                amount += crate::dams::loads_left(sim, b.id) as f32 * crate::dams::sticks_per_step();
            }
            if crate::canals::spoil_good() == Some(good) && !crate::agents::frozen(sim) {
                amount += crate::canals::fill_left(sim, b.id);
            }
            amount
        }).sum()
}

pub fn reserve_target(sim: &SimState, pond: PondId, good: Good) -> f32 {
    let reserve = if good == Good::food() {
        food_target_days(sim, pond) * crate::hud::pond_food_need_per_day(sim, pond)
    } else { 0.0 };
    reserve + project_need(sim, pond, good)
}

pub struct Staffing {
    pub role: Job,
    pub current: usize,
    pub target: usize,
    pub weight: u32,
}

fn staffing_available(sim: &SimState, who: BeaverId) -> bool {
    available(sim, who) && sim.agents.get(who).is_some_and(|a| matches!(a.task, crate::agents::Task::Idle | crate::agents::Task::Rest))
}

fn staffing(sim: &SimState, pond: PondId) -> (usize, usize, Vec<(usize, Staffing)>) {
    let Some(config) = crate::ponds::directive(sim, pond).config() else { return (0, 0, Vec::new()) };
    let workers: Vec<_> = sim.colony.beavers.iter().filter(|b| b.can_work()
        && crate::ponds::pond_of_beaver(sim, b.id) == pond).collect();
    let left = workers.iter().filter(|b| staffing_available(sim, b.id)).count();
    let roles = slot_jobs(sim);
    let places: Vec<_> = working_places(sim, Some(pond)).collect();
    let plan: Vec<_> = Job::by_priority().into_iter().map(|role| {
        let current = workers.iter().filter(|b| roles.get(&b.id).is_some_and(|&(r, _)| r == role)).count();
        let occupied = workers.iter().filter(|b| !staffing_available(sim, b.id)
            && roles.get(&b.id).is_some_and(|&(r, _)| r == role)).count();
        let limit = if role.is_seated() {
            places.iter().filter(|p| p.site.is_none()).flat_map(|p| &p.slots).filter(|s| s.role == role).count()
        } else if role.requires().is_some_and(|kind| !sim.buildings.buildings.iter().any(|b|
            b.kind == kind && crate::ponds::pond_of_building(sim, b.id) == pond && crate::agents::usable_building(sim, b)))
            || gather_kind(role).is_some_and(|k| !crate::agents::tools_at_hand(sim, k)) {
            0
        } else { workers.len() };
        (limit, Staffing { role, current, target: occupied, weight: config.jobs[&role] })
    }).collect();
    (workers.len(), left, plan)
}

fn rotation_cycle(workers: usize, plan: &[(usize, Staffing)]) -> Vec<Job> {
    let eligible: Vec<_> = plan.iter().filter(|(limit, row)| *limit > 0 && row.weight > 0).map(|(_, row)| row).collect();
    if workers == 0 || workers >= eligible.len() { return Vec::new(); }
    let rounds = eligible.iter().map(|row| row.weight).max().unwrap_or(0);
    let mut cycle = Vec::new();
    for round in 0..rounds { cycle.extend(eligible.iter().filter(|row| row.weight > round).map(|row| row.role)); }
    cycle
}

pub fn rotate_worker(sim: &mut SimState, who: BeaverId) -> bool {
    if !sim.agents.get(who).is_some_and(|a| a.queue.is_empty() && matches!(a.task, crate::agents::Task::Idle | crate::agents::Task::Rest))
        || !sim.colony.beaver(who).is_some_and(|b| b.can_work() && !b.resting) { return false; }
    let pond = crate::ponds::pond_of_beaver(sim, who);
    let (workers, _, plan) = staffing(sim, pond);
    let cycle = rotation_cycle(workers, &plan);
    if cycle.is_empty() { return false; }
    let previous = role_of(sim, who);
    let owner = crate::agents::load_pond(sim, who);
    let mut load = sim.agents.by_id.get_mut(&who).unwrap().load.take();
    sim.work.vacate(who);
    sim.agents.assign(who, None);
    let mut assigned = false;
    for _ in 0..cycle.len() {
        let turn = sim.ponds.rotation_turns.entry(pond).or_default();
        let role = cycle[(*turn % cycle.len() as u64) as usize];
        *turn = turn.wrapping_add(1);
        if assign_role(sim, pond, role, Some(who)).is_ok() { assigned = true; break; }
    }
    if previous != role_of(sim, who) && let Some(cargo) = load.take() {
        crate::agents::drop_owned(sim, sim.agents.get(who).unwrap().cell, cargo, owner);
        sim.ponds.load_owners.remove(&who);
    }
    let ag = sim.agents.by_id.get_mut(&who).unwrap();
    ag.load = load;
    ag.task = crate::agents::carry_task(load);
    assigned
}

pub fn staffing_plan(sim: &SimState, pond: PondId) -> Vec<Staffing> {
    let (workers, mut left, mut plan) = staffing(sim, pond);
    if !rotation_cycle(workers, &plan).is_empty() {
        return plan.into_iter().map(|(_, mut row)| { row.target = row.current; row }).collect();
    }
    while left > 0 {
        let next = plan.iter_mut().filter(|(limit, row)| row.weight > 0 && row.target < *limit)
            .min_by(|(_, a), (_, b)| {
                ((a.target as u64) * b.weight as u64).cmp(&((b.target as u64) * a.weight as u64))
                    .then(b.weight.cmp(&a.weight))
                    .then(b.current.saturating_sub(b.target).cmp(&a.current.saturating_sub(a.target)))
                    .then(a.role.row().priority.cmp(&b.role.row().priority))
            });
        let Some((_, row)) = next else { break };
        row.target += 1;
        left -= 1;
    }
    plan.into_iter().map(|(_, row)| row).collect()
}

pub fn auto_assign_pond(sim: &mut SimState, pond: PondId) {
    if crate::ponds::directive(sim, pond) != crate::ponds::PondDirective::None { return; }
    while free_workers(sim, Some(pond)).next().is_some() {
        let Some(row) = jobs_board_pond(sim, Some(pond)).into_iter()
            .filter(|row| role_add_check_pond(sim, Some(pond), row.role).is_ok())
            .min_by_key(|row| row.filled) else { break };
        if assign_one_role(sim, pond, row.role).is_err() { break; }
    }
}

pub(crate) fn apply_staffing(sim: &mut SimState, pond: PondId) {
    let (workers, _, rows) = staffing(sim, pond);
    if !rotation_cycle(workers, &rows).is_empty() {
        let free: Vec<_> = free_workers(sim, Some(pond)).collect();
        for who in free { rotate_worker(sim, who); }
        return;
    }
    let plan = staffing_plan(sim, pond);
    let workers: Vec<_> = sim.colony.beavers.iter()
        .filter(|b| b.can_work() && crate::ponds::pond_of_beaver(sim, b.id) == pond && staffing_available(sim, b.id))
        .map(|b| b.id).collect();
    for row in &plan {
        if row.current <= row.target { continue; }
        let candidates: Vec<_> = workers.iter().copied()
            .filter(|&id| role_of(sim, id) == Some(row.role))
            .take(row.current - row.target).collect();
        for who in candidates {
            sim.work.vacate(who);
            sim.agents.assign(who, None);
        }
    }
    let mut counts = std::collections::BTreeMap::new();
    for b in &sim.colony.beavers {
        if crate::ponds::pond_of_beaver(sim, b.id) == pond && let Some(role) = role_of(sim, b.id) {
            *counts.entry(role).or_insert(0usize) += 1;
        }
    }
    for row in plan {
        let current = counts.get(&row.role).copied().unwrap_or(0);
        for _ in current..row.target {
            if assign_one_role(sim, pond, row.role).is_err() { break; }
        }
    }
}

pub fn step_auto_assign(sim: &mut SimState) {
    if sim.steps % 24 != 0 || sim.ponds.auto_assign.is_empty() { return; }
    let ponds: Vec<PondId> = sim.ponds.auto_assign.iter().copied()
        .filter(|&pid| free_workers(sim, Some(pid)).next().is_some())
        .collect();
    for pond in ponds { auto_assign_pond(sim, pond); }
}

fn pick_work_target(sim: &SimState, pond: Option<PondId>, is_mender: bool, only: Option<BeaverId>) -> Option<(BeaverId, Assignment)> {
    let target = sim.buildings.buildings.iter()
        .filter(|b| pond.is_none_or(|pid| if is_mender { crate::ponds::pond_of_building(sim, b.id) == pid }
            else { pond_project(sim, pid, b.id) })
            && if is_mender {
                crate::agents::place_needs_menders(sim, b.id)
            } else {
                crate::agents::place_needs_builders(sim, b.id)
                    && sim.work.place(b.id).is_some_and(|p| place_wait(sim, p, false).is_none())
            })
        .filter_map(|b| pick_pond(sim, pond, b.pos, true, only).map(|(pv, d)| {
            let staff = if is_mender { crate::agents::menders_on(sim, b.id) } else { crate::agents::builders_on(sim, b.id) };
            (staff, d, b.id, pv.who)
        }))
        .min();
    let mk = if is_mender { Assignment::Mend } else { Assignment::Build };
    if let Some((_, _, bid, who)) = target {
        return Some((who, mk(Some(bid))));
    }
    Some((pick_pond(sim, pond, pond_center(sim, pond), false, only)?.0.who, mk(None)))
}

fn send_out_who_pond(sim: &SimState, pond: Option<PondId>, role: Job, only: Option<BeaverId>) -> Option<(BeaverId, Assignment)> {
    if role.is_seated() { return None; }
    match role.duty() {
        Duty::Mend => pick_work_target(sim, pond, true, only),
        Duty::Build => pick_work_target(sim, pond, false, only),
        Duty::Farm => {
            let req = role.requires()?;
            sim.buildings.buildings.iter()
                .filter(|b| b.kind == req && pond.is_none_or(|pid| crate::ponds::pond_of_building(sim, b.id) == pid) && crate::agents::usable_building(sim, b))
                .filter_map(|b| pick_pond(sim, pond, b.pos, true, only).map(|(pv, d)| (d, b.id, pv.who)))
                .min_by_key(|t| (t.0, t.1))
                .map(|(_, _, who)| (who, Assignment::Farm))
        }
        Duty::Gather => {
            let kind = if role.strata().is_some() {
                None
            } else {
                let k = gather_kind(role)?;
                if !crate::agents::tools_at_hand(sim, k) { return None; }
                Some(k)
            };
            let who = pick_pond(sim, pond, pond_center(sim, pond), false, only)?.0.who;
            let max = sim.world.size.saturating_sub(1);
            let area = crate::agents::lodge_area(sim, who).unwrap_or(crate::work::Area { min: (0, 0), max: (max, max) });
            Some((who, kind.map_or(Assignment::Strata(role, area), |k| Assignment::Area(k, area))))
        }
        _ => None,
    }
}

pub fn slot_jobs(sim: &SimState) -> std::collections::HashMap<BeaverId, (Job, bool)> {
    let mut out = std::collections::HashMap::with_capacity(sim.colony.beavers.len());
    let working = |id: BeaverId| sim.agents.get(id).is_some_and(|a| !matches!(a.task, crate::agents::Task::Idle | crate::agents::Task::Rest));
    for p in &sim.work.places {
        for s in &p.slots {
            if let Some(w) = s.beaver {
                out.insert(w, (s.role, working(w)));
            }
        }
    }
    for b in &sim.colony.beavers {
        if out.contains_key(&b.id) { continue; }
        let Some(ag) = sim.agents.get(b.id) else { continue };
        let Some(job) = ag.assignment.and_then(assignment_role) else { continue };
        out.insert(b.id, (job, !matches!(ag.task, crate::agents::Task::Idle | crate::agents::Task::Rest)));
    }
    out
}
