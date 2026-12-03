use std::collections::BTreeMap;

use crate::buildings::{BuildingId, BuildingKind, Good};
use crate::calendar::Season;
use crate::colony::{BeaverId, Stage};
use crate::jobs::{Duty, Job};
use crate::ponds::{self, PondDirective, PondId};
use crate::water::Cell;
use crate::SimState;

pub fn step(sim: &mut SimState) {
    if sim.ponds.auto_manage.is_empty() {
        return;
    }
    let managed: Vec<PondId> = sim.ponds.auto_manage.iter().copied().collect();
    for pid in managed {
        if !sim.ponds.leaders.contains_key(&pid) {
            continue;
        }
        manage_pond(sim, pid);
    }
}

pub fn step_pond(sim: &mut SimState, pid: PondId) {
    if sim.ponds.auto_manage.contains(&pid) && sim.ponds.leaders.contains_key(&pid) {
        manage_pond(sim, pid);
    }
}

fn manage_pond(sim: &mut SimState, pid: PondId) {
    let directive = ponds::directive(sim, pid);
    enable_balancing(sim, pid, directive);
    allocate_jobs(sim, pid, directive);
    plan_construction(sim, pid, directive);
    try_pair_adults(sim, pid, directive);
}

fn enable_balancing(sim: &mut SimState, pid: PondId, directive: PondDirective) {
    let want_balance = matches!(directive, PondDirective::Supply(_) | PondDirective::Balanced | PondDirective::Projects);
    if !want_balance {
        return;
    }
    let ids: Vec<BuildingId> = sim.buildings.buildings.iter()
        .filter(|b| b.is_complete() && (b.kind.balances() || b.kind.balances_rafts()) && ponds::pond_of_building(sim, b.id) == pid)
        .map(|b| b.id)
        .collect();
    for id in ids {
        sim.work.balanced.insert(id);
    }
}

fn job_for_good(good: Good) -> Job {
    match good.key() {
        "Sticks" => Job::of("Feller"),
        "Mud" => Job::of("MudDigger"),
        "Pebbles" => Job::of("Pebbler"),
        _ => Job::of("Forager"),
    }
}

fn role_available(sim: &SimState, pid: PondId, role: Job) -> bool {
    if role.is_seated() {
        return sim.work.places.iter().any(|p| {
            crate::agents::place_open(sim, p)
                && p.site.is_none()
                && ponds::pond_of_building(sim, p.building) == pid
                && p.slots.iter().any(|s| s.role == role)
        });
    }
    match role.requires() {
        Some(req) => sim.buildings.buildings.iter().any(|b| b.kind == req && b.is_complete() && ponds::pond_of_building(sim, b.id) == pid),
        None => crate::jobs::gather_kind(role).is_none_or(|k| crate::agents::tools_at_hand(sim, k)),
    }
}

fn pond_has_projects(sim: &SimState, pid: PondId) -> bool {
    sim.buildings.buildings.iter().any(|b| {
        if !crate::agents::place_needs_builders(sim, b.id) {
            return false;
        }
        let bp = ponds::pond_of_building(sim, b.id);
        bp == pid || (bp == PondId::NONE && sim.colony.beavers.iter().any(|bv| ponds::pond_of_beaver(sim, bv.id) == pid && crate::agents::place_in_lodge_range(sim, bv.id, b.id)))
    })
}

fn pond_needs_mend(sim: &SimState, pid: PondId) -> bool {
    sim.buildings.buildings.iter().any(|b| {
        ponds::pond_of_building(sim, b.id) == pid && crate::agents::place_needs_menders(sim, b.id)
    })
}

fn seat_capacity(sim: &SimState, pid: PondId, role: Job) -> usize {
    sim.work.places.iter()
        .filter(|p| crate::agents::place_open(sim, p) && p.site.is_none() && ponds::pond_of_building(sim, p.building) == pid)
        .map(|p| p.slots.iter().filter(|s| s.role == role).count())
        .sum()
}

