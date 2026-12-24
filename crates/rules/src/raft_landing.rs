pub use crate::tuning::raft_landing::*;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

use crate::buildings::{Building, BuildingId, Good};
use crate::colony::BeaverId;
use crate::nav::{Gait, Path, Surface};
use crate::ponds::PondId;
use crate::water::Cell;
use crate::SimState;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RaftFlow {
    pub day: f64,
    pub from: BuildingId,
    pub to: BuildingId,
    pub from_pond: PondId,
    pub to_pond: PondId,
    pub good: Good,
    pub amount: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConnectedRoute {
    pub from: BuildingId,
    pub to: BuildingId,
    pub from_pond: PondId,
    pub to_pond: PondId,
    pub cells: Vec<Cell>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlowEdge {
    pub from_pond: PondId,
    pub to_pond: PondId,
    pub from: BuildingId,
    pub to: BuildingId,
    pub good: Good,
    pub amount: f32,
    pub trips: u32,
    pub active: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Raft {
    pub id: u32,
    pub raft_landing: BuildingId,
    pub cell: Cell,
    pub hauler: Option<BeaverId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaterClass {
    Dry,
    Shallow,
    Frozen,
    Raftable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PotentialRoute {
    pub from: BuildingId,
    pub to: BuildingId,
    pub cells: Vec<Cell>,
    pub blocked: Vec<Cell>,
    pub shallow: usize,
    pub land: usize,
    pub locks: usize,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Fleet {
    pub rafts: Vec<Raft>,
    next: u32,
    #[serde(default)]
    pub flows: Vec<RaftFlow>,
    #[serde(skip)]
    regions: Vec<u32>,
    #[serde(skip)]
    wet: Vec<bool>,
    #[serde(skip)]
    had_switches: bool,
    #[serde(skip)]
    regions_key: Option<(u64, u64, u64)>,
    #[serde(skip)]
    pub recent_routes: Vec<(f64, Vec<Cell>)>,
    #[serde(skip)]
    pub route_paths: BTreeMap<(BuildingId, BuildingId), Vec<Cell>>,
}

impl Fleet {
    pub fn continuation(&self) -> Continuation {
        (self.regions.clone(), self.wet.clone(), self.had_switches, self.regions_key, self.recent_routes.clone(), self.route_paths.clone())
    }

    pub fn restore_continuation(&mut self, c: Continuation) {
        (self.regions, self.wet, self.had_switches, self.regions_key, self.recent_routes, self.route_paths) = c;
    }
    pub fn get(&self, id: u32) -> Option<&Raft> {
        self.rafts.iter().find(|b| b.id == id)
    }
    pub fn get_mut(&mut self, id: u32) -> Option<&mut Raft> {
        self.rafts.iter_mut().find(|b| b.id == id)
    }
    pub fn of(&self, who: BeaverId) -> Option<&Raft> {
        self.rafts.iter().find(|b| b.hauler == Some(who))
    }
    pub fn record_route(&mut self, day: f64, cells: Vec<Cell>) {
        if cells.len() < 2 { return; }
        self.recent_routes.push((day, cells));
        if self.recent_routes.len() > 24 {
            self.recent_routes.remove(0);
        }
    }
    pub fn record_path(&mut self, from: BuildingId, to: BuildingId, cells: Vec<Cell>) {
        if cells.len() >= 2 {
            self.route_paths.insert((from, to), cells);
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn record_flow(&mut self, day: f64, from: BuildingId, to: BuildingId, from_pond: PondId, to_pond: PondId, good: Good, amount: f32) {
        if amount <= 0.0 || from_pond == to_pond { return; }
        self.flows.push(RaftFlow { day, from, to, from_pond, to_pond, good, amount });
        if self.flows.len() > 160 {
            self.flows.drain(..self.flows.len() - 160);
        }
    }
}

pub type Continuation = (Vec<u32>, Vec<bool>, bool, Option<(u64, u64, u64)>, Vec<(f64, Vec<Cell>)>, BTreeMap<(BuildingId, BuildingId), Vec<Cell>>);

pub const RAFT_ICE_M: f32 = crate::tuning::water::ICE_WALK_M;

pub fn water_class(sim: &SimState, c: Cell) -> WaterClass {
    if raft_water(sim, c) {
        return WaterClass::Raftable;
    }
    let d = sim.water.depth.get(c.0, c.1).copied().unwrap_or(0.0);
    if d >= RAFT_DEPTH && sim.water.ice.get(c.0, c.1).is_some_and(|&t| t >= RAFT_ICE_M) {
        WaterClass::Frozen
    } else if d >= crate::buildings::WET_DEPTH {
        WaterClass::Shallow
    } else {
        WaterClass::Dry
    }
}

pub fn raft_water(sim: &SimState, c: Cell) -> bool {
    match sim.nav.surface_at(c) {
        Some(Surface::Lock) => true,
        Some(Surface::Water | Surface::Canal | Surface::LodgeEntrance) => sim.water.depth.get(c.0, c.1).is_some_and(|&d| d >= RAFT_DEPTH) && sim.water.ice.get(c.0, c.1).is_none_or(|&t| t < RAFT_ICE_M),
        _ => false,
    }
}

pub fn docks(sim: &SimState, b: &Building) -> Vec<Cell> {
    approaches(sim, b).filter(|&c| raft_water(sim, c)).collect()
}

pub fn approaches(sim: &SimState, b: &Building) -> impl Iterator<Item = Cell> {
    let cells: Vec<Cell> = b.cells().collect();
    let mut out: Vec<Cell> = cells
        .iter()
        .flat_map(|&(x, y)| [(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y.wrapping_sub(1))])
        .filter(|c| !cells.contains(c) && sim.water.depth.get(c.0, c.1).is_some())
        .collect();
    out.sort();
    out.dedup();
    out.into_iter()
}

pub fn route(sim: &SimState, from: Cell, to: &[Cell]) -> Option<Path> {
    if to.is_empty() || !raft_water(sim, from) {
        return None;
    }
    if to.contains(&from) {
        return Some(Path { steps: Vec::new(), cost: 0.0 });
    }
    let (w, h) = (sim.nav.surface.width(), sim.nav.surface.height());
    let (x0, x1) = (to.iter().map(|t| t.0).min()?, to.iter().map(|t| t.0).max()?);
    let (y0, y1) = (to.iter().map(|t| t.1).min()?, to.iter().map(|t| t.1).max()?);
    let min_step = sim.nav.minimum_cost(1) / RAFT_PACE.max(1.0);
    let heur = |c: Cell| {
        let dx = if c.0 < x0 { x0 - c.0 } else { c.0.saturating_sub(x1) } as f32;
        let dy = if c.1 < y0 { y0 - c.1 } else { c.1.saturating_sub(y1) } as f32;
        let (a, b) = (dx.max(dy), dx.min(dy));
        (a + (std::f32::consts::SQRT_2 - 1.0) * b) * min_step
    };
    let idx = |c: Cell| c.1 * w + c.0;
    let mut best: HashMap<usize, (f32, Option<Cell>)> = HashMap::new();
    let mut heap = BinaryHeap::new();
    best.insert(idx(from), (0.0, None));
    heap.push((Reverse((heur(from) * 1e4) as u64), from));
    let mut done = None;
    let mut seen = 0usize;
    while let Some((Reverse(k), c)) = heap.pop() {
        let cost = best[&idx(c)].0;
        if (k as f32 / 1e4) > cost + heur(c) + 1e-3 {
            continue;
        }
        if to.contains(&c) {
            done = Some(c);
            break;
        }
        seen += 1;
        if seen > 60_000 {
            return None;
        }
        for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let (x, y) = (c.0 as i32 + dx, c.1 as i32 + dy);
            if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
                continue;
            }
            let n = (x as usize, y as usize);
            if !can_sail_step(sim, c, n) { continue; }
            let Some(step) = sim.nav.move_cost(c, n, RAFT_PACE) else { continue };
            let next = cost + step;
            if best.get(&idx(n)).is_none_or(|b| next + 1e-4 < b.0) {
                best.insert(idx(n), (next, Some(c)));
                heap.push((Reverse(((next + heur(n)) * 1e4) as u64), n));
            }
        }
    }
    let end = done?;
    let total = best[&idx(end)].0;
    let mut steps = Vec::new();
    let mut c = end;
    while let Some(&(_, Some(prev))) = best.get(&idx(c)) {
        steps.push((c, Gait::Swim));
        c = prev;
    }
    steps.reverse();
    Some(Path { steps, cost: total })
}

pub fn joined_cell(sim: &SimState, cell: Cell, dock: BuildingId) -> bool {
    if !raft_water(sim, cell) { return false; }
    let Some(b) = sim.buildings.building(dock) else { return false };
    let w = sim.nav.surface.width();
    let reg = sim.fleet.regions.get(cell.1 * w + cell.0).copied().unwrap_or(0);
    reg != 0 && docks(sim, b).into_iter().any(|c| sim.fleet.regions.get(c.1 * w + c.0).copied().unwrap_or(0) == reg)
}

pub fn joined(sim: &SimState, a: BuildingId, b: BuildingId) -> bool {
    sim.buildings.building(a).is_some_and(|x| docks(sim, x).into_iter().any(|c| joined_cell(sim, c, b)))
}

fn endpoint_pair(a: BuildingId, b: BuildingId) -> (BuildingId, BuildingId) {
    (a.min(b), a.max(b))
}

pub fn route_established(sim: &SimState, a: BuildingId, b: BuildingId) -> bool {
    sim.ponds.routes.contains(&endpoint_pair(a, b))
}

pub fn route_operational(sim: &SimState, a: BuildingId, b: BuildingId) -> bool {
    crate::ponds::pond_of_building(sim, a) != crate::ponds::pond_of_building(sim, b)
        && [a, b].into_iter().all(|id| sim.buildings.building(id).is_some_and(|x| {
            x.kind.docks_rafts() && crate::stock::open_store(sim, x)
        }))
        && !crate::agents::frozen(sim) && joined(sim, a, b)
}

pub fn route_staffed(sim: &SimState, id: BuildingId) -> bool {
    crate::stock::raft_dispatch_enabled(sim, id)
        && sim.work.place(id).is_some_and(|p| !p.paused && p.slots.iter().any(|slot| {
            slot.role.duty() == crate::content::Duty::Raft && slot.beaver.is_some_and(|who| {
                crate::ponds::pond_of_beaver(sim, who) == crate::ponds::pond_of_building(sim, id)
                    && sim.colony.beaver(who).is_some_and(|b| b.can_work())
            })
        }))
        && sim.fleet.rafts.iter().any(|r| r.raft_landing == id && joined_cell(sim, r.cell, id))
}

pub fn can_sail_step(sim: &SimState, from: Cell, to: Cell) -> bool {
    raft_water(sim, from) && raft_water(sim, to) && if from.0 == to.0 || from.1 == to.1 {
        !sim.water.face_blocked(from, to)
    } else {
        corner_ok(sim, from, to)
    }
}

fn corner_ok(sim: &SimState, a: Cell, b: Cell) -> bool {
    let lock = |c: Cell| sim.nav.surface_at(c) == Some(Surface::Lock);
    let c1 = (b.0, a.1);
    let c2 = (a.0, b.1);
    let path1 = !sim.water.face_blocked(a, c1) && !sim.water.face_blocked(c1, b);
    let path2 = !sim.water.face_blocked(a, c2) && !sim.water.face_blocked(c2, b);
    if !path1 && !path2 { return false; }
    lock(a) || lock(b) || (raft_water(sim, c1) && raft_water(sim, c2))
}

fn label_regions(sim: &mut SimState, topology_changed: bool) {
    let (w, h) = (sim.nav.surface.width(), sim.nav.surface.height());
    let wet: Vec<bool> = (0..w * h).map(|i| raft_water(sim, (i % w, i / w))).collect();
    let has_sw = !sim.water.switches.is_empty();
    if !topology_changed && !sim.fleet.regions.is_empty() && sim.fleet.wet == wet && !has_sw && !sim.fleet.had_switches {
        return;
    }
    let mut regions = vec![0u32; w * h];
    let mut next = 0u32;
    let mut queue = std::collections::VecDeque::new();
    for start in 0..w * h {
        if !wet[start] || regions[start] != 0 {
            continue;
        }
        next += 1;
        regions[start] = next;
        queue.push_back(start);
        while let Some(i) = queue.pop_front() {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            let from = (x as usize, y as usize);
            for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx as usize >= w || ny as usize >= h {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                let to = (nx as usize, ny as usize);
                if wet[j] && regions[j] == 0 && can_sail_step(sim, from, to) {
                    regions[j] = next;
                    queue.push_back(j);
                }
            }
        }
    }
    sim.fleet.wet = wet;
    sim.fleet.had_switches = has_sw;
    sim.fleet.regions = regions;
}

pub fn step(sim: &mut SimState) {
    let key = Some((sim.water.nav_revision, sim.water.topology_revision, sim.nav.refresh_key().map_or(0, |k| k.2)));
    let any = sim.buildings.buildings.iter().any(|b| b.kind.docks_rafts());
    if any && (sim.fleet.regions.is_empty() || sim.fleet.regions_key != key) {
        let topology_changed = sim.fleet.regions_key.map(|k| (k.1, k.2)) != key.map(|k| (k.1, k.2));
        label_regions(sim, topology_changed);
        sim.fleet.regions_key = key;
    }
    let raft_landings: Vec<(BuildingId, Vec<Cell>)> = sim
        .buildings
        .buildings
        .iter()
        .filter(|b| b.kind.docks_rafts() && sim.finished(b))
        .map(|b| (b.id, docks(sim, b)))
        .collect();
    let mut added = false;
    for (i, (a, _)) in raft_landings.iter().enumerate() {
        for (b, _) in &raft_landings[i + 1..] {
            if route_operational(sim, *a, *b) { added |= sim.ponds.routes.insert(endpoint_pair(*a, *b)); }
        }
    }
    if added { crate::agents::wake_idle(sim); }
    sim.fleet.rafts.retain(|b| raft_landings.iter().any(|h| h.0 == b.raft_landing));
    for (id, docks) in &raft_landings {
        let mut owned: Vec<(u32, bool)> = sim.fleet.rafts.iter().filter(|b| b.raft_landing == *id).map(|b| (b.id, b.hauler.is_some())).collect();
        if owned.len() > RAFTS_PER_RAFT_LANDING {
            owned.sort_by_key(|&(rid, busy)| (!busy, rid));
            let drop: Vec<u32> = owned.into_iter().skip(RAFTS_PER_RAFT_LANDING).map(|(rid, _)| rid).collect();
            sim.fleet.rafts.retain(|r| !drop.contains(&r.id));
        }
        let have = sim.fleet.rafts.iter().filter(|b| b.raft_landing == *id).count();
        for k in have..RAFTS_PER_RAFT_LANDING {
            let Some(&cell) = docks.get(k % docks.len().max(1)) else { break };
            let n = sim.fleet.next;
            sim.fleet.next += 1;
            sim.fleet.rafts.push(Raft { id: n, raft_landing: *id, cell, hauler: None });
        }
    }
    let using: Vec<(u32, BeaverId)> = sim.fleet.rafts.iter().filter_map(|b| b.hauler.map(|h| (b.id, h))).collect();
    for (raft, who) in using {
        let still = sim.agents.get(who).is_some_and(|a| matches!(a.task, crate::agents::Task::Raft { raft: x, .. } if x == raft));
        if !still {
            if let Some(b) = sim.fleet.get_mut(raft) {
                b.hauler = None;
            }
        }
    }
}

pub fn free_raft_at(sim: &SimState, dock: BuildingId, at: Cell) -> Option<u32> {
    sim.fleet
        .rafts
        .iter()
        .filter(|r| r.raft_landing == dock && r.hauler.is_none() && joined_cell(sim, r.cell, dock))
        .min_by_key(|r| (r.cell.0.abs_diff(at.0) + r.cell.1.abs_diff(at.1), r.id))
        .map(|r| r.id)
}

pub fn potential_routes(sim: &SimState) -> Vec<PotentialRoute> {
    let nodes: Vec<(BuildingId, Cell, Vec<u32>, crate::ponds::PondId)> = sim.buildings.buildings.iter()
        .filter(|b| b.is_complete() && b.kind.docks_rafts())
        .map(|b| {
            let (w, h) = b.kind.spec().footprint;
            let ctr = (b.pos.0 + w / 2, b.pos.1 + h / 2);
            let nw = sim.nav.surface.width();
            let mut regs: Vec<u32> = docks(sim, b).into_iter()
                .filter_map(|c| sim.fleet.regions.get(c.1 * nw + c.0).copied().filter(|&r| r != 0))
                .collect();
            regs.sort_unstable();
            regs.dedup();
            (b.id, ctr, regs, crate::ponds::pond_of_building(sim, b.id))
        })
        .collect();
    let max_d = crate::colony::LODGE_RADIUS + 40;
    let max_d2 = max_d * max_d;
    let mut pairs: Vec<(usize, BuildingId, BuildingId, Cell, Cell)> = Vec::new();
    for i in 0..nodes.len() {
        let (a_id, a_pos, ref a_regs, a_pond) = nodes[i];
        let mut cands: Vec<(usize, BuildingId, Cell)> = Vec::new();
        for j in (i + 1)..nodes.len() {
            let (b_id, b_pos, ref b_regs, b_pond) = nodes[j];
            if a_pond == b_pond { continue; }
            let d2 = a_pos.0.abs_diff(b_pos.0).pow(2) + a_pos.1.abs_diff(b_pos.1).pow(2);
            if d2 > max_d2 || d2 < 25 { continue; }
            if !a_regs.is_empty() && a_regs.iter().any(|r| b_regs.contains(r)) { continue; }
            cands.push((d2, b_id, b_pos));
        }
        cands.sort_by_key(|x| x.0);
        for (d2, b_id, b_pos) in cands.into_iter().take(2) {
            pairs.push((d2, a_id, b_id, a_pos, b_pos));
        }
    }
    pairs.sort_by_key(|x| x.0);
    pairs.into_iter().take(12).filter_map(|(_, from, to, a, b)| feasible_route(sim, from, to, a, b)).collect()
}

fn feasible_route(sim: &SimState, from: BuildingId, to: BuildingId, start: Cell, goal: Cell) -> Option<PotentialRoute> {
    let (w, h) = (sim.nav.surface.width(), sim.nav.surface.height());
    let idx = |c: Cell| c.1 * w + c.0;
    let water_level = |c: Cell| sim.height.get(c.0, c.1).copied().unwrap_or(0.0) + sim.water.depth.get(c.0, c.1).copied().unwrap_or(0.0);
    let ref_lvl = water_level(start).max(water_level(goal));
    let cell_cost = |c: Cell| -> Option<(f32, u8)> {
        if !sim.fog.explored(c) { return None; }
        if raft_water(sim, c) { return Some((1.0, 0)); }
        if sim.water.dam_height.get(c.0, c.1).copied().unwrap_or(0.0) > 0.0 { return Some((12.0, 3)); }
        if sim.resources.boulder_at(c) { return None; }
        match water_class(sim, c) {
            WaterClass::Raftable => Some((1.0, 0)),
            WaterClass::Frozen => Some((2.0, 0)),
            WaterClass::Shallow => Some((7.0, 1)),
            WaterClass::Dry => {
                let g = sim.height.get(c.0, c.1).copied().unwrap_or(1e6);
                (g <= ref_lvl + crate::canals::MAX_CUT).then_some((22.0, 2))
            }
        }
    };
    let mut best: HashMap<usize, (f32, Option<Cell>)> = HashMap::new();
    let mut heap = BinaryHeap::new();
    best.insert(idx(start), (0.0, None));
    heap.push((Reverse(0u64), start));
    let mut done = None;
    let mut pops = 0usize;
    while let Some((Reverse(k), c)) = heap.pop() {
        let g = best[&idx(c)].0;
        let h_est = ((c.0.abs_diff(goal.0).pow(2) + c.1.abs_diff(goal.1).pow(2)) as f32).sqrt();
        if (k as f32 / 100.0) > g + h_est + 0.1 { continue; }
        if c.0.abs_diff(goal.0) <= 2 && c.1.abs_diff(goal.1) <= 2 {
            done = Some(c);
            break;
        }
        pops += 1;
        if pops > 18_000 { return None; }
        for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
            let (nx, ny) = (c.0 as i32 + dx, c.1 as i32 + dy);
            if nx < 0 || ny < 0 || nx as usize >= w || ny as usize >= h { continue; }
            let nc = (nx as usize, ny as usize);
            let Some((step, _)) = cell_cost(nc) else { continue };
            let ng = g + step;
            let ni = idx(nc);
            if best.get(&ni).is_none_or(|b| ng + 1e-3 < b.0) {
                best.insert(ni, (ng, Some(c)));
                let nh = ((nc.0.abs_diff(goal.0).pow(2) + nc.1.abs_diff(goal.1).pow(2)) as f32).sqrt();
                heap.push((Reverse(((ng + nh) * 100.0) as u64), nc));
            }
        }
    }
    let end = done?;
    let mut cells = Vec::new();
    let mut c = end;
    while let Some(&(_, Some(prev))) = best.get(&idx(c)) {
        cells.push(c);
        c = prev;
    }
    cells.push(start);
    cells.reverse();
    let (mut blocked, mut shallow, mut land, mut locks) = (Vec::new(), 0, 0, 0);
    for &p in &cells {
        match cell_cost(p).map_or(0, |x| x.1) {
            1 => { shallow += 1; blocked.push(p); }
            2 => { land += 1; blocked.push(p); }
            3 => { locks += 1; blocked.push(p); }
            _ => {}
        }
    }
    Some(PotentialRoute { from, to, cells, blocked, shallow, land, locks })
}

pub fn connected_routes(sim: &SimState) -> Vec<ConnectedRoute> {
    let landings: Vec<(BuildingId, PondId, Vec<Cell>)> = sim.buildings.buildings.iter()
        .filter(|b| b.is_complete() && b.kind.docks_rafts())
        .map(|b| (b.id, crate::ponds::pond_of_building(sim, b.id), docks(sim, b)))
        .filter(|(_, _, d)| !d.is_empty())
        .collect();
    let mut best: BTreeMap<(PondId, PondId), (usize, BuildingId, BuildingId, Vec<Cell>)> = BTreeMap::new();
    for i in 0..landings.len() {
        let (a_id, a_p, ref a_d) = landings[i];
        for j in (i + 1)..landings.len() {
            let (b_id, b_p, ref b_d) = landings[j];
            if !route_operational(sim, a_id, b_id) || !(route_staffed(sim, a_id) || route_staffed(sim, b_id)) { continue; }
            let path = sim.fleet.route_paths.get(&(a_id, b_id)).cloned()
                .or_else(|| sim.fleet.route_paths.get(&(b_id, a_id)).map(|p| p.iter().rev().copied().collect()))
                .or_else(|| route(sim, a_d[0], b_d).map(|p| {
                    let mut v = vec![a_d[0]];
                    v.extend(p.steps.into_iter().map(|s| s.0));
                    v
                }));
            let Some(cells) = path else { continue };
            let key = if a_p < b_p { (a_p, b_p) } else { (b_p, a_p) };
            let (from, to, cells) = if a_p < b_p { (a_id, b_id, cells) } else { (b_id, a_id, cells.into_iter().rev().collect()) };
            if best.get(&key).is_none_or(|e| cells.len() < e.0) {
                best.insert(key, (cells.len(), from, to, cells));
            }
        }
    }
    best.into_iter().map(|((from_pond, to_pond), (_, from, to, cells))| ConnectedRoute { from, to, from_pond, to_pond, cells }).collect()
}

pub fn flow_edges(sim: &SimState) -> Vec<FlowEdge> {
    let cutoff = sim.time_days - 180.0;
    let mut map: BTreeMap<(PondId, PondId, Good), FlowEdge> = BTreeMap::new();
    for f in sim.fleet.flows.iter().filter(|f| f.day >= cutoff && f.from_pond != f.to_pond) {
        let e = map.entry((f.from_pond, f.to_pond, f.good)).or_insert(FlowEdge {
            from_pond: f.from_pond, to_pond: f.to_pond, from: f.from, to: f.to, good: f.good, amount: 0.0, trips: 0, active: 0,
        });
        e.from = f.from;
        e.to = f.to;
        e.amount += f.amount;
        e.trips += 1;
    }
    for ag in sim.agents.by_id.values() {
        if let crate::agents::Task::Raft { from, to, good, leg, .. } = ag.task && leg <= 4 && route_operational(sim, from, to) {
            let (fp, tp) = (crate::ponds::pond_of_building(sim, from), crate::ponds::pond_of_building(sim, to));
            if fp == tp { continue; }
            let e = map.entry((fp, tp, good)).or_insert(FlowEdge {
                from_pond: fp, to_pond: tp, from, to, good, amount: 0.0, trips: 0, active: 0,
            });
            e.from = from;
            e.to = to;
            e.active += 1;
        }
    }
    let mut out: Vec<_> = map.into_values().collect();
    out.sort_by(|a, b| (b.active > 0).cmp(&(a.active > 0)).then(b.amount.total_cmp(&a.amount)).then(a.from_pond.cmp(&b.from_pond)).then(a.to_pond.cmp(&b.to_pond)));
    out
}
