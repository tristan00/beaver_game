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
    crate::jobs::apply_staffing(sim, pid);
    plan_construction(sim, pid);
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
            && ponds::pond_of_cell(sim, c) == pid
            && sim.colony.beavers.iter().any(|b| ponds::pond_of_beaver(sim, b.id) == pid && crate::agents::in_lodge_range(sim, b.id, c))
    })
}

pub fn construction_choice(sim: &SimState, pid: PondId) -> Option<(BuildingKind, Cell)> {
    let config = ponds::directive(sim, pid).config()?;
    let overcrowded = ponds::list(sim).into_iter().find(|p| p.id == pid)
        .is_some_and(|p| p.crowding >= ponds::OVERCROWD_WARN);
    let buildings: Vec<_> = sim.buildings.buildings.iter().filter(|b| ponds::pond_of_building(sim, b.id) == pid).collect();
    let mut choices: Vec<_> = config.buildings.iter().filter(|rule| rule.weight > 0
        && !(rule.disable_overcrowded && overcrowded)).collect();
    choices.sort_by_key(|rule| std::cmp::Reverse(rule.weight));
    choices.into_iter().find_map(|rule| {
        let kind = rule.building;
        let matching: Vec<_> = buildings.iter().filter(|b| b.kind == kind).collect();
        if (rule.maximum > 0 && matching.len() >= rule.maximum)
            || matching.iter().any(|b| !b.is_complete()) || sim.unlocked(kind).is_err() { return None; }
        let needed = if kind.is_home() {
            !buildings.iter().any(|b| b.is_home_ready() && !sim.colony.beavers.iter().any(|v| v.lodge == Some(b.id)))
        } else if kind.spec().capacity > 0.0 {
            kind.spec().stores.iter().any(|&good| ponds::pond_store_space(sim, pid, good) <= crate::work::EPS
                && !buildings.iter().any(|b| !b.is_complete() && b.kind.spec().stores.contains(&good)))
        } else { matching.is_empty() };
        needed.then(|| pick_shore_site(sim, pid, kind)).flatten().map(|cell| (kind, cell))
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