fn allocate_jobs(sim: &mut SimState, pid: PondId, directive: PondDirective) {
    let workers: Vec<BeaverId> = sim.colony.beavers.iter()
        .filter(|b| b.can_work() && ponds::pond_of_beaver(sim, b.id) == pid && !sim.ponds.manual_free.contains(&b.id))
        .map(|b| b.id)
        .collect();
    let total = workers.len();
    if total == 0 {
        return;
    }

    let pop = sim.colony.beavers.iter().filter(|b| ponds::pond_of_beaver(sim, b.id) == pid).count().max(1) as f32;
    let (food_have, _) = ponds::pond_stock(sim, pid, Good::food());
    let fph = food_have / pop;
    let season = crate::calendar::Date::at(sim.time_days).season;
    let prep_winter = matches!(season, Season::Autumn | Season::Winter);
    let frozen = crate::agents::frozen(sim);
    let projects = pond_has_projects(sim, pid);
    let needs_mend = pond_needs_mend(sim, pid);

    let forager = Job::of("Forager");
    let feller = Job::of("Feller");
    let mud = Job::of("MudDigger");
    let builder = Job::with_duty(Duty::Build);
    let mender = Job::with_duty(Duty::Mend);
    let hauler = Job::with_duty(Duty::Haul);
    let rafter = Job::with_duty(Duty::Raft);
    let sentry = Job::with_duty(Duty::Watch);
    let planter = Job::with_duty(Duty::Farm);
    let pebbler = Job::of("Pebbler");

    let mut target: BTreeMap<Job, usize> = BTreeMap::new();
    let mut left = total;
    let mut add = |role: Job, n: usize, left: &mut usize| {
        if n == 0 || *left == 0 { return; }
        let cap = if role.is_seated() { seat_capacity(sim, pid, role) } else { usize::MAX };
        let cur = target.get(&role).copied().unwrap_or(0);
        let give = n.min(*left).min(cap.saturating_sub(cur));
        if give > 0 {
            *target.entry(role).or_default() += give;
            *left -= give;
        }
    };

    let food_need = if fph < 7.0 {
        (total.div_ceil(2)).max(1)
    } else if fph < if prep_winter { 22.0 } else { 14.0 } {
        (total.div_ceil(3)).max(1)
    } else {
        1.min(total)
    };
    add(forager, food_need, &mut left);

    if needs_mend && total >= 4 {
        add(mender, 1, &mut left);
    }
    if seat_capacity(sim, pid, sentry) > 0 && total >= 5 {
        add(sentry, 1, &mut left);
    }
    if projects {
        let base_b = match directive {
            PondDirective::Projects => (total / 2).max(2),
            PondDirective::Grow => (total / 3).max(1),
            _ => 1,
        };
        add(builder, base_b, &mut left);
    }
    if seat_capacity(sim, pid, rafter) > 0 && !frozen {
        let n = if matches!(directive, PondDirective::Supply(_)) { seat_capacity(sim, pid, rafter) } else { 1 };
        add(rafter, n, &mut left);
    }
    if seat_capacity(sim, pid, hauler) > 0 {
        let n = if matches!(directive, PondDirective::Supply(_) | PondDirective::Projects) { seat_capacity(sim, pid, hauler) } else { 1 };
        add(hauler, n, &mut left);
    }
    let pond_has_fields = sim.fields.items.iter().any(|f| ponds::pond_of_building(sim, f.seedbed) == pid);
    if role_available(sim, pid, planter) && !frozen && pond_has_fields {
        let n = if matches!(directive, PondDirective::Grow) || directive == PondDirective::Supply(Good::food()) { 2 } else { 1 };
        add(planter, n, &mut left);
    }

    match directive {
        PondDirective::Supply(good) => {
            let main = job_for_good(good);
            if role_available(sim, pid, main) && !(frozen && main.freezes()) {
                let bulk = (left * 3 / 4).max(1).min(left);
                add(main, bulk, &mut left);
            }
            if left > 0 { add(feller, left.div_ceil(2), &mut left); }
            if left > 0 && !frozen { add(mud, left, &mut left); }
            if left > 0 { add(forager, left, &mut left); }
        }
        PondDirective::Projects => {
            if left > 0 && projects { add(builder, (left / 2).max(1), &mut left); }
            if left > 0 && !frozen { add(mud, left.div_ceil(2), &mut left); }
            if left > 0 { add(feller, left, &mut left); }
        }
        PondDirective::Grow => {
            if left > 0 { add(forager, (left / 3).max(1), &mut left); }
            if left > 0 { add(feller, left.div_ceil(2), &mut left); }
            if left > 0 && !frozen { add(mud, left, &mut left); }
            if left > 0 { add(forager, left, &mut left); }
        }
        PondDirective::Balanced => {
            let mut ring = vec![feller, forager];
            if !frozen { ring.push(mud); }
            if role_available(sim, pid, pebbler) && !frozen && total >= 6 { ring.push(pebbler); }
            let mut idx = 0;
            while left > 0 && !ring.is_empty() {
                add(ring[idx % ring.len()], 1, &mut left);
                idx += 1;
            }
        }
    }

    let current: BTreeMap<Job, usize> = crate::jobs::jobs_board_pond(sim, Some(pid))
        .into_iter()
        .map(|r| (r.role, r.filled))
        .collect();
    let max_shifts = if fph < 6.0 { total } else { 2 };
    let mut freed = 0usize;
    for (&role, &cur) in &current {
        let want = target.get(&role).copied().unwrap_or(0);
        if cur > want {
            let drop_n = (cur - want).min(max_shifts.saturating_sub(freed));
            if drop_n > 0 {
                let _ = crate::jobs::adjust_role(sim, pid, role, -(drop_n as i32));
                for &id in &workers {
                    sim.ponds.manual_free.remove(&id);
                }
                freed += drop_n;
            }
        }
    }
    for (role, want) in target {
        let cur = crate::jobs::jobs_board_pond(sim, Some(pid))
            .into_iter()
            .find(|r| r.role == role)
            .map_or(0, |r| r.filled);
        if cur < want {
            let _ = crate::jobs::adjust_role(sim, pid, role, (want - cur) as i32);
        }
    }
}

