pub use crate::tuning::stock::*;
use std::collections::BTreeMap;
use crate::agents::{accepts, is_store, Task};
use crate::buildings::{Building, BuildingId, Good};
use crate::ponds::{pond_of_building, PondId};
use crate::water::Cell;
use crate::SimState;

pub fn decay_rate(good: Good, exposed: bool, frozen: bool) -> f32 {
    if frozen { 0.0 } else if exposed { good.row().exposed_decay } else if good.row().edible { crate::tuning::colony::FOOD_SPOILAGE } else { 0.0 }
}

pub fn dist(c: Cell, b: &Building) -> usize {
    b.cells().map(|q| c.0.abs_diff(q.0) + c.1.abs_diff(q.1)).min().unwrap_or(usize::MAX)
}

pub fn holders(sim: &SimState, good: Good) -> Vec<BuildingId> {
    sim.buildings.buildings.iter().filter(|b| b.is_complete() && accepts(b.kind, good)).map(|b| b.id).collect()
}

pub fn balancing_pond(sim: &SimState, pond: PondId) -> bool {
    sim.buildings.buildings.iter().any(|b| b.kind.balances() && b.is_complete() && sim.work.balanced.contains(&b.id) && pond_of_building(sim, b.id) == pond)
}

fn open_store(sim: &SimState, b: &Building) -> bool {
    b.is_complete() && is_store(b.kind) && !sim.buildings.unusable(b, &sim.water.depth)
}

fn in_flight(sim: &SimState) -> Vec<(BuildingId, BuildingId, Good, f32)> {
    use crate::agents::{Dest, Source};
    let mut out = Vec::new();
    for a in sim.agents.by_id.values() {
        let cap = |g: Good| crate::agents::load_cap(sim, a.id, g);
        match (&a.task, a.load) {
            (Task::Move { from: Some(Source::Store(from)), to: Dest::Store(to), good, haul: true }, None) => {
                out.push((*from, *to, *good, cap(*good).min(sim.buildings.stores.stock_of(*from, *good)).min(sim.buildings.store_space(*to, *good))));
            }
            (Task::Move { to: Dest::Store(to), haul: true, .. }, Some(l)) => out.push((BuildingId(0), *to, l.good, l.amount)),
            (Task::Raft { from, to, good, leg, .. }, None) if *leg <= 2 => {
                let amt = (crate::raft_landing::RAFT_LOADS * cap(*good))
                    .min(sim.buildings.stores.stock_of(*from, *good))
                    .min(sim.buildings.store_space(*to, *good));
                out.push((*from, *to, *good, amt));
            }
            (Task::Raft { to, leg, .. }, Some(l)) if *leg <= 4 => out.push((BuildingId(0), *to, l.good, l.amount)),
            _ => {}
        }
    }
    out
}

fn incoming_of(moving: &[(BuildingId, BuildingId, Good, f32)], id: BuildingId, g: Good) -> f32 {
    moving.iter().filter(|m| m.1 == id && m.2 == g).map(|m| m.3).sum()
}

fn leaving_of(moving: &[(BuildingId, BuildingId, Good, f32)], id: BuildingId, g: Good) -> f32 {
    moving.iter().filter(|m| m.0 == id && m.2 == g).map(|m| m.3).sum()
}

pub fn fill_move(sim: &SimState, pond: PondId, allow: impl Fn(BuildingId, BuildingId) -> bool) -> Option<(BuildingId, BuildingId, Good)> {
    if sim.work.fills.is_empty() {
        return None;
    }
    let moving = in_flight(sim);
    for &to in &sim.work.fills {
        let Some(target) = sim.buildings.building(to).filter(|b| open_store(sim, b) && pond_of_building(sim, b.id) == pond && !crate::predators::building_in_view(sim, b.id)) else { continue };
        for g in Good::all().filter(|&g| accepts(target.kind, g)) {
            let room = target.kind.spec().capacity - sim.buildings.stores.stock_of(to, g) - incoming_of(&moving, to, g);
            if room < 1.0 {
                continue;
            }
            let from = sim.buildings.buildings.iter()
                .filter(|b| b.id != to && open_store(sim, b) && accepts(b.kind, g) && pond_of_building(sim, b.id) == pond
                    && !sim.work.fills.contains(&b.id) && !crate::predators::building_in_view(sim, b.id) && allow(b.id, to))
                .map(|b| (sim.buildings.stores.stock_of(b.id, g) - leaving_of(&moving, b.id, g), b.id))
                .filter(|(s, _)| *s >= 1.0)
                .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
            if let Some((_, from)) = from {
                return Some((from, to, g));
            }
        }
    }
    None
}

