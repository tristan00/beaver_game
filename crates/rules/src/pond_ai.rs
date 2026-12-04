use crate::buildings::BuildingKind;
use crate::ponds::{self, PondDirective, PondId};
use crate::water::Cell;
use crate::SimState;

pub fn step(sim: &mut SimState) {
    let ponds: Vec<_> = sim.ponds.directives.keys().copied().collect();
    for pond in ponds { step_pond(sim, pond); }
}

pub fn step_pond(sim: &mut SimState, pid: PondId) {
    let directive = ponds::directive(sim, pid);
    if directive == PondDirective::None { return; }
    let stockpile = BuildingKind::of("Stockpile");
    if !sim.buildings.buildings.iter().any(|b| b.kind == stockpile && ponds::pond_of_building(sim, b.id) == pid)
        && let Some(pos) = pick_site(sim, pid, stockpile)
        && sim.place_site(stockpile, pos).is_ok() {
        ponds::step(sim);
    }
    crate::jobs::apply_staffing(sim, pid);
    plan_construction(sim, pid);
}

fn pick_site(sim: &SimState, pid: PondId, kind: BuildingKind) -> Option<Cell> {
    let (w, h) = (sim.world.size as i64, sim.world.size as i64);
    let residents: Vec<_> = sim.colony.beavers.iter().filter(|b| ponds::pond_of_beaver(sim, b.id) == pid).collect();
    let mut ring: Vec<Cell> = Vec::new();
    if kind.needs_water() {
        for &(wx, wy) in ponds::pond_water_cells(sim, pid)? {
            for (dx, dy) in [(-2, -2), (-2, -1), (-2, 0), (-1, -2), (-1, 0), (0, -2), (0, -1), (0, 0), (-1, -1), (1, 0), (0, 1)] {
                let (x, y) = (wx as i64 + dx, wy as i64 + dy);
                if x >= 0 && y >= 0 && x < w && y < h { ring.push((x as usize, y as usize)); }
            }
        }
    } else {
        let areas: std::collections::BTreeSet<_> = residents.iter().filter_map(|b| crate::agents::lodge_area(sim, b.id))
            .map(|a| (a.min, a.max)).collect();
        for (min, max) in areas {
            for y in min.1..=max.1.min(sim.world.size - 1) {
                for x in min.0..=max.0.min(sim.world.size - 1) { ring.push((x, y)); }
            }
        }
    }
    ring.sort_unstable();
    ring.dedup();
    let homes: Vec<_> = residents.iter().filter_map(|b| crate::agents::lodge_anchor(sim, b.id)).collect();
    ring.sort_by_cached_key(|&c| (homes.iter().map(|&home| crate::agents::dist2(c, home)).min(), c));
    let (fw, fh) = kind.spec().footprint;
    ring.into_iter().find(|&c| {
        sim.check_site(kind, c).is_ok()
            && sim.ponds.pos_pond((c.0 as f32 + fw as f32 / 2.0, c.1 as f32 + fh as f32 / 2.0)) == pid
            && residents.iter().any(|b| crate::agents::in_lodge_range(sim, b.id, c)
                && sim.agents.get(b.id).is_some_and(|a| crate::agents::can_reach_beside(sim, Some(b.id), a.cell, &crate::buildings::Buildings::footprint(kind, c))))
    })
}

pub fn construction_choice(sim: &SimState, pid: PondId) -> Option<(BuildingKind, Cell)> {
    let config = ponds::directive(sim, pid).config()?;
    let overcrowded = ponds::list(sim).into_iter().find(|p| p.id == pid)
        .is_some_and(|p| p.crowding >= ponds::OVERCROWD_WARN);
    let buildings: Vec<_> = sim.buildings.buildings.iter().filter(|b| ponds::pond_of_building(sim, b.id) == pid).collect();
    if buildings.iter().any(|b| !sim.finished(b)) { return None; }
    let mut choices: Vec<_> = config.buildings.iter().filter(|rule| rule.weight > 0
        && !(rule.disable_overcrowded && overcrowded)).collect();
    choices.sort_by_key(|rule| std::cmp::Reverse(rule.weight));
    choices.into_iter().find_map(|rule| {
        let kind = rule.building;
        let matching: Vec<_> = buildings.iter().filter(|b| b.kind == kind).collect();
        if (rule.maximum > 0 && matching.len() >= rule.maximum) || sim.unlocked(kind).is_err() { return None; }
        let needed = if kind.is_home() {
            !buildings.iter().any(|b| b.is_home_ready() && !sim.colony.beavers.iter().any(|v| v.lodge == Some(b.id)))
        } else if kind.spec().capacity > 0.0 {
            kind.spec().stores.iter().any(|&good| ponds::pond_store_space(sim, pid, good) <= crate::work::EPS
                || !crate::stock::open_stores_in_pond(sim, pid, good).any(|b| b.kind != BuildingKind::of("Stockpile")))
        } else { matching.is_empty() };
        needed.then(|| pick_site(sim, pid, kind)).flatten().map(|cell| (kind, cell))
    })
}

fn plan_construction(sim: &mut SimState, pid: PondId) {
    if let Some((kind, pos)) = construction_choice(sim, pid) {
        if sim.place_site(kind, pos).is_ok() {
            ponds::invalidate(sim);
            ponds::step(sim);
        }
    }
}