fn pick_shore_site(sim: &SimState, pid: PondId, kind: BuildingKind) -> Option<Cell> {
    let water = ponds::pond_water_cells(sim, pid)?;
    let (w, h) = (sim.world.size as i64, sim.world.size as i64);
    let mut ring: Vec<Cell> = Vec::new();
    let offsets: &[(i64, i64)] = if kind.needs_water() {
        &[(-2, -2), (-2, -1), (-2, 0), (-1, -2), (-1, 0), (0, -2), (0, -1), (0, 0), (-1, -1), (1, 0), (0, 1)]
    } else {
        &[(-2, 0), (2, 0), (0, -2), (0, 2), (-3, 0), (3, 0), (0, -3), (0, 3), (-3, -3), (3, -3), (-3, 3), (3, 3), (-4, 0), (4, 0), (0, -4), (0, 4)]
    };
    for &(wx, wy) in water {
        for &(dx, dy) in offsets {
            let (x, y) = (wx as i64 + dx, wy as i64 + dy);
            if x >= 1 && y >= 1 && x + 4 < w && y + 4 < h {
                ring.push((x as usize, y as usize));
            }
        }
    }
    ring.sort_unstable();
    ring.dedup();
    ring.into_iter().find(|&c| {
        sim.check_site(kind, c).is_ok()
            && (kind.needs_water() || ponds::pond_of_cell(sim, c) == pid)
            && sim.colony.beavers.iter().any(|b| ponds::pond_of_beaver(sim, b.id) == pid && crate::agents::in_lodge_range(sim, b.id, c))
    })
}

