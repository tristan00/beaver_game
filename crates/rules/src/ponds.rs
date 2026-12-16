pub use crate::tuning::ponds::*;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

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
#[serde(from = "SavedDirective", into = "SavedDirective")]
pub enum PondDirective {
    Balanced,
    Supply(Good),
    Projects,
    #[default]
    None,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum SavedDirective { Balanced, Grow, Supply(Good), Projects, None }

impl From<SavedDirective> for PondDirective {
    fn from(value: SavedDirective) -> Self {
        match value {
            SavedDirective::Balanced | SavedDirective::Grow => Self::Balanced,
            SavedDirective::Supply(good) => Self::Supply(good),
            SavedDirective::Projects => Self::Projects,
            SavedDirective::None => Self::None,
        }
    }
}

impl From<PondDirective> for SavedDirective {
    fn from(value: PondDirective) -> Self {
        match value {
            PondDirective::Balanced => Self::Balanced,
            PondDirective::Supply(good) => Self::Supply(good),
            PondDirective::Projects => Self::Projects,
            PondDirective::None => Self::None,
        }
    }
}

impl PondDirective {
    pub fn from_config(row: &crate::content::DirectiveRow) -> Self {
        row.good.map_or(if row.key == "Projects" { Self::Projects } else { Self::Balanced }, Self::Supply)
    }
    pub fn config(self) -> Option<&'static crate::content::DirectiveRow> {
        crate::content::content().directives.iter().find(|row| Self::from_config(row) == self)
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Ponds {
    #[serde(skip)]
    pub rotation_turns: BTreeMap<PondId, u64>,
    pub leaders: BTreeMap<PondId, BeaverId>,
    #[serde(serialize_with = "crate::empty_save_map", deserialize_with = "crate::discard_save_map::<_, (PondId, Job), u16>")]
    retired_shore_limits: (),
    pub auto_assign: BTreeSet<PondId>,
    #[serde(with = "directive_wire")]
    pub(crate) directives: BTreeMap<PondId, PondDirective>,
    #[serde(skip)]
    water: BTreeMap<PondId, (usize, Cell)>,
    #[serde(skip)]
    flooded: BTreeMap<PondId, HashSet<Cell>>,
    #[serde(skip)]
    crowding: BTreeMap<PondId, f32>,
    #[serde(skip)]
    leader_aura: BTreeMap<PondId, Modifier>,
    beaver_pond: BTreeMap<BeaverId, PondId>,
    building_pond: BTreeMap<BuildingId, PondId>,
    pub(crate) claims: BTreeMap<PondId, Cell>,
    pub pile_owners: BTreeMap<u64, PondId>,
    pub load_owners: BTreeMap<BeaverId, PondId>,
    pub(crate) routes: BTreeSet<(BuildingId, BuildingId)>,
    pub(crate) delivered_owners: BTreeMap<(crate::supply::Spot, Good, PondId), f32>,
    #[serde(skip)]
    populated: BTreeSet<PondId>,
    #[serde(skip)]
    cache_key: Option<(i64, usize, usize)>,
    #[serde(skip)]
    beaver_hash: Option<u64>,
}

pub type Continuation = (BTreeMap<PondId, (usize, Cell)>, BTreeMap<PondId, HashSet<Cell>>, BTreeMap<PondId, f32>,
    BTreeMap<PondId, Modifier>, BTreeSet<PondId>, Option<(i64, usize, usize)>, Option<u64>);

impl Ponds {
    pub fn continuation(&self) -> Continuation {
        (self.water.clone(), self.flooded.clone(), self.crowding.clone(), self.leader_aura.clone(), self.populated.clone(), self.cache_key, self.beaver_hash)
    }

