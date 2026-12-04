pub use crate::tuning::stock::*;
use std::collections::BTreeMap;
use crate::agents::{accepts, is_store, Dest, Source, Task};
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

pub fn open_stores(sim: &SimState, good: Good) -> impl Iterator<Item = &Building> {
    sim.buildings.buildings.iter().filter(move |b| accepts(b.kind, good) && store_accessible(sim, b))
}

pub fn open_stores_in_pond(sim: &SimState, pond: PondId, good: Good) -> impl Iterator<Item = &Building> {
    open_stores(sim, good).filter(move |b| pond_of_building(sim, b.id) == pond)
}

pub fn store_operational(buildings: &crate::buildings::Buildings, depth: &crate::grid::Grid<f32>, b: &Building) -> bool {
    b.operational() && is_store(b.kind) && !buildings.unusable(b, depth)
}

pub fn open_store(sim: &SimState, b: &Building) -> bool {
    store_operational(&sim.buildings, &sim.water.depth, b)
        && !crate::predators::building_in_view(sim, b.id)
        && sim.work.place(b.id).is_none_or(|p| p.site.is_none())
}

fn accessible(sim: &SimState, pond: PondId, targets: &[Cell]) -> bool {
    let mut has_anchor = false;
    for b in sim.colony.beavers.iter().filter(|b| crate::ponds::pond_of_beaver(sim, b.id) == pond) {
        let lodge = crate::agents::lodge_anchor(sim, b.id);
        let Some(anchor) = lodge.or_else(|| sim.agents.get(b.id).map(|a| a.cell)) else { continue };
        has_anchor = true;
        let range2 = crate::colony::LODGE_RADIUS.pow(2);
        if targets.iter().any(|&cell| (lodge.is_none() || crate::agents::dist2(anchor, cell) <= range2)
            && sim.nav.may_reach_beside(anchor, cell)) {
            return true;
        }
    }
    !has_anchor
}

pub fn store_accessible(sim: &SimState, b: &Building) -> bool {
    open_store(sim, b) && accessible(sim, pond_of_building(sim, b.id), &b.cells().collect::<Vec<_>>())
}

pub fn pile_open(sim: &SimState, pond: PondId, pile: &crate::piles::Pile) -> bool {
    sim.ponds.pile_pond(pile) == pond && !crate::predators::in_view(sim, pile.cell)
        && accessible(sim, pond, &[pile.cell])
}

#[derive(Default)]
pub struct FoodAccess {
    pub stores: BTreeMap<PondId, Vec<BuildingId>>,
    pub piles: std::collections::BTreeSet<u64>,
}

pub fn food_access(sim: &SimState) -> FoodAccess {
    let food = Good::food();
    let mut access = FoodAccess::default();
    for (docks, b) in [false, true].into_iter().flat_map(|docks| sim.buildings.buildings.iter().map(move |b| (docks, b))) {
        if b.kind.docks_rafts() == docks && accepts(b.kind, food)
            && sim.buildings.stores.stock_of(b.id, food) > 0.0 && store_accessible(sim, b)
        {
            access.stores.entry(pond_of_building(sim, b.id)).or_default().push(b.id);
        }
    }
    access.piles = sim.work.piles.items.iter()
        .filter(|p| p.good == food && pile_open(sim, sim.ponds.pile_pond(p), p)).map(|p| p.id).collect();
    access
}

#[derive(Default)]
pub struct StockTotals {
    pub usable: f32,
    pub inaccessible: f32,
    pub in_transit: f32,
    pub capacity: f32,
}

pub fn totals(sim: &SimState, pond: Option<PondId>, good: Good) -> StockTotals {
    let belongs = |owner| pond.is_none_or(|p| p == owner);
    let mut result = StockTotals::default();
    for b in &sim.buildings.buildings {
        if !accepts(b.kind, good) || !belongs(pond_of_building(sim, b.id)) { continue; }
        let amount = sim.buildings.stores.stock_of(b.id, good);
        if store_accessible(sim, b) {
            result.usable += amount;
            result.capacity += b.kind.spec().capacity;
        } else {
            result.inaccessible += amount;
        }
    }
    for p in &sim.work.piles.items {
        if p.good != good || !belongs(sim.ponds.pile_pond(p)) { continue; }
        if pile_open(sim, sim.ponds.pile_pond(p), p) {
            result.usable += p.amount;
        } else {
            result.inaccessible += p.amount;
        }
    }
    result.in_transit = sim.agents.by_id.values().filter_map(|a| {
        let l = a.load?;
        let owner = crate::agents::load_pond(sim, a.id);
        (l.good == good && belongs(owner)).then_some(l.amount)
    }).sum();
    result
}