pub fn retire_fills(sim: &mut SimState) {
    let done: Vec<BuildingId> = sim.work.fills.iter().copied().filter(|&id| {
        sim.buildings.building(id).is_none_or(|b| {
            Good::all().filter(|&g| accepts(b.kind, g)).all(|g| b.kind.spec().capacity - sim.buildings.stores.stock_of(id, g) < 1.0)
        })
    }).collect();
    for id in done {
        sim.work.fills.remove(&id);
    }
}

pub fn balance_move(sim: &SimState, pond: PondId, at: Option<BuildingId>, allow: impl Fn(BuildingId, BuildingId) -> bool) -> Option<(BuildingId, BuildingId, Good)> {
    if !balancing_pond(sim, pond) {
        return None;
    }
    let moving = in_flight(sim);
    let mut best: Option<(bool, f32, BuildingId, BuildingId, Good)> = None;
    for g in Good::all() {
        let stores: Vec<&Building> = sim.buildings.buildings.iter()
            .filter(|b| open_store(sim, b) && accepts(b.kind, g) && pond_of_building(sim, b.id) == pond
                && !crate::predators::building_in_view(sim, b.id) && allow(b.id, b.id))
            .collect();
        if stores.len() < 2 {
            continue;
        }
        for from in stores.iter().filter(|b| b.kind.row().exposed) {
            if sim.buildings.stores.stock_of(from.id, g) - leaving_of(&moving, from.id, g) < 1.0 { continue; }
            if let Some(to) = stores.iter().filter(|b| !b.kind.row().exposed && allow(from.id, b.id))
                .filter(|b| sim.buildings.store_space(b.id, g) - incoming_of(&moving, b.id, g) >= 1.0)
                .min_by_key(|b| (dist(from.pos, b), b.id)) {
                return Some((from.id, to.id, g));
            }
        }
        let stores: Vec<_> = stores.into_iter().filter(|b| !b.kind.row().exposed).collect();
        if stores.len() < 2 { continue; }
        let cap = |b: &Building| b.kind.spec().capacity.max(1.0);
        let eff = |b: &Building| (sim.buildings.stores.stock_of(b.id, g) - leaving_of(&moving, b.id, g) + incoming_of(&moving, b.id, g)).max(0.0);
        let total: f32 = stores.iter().map(|b| eff(b)).sum();
        let room: f32 = stores.iter().map(|b| cap(b)).sum();
        let off = |b: &Building| eff(b) - total * cap(b) / room;
        let over = stores.iter()
            .filter(|b| sim.buildings.stores.stock_of(b.id, g) - leaving_of(&moving, b.id, g) >= 1.0)
            .map(|b| (off(b), b.id))
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
        let under = stores.iter()
            .filter(|b| cap(b) - sim.buildings.stores.stock_of(b.id, g) - incoming_of(&moving, b.id, g) >= 1.0)
            .map(|b| (off(b), b.id))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let (Some(over), Some(under)) = (over, under) else { continue };
        if over.1 == under.1 {
            continue;
        }
        let gap = over.0.min(-under.0);
        if gap < BALANCE_SLACK {
            continue;
        }
        let mine = at.is_some_and(|s| s == over.1 || s == under.1);
        if best.as_ref().is_none_or(|b| (mine, gap) > (b.0, b.1)) {
            best = Some((mine, gap, over.1, under.1, g));
        }
    }
    best.map(|b| (b.2, b.3, b.4))
}

