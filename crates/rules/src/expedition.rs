use crate::{SimError, SimState, agents, colony::BeaverId, buildings::{BuildingId, BuildingKind, Good, Use}, ponds::{self, PondId}, water::Cell};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Phase { Packing(BuildingId), Travelling, Building }

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Expedition {
    pub members: Vec<BeaverId>,
    pub phase: Phase,
    pub food: f32,
    pub restore: Option<PondId>,
}

impl Expedition {
    pub fn target(&self, lodge: BuildingId) -> BuildingId {
        if let Phase::Packing(store) = self.phase { store } else { lodge }
    }
}

fn invalid(s: &str) -> SimError { SimError::InvalidCommand(s.into()) }

pub fn pair(sim: &SimState, a: BeaverId, b: BeaverId) -> bool {
    let (Some(x), Some(y)) = (sim.colony.beaver(a), sim.colony.beaver(b)) else { return false };
    [x, y].iter().all(|v| v.stage == crate::colony::Stage::Adult && v.lodge.is_some() && sim.ponds.expedition(v.id).is_none())
        && ((x.mate == Some(b) && y.mate == Some(a)) || sim.colony.can_pair(a, b))
}

pub fn members(sim: &SimState, a: BeaverId, b: BeaverId) -> Vec<BeaverId> {
    let mut ids = vec![a, b];
    ids.extend(sim.colony.beavers.iter().filter(|v| v.is_young()
        && [v.mother, v.father].into_iter().flatten().any(|id| id == a || id == b)).map(|v| v.id));
    ids
}

pub fn in_reach(sim: &SimState, at: Cell, c: Cell) -> bool {
    let d = agents::dist2(at, c);
    d <= crate::colony::LODGE_RADIUS.pow(2) && sim.ponds.anchors.values().all(|&(_, home)| d < agents::dist2(home, c))
}

pub fn depth(sim: &SimState, pos: Cell) -> f32 {
    crate::buildings::footprint_depth(BuildingKind::home(), pos, |x, y| sim.water.depth.get(x, y).copied().unwrap_or_default())
}

pub fn site(sim: &SimState, pos: Cell, restore: Option<PondId>) -> Result<Option<BuildingId>, String> {
    if let Some(pid) = restore {
        if sim.ponds.has_residents(pid) || sim.ponds.expeditions.values().any(|e| e.restore == restore) {
            return Err("Pond already has a household or expedition".into());
        }
        let at = sim.ponds.claims.get(&pid).ok_or("Unknown pond")?;
        if let Some(b) = sim.buildings.buildings.iter().find(|b| b.is_home_ready()
            && ponds::pond_of_building(sim, b.id) == pid && b.cells().any(|c| c == pos)) {
            if sim.buildings.unusable(b, &sim.water.depth) { return Err("The old lodge needs a habitable shore".into()); }
            return Ok(Some(b.id));
        }
        if agents::dist2(*at, pos) > crate::colony::LODGE_RADIUS.pow(2) {
            return Err("Choose a shore near the old settlement".into());
        }
    }
    sim.check_ground_site(BuildingKind::home(), pos).map_err(|e| e.to_string())?;
    if depth(sim, pos) > crate::buildings::MAX_BUILDING_DEPTH { return Err("Water is too deep for a home".into()); }
    Ok(None)
}

pub fn store(sim: &SimState, a: BeaverId, food: u8) -> Option<BuildingId> {
    let at = sim.agents.get(a)?.cell;
    crate::stock::open_stores_in_pond(sim, ponds::pond_of_beaver(sim, a), Good::food())
        .filter(|b| sim.buildings.stores.stock_of(b.id, Good::food()) >= food as f32)
        .min_by_key(|b| (agents::dist2(b.pos, at), b.id)).map(|b| b.id)
}

pub fn start(sim: &mut SimState, a: BeaverId, b: BeaverId, pos: Cell, food: u8, restore: Option<PondId>) -> Result<(), SimError> {
    if !pair(sim, a, b) { return Err(invalid("Choose an established pair or two eligible adults")); }
    let members = members(sim, a, b);
    if members.len() > crate::colony::LODGE_CAPACITY { return Err(invalid("The household is too large for one lodge")); }
    let existing = site(sim, pos, restore).map_err(SimError::InvalidCommand)?;
    let capacity = agents::load_cap(sim, a, Good::food()) + agents::load_cap(sim, b, Good::food());
    if food as f32 > capacity { return Err(invalid("The pair cannot carry that much food")); }
    let phase = if food == 0 { Phase::Travelling } else {
        Phase::Packing(store(sim, a, food).ok_or_else(|| invalid("Choose less food or stock a food store at home"))?)
    };
    let cells = existing.map_or_else(|| crate::buildings::Buildings::footprint(BuildingKind::home(), pos), |id| agents::place_cells(sim, id));
    for &id in &members {
        let ag = sim.agents.get(id).ok_or_else(|| invalid("Household is unavailable"))?;
        if matches!(ag.task, agents::Task::Raft { .. }) { return Err(invalid("Wait until the rafter returns")); }
        let route = |from, target: &[Cell]| agents::route_beside(sim, id, ag.sight, from, target)
            .map(|(_, end, _)| end).ok_or_else(|| invalid("No route for the whole household"));
        let from = match phase {
            Phase::Packing(s) => route(ag.cell, &agents::place_cells(sim, s))?,
            _ => ag.cell,
        };
        route(from, &cells)?;
    }
    let lodge = match existing {
        Some(id) => id,
        None => sim.place_ground_site(BuildingKind::home(), pos)?,
    };
    if let Phase::Packing(id) = phase { sim.buildings.stores.take_from(id, Good::food(), food as f32); }
    for &id in &members {
        crate::jobs::take_control(sim, id);
        sim.work.vacate(id);
        sim.agents.courting.remove(&id);
        sim.agents.assign(id, None);
        if let Some(mut ag) = sim.agents.by_id.remove(&id) {
            agents::drop_load(sim, &mut ag);
            sim.agents.by_id.insert(id, ag);
        }
    }
    sim.ponds.expeditions.insert(lodge, Expedition { members, phase, food: food as f32, restore });
    ponds::invalidate(sim);
    ponds::step(sim);
    Ok(())
}

