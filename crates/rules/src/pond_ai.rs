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
    if let Some((kind, pos)) = construction_choice(sim, pid)
        && let Ok(id) = sim.place_site(kind, pos) {
        sim.ponds.orders.entry(pid).or_default().routine = Some(id);
        ponds::step(sim);
    }
    crate::jobs::apply_staffing(sim, pid);
}

fn pick_site(sim: &SimState, pid: PondId, kind: BuildingKind) -> Option<Cell> {
    let residents: Vec<_> = sim.colony.beavers.iter().filter(|b| b.can_work() && ponds::pond_of_beaver(sim, b.id) == pid && !sim.ponds.away(b.id)).collect();
    let mut ring: Vec<Cell> = Vec::new();
    let areas: std::collections::BTreeSet<_> = residents.iter().filter_map(|b| crate::agents::lodge_area(sim, b.id))
        .map(|a| (a.min, a.max)).collect();
    for (min, max) in areas {
        for y in min.1..=max.1.min(sim.world.size - 1) {
            for x in min.0..=max.0.min(sim.world.size - 1) { ring.push((x, y)); }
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
    if ponds::directive(sim, pid) == PondDirective::None { return None; }
    let plan = sim.ponds.orders.get(&pid)?;
    if !plan.housing && !plan.storage { return None; }
    let local: Vec<_> = sim.buildings.buildings.iter().filter(|b| ponds::pond_of_building(sim, b.id) == pid).collect();
    if local.iter().any(|b| !sim.finished(b)) { return None; }
    let mut choices = Vec::new();
    if plan.housing && !local.iter().any(|b| b.is_home_ready() && sim.colony.lodge_family(b.id).is_none())
        && ponds::list(sim).iter().any(|p| p.id == pid && p.crowding < ponds::OVERCROWD_WARN) {
        choices.push(BuildingKind::home());
    }
    if plan.storage {
        for kind in BuildingKind::all().filter(|k| crate::agents::is_store(*k) && !k.docks_rafts() && k.spec().work > 0.0) {
            if kind.spec().stores.iter().any(|&g| {
                let (have, cap) = ponds::pond_stored(sim, pid, g);
                (cap <= have + crate::work::EPS || cap < crate::economy::target(sim, pid, g))
                    && (have > 0.0 || crate::economy::target(sim, pid, g) > 0.0 || ponds::directive(sim, pid) == PondDirective::Supply(g))
            }) { choices.push(kind); }
        }
    }
    choices.into_iter().find_map(|kind| pick_site(sim, pid, kind).map(|pos| (kind, pos)))
}