pub fn raft_balance_move(sim: &SimState, home_dock: BuildingId, allow: impl Fn(BuildingId) -> bool) -> Option<(BuildingId, BuildingId, Good)> {
    if !sim.work.balanced.contains(&home_dock) {
        return None;
    }
    let home = sim.buildings.building(home_dock).filter(|b| open_store(sim, b) && b.kind.docks_rafts() && !crate::predators::building_in_view(sim, b.id))?;
    let home_pond = pond_of_building(sim, home.id);
    let mut by_pond: BTreeMap<PondId, Vec<&Building>> = BTreeMap::new();
    for b in &sim.buildings.buildings {
        if open_store(sim, b) && b.kind.docks_rafts() && !crate::predators::building_in_view(sim, b.id) && allow(b.id)
            && (b.id == home_dock || crate::raft_landing::joined(sim, home_dock, b.id))
        {
            by_pond.entry(pond_of_building(sim, b.id)).or_default().push(b);
        }
    }
    if by_pond.len() < 2 {
        return None;
    }
    let moving = in_flight(sim);
    let mut leave_map: std::collections::HashMap<(BuildingId, Good), f32> = std::collections::HashMap::new();
    let mut in_map: std::collections::HashMap<(BuildingId, Good), f32> = std::collections::HashMap::new();
    for &(from, to, g, amt) in &moving {
        if from != BuildingId(0) { *leave_map.entry((from, g)).or_default() += amt; }
        *in_map.entry((to, g)).or_default() += amt;
    }
    let lv = |id: BuildingId, g: Good| leave_map.get(&(id, g)).copied().unwrap_or(0.0);
    let inc = |id: BuildingId, g: Good| in_map.get(&(id, g)).copied().unwrap_or(0.0);
    let mut pond_stats: BTreeMap<(PondId, Good), (f32, f32)> = BTreeMap::new();
    for b in &sim.buildings.buildings {
        if !open_store(sim, b) { continue; }
        let pid = pond_of_building(sim, b.id);
        if !by_pond.contains_key(&pid) { continue; }
        let cap = b.kind.spec().capacity.max(1.0);
        for &g in &b.kind.spec().stores {
            let eff = (sim.buildings.stores.stock_of(b.id, g) - lv(b.id, g) + inc(b.id, g)).max(0.0);
            let e = pond_stats.entry((pid, g)).or_default();
            e.0 += eff;
            e.1 += cap;
        }
    }
    let mut best: Option<(f32, BuildingId, BuildingId, Good)> = None;
    for g in Good::all() {
        let Some(&(home_total, home_cap)) = pond_stats.get(&(home_pond, g)) else { continue };
        let (mut all_total, mut all_cap) = (0.0f32, 0.0f32);
        for &pid in by_pond.keys() {
            if let Some(&(t, c)) = pond_stats.get(&(pid, g)) {
                all_total += t;
                all_cap += c;
            }
        }
        if all_cap <= 0.0 {
            continue;
        }
        let home_off = home_total - all_total * home_cap / all_cap;
        let home_avail = sim.buildings.stores.stock_of(home_dock, g) - lv(home_dock, g);
        let home_room = home.kind.spec().capacity - sim.buildings.stores.stock_of(home_dock, g) - inc(home_dock, g);
        for (&other, docks) in &by_pond {
            if other == home_pond {
                continue;
            }
            let Some(&(other_total, other_cap)) = pond_stats.get(&(other, g)) else { continue };
            let other_off = other_total - all_total * other_cap / all_cap;
            let (src, dst, gap) = if home_off > 0.0 && other_off < 0.0 && home_avail >= 1.0 {
                let Some((_, d)) = docks.iter()
                    .map(|d| (d.kind.spec().capacity - sim.buildings.stores.stock_of(d.id, g) - inc(d.id, g), d.id))
                    .filter(|(r, _)| *r >= 1.0)
                    .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1))) else { continue };
                (home_dock, d, home_off.min(-other_off))
            } else if other_off > 0.0 && home_off < 0.0 && home_room >= 1.0 {
                let Some((_, s)) = docks.iter()
                    .map(|d| (sim.buildings.stores.stock_of(d.id, g) - lv(d.id, g), d.id))
                    .filter(|(a, _)| *a >= 1.0)
                    .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1))) else { continue };
                (s, home_dock, other_off.min(-home_off))
            } else {
                continue;
            };
            if gap >= BALANCE_SLACK && best.as_ref().is_none_or(|b| gap > b.0) {
                best = Some((gap, src, dst, g));
            }
        }
    }
    best.map(|b| (b.1, b.2, b.3))
}