pub fn recall(sim: &mut SimState, lodge: BuildingId) -> Result<(), SimError> {
    let mut e = sim.ponds.expeditions.remove(&lodge).ok_or_else(|| invalid("No expedition here"))?;
    if sim.buildings.building(lodge).is_some_and(|b| !b.is_complete()) { sim.cancel_site(lodge)?; }
    if let Phase::Packing(store) = e.phase {
        if let Some(b) = sim.buildings.building(store) {
            let at = b.pos;
            let load = agents::Load::new(Good::food(), e.food, true);
            let put = agents::stow(sim, store, load, crate::buildings::Producer::Other).unwrap_or_default();
            if e.food > put {
                agents::drop_owned(sim, at, agents::Load::new(Good::food(), e.food - put, true), ponds::pond_of_building(sim, store));
            }
        }
        e.food = 0.0;
    }
    for id in e.members {
        if let Some(mut ag) = sim.agents.by_id.remove(&id) {
            agents::drop_load(sim, &mut ag);
            if e.food > 0.0 {
                let carried = e.food.min(agents::load_cap(sim, id, Good::food()));
                agents::set_load(sim, &mut ag, agents::Load::new(Good::food(), carried, true), ponds::pond_of_beaver(sim, id));
                e.food -= carried;
            }
            ag.reset_for(agents::home_of(sim, id).map(|h| agents::Assignment::Go(crate::nav::lodge_entrance(h.pos))));
            sim.agents.by_id.insert(id, ag);
        }
    }
    ponds::invalidate(sim);
    ponds::step(sim);
    Ok(())
}

pub fn advance(sim: &mut SimState) {
    for lodge in sim.ponds.expeditions.keys().copied().collect::<Vec<_>>() {
        let e = &sim.ponds.expeditions[&lodge];
        let (a, b) = (e.members[0], e.members[1]);
        if sim.buildings.building(lodge).is_none() || [a, b].iter().any(|&id| sim.colony.beaver(id).is_none())
            || matches!(e.phase, Phase::Packing(s) if sim.buildings.building(s).is_none()) {
            let _ = recall(sim, lodge);
            continue;
        }
        let cells = agents::place_cells(sim, e.target(lodge));
        let source = sim.ponds.beaver_pond_of(a);
        let children = members(sim, a, b);
        let e = sim.ponds.expeditions.get_mut(&lodge).unwrap();
        e.members.retain(|&id| sim.colony.beaver(id).is_some());
        for id in children { if !e.members.contains(&id) { e.members.push(id); } }
        if e.phase != Phase::Building {
            let near = e.members.iter().all(|&id| sim.agents.get(id).is_some_and(|ag|
                cells.iter().any(|&c| agents::dist2(c, ag.cell) <= 1)));
            if matches!(e.phase, Phase::Packing(_)) {
                if near {
                    e.phase = Phase::Travelling;
                    ponds::invalidate(sim);
                    ponds::step(sim);
                }
                continue;
            }
            if near { e.phase = Phase::Building; }
        }
        for &id in &e.members {
            if let Some(v) = sim.colony.beavers.iter_mut().find(|v| v.id == id) {
                let w = v.stage.food_weight();
                let used = ((1.0 - v.needs.food) * w).clamp(0.0, e.food);
                v.needs.food += used / w;
                e.food -= used;
                if used > 0.0 { sim.buildings.stores.book_used(source, Good::food(), used, Use::eaten_by(v.stage)); }
            }
        }
        if e.phase != Phase::Building || !sim.buildings.building(lodge).is_some_and(|l| l.is_home_ready()) { continue; }
        if sim.colony.beaver(a).unwrap().mate != Some(b) {
            if sim.colony.pair_beavers(a, b, lodge, &sim.buildings.buildings).is_err() {
                let _ = recall(sim, lodge);
                continue;
            }
            crate::names::step(sim);
        }
        let e = sim.ponds.expeditions.remove(&lodge).unwrap();
        let family = sim.colony.beaver(a).unwrap().family;
        let pid = ponds::establish(sim, lodge, e.restore);
        for v in sim.colony.beavers.iter_mut().filter(|v| e.members.contains(&v.id)) {
            v.lodge = Some(lodge);
            v.family = family;
            sim.agents.assign(v.id, None);
            if sim.agents.get(v.id).is_some_and(|ag| ag.load.is_some()) { sim.ponds.load_owners.insert(v.id, pid); }
        }
        if e.food > 0.0 {
            let at = crate::nav::lodge_entrance(sim.buildings.building(lodge).unwrap().pos);
            agents::drop_owned(sim, at, agents::Load::new(Good::food(), e.food, true), pid);
        }
        ponds::step(sim);
        crate::names::step(sim);
        crate::raft_landing::step(sim);
    }
}