pub fn balancing_pond(sim: &SimState, pond: PondId) -> bool {
    managed(sim, pond) || sim.buildings.buildings.iter().any(|b| b.kind.balances() && b.is_complete()
        && sim.work.balanced.contains(&b.id) && pond_of_building(sim, b.id) == pond)
}

fn in_flight(sim: &SimState) -> Vec<(BuildingId, BuildingId, Good, f32)> {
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
                    .min(raft_cargo_limit(sim, *from, *to, *good));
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
        let Some(target) = sim.buildings.building(to).filter(|b| store_accessible(sim, b) && pond_of_building(sim, b.id) == pond) else { continue };
        for g in Good::all().filter(|&g| accepts(target.kind, g)) {
            let room = target.kind.spec().capacity - sim.buildings.stores.stock_of(to, g) - incoming_of(&moving, to, g);
            if room < 1.0 {
                continue;
            }
            let from = sim.buildings.buildings.iter()
                .filter(|b| b.id != to && store_accessible(sim, b) && accepts(b.kind, g) && pond_of_building(sim, b.id) == pond
                    && !sim.work.fills.contains(&b.id) && allow(b.id, to))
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
            .filter(|b| !b.kind.docks_rafts() && store_accessible(sim, b) && accepts(b.kind, g)
                && pond_of_building(sim, b.id) == pond && allow(b.id, b.id))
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

pub fn raft_dispatch_enabled(sim: &SimState, dock: BuildingId) -> bool {
    sim.work.balanced.contains(&dock) || managed(sim, pond_of_building(sim, dock))
}

fn managed(sim: &SimState, pond: PondId) -> bool {
    crate::ponds::directive(sim, pond) != crate::ponds::PondDirective::None
}

fn route_neighbors(sim: &SimState, dock: BuildingId) -> impl Iterator<Item = BuildingId> + '_ {
    sim.ponds.routes.iter().filter_map(move |&(a, b)| {
        let other = if a == dock { b } else if b == dock { a } else { return None };
        (crate::raft_landing::route_operational(sim, dock, other)
            && sim.buildings.building(other).is_some_and(|b| store_accessible(sim, b))).then_some(other)
    })
}

fn incoming_reserves(sim: &SimState, pond: PondId, good: Good) -> f32 {
    sim.agents.by_id.values().filter_map(|a| {
        let to = match a.task {
            Task::Raft { to, leg: 3 | 4, .. } | Task::Move { to: Dest::Store(to), .. } => to,
            _ => return None,
        };
        let load = a.load?;
        (load.good == good && pond_of_building(sim, to) == pond).then_some(load.amount)
    }).sum()
}

pub fn reserve_shortfall(sim: &SimState, pond: PondId, good: Good) -> f32 {
    let target = crate::jobs::reserve_target(sim, pond, good);
    if target <= crate::work::EPS { return 0.0; }
    (target - totals(sim, Some(pond), good).usable - incoming_reserves(sim, pond, good)).max(0.0)
}

pub fn export_demand(sim: &SimState, pond: PondId, good: Good) -> f32 {
    let partners: std::collections::BTreeSet<_> = sim.ponds.routes.iter()
        .filter(|&&(a, b)| crate::raft_landing::route_operational(sim, a, b))
        .filter_map(|&(a, b)| {
            let (from, to) = (pond_of_building(sim, a), pond_of_building(sim, b));
            if from == pond { Some(to) } else if to == pond { Some(from) } else { None }
        }).collect();
    partners.into_iter().map(|other| reserve_shortfall(sim, other, good)).sum()
}

fn raft_surplus(sim: &SimState, pond: PondId, good: Good) -> f32 {
    (totals(sim, Some(pond), good).usable - crate::jobs::reserve_target(sim, pond, good)).max(0.0)
}

fn raft_committed(sim: &SimState, dock: BuildingId, good: Good) -> f32 {
    sim.agents.by_id.values().filter_map(|a| {
        let Task::Raft { to, leg: 3 | 4, .. } = a.task else { return None };
        let load = a.load?;
        (to == dock && load.good == good).then_some(load.amount)
    }).sum()
}

fn raft_transfer_goal(sim: &SimState, from: BuildingId, to: BuildingId, good: Good) -> f32 {
    let request = reserve_shortfall(sim, pond_of_building(sim, to), good)
        .min(sim.buildings.store_space(to, good) - raft_committed(sim, to, good));
    if request <= crate::work::EPS { return 0.0; }
    request.min(raft_surplus(sim, pond_of_building(sim, from), good))
}

pub fn raft_cargo_limit(sim: &SimState, from: BuildingId, to: BuildingId, good: Good) -> f32 {
    raft_transfer_goal(sim, from, to, good).min(sim.buildings.stores.stock_of(from, good))
}

pub fn raft_objective_at(sim: &SimState, dock: BuildingId) -> bool {
    raft_dispatch_enabled(sim, dock)
        && sim.fleet.rafts.iter().any(|r| r.raft_landing == dock)
        && raft_balance_move(sim, dock).is_some()
}

pub fn raft_balance_move(sim: &SimState, home_dock: BuildingId) -> Option<(BuildingId, BuildingId, Good)> {
    if !raft_dispatch_enabled(sim, home_dock)
        || !sim.buildings.building(home_dock).is_some_and(|b| store_accessible(sim, b)) { return None; }
    route_neighbors(sim, home_dock).flat_map(|other| [(home_dock, other), (other, home_dock)])
        .flat_map(|(from, to)| Good::all().map(move |g| (from, to, g, raft_cargo_limit(sim, from, to, g))))
        .filter(|&(from, to, g, qty)| qty > crate::work::EPS && !sim.agents.by_id.values().any(|a|
            matches!(a.task, Task::Raft { from: f, to: t, good, leg: 0..=2, .. } if f == from && good == g
                && pond_of_building(sim, t) == pond_of_building(sim, to))))
        .max_by(|a, b| a.3.total_cmp(&b.3).then_with(|| (b.0, b.1, b.2).cmp(&(a.0, a.1, a.2))))
        .map(|(from, to, g, _)| (from, to, g))
}

pub fn stage_raft_move(sim: &SimState, pond: PondId, allow_store: impl Fn(BuildingId, BuildingId) -> bool,
    allow_pile: impl Fn(Cell, BuildingId) -> bool) -> Option<(Source, BuildingId, Good)> {
    if !managed(sim, pond) { return None; }
    let moving = in_flight(sim);
    sim.buildings.buildings.iter().filter(|dock| dock.kind.docks_rafts()
        && pond_of_building(sim, dock.id) == pond && store_accessible(sim, dock))
        .find_map(|dock| route_neighbors(sim, dock.id).find_map(|other| {
            Good::all().find_map(|g| {
                let requested = raft_transfer_goal(sim, dock.id, other, g).min(crate::raft_landing::RAFT_LOADS * crate::agents::load_size(g));
                let incoming = incoming_of(&moving, dock.id, g);
                let staged = sim.buildings.stores.stock_of(dock.id, g) + incoming;
                let room = sim.buildings.store_space(dock.id, g) - incoming;
                if requested - staged <= crate::work::EPS || room <= crate::work::EPS { return None; }
                open_stores_in_pond(sim, pond, g)
                    .filter(|b| b.id != dock.id && !b.kind.docks_rafts() && allow_store(b.id, dock.id))
                    .find(|b| sim.buildings.stores.stock_of(b.id, g) - leaving_of(&moving, b.id, g) > crate::work::EPS)
                    .map(|b| Source::Store(b.id))
                    .or_else(|| sim.work.piles.items.iter().find(|p| p.good == g && p.amount > crate::work::EPS
                        && pile_open(sim, pond, p) && allow_pile(p.cell, dock.id)).map(|p| Source::Pile(p.id)))
                    .map(|source| (source, dock.id, g))
            })
        }))
}

pub fn haul_objective(sim: &SimState, pond: PondId) -> bool {
    fill_move(sim, pond, |_, _| true).is_some()
        || stage_raft_move(sim, pond, |_, _| true, |_, _| true).is_some()
        || balance_move(sim, pond, None, |_, _| true).is_some()
}