fn plan_construction(sim: &mut SimState, pid: PondId, directive: PondDirective) {
    let open_sites = sim.buildings.buildings.iter()
        .filter(|b| !b.is_complete() && ponds::pond_of_building(sim, b.id) == pid)
        .count();
    if open_sites > 0 {
        return;
    }

    let pop = sim.colony.beavers.iter().filter(|b| ponds::pond_of_beaver(sim, b.id) == pid).count();
    let (food_have, food_cap) = ponds::pond_stored(sim, pid, Good::food());
    let (sticks_have, sticks_cap) = ponds::pond_stored(sim, pid, Good::of("Sticks"));
    let (mud_have, _) = ponds::pond_stored(sim, pid, Good::of("Mud"));
    let fph = food_have / pop.max(1) as f32;

    let stockpile = BuildingKind::of("Stockpile");
    let food_cache = BuildingKind::of("FoodCache");
    let stick_pile = BuildingKind::of("StickPile");
    let pebble_heap = BuildingKind::of("PebbleHeap");
    let lodge = BuildingKind::home();

    let has_food_cache = sim.buildings.buildings.iter().any(|b| b.kind == food_cache && ponds::pond_of_building(sim, b.id) == pid);
    let has_stick_pile = sim.buildings.buildings.iter().any(|b| b.kind == stick_pile && ponds::pond_of_building(sim, b.id) == pid);

    let want_kind = if food_cap < 1.0 && sticks_cap < 1.0 && sim.unlocked(stockpile).is_ok() {
        Some(stockpile)
    } else if (!has_food_cache || (food_have > food_cap * 0.85 && food_cap < pop as f32 * 30.0)) && sim.unlocked(food_cache).is_ok() {
        Some(food_cache)
    } else if (!has_stick_pile || sticks_have + mud_have > sticks_cap * 0.85) && sim.unlocked(stick_pile).is_ok() {
        Some(stick_pile)
    } else if directive == PondDirective::Supply(Good::of("Pebbles"))
        && !sim.buildings.buildings.iter().any(|b| b.kind == pebble_heap && ponds::pond_of_building(sim, b.id) == pid)
        && sim.unlocked(pebble_heap).is_ok()
    {
        Some(pebble_heap)
    } else if matches!(directive, PondDirective::Balanced | PondDirective::Grow) && fph >= 14.0 {
        let info = ponds::list(sim).into_iter().find(|p| p.id == pid);
        let crowd_ok = info.as_ref().is_some_and(|p| p.crowding < ponds::OVERCROWD_WARN);
        let empty_lodges = sim.buildings.buildings.iter()
            .filter(|b| b.is_home_ready() && ponds::pond_of_building(sim, b.id) == pid && !sim.colony.beavers.iter().any(|bv| bv.lodge == Some(b.id)))
            .count();
        let unmated_adults = sim.colony.beavers.iter()
            .filter(|b| b.stage == Stage::Adult && b.mate.is_none() && ponds::pond_of_beaver(sim, b.id) == pid)
            .count();
        (crowd_ok && empty_lodges == 0 && unmated_adults >= 2 && sim.unlocked(lodge).is_ok()).then_some(lodge)
    } else {
        None
    };

    if let Some(kind) = want_kind && let Some(pos) = pick_shore_site(sim, pid, kind) {
        if sim.place_site(kind, pos).is_ok() {
            ponds::invalidate(sim);
            ponds::step(sim);
        }
    }
}

fn try_pair_adults(sim: &mut SimState, pid: PondId, directive: PondDirective) {
    if !matches!(directive, PondDirective::Balanced | PondDirective::Grow) {
        return;
    }
    let pop = sim.colony.beavers.iter().filter(|b| ponds::pond_of_beaver(sim, b.id) == pid).count().max(1) as f32;
    let (food_have, _) = ponds::pond_stock(sim, pid, Good::food());
    if food_have / pop < 14.0 {
        return;
    }
    let Some(lodge) = sim.buildings.buildings.iter()
        .find(|b| b.is_home_ready() && ponds::pond_of_building(sim, b.id) == pid && !sim.colony.beavers.iter().any(|bv| bv.lodge == Some(b.id)))
        .map(|b| b.id)
    else { return };
    let singles: Vec<BeaverId> = sim.colony.beavers.iter()
        .filter(|b| b.stage == Stage::Adult && b.mate.is_none() && ponds::pond_of_beaver(sim, b.id) == pid)
        .map(|b| b.id)
        .collect();
    for i in 0..singles.len() {
        for j in (i + 1)..singles.len() {
            if sim.colony.can_pair(singles[i], singles[j]) {
                let _ = crate::command::pair_beavers_internal(sim, singles[i], singles[j], lodge);
                return;
            }
        }
    }
}
