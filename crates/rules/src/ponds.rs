pub use crate::tuning::ponds::*;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::buildings::{BuildingId, Good};
use crate::colony::{BeaverId, Stage};
use crate::jobs::Job;
use crate::traits::Modifier;
use crate::water::Cell;
use crate::{SimError, SimState};

pub const POND_REACH: i64 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub struct PondId(pub u64);

impl PondId {
    pub const NONE: PondId = PondId(0);
    pub fn of_dam(dam: BuildingId) -> PondId { PondId(dam.0) }
    pub fn dam(self) -> Option<BuildingId> { (self.0 != 0).then_some(BuildingId(self.0)) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PondInfo {
    pub id: PondId,
    pub name: String,
    pub settled: bool,
    pub founder: Option<crate::names::PondFounder>,
    pub center: Cell,
    pub water_cells: usize,
    pub population: usize,
    pub workers: usize,
    pub capacity: f32,
    pub crowding: f32,
    pub leader: Option<BeaverId>,
    pub lodges: Vec<BuildingId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PondDirective {
    #[default]
    Balanced,
    Grow,
    Supply(Good),
    Projects,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Ponds {
    pub leaders: BTreeMap<PondId, BeaverId>,
    pub shore_limits: BTreeMap<(PondId, Job), u16>,
    pub auto_assign: BTreeSet<PondId>,
    #[serde(default)]
    pub auto_manage: BTreeSet<PondId>,
    #[serde(default)]
    pub directives: BTreeMap<PondId, PondDirective>,
    #[serde(skip)]
    pub manual_free: BTreeSet<BeaverId>,
    #[serde(skip)]
    water: BTreeMap<PondId, (usize, Cell)>,
    #[serde(skip)]
    flooded: BTreeMap<PondId, HashSet<Cell>>,
    #[serde(skip)]
    crowding: BTreeMap<PondId, f32>,
    #[serde(skip)]
    leader_aura: BTreeMap<PondId, Modifier>,
    #[serde(skip)]
    beaver_pond: BTreeMap<BeaverId, PondId>,
    #[serde(skip)]
    building_pond: BTreeMap<BuildingId, PondId>,
    #[serde(skip)]
    populated: BTreeSet<PondId>,
    #[serde(skip)]
    cache_key: Option<(i64, usize, usize)>,
    #[serde(skip)]
    beaver_hash: Option<u64>,
}

impl Ponds {
    pub fn building_pond_of(&self, id: BuildingId) -> PondId {
        self.building_pond.get(&id).copied().unwrap_or(PondId::NONE)
    }
    pub fn beaver_pond_of(&self, id: BeaverId) -> PondId {
        self.beaver_pond.get(&id).copied().unwrap_or(PondId::NONE)
    }
    pub fn pos_pond(&self, pos: (f32, f32)) -> PondId {
        if let Some((&pid, _)) = self.flooded.iter().find(|(_, set)| on_flooded(pos, set)) {
            return pid;
        }
        let c = (pos.0.max(0.0) as usize, pos.1.max(0.0) as usize);
        let r2 = crate::colony::LODGE_RADIUS * crate::colony::LODGE_RADIUS;
        self.water.iter()
            .map(|(&pid, &(_, ctr))| (pid, ctr.0.abs_diff(c.0).pow(2) + ctr.1.abs_diff(c.1).pow(2)))
            .filter(|&(_, d2)| d2 <= r2 / 4)
            .min_by_key(|&(pid, d2)| (d2, pid))
            .map_or(PondId::NONE, |(pid, _)| pid)
    }
    pub fn cell_pond(&self, c: Cell) -> PondId {
        self.pos_pond((c.0 as f32 + 0.5, c.1 as f32 + 0.5))
    }
    pub fn has_residents(&self, pid: PondId) -> bool {
        pid != PondId::NONE && self.populated.contains(&pid)
    }
    pub fn same_or_unsettled(&self, beaver_pond: PondId, target_pond: PondId) -> bool {
        target_pond == beaver_pond
            || (target_pond != PondId::NONE && !self.populated.contains(&target_pond))
    }
}

fn on_flooded(pos: (f32, f32), wet: &HashSet<Cell>) -> bool {
    let (x, y) = (pos.0 as i64, pos.1 as i64);
    (-POND_REACH..=POND_REACH).any(|dy| (-POND_REACH..=POND_REACH).any(|dx| {
        let (cx, cy) = (x + dx, y + dy);
        cx >= 0 && cy >= 0 && wet.contains(&(cx as usize, cy as usize))
    }))
}

pub fn standing_water(sim: &SimState) -> Vec<(BuildingId, Vec<Cell>)> {
    let mut out = Vec::new();
    for b in &sim.buildings.buildings {
        if let Some(p) = b.dam.as_deref().and_then(|d| d.pond.as_ref()) && !p.flooded.is_empty() {
            out.push((b.id, p.flooded.clone()));
        }
    }
    for b in &sim.buildings.buildings {
        if b.kind.is_pond_excavation() && let Some(k) = b.canal.as_deref() {
            let flooded = crate::canals::flooded_cells(sim, k);
            if flooded.len() >= 4 {
                out.push((b.id, flooded));
            }
        }
    }
    out
}

fn dam_sets(sim: &SimState) -> Vec<(PondId, HashSet<Cell>, usize, Cell)> {
    let mut out: Vec<(PondId, HashSet<Cell>, usize, Cell)> = Vec::new();
    for (id, flooded) in standing_water(sim) {
        if out.iter().any(|(_, set, _, _)| flooded.iter().any(|c| set.contains(c))) { continue; }
        let (sx, sy) = flooded.iter().fold((0usize, 0usize), |a, c| (a.0 + c.0, a.1 + c.1));
        let (area, center) = (flooded.len(), (sx / flooded.len(), sy / flooded.len()));
        out.push((PondId::of_dam(id), flooded.into_iter().collect(), area, center));
    }
    out
}

pub fn pond_name(sim: &SimState, id: PondId) -> String {
    let Some(dam) = id.dam() else { return "—".into() };
    crate::names::pond_name(sim, dam).map_or_else(|| format!("Pond #{}", dam.0), str::to_string)
}

pub fn pond_label(sim: &SimState, id: PondId) -> String {
    if id.dam().is_some() { pond_name(sim, id) } else { "No pond".into() }
}

pub fn is_settled(sim: &SimState, id: PondId) -> bool {
    id.dam().is_some_and(|d| crate::names::pond_settled(sim, d))
}

pub fn founder(sim: &SimState, id: PondId) -> Option<&crate::names::PondFounder> {
    id.dam().and_then(|d| crate::names::pond_founder(sim, d))
}

pub fn pond_of_building(sim: &SimState, id: BuildingId) -> PondId {
    sim.ponds.building_pond_of(id)
}

pub fn pond_of_beaver(sim: &SimState, id: BeaverId) -> PondId {
    sim.ponds.beaver_pond_of(id)
}

pub fn pond_of_cell(sim: &SimState, c: Cell) -> PondId {
    sim.ponds.cell_pond(c)
}

pub fn can_use_pond(sim: &SimState, beaver_pond: PondId, target_pond: PondId) -> bool {
    sim.ponds.same_or_unsettled(beaver_pond, target_pond)
}

pub fn crowding_of(sim: &SimState, id: BeaverId) -> f32 {
    let pid = pond_of_beaver(sim, id);
    let raw = sim.ponds.crowding.get(&pid).copied().unwrap_or(0.0);
    let ease = sim.ponds.leader_aura.get(&pid).map_or(0.0, |m| m.crowd_ease);
    (raw * (1.0 - ease).clamp(0.4, 1.2)).max(0.0)
}

pub fn leader_aura_of(sim: &SimState, id: BeaverId) -> Modifier {
    let pid = pond_of_beaver(sim, id);
    sim.ponds.leader_aura.get(&pid).copied().unwrap_or(Modifier::ZERO)
}

pub fn shore_limit(sim: &SimState, pond: PondId, role: Job) -> Option<u16> {
    sim.ponds.shore_limits.get(&(pond, role)).copied()
}

pub fn set_shore_limit(sim: &mut SimState, pond: PondId, role: Job, cells: Option<u16>) {
    match cells {
        Some(n) => { sim.ponds.shore_limits.insert((pond, role), n); }
        None => { sim.ponds.shore_limits.remove(&(pond, role)); }
    }
}

pub fn auto_assign(sim: &SimState, pond: PondId) -> bool {
    sim.ponds.auto_assign.contains(&pond)
}

pub fn set_auto_assign(sim: &mut SimState, pond: PondId, on: bool) {
    if on { sim.ponds.auto_assign.insert(pond); } else { sim.ponds.auto_assign.remove(&pond); }
}

pub fn auto_manage(sim: &SimState, pond: PondId) -> bool {
    sim.ponds.auto_manage.contains(&pond)
}

pub fn set_auto_manage(sim: &mut SimState, pond: PondId, on: bool) -> Result<(), SimError> {
    if pond.dam().is_none() || !sim.ponds.water.contains_key(&pond) {
        return Err(SimError::InvalidCommand("no such pond".into()));
    }
    if on {
        if !sim.ponds.leaders.contains_key(&pond) {
            return Err(SimError::InvalidCommand("pond needs a leader to auto-manage".into()));
        }
        sim.ponds.auto_manage.insert(pond);
    } else {
        sim.ponds.auto_manage.remove(&pond);
    }
    Ok(())
}

pub fn directive(sim: &SimState, pond: PondId) -> PondDirective {
    sim.ponds.directives.get(&pond).copied().unwrap_or_default()
}

pub fn set_directive(sim: &mut SimState, pond: PondId, d: PondDirective) -> Result<(), SimError> {
    if pond.dam().is_none() || !sim.ponds.water.contains_key(&pond) {
        return Err(SimError::InvalidCommand("no such pond".into()));
    }
    sim.ponds.directives.insert(pond, d);
    Ok(())
}

pub fn pond_water_cells(sim: &SimState, pond: PondId) -> Option<&HashSet<Cell>> {
    sim.ponds.flooded.get(&pond)
}

pub fn set_leader(sim: &mut SimState, pond: PondId, beaver: Option<BeaverId>) -> Result<(), SimError> {
    if pond.dam().is_none() || !sim.ponds.water.contains_key(&pond) {
        return Err(SimError::InvalidCommand("no such pond".into()));
    }
    if let Some(id) = beaver {
        let Some(b) = sim.colony.beaver(id) else { return Err(SimError::InvalidCommand("no such beaver".into())); };
        if b.stage != Stage::Adult { return Err(SimError::InvalidCommand("only adults can lead a pond".into())); }
        if pond_of_beaver(sim, id) != pond { return Err(SimError::InvalidCommand("beaver does not live in this pond".into())); }
        sim.ponds.leaders.insert(pond, id);
    } else {
        sim.ponds.leaders.remove(&pond);
    }
    refresh_leaders(sim);
    Ok(())
}

pub fn pond_stored(sim: &SimState, pond: PondId, good: Good) -> (f32, f32) {
    let mut have = 0.0f32;
    let mut cap = 0.0f32;
    for b in &sim.buildings.buildings {
        if !b.is_complete() || !crate::agents::accepts(b.kind, good) { continue; }
        if pond_of_building(sim, b.id) != pond { continue; }
        have += sim.buildings.stores.stock_of(b.id, good);
        if !sim.buildings.unusable(b, &sim.water.depth) {
            cap += b.kind.spec().capacity;
        }
    }
    (have.max(0.0), cap)
}

pub fn pond_piles(sim: &SimState, pond: PondId, good: Good) -> f32 {
    sim.work.piles.items.iter()
        .filter(|p| p.good == good && pond_of_cell(sim, p.cell) == pond)
        .map(|p| p.amount)
        .sum::<f32>()
        .max(0.0)
}

pub fn pond_stock(sim: &SimState, pond: PondId, good: Good) -> (f32, f32) {
    let (stored, cap) = pond_stored(sim, pond, good);
    (stored + pond_piles(sim, pond, good), cap)
}

pub fn pond_store_space(sim: &SimState, pond: PondId, good: Good) -> f32 {
    sim.buildings.buildings.iter()
        .filter(|b| b.is_complete() && crate::agents::accepts(b.kind, good) && !sim.buildings.unusable(b, &sim.water.depth) && can_use_pond(sim, pond, pond_of_building(sim, b.id)))
        .map(|b| sim.buildings.store_space(b.id, good))
        .sum()
}

pub fn active_ponds(sim: &SimState) -> Vec<PondId> {
    let mut ids: Vec<PondId> = sim.ponds.water.keys().copied().filter(|id| id.dam().is_some()).collect();
    ids.sort();
    let has_unponded = sim.colony.beavers.iter().any(|b| pond_of_beaver(sim, b.id) == PondId::NONE)
        || sim.buildings.buildings.iter().any(|b| b.is_complete() && crate::agents::is_store(b.kind) && pond_of_building(sim, b.id) == PondId::NONE)
        || sim.work.piles.items.iter().any(|p| p.amount > 0.05 && pond_of_cell(sim, p.cell) == PondId::NONE);
    if has_unponded {
        ids.insert(0, PondId::NONE);
    }
    ids
}

pub fn pond_focus(sim: &SimState, pond: PondId) -> Option<Cell> {
    if let Some(&(_, ctr)) = sim.ponds.water.get(&pond) {
        return Some(ctr);
    }
    sim.buildings.buildings.iter()
        .find(|b| b.is_home_ready() && pond_of_building(sim, b.id) == pond)
        .or_else(|| sim.buildings.buildings.iter().find(|b| b.is_complete() && crate::agents::is_store(b.kind) && pond_of_building(sim, b.id) == pond))
        .map(|b| b.pos)
}

pub fn list(sim: &SimState) -> Vec<PondInfo> {
    let mut ids: Vec<PondId> = sim.ponds.water.keys().copied().filter(|id| id.dam().is_some()).collect();
    ids.sort();
    ids.into_iter().map(|id| {
        let lodges: Vec<BuildingId> = sim.buildings.buildings.iter()
            .filter(|b| b.is_home_ready() && pond_of_building(sim, b.id) == id)
            .map(|b| b.id).collect();
        let population = sim.colony.beavers.iter().filter(|b| pond_of_beaver(sim, b.id) == id).count();
        let workers = sim.colony.beavers.iter().filter(|b| b.can_work() && pond_of_beaver(sim, b.id) == id).count();
        let (water_cells, center) = sim.ponds.water.get(&id).copied().unwrap_or((0, (0, 0)));
        let capacity = BASE_POND_CAP + water_cells as f32 / CELLS_PER_BEAVER.max(1.0);
        let crowding = sim.ponds.crowding.get(&id).copied().unwrap_or(0.0);
        let leader = sim.ponds.leaders.get(&id).copied();
        let settled = is_settled(sim, id);
        let founder = founder(sim, id).cloned();
        PondInfo { id, name: pond_name(sim, id), settled, founder, center, water_cells, population, workers, capacity, crowding, leader, lodges }
    }).collect()
}

fn leader_score(sim: &SimState, b: &crate::colony::Beaver) -> f32 {
    let deeds = sim.deeds.get(b.id).map_or(0.0, |r| {
        r.dam_loads as f32 * 0.01 + r.mended * 0.05 + r.hauled * 0.005 + r.gathered[Good::food()] * 0.005
    });
    let ep: f32 = b.epithets.iter().map(|e| e.tier() as f32 * 0.9).sum();
    b.experience * 3.0 + ep + deeds + b.age_years() * 0.05
}

fn refresh_leaders(sim: &mut SimState) {
    let pond_ids: Vec<PondId> = sim.ponds.water.keys().copied().collect();
    let mut leaders = std::mem::take(&mut sim.ponds.leaders);
    let mut auras = BTreeMap::new();
    for pid in pond_ids {
        let valid = leaders.get(&pid).copied().filter(|&id| {
            sim.colony.beaver(id).is_some_and(|b| b.stage == Stage::Adult && pond_of_beaver(sim, id) == pid)
        });
        let chosen = valid.or_else(|| {
            sim.colony.beavers.iter()
                .filter(|b| b.stage == Stage::Adult && pond_of_beaver(sim, b.id) == pid)
                .max_by(|a, b| leader_score(sim, a).total_cmp(&leader_score(sim, b)).then(b.id.cmp(&a.id)))
                .map(|b| b.id)
        });
        match chosen {
            Some(id) => {
                leaders.insert(pid, id);
                if let Some(b) = sim.colony.beaver(id) {
                    auras.insert(pid, crate::traits::leader_aura(b));
                }
            }
            None => { leaders.remove(&pid); }
        }
    }
    sim.ponds.leaders = leaders;
    sim.ponds.leader_aura = auras;
}

pub fn step(sim: &mut SimState) {
    if sim.colony.beavers.is_empty() { return; }
    let day = sim.time_days.floor() as i64;
    let key = (day, sim.buildings.buildings.len(), sim.colony.beavers.len());
    let need_water = sim.ponds.cache_key != Some(key);
    let mut bhash = 0xcbf29ce484222325u64;
    for b in &sim.colony.beavers {
        for v in [b.id.0, b.lodge.map_or(0, |l| l.0), b.stage as u64] {
            bhash = (bhash ^ v).wrapping_mul(0x100000001b3);
        }
    }
    if !need_water && sim.ponds.beaver_hash == Some(bhash) {
        return;
    }
    if need_water {
        let dams = dam_sets(sim);
        let mut water = BTreeMap::new();
        let mut flooded = BTreeMap::new();
        for (pid, set, area, center) in dams {
            water.insert(pid, (area, center));
            flooded.insert(pid, set);
        }
        sim.ponds.water = water;
        sim.ponds.flooded = flooded;
        let mut bld_map = BTreeMap::new();
        for b in &sim.buildings.buildings {
            let pid = if (b.dam.is_some() || b.kind.is_pond_excavation()) && sim.ponds.water.contains_key(&PondId::of_dam(b.id)) {
                PondId::of_dam(b.id)
            } else {
                sim.ponds.pos_pond(b.centre())
            };
            bld_map.insert(b.id, pid);
        }
        sim.ponds.building_pond = bld_map;
        sim.ponds.cache_key = Some(key);
    }
    let mut bev_map = BTreeMap::new();
    for b in &sim.colony.beavers {
        let pid = b.lodge
            .and_then(|l| sim.ponds.building_pond.get(&l).copied())
            .unwrap_or(PondId::NONE);
        bev_map.insert(b.id, pid);
    }
    sim.ponds.beaver_pond = bev_map;

    let mut counts: BTreeMap<PondId, usize> = BTreeMap::new();
    for &pid in sim.ponds.beaver_pond.values() {
        *counts.entry(pid).or_default() += 1;
    }
    sim.ponds.populated = counts.keys().copied().filter(|&p| p != PondId::NONE).collect();
    let mut crowding = BTreeMap::new();
    for (&pid, &(wc, _)) in &sim.ponds.water {
        let pop = counts.get(&pid).copied().unwrap_or(0) as f32;
        let cap = BASE_POND_CAP + wc as f32 / CELLS_PER_BEAVER.max(1.0);
        crowding.insert(pid, ((pop / cap) - 1.0).max(0.0));
    }
    sim.ponds.crowding = crowding;
    sim.ponds.beaver_hash = Some(bhash);
    refresh_leaders(sim);
}

pub fn invalidate(sim: &mut SimState) {
    sim.ponds.cache_key = None;
    sim.ponds.beaver_hash = None;
}
