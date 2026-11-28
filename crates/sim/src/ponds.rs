include!(concat!(env!("OUT_DIR"), "/ponds_constants.rs"));

use std::collections::{BTreeMap, HashSet};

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
    pub const HOME: PondId = PondId(0);
    pub fn of_dam(dam: BuildingId) -> PondId { PondId(dam.0) }
    pub fn dam(self) -> Option<BuildingId> { (self.0 != 0).then_some(BuildingId(self.0)) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PondInfo {
    pub id: PondId,
    pub name: String,
    pub center: Cell,
    pub water_cells: usize,
    pub population: usize,
    pub workers: usize,
    pub capacity: f32,
    pub crowding: f32,
    pub leader: Option<BeaverId>,
    pub lodges: Vec<BuildingId>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Ponds {
    pub leaders: BTreeMap<PondId, BeaverId>,
    pub shore_limits: BTreeMap<(PondId, Job), u16>,
    #[serde(skip)]
    water: BTreeMap<PondId, (usize, Cell)>,
    #[serde(skip)]
    crowding: BTreeMap<PondId, f32>,
    #[serde(skip)]
    leader_aura: BTreeMap<PondId, Modifier>,
    #[serde(skip)]
    beaver_pond: BTreeMap<BeaverId, PondId>,
    #[serde(skip)]
    building_pond: BTreeMap<BuildingId, PondId>,
    #[serde(skip)]
    cache_key: Option<(i64, usize, usize)>,
    #[serde(skip)]
    beaver_hash: Option<u64>,
}

fn on_flooded(pos: (f32, f32), wet: &HashSet<Cell>) -> bool {
    let (x, y) = (pos.0 as i64, pos.1 as i64);
    (-POND_REACH..=POND_REACH).any(|dy| (-POND_REACH..=POND_REACH).any(|dx| {
        let (cx, cy) = (x + dx, y + dy);
        cx >= 0 && cy >= 0 && wet.contains(&(cx as usize, cy as usize))
    }))
}

fn dam_sets(sim: &SimState) -> Vec<(PondId, HashSet<Cell>, usize, Cell)> {
    let mut out: Vec<(PondId, HashSet<Cell>, usize, Cell)> = sim.buildings.buildings.iter().filter_map(|b| {
        let pond = b.dam.as_deref()?.pond.as_ref()?;
        if pond.flooded.is_empty() { return None; }
        let set: HashSet<Cell> = pond.flooded.iter().copied().collect();
        let (sx, sy) = pond.flooded.iter().fold((0usize, 0usize), |a, c| (a.0 + c.0, a.1 + c.1));
        let center = (sx / pond.flooded.len(), sy / pond.flooded.len());
        Some((PondId::of_dam(b.id), set, pond.area, center))
    }).collect();
    for b in &sim.buildings.buildings {
        let Some(k) = b.basin.as_deref() else { continue };
        let flooded = crate::basins::flooded_cells(sim, k);
        if flooded.len() < 4 { continue; }
        if out.iter().any(|(_, set, _, _)| flooded.iter().any(|c| set.contains(c))) { continue; }
        let (sx, sy) = flooded.iter().fold((0usize, 0usize), |a, c| (a.0 + c.0, a.1 + c.1));
        let center = (sx / flooded.len(), sy / flooded.len());
        let area = flooded.len();
        out.push((PondId::of_dam(b.id), flooded.into_iter().collect(), area, center));
    }
    out
}

fn nearest_pond(pos: (f32, f32), dams: &[(PondId, HashSet<Cell>, usize, Cell)]) -> PondId {
    if let Some((pid, _, _, _)) = dams.iter().find(|(_, set, _, _)| on_flooded(pos, set)) {
        return *pid;
    }
    let c = (pos.0.max(0.0) as usize, pos.1.max(0.0) as usize);
    let r2 = crate::colony::LODGE_RADIUS * crate::colony::LODGE_RADIUS;
    dams.iter()
        .map(|(pid, _, _, ctr)| (*pid, ctr.0.abs_diff(c.0).pow(2) + ctr.1.abs_diff(c.1).pow(2)))
        .filter(|&(_, d2)| d2 <= r2 / 4)
        .min_by_key(|&(pid, d2)| (d2, pid))
        .map_or(PondId::HOME, |(pid, _)| pid)
}

pub fn pond_name(sim: &SimState, id: PondId) -> String {
    let Some(dam) = id.dam() else { return "—".into() };
    crate::names::pond_name(sim, dam).map_or_else(|| format!("Pond #{}", dam.0), str::to_string)
}

pub fn pond_of_building(sim: &SimState, id: BuildingId) -> PondId {
    sim.ponds.building_pond.get(&id).copied().unwrap_or(PondId::HOME)
}

pub fn pond_of_beaver(sim: &SimState, id: BeaverId) -> PondId {
    sim.ponds.beaver_pond.get(&id).copied().unwrap_or(PondId::HOME)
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

pub fn pond_stock(sim: &SimState, pond: PondId, good: Good) -> (f32, f32) {
    let mut have = 0.0f32;
    let mut cap = 0.0f32;
    for b in &sim.buildings.buildings {
        if !b.is_complete() || !crate::agents::accepts(b.kind, good) { continue; }
        if pond_of_building(sim, b.id) != pond { continue; }
        have += sim.buildings.stores.stock_of(b.id, good);
        cap += b.kind.spec().capacity;
    }
    let infos = &sim.ponds.water;
    for p in &sim.work.piles.items {
        if p.good != good { continue; }
        let near = infos.iter()
            .min_by_key(|&(&pid, &(_, ctr))| (ctr.0.abs_diff(p.cell.0).pow(2) + ctr.1.abs_diff(p.cell.1).pow(2), pid))
            .map_or(PondId::HOME, |(&pid, _)| pid);
        if near == pond {
            have += p.amount;
        }
    }
    (have.max(0.0), cap)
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
        PondInfo { id, name: pond_name(sim, id), center, water_cells, population, workers, capacity, crowding, leader, lodges }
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
    if !sim.colony.is_founded() { return; }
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
        for &(pid, _, area, center) in &dams {
            water.insert(pid, (area, center));
        }
        let mut bld_map = BTreeMap::new();
        for b in &sim.buildings.buildings {
            let pid = if b.dam.is_some() && water.contains_key(&PondId::of_dam(b.id)) {
                PondId::of_dam(b.id)
            } else {
                nearest_pond(b.centre(), &dams)
            };
            bld_map.insert(b.id, pid);
        }
        sim.ponds.water = water;
        sim.ponds.building_pond = bld_map;
        sim.ponds.cache_key = Some(key);
    }
    let mut bev_map = BTreeMap::new();
    for b in &sim.colony.beavers {
        let pid = b.lodge.and_then(|l| sim.ponds.building_pond.get(&l).copied()).unwrap_or(PondId::HOME);
        bev_map.insert(b.id, pid);
    }
    sim.ponds.beaver_pond = bev_map;

    let mut counts: BTreeMap<PondId, usize> = BTreeMap::new();
    for &pid in sim.ponds.beaver_pond.values() {
        *counts.entry(pid).or_default() += 1;
    }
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