    pub fn restore_continuation(&mut self, c: Continuation) {
        (self.water, self.flooded, self.crowding, self.leader_aura, self.populated, self.cache_key, self.beaver_hash) = c;
    }
}

mod directive_wire {
    use super::{BTreeMap, BTreeSet, PondDirective, PondId};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(directives: &BTreeMap<PondId, PondDirective>, serializer: S) -> Result<S::Ok, S::Error> {
        let enabled: BTreeSet<_> = directives.keys().copied().collect();
        (enabled, directives).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<BTreeMap<PondId, PondDirective>, D::Error> {
        let (enabled, mut directives) = <(BTreeSet<PondId>, BTreeMap<PondId, PondDirective>)>::deserialize(deserializer)?;
        Ok(enabled.into_iter().filter_map(|id| {
            let directive = directives.remove(&id).unwrap_or(PondDirective::Balanced);
            (directive != PondDirective::None).then_some((id, directive))
        }).collect())
    }
}

impl Ponds {
    pub fn building_pond_of(&self, id: BuildingId) -> PondId {
        self.building_pond.get(&id).copied().unwrap_or(PondId::NONE)
    }
    pub fn beaver_pond_of(&self, id: BeaverId) -> PondId {
        self.beaver_pond.get(&id).copied().unwrap_or(PondId::NONE)
    }
    pub fn pos_pond(&self, pos: (f32, f32)) -> PondId {
        let c = (pos.0.max(0.0) as usize, pos.1.max(0.0) as usize);
        let shore = self.flooded.iter().filter_map(|(&pid, wet)| {
            nearest_wet(c, wet).map(|distance| (distance, crate::agents::dist2(c, self.claims[&pid]), pid))
        }).min();
        if let Some((_, _, pid)) = shore {
            return pid;
        }
        let r2 = crate::colony::LODGE_RADIUS * crate::colony::LODGE_RADIUS;
        self.claims.iter()
            .map(|(&pid, &ctr)| (pid, ctr.0.abs_diff(c.0).pow(2) + ctr.1.abs_diff(c.1).pow(2)))
            .filter(|&(_, d2)| d2 <= r2 / 4)
            .min_by_key(|&(pid, d2)| (d2, pid))
            .map_or(PondId::NONE, |(pid, _)| pid)
    }
    pub fn cell_pond(&self, c: Cell) -> PondId {
        self.pos_pond((c.0 as f32 + 0.5, c.1 as f32 + 0.5))
    }
    pub fn has_residents(&self, pid: PondId) -> bool {
        self.populated.contains(&pid)
    }
    pub fn pile_pond(&self, pile: &crate::piles::Pile) -> PondId {
        self.pile_owners.get(&pile.id).copied().unwrap_or_else(|| self.cell_pond(pile.cell))
    }
}

fn nearest_wet((x, y): Cell, wet: &HashSet<Cell>) -> Option<usize> {
    let r = POND_REACH as usize;
    (y.saturating_sub(r)..=y + r).flat_map(|cy| (x.saturating_sub(r)..=x + r).map(move |cx| (cx, cy)))
        .filter(|c| wet.contains(c)).map(|c| crate::agents::dist2((x, y), c)).min()
}

struct WaterBody {
    dam: BuildingId,
    dams: Vec<BuildingId>,
    cells: HashSet<Cell>,
}

fn water_bodies(sim: &SimState) -> Vec<WaterBody> {
    let mut out = Vec::new();
    for b in &sim.buildings.buildings {
        if let Some(d) = b.dam.as_deref() {
            out.push((b.id, d.pond.as_ref().map_or_else(Vec::new, |p| p.flooded.clone())));
        } else if b.kind.is_pond_excavation() && let Some(k) = b.canal.as_deref() {
            let flooded = crate::canals::flooded_cells(sim, k);
            out.push((b.id, if flooded.len() >= 4 { flooded } else { Vec::new() }));
        }
    }
    let owner = |id| {
        let own = PondId::of_dam(id);
        let prior = sim.ponds.building_pond_of(id);
        if sim.ponds.claims.contains_key(&own) { Some(id) }
        else if sim.ponds.claims.contains_key(&prior) { prior.dam() }
        else { None }
    };
    out.sort_by_key(|(id, _)| (owner(*id).is_none(), *id));
    let mut bodies: Vec<WaterBody> = Vec::new();
    for (dam, cells) in out {
        let cells: HashSet<_> = cells.into_iter().collect();
        let known = owner(dam);
        if cells.is_empty() && known.is_none() { continue; }
        let shared = || bodies.iter().filter_map(|body| {
            let overlap = cells.intersection(&body.cells).count();
            (overlap * 2 > cells.len() && overlap * 2 > body.cells.len()).then_some((overlap, body.dam))
        }).max_by_key(|&(overlap, id)| (overlap, std::cmp::Reverse(id))).map(|(_, id)| id);
        let root = known.or_else(shared).unwrap_or(dam);
        if let Some(body) = bodies.iter_mut().find(|body| body.dam == root) {
            body.dams.push(dam);
            body.cells.extend(cells);
        } else {
            bodies.push(WaterBody { dam: root, dams: vec![dam], cells });
        }
    }
    let mut territory = HashMap::new();
    for body in &bodies {
        let origin = sim.ponds.claims.get(&PondId::of_dam(body.dam)).copied()
            .or_else(|| sim.buildings.building(body.dam).map(|b| b.pos)).unwrap();
        for &cell in &body.cells {
            let candidate = (crate::agents::dist2(cell, origin), body.dam);
            let assigned = territory.entry(cell).or_insert(candidate);
            *assigned = (*assigned).min(candidate);
        }
    }
    for body in &mut bodies { body.cells.retain(|c| territory[c].1 == body.dam); }
    bodies.retain(|body| !body.cells.is_empty() || sim.ponds.claims.contains_key(&PondId::of_dam(body.dam)));
    bodies
}

pub fn standing_water(sim: &SimState) -> Vec<(BuildingId, Vec<Cell>)> {
    water_bodies(sim).into_iter().map(|body| {
        let mut cells: Vec<_> = body.cells.into_iter().collect();
        cells.sort_unstable();
        (body.dam, cells)
    }).collect()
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

pub fn can_work_site(sim: &SimState, worker: PondId, site: PondId) -> bool {
    site == worker || !sim.ponds.has_residents(site) && !is_settled(sim, site)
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

pub fn auto_assign(sim: &SimState, pond: PondId) -> bool {
    sim.ponds.auto_assign.contains(&pond)
}

pub fn set_auto_assign(sim: &mut SimState, pond: PondId, on: bool) {
    if on { sim.ponds.auto_assign.insert(pond); } else { sim.ponds.auto_assign.remove(&pond); }
}

fn settled_community(sim: &SimState, pond: PondId) -> bool {
    sim.ponds.water.contains_key(&pond) && sim.ponds.has_residents(pond) && is_settled(sim, pond)
}

pub fn directives_unlocked(sim: &SimState) -> bool {
    sim.ponds.water.keys().filter(|&&pond| settled_community(sim, pond)).take(2).count() == 2
}

pub fn directive_blocker(sim: &SimState, pond: PondId) -> Option<&'static str> {
    if !directives_unlocked(sim) { Some("Settle two ponds to unlock directives") }
    else if !settled_community(sim, pond) || !sim.ponds.leaders.contains_key(&pond) { Some("Settle this pond and appoint a leader") }
    else { None }
}

pub fn directive(sim: &SimState, pond: PondId) -> PondDirective {
    sim.ponds.directives.get(&pond).copied()
        .filter(|_| directive_blocker(sim, pond).is_none()).unwrap_or_default()
}

pub fn clear_unavailable_directives(sim: &mut SimState) {
    let unavailable: Vec<_> = sim.ponds.directives.keys().filter(|&&id| directive_blocker(sim, id).is_some()).copied().collect();
    for id in unavailable { sim.ponds.directives.remove(&id); }
}

pub fn set_directive(sim: &mut SimState, pond: PondId, d: PondDirective) -> Result<(), SimError> {
    if !sim.ponds.water.contains_key(&pond) {
        return Err(SimError::InvalidCommand("no such pond".into()));
    }
    if d == PondDirective::None {
        sim.ponds.directives.remove(&pond);
    } else {
        if let Some(reason) = directive_blocker(sim, pond) {
            return Err(SimError::InvalidCommand(reason.into()));
        }
        sim.ponds.directives.insert(pond, d);
    }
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
    crate::stock::open_stores_in_pond(sim, pond, good).fold((0.0, 0.0), |(have, capacity), b| {
        (have + sim.buildings.stores.stock_of(b.id, good), capacity + b.kind.spec().capacity)
    })
}

pub fn pond_piles(sim: &SimState, pond: PondId, good: Good) -> f32 {
    sim.work.piles.items.iter().filter(|p| p.good == good && crate::stock::pile_open(sim, pond, p)).map(|p| p.amount).sum()
}

pub fn pond_stock(sim: &SimState, pond: PondId, good: Good) -> (f32, f32) {
    let totals = crate::stock::totals(sim, Some(pond), good);
    (totals.usable, totals.capacity)
}

pub fn pond_store_space(sim: &SimState, pond: PondId, good: Good) -> f32 {
    crate::stock::open_stores_in_pond(sim, pond, good).map(|b| sim.buildings.store_space(b.id, good)).sum()
}

pub fn active_ponds(sim: &SimState) -> Vec<PondId> {
    let mut ids: Vec<PondId> = sim.ponds.water.keys().copied().filter(|id| id.dam().is_some()).collect();
    ids.sort();
    let has_unponded = sim.colony.beavers.iter().any(|b| pond_of_beaver(sim, b.id) == PondId::NONE)
        || sim.buildings.buildings.iter().any(|b| b.is_complete() && crate::agents::is_store(b.kind) && pond_of_building(sim, b.id) == PondId::NONE)
        || sim.work.piles.items.iter().any(|p| p.amount > 0.05 && sim.ponds.pile_pond(p) == PondId::NONE);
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
        let bodies = water_bodies(sim);
        let established: BTreeSet<_> = sim.ponds.claims.keys().copied().collect();
        let mut water = BTreeMap::new();
        let mut flooded = BTreeMap::new();
        let mut dam_pond = BTreeMap::new();
        for body in bodies {
            let pid = PondId::of_dam(body.dam);
            let area = body.cells.len();
            let (sx, sy) = body.cells.iter().fold((0, 0), |(x, y), c| (x + c.0, y + c.1));
            let center = if area == 0 { sim.ponds.claims[&pid] } else { (sx / area, sy / area) };
            for id in body.dams { dam_pond.insert(id, pid); }
            water.insert(pid, (area, center));
            let origin = sim.buildings.building(BuildingId(pid.0)).map_or(center, |b| b.pos);
            sim.ponds.claims.entry(pid).or_insert(origin);
            flooded.insert(pid, body.cells);
        }
        sim.ponds.claims.retain(|pid, _| water.contains_key(pid) || sim.ponds.building_pond.values().any(|p| p == pid)
            || sim.ponds.pile_owners.values().any(|p| p == pid) || sim.ponds.load_owners.values().any(|p| p == pid));
        for (&pid, &center) in &sim.ponds.claims {
            water.entry(pid).or_insert((0, center));
        }
        sim.ponds.water = water;
        sim.ponds.flooded = flooded;
        let mut bld_map = BTreeMap::new();
        for b in &sim.buildings.buildings {
            let pid = if let Some(&pid) = dam_pond.get(&b.id) {
                pid
            } else if b.dam.is_some() || b.kind.is_pond_excavation() {
                PondId::NONE
            } else {
                let prior = sim.ponds.building_pond_of(b.id);
                let at = sim.ponds.pos_pond(b.centre());
                if established.contains(&prior) && (at == PondId::NONE || established.contains(&at)) { prior } else { at }
            };
            bld_map.insert(b.id, pid);
        }
        sim.ponds.building_pond = bld_map;
        sim.ponds.pile_owners.retain(|id, _| sim.work.piles.get(*id).is_some());
        sim.ponds.load_owners.retain(|id, _| sim.agents.get(*id).is_some_and(|a| a.load.is_some()));
        for p in &sim.work.piles.items {
            let owner = sim.ponds.cell_pond(p.cell);
            if owner != PondId::NONE {
                let assigned = sim.ponds.pile_owners.entry(p.id).or_insert(owner);
                if sim.ponds.claims.len() == 1 && *assigned == PondId::NONE { *assigned = owner; }
            }
        }
        sim.ponds.cache_key = Some(key);
    }
    let founding_pond = sim.buildings.buildings.iter().filter(|b| b.is_complete() && crate::agents::is_store(b.kind))
        .min_by_key(|b| b.id).map_or(PondId::NONE, |b| sim.ponds.building_pond_of(b.id));
    let mut bev_map = BTreeMap::new();
    for b in &sim.colony.beavers {
        let pid = b.lodge
            .and_then(|l| sim.ponds.building_pond.get(&l).copied())
            .unwrap_or_else(|| {
                let prior = sim.ponds.beaver_pond_of(b.id);
                if prior == PondId::NONE && sim.ponds.claims.len() == 1 { founding_pond } else { prior }
            });
        if sim.ponds.claims.len() == 1 && founding_pond == pid && sim.ponds.load_owners.get(&b.id) == Some(&PondId::NONE) {
            sim.ponds.load_owners.insert(b.id, pid);
        }
        bev_map.insert(b.id, pid);
    }
    sim.ponds.beaver_pond = bev_map;
    if sim.ponds.claims.len() == 1 && sim.ponds.auto_assign.remove(&PondId::NONE) {
        sim.ponds.auto_assign.insert(*sim.ponds.claims.keys().next().unwrap());
    }

    let mut counts: BTreeMap<PondId, usize> = BTreeMap::new();
    for &pid in sim.ponds.beaver_pond.values() {
        *counts.entry(pid).or_default() += 1;
    }
    sim.ponds.populated = counts.keys().copied().collect();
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
