use std::collections::BTreeMap;

use crate::buildings::{Amount, BuildingId, Good};
use crate::water::Cell;
use crate::SimState;

const EPS: f32 = 1e-3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct Spot {
    pub building: BuildingId,
    pub cell: Option<Cell>,
}

impl Spot {
    pub fn building(building: BuildingId) -> Spot { Spot { building, cell: None } }
    pub fn cell(building: BuildingId, cell: Cell) -> Spot { Spot { building, cell: Some(cell) } }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Supplies {
    pub at: BTreeMap<Spot, Vec<Amount>>,
    pub labour: BTreeMap<Spot, f32>,
}

pub fn labour(sim: &SimState, s: Spot) -> f32 {
    sim.supplies.labour.get(&s).copied().unwrap_or(0.0)
}

pub fn set_labour(sim: &mut SimState, s: Spot, amount: f32) {
    if amount > EPS {
        sim.supplies.labour.insert(s, amount);
    } else {
        sim.supplies.labour.remove(&s);
    }
}

fn repairing(sim: &SimState, s: Spot) -> bool {
    s.cell.is_none() && sim.buildings.building(s.building).is_some_and(|b| crate::maintenance::needs_mending(sim, b))
}

pub fn is_site(sim: &SimState, s: Spot) -> bool {
    s.cell.is_none() && !repairing(sim, s) && sim.work.place(s.building).is_some_and(|p| p.site.is_some())
}

pub fn cells(sim: &SimState, s: Spot) -> Vec<Cell> {
    match s.cell {
        Some(c) => vec![c],
        None => sim.buildings.building(s.building).map(|b| b.cells().collect()).unwrap_or_default(),
    }
}

pub fn in_view(sim: &SimState, s: Spot) -> bool {
    match s.cell {
        Some(c) => crate::predators::in_view(sim, c),
        None => crate::predators::building_in_view(sim, s.building),
    }
}

fn add(out: &mut Vec<Amount>, good: Good, amount: f32) {
    match out.iter_mut().find(|a| a.0 == good) {
        Some(a) => a.1 += amount,
        None => out.push((good, amount)),
    }
}

pub fn needs(sim: &SimState, s: Spot) -> Vec<Amount> {
    let mut out = Vec::new();
    if let Some(cell) = s.cell {
        if let Some(gt) = sim.buildings.building(s.building).and_then(|b| b.gates().iter().find(|g| g.cell == cell)) {
            if !gt.built {
                let mats = if gt.switch { &crate::content::content().works.switch } else { &crate::content::content().works.gate };
                for &(g, a) in mats {
                    add(&mut out, g, a);
                }
            }
            if !gt.switch && crate::locks::pending(sim, cell) {
                for &(g, a) in &crate::content::content().works.lock {
                    add(&mut out, g, a);
                }
            }
        }
    } else if is_site(sim, s) {
        return sim.work.place(s.building).unwrap().site.as_ref().unwrap().needed.clone();
    } else if let Some(b) = sim.buildings.building(s.building).filter(|b| crate::maintenance::needs_mending(sim, b)) {
        let (rates, _) = crate::maintenance::mend_rates(b);
        let left = (1.0 - b.condition + crate::maintenance::MEND_MARGIN).min(1.0);
        for (g, a) in rates {
            add(&mut out, g, a * left);
        }
    }
    out
}

pub fn fetch_floor(sim: &SimState, s: Spot) -> f32 {
    if s.cell.is_some() || is_site(sim, s) {
        return 1.0;
    }
    sim.buildings.building(s.building)
        .filter(|b| crate::maintenance::needs_mending(sim, b))
        .map_or(1.0, |b| {
            let dmg = (1.0 - b.condition).max(1e-3);
            dmg / (1.0 - b.condition + crate::maintenance::MEND_MARGIN).min(1.0)
        })
}

pub fn delivered(sim: &SimState, s: Spot, good: Good) -> f32 {
    if is_site(sim, s) && let Some(site) = sim.work.place(s.building).and_then(|p| p.site.as_ref()) {
        return site.delivered.iter().filter(|a| a.0 == good).map(|a| a.1).sum();
    }
    sim.supplies.at.get(&s).and_then(|v| v.iter().find(|a| a.0 == good)).map_or(0.0, |a| a.1)
}

pub fn missing(sim: &SimState, s: Spot, good: Good) -> f32 {
    if is_site(sim, s) && let Some(site) = sim.work.place(s.building).and_then(|p| p.site.as_ref()) {
        return site.missing(good);
    }
    needs(sim, s).iter().find(|a| a.0 == good).map_or(0.0, |a| (a.1 - delivered(sim, s, good)).max(0.0))
}

pub fn has(sim: &SimState, s: Spot, amounts: &[Amount]) -> bool {
    amounts.iter().all(|&(g, a)| delivered(sim, s, g) + EPS >= a)
}

pub fn deposit(sim: &mut SimState, s: Spot, good: Good, amount: f32) -> f32 {
    if is_site(sim, s) {
        return sim.work.deliver(s.building, good, amount).unwrap_or(0.0);
    }
    let put = amount.min(missing(sim, s, good)).max(0.0);
    if put > 0.0 {
        let v = sim.supplies.at.entry(s).or_default();
        add(v, good, put);
    }
    put
}

pub fn deposit_owned(sim: &mut SimState, spot: Spot, good: Good, amount: f32, owner: crate::ponds::PondId) -> f32 {
    let used = deposit(sim, spot, good, amount);
    if used > 0.0 {
        *sim.ponds.delivered_owners.entry((spot, good, owner)).or_default() += used;
    }
    used
}

fn drain_owners(sim: &mut SimState, spot: Spot, good: Good, mut amount: f32) -> Vec<(crate::ponds::PondId, f32)> {
    use crate::ponds::PondId;
    let mut owners = Vec::new();
    let keys: Vec<_> = sim.ponds.delivered_owners.range((spot, good, PondId::NONE)..=(spot, good, PondId(u64::MAX)))
        .map(|(&key, _)| key).collect();
    for key in keys {
        if amount <= EPS { break; }
        let Some(input) = sim.ponds.delivered_owners.get_mut(&key) else { continue; };
        let taken = input.min(amount);
        *input -= taken;
        if *input <= EPS { sim.ponds.delivered_owners.remove(&key); }
        owners.push((key.2, taken));
        amount -= taken;
    }
    if amount > EPS {
        owners.push((crate::ponds::pond_of_building(sim, spot.building), amount));
    }
    owners
}

pub fn refund(sim: &mut SimState, spot: Spot, cell: Cell, good: Good, amount: f32) -> f32 {
    drain_owners(sim, spot, good, amount).into_iter()
        .map(|(owner, part)| sim.refund_or_drop(owner, cell, good, part)).sum()
}

pub fn take(sim: &mut SimState, s: Spot, amounts: &[Amount]) -> bool {
    if !has(sim, s, amounts) {
        return false;
    }
    if let Some(v) = sim.supplies.at.get_mut(&s) {
        for &(g, a) in amounts {
            if let Some(x) = v.iter_mut().find(|x| x.0 == g) {
                x.1 = (x.1 - a).max(0.0);
            }
        }
        v.retain(|x| x.1 > 1e-6);
        if v.is_empty() {
            sim.supplies.at.remove(&s);
        }
    }
    for &(g, a) in amounts { drain_owners(sim, s, g, a); }
    true
}

pub fn tidy(sim: &mut SimState) {
    let worked: Vec<Spot> = sim.supplies.labour.keys().copied().collect();
    for s in worked {
        let wanted = s.cell.is_some_and(|cell| {
            crate::gates::gate_of(sim, s.building, cell).is_some_and(|g| crate::gates::piece(sim, s.building, &g).is_some())
        });
        if !wanted {
            sim.supplies.labour.remove(&s);
        }
    }
    let spots: Vec<Spot> = sim.supplies.at.keys().copied().collect();
    for s in spots {
        let need = if is_site(sim, s) { Vec::new() } else { needs(sim, s) };
        let Some(v) = sim.supplies.at.get(&s).cloned() else { continue };
        let drop_at = s.cell.or_else(|| sim.buildings.building(s.building).map(|b| b.pos)).unwrap_or((0, 0));
        let mut kept = Vec::new();
        for (g, a) in v {
            let keep = need.iter().find(|n| n.0 == g).map_or(0.0, |n| n.1).min(a);
            let back = a - keep;
            if back > EPS {
                refund(sim, s, drop_at, g, back);
            }
            if keep > EPS {
                kept.push((g, keep));
            }
        }
        if kept.is_empty() {
            sim.supplies.at.remove(&s);
        } else {
            sim.supplies.at.insert(s, kept);
        }
    }
    sim.ponds.delivered_owners.retain(|(spot, good, _), _| {
        spot.cell.is_none() && sim.work.place(spot.building).is_some_and(|p| p.site.as_ref().is_some_and(|s| s.delivered.iter().any(|a| a.0 == *good)))
            || sim.supplies.at.get(spot).is_some_and(|v| v.iter().any(|a| a.0 == *good))
    });
}
