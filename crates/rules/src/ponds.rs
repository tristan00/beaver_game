pub use crate::tuning::ponds::*;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::buildings::{BuildingId, Good};
use crate::colony::{BeaverId, Stage};
use crate::jobs::Job;
use crate::traits::Modifier;
use crate::water::Cell;
use crate::{SimError, SimState};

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
pub struct PondHistory {
    pub founded: Option<u32>,
    pub occupied: bool,
    pub restorations: Vec<(u32, String)>,
    pub earthwork: BTreeMap<String, u32>,
    pub food_sent: BTreeMap<PondId, f32>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Ponds {
    #[serde(skip)]
    pub history: BTreeMap<PondId, PondHistory>,
    #[serde(skip)]
    pub founding: BTreeMap<PondId, BuildingId>,
    #[serde(skip)]
    pub expeditions: BTreeMap<BuildingId, crate::expedition::Expedition>,
    #[serde(skip)]
    pub anchors: BTreeMap<BuildingId, (PondId, Cell)>,
    #[serde(skip)]
    pub orders: BTreeMap<PondId, crate::economy::Orders>,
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
        (self.water.clone(), self.flooded.clone(), self.crowding.clone(), BTreeMap::new(), self.populated.clone(), self.cache_key, self.beaver_hash)
    }

    pub fn restore_continuation(&mut self, c: Continuation) {
        (self.water, self.flooded, self.crowding, _, self.populated, self.cache_key, self.beaver_hash) = c;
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
        self.cell_pond(c)
    }
    pub fn cell_pond(&self, c: Cell) -> PondId {
        self.anchors.values().map(|&(id, at)| (crate::agents::dist2(at, c), id))
            .filter(|&(d, _)| d <= crate::colony::LODGE_RADIUS.pow(2))
            .min().map_or(PondId::NONE, |(_, id)| id)
    }
    pub fn covers(&self, id: PondId, c: Cell) -> bool {
        self.anchors.values().any(|&(p, at)| p == id && crate::agents::dist2(at, c) <= crate::colony::LODGE_RADIUS.pow(2))
    }
    pub fn expedition(&self, who: BeaverId) -> Option<BuildingId> {
        self.expeditions.iter().find_map(|(&id, e)| e.members.contains(&who).then_some(id))
    }
    pub fn away(&self, who: BeaverId) -> bool {
        self.expeditions.values().any(|e| !matches!(e.phase, crate::expedition::Phase::Packing(_)) && e.members.contains(&who))
    }
    pub fn established(&self) -> bool {
        !self.founding.is_empty()
    }
    pub fn has_residents(&self, pid: PondId) -> bool {
        self.populated.contains(&pid)
    }
    pub fn available_home(&self, id: BuildingId) -> bool {
        let pond = self.building_pond_of(id);
        !self.expeditions.contains_key(&id) && (!self.founding.contains_key(&pond) || self.has_residents(pond))
    }
    pub fn pile_pond(&self, pile: &crate::piles::Pile) -> PondId {
        self.pile_owners.get(&pile.id).copied().unwrap_or_else(|| self.cell_pond(pile.cell))
    }
}

pub fn centre(b: &crate::buildings::Building) -> Cell {
    let (x, y) = b.centre();
    (x as usize, y as usize)
}

pub fn establish(sim: &mut SimState, home: BuildingId, restore: Option<PondId>) -> PondId {
    let at = centre(sim.buildings.building(home).expect("founding lodge"));
    let id = restore.unwrap_or(PondId(home.0));
    sim.ponds.claims.insert(id, at);
    sim.ponds.founding.insert(id, home);
    sim.ponds.building_pond.insert(home, id);
    invalidate(sim);
    id
}

pub fn check_reach(sim: &SimState, cells: impl IntoIterator<Item = Cell>) -> Result<(), String> {
    if !sim.ponds.established() { return Ok(()); }
    let reachable = |c| sim.ponds.anchors.values().any(|&(_, home)|
        crate::agents::dist2(home, c) <= crate::colony::LODGE_RADIUS.pow(2) && sim.nav.may_reach_beside(home, c));
    if let Some((x, y)) = cells.into_iter().find(|&c| !reachable(c)) {
        return Err(format!("No occupied lodge reaches ({x}, {y})"));
    }
    Ok(())
}

pub fn transfer(sim: &mut SimState, building: BuildingId, to: PondId) -> Result<(), SimError> {
    let b = sim.buildings.building(building).ok_or_else(|| SimError::InvalidCommand("Missing building".into()))?;
    let from = pond_of_building(sim, building);
    if b.kind.is_home() || from == to || !b.is_complete() || !sim.ponds.covers(to, centre(b)) {
        return Err(SimError::InvalidCommand("Choose a finished workplace within the receiving pond’s reach".into()));
    }
    if let Ok(p) = sim.work.place_mut(building) {
        for slot in &mut p.slots { slot.beaver = None; }
    }
    sim.work.fills.remove(&building);
    sim.ponds.building_pond.insert(building, to);
    crate::raft_landing::step(sim);
    Ok(())
}

pub fn refresh_anchors(sim: &mut SimState) {
    sim.ponds.anchors = sim.colony.beavers.iter().filter_map(|b| {
        if sim.ponds.away(b.id) { return None; }
        let home = b.lodge?;
        let lodge = sim.buildings.building(home).filter(|l| l.is_home_ready())?;
        let pid = sim.ponds.building_pond_of(home);
        (pid != PondId::NONE).then(|| (home, (pid, centre(lodge))))
    }).collect();
}

fn refresh_territory(sim: &mut SimState) {
    let mut managed = HashSet::new();
    for b in &sim.buildings.buildings {
        if let Some(p) = b.dam.as_ref().and_then(|d| d.pond.as_ref()) {
            managed.extend(p.flooded.iter().copied());
        } else if b.kind.is_pond_excavation() && let Some(k) = b.canal.as_deref() {
            managed.extend(crate::canals::flooded_cells(sim, k));
        } else { continue; }
        if sim.ponds.claims.is_empty() && !managed.is_empty() && (b.dam.is_some() || managed.len() >= 4) {
            sim.ponds.claims.insert(PondId(b.id.0), b.pos);
        }
    }
    let homes = sim.buildings.buildings.iter().filter(|b| b.is_home_ready() && !sim.ponds.expeditions.contains_key(&b.id)
        && sim.colony.lodge_family(b.id).is_some()).map(|b| (b.id, centre(b))).collect::<Vec<_>>();
    let first = sim.ponds.claims.keys().next().copied();
    let bootstrap = !sim.ponds.established();
    for (home, at) in homes {
        let pid = sim.ponds.building_pond_of(home);
        let id = if pid != PondId::NONE { pid } else {
            let at_pond = sim.ponds.cell_pond(at);
            if at_pond != PondId::NONE { at_pond } else { first.unwrap_or(PondId(home.0)) }
        };
        sim.ponds.building_pond.insert(home, id);
        sim.ponds.claims.entry(id).or_insert(at);
        sim.ponds.founding.entry(id).or_insert(home);
    }
    refresh_anchors(sim);
    let ponds = &mut sim.ponds;
    let mut flooded: BTreeMap<_, HashSet<Cell>> = ponds.claims.keys().map(|&id| (id, HashSet::new())).collect();
    for c in managed {
        let id = if !ponds.established() { first.unwrap_or_default() } else { ponds.cell_pond(c) };
        if let Some(wet) = flooded.get_mut(&id) { wet.insert(c); }
    }
    ponds.water = flooded.iter().map(|(&id, cells)| {
        let focus = ponds.anchors.values().find(|&&(pid, _)| pid == id).map_or(ponds.claims[&id], |a| a.1);
        (id, (cells.len(), focus))
    }).collect();
    ponds.flooded = flooded;
    ponds.building_pond.retain(|id, _| sim.buildings.building(*id).is_some());
    for b in &sim.buildings.buildings {
        if ponds.expeditions.contains_key(&b.id) { continue; }
        let old = ponds.building_pond_of(b.id);
        let c = centre(b);
        if old != PondId::NONE && (b.kind.is_home() || ponds.covers(old, c)) { continue; }
        let at = ponds.cell_pond(c);
        if at != PondId::NONE {
            ponds.building_pond.insert(b.id, at);
        } else if bootstrap && let Some(pid) = first {
            ponds.building_pond.insert(b.id, pid);
        }
    }
}

pub fn standing_water(sim: &SimState) -> Vec<(BuildingId, Vec<Cell>)> {
    sim.ponds.flooded.iter().map(|(&id, wet)| {
        let mut cells: Vec<_> = wet.iter().copied().collect();
        cells.sort_unstable();
        (BuildingId(id.0), cells)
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

pub fn work_pond(sim: &SimState, site: BuildingId, cell: Cell) -> PondId {
    let owner = pond_of_building(sim, site);
    if sim.ponds.covers(owner, cell) { owner } else { sim.ponds.cell_pond(cell) }
}

pub fn can_work_site(sim: &SimState, worker: PondId, site: BuildingId) -> bool {
    if sim.ponds.expeditions.contains_key(&site) { return false; }
    !sim.ponds.established() || pond_of_building(sim, site) == worker ||
        sim.buildings.building(site).is_some_and(|b| (b.dam.is_some() || b.canal.is_some())
            && b.cells().any(|c| work_pond(sim, site, c) == worker))
}

pub fn crowding_of(sim: &SimState, id: BeaverId) -> f32 {
    let pid = pond_of_beaver(sim, id);
    sim.ponds.crowding.get(&pid).copied().unwrap_or_default()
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
    if !directives_unlocked(sim) { Some("Settle two ponds to unlock objectives") }
    else if !settled_community(sim, pond) || !sim.ponds.leaders.contains_key(&pond) { Some("Settle this pond and appoint a leader") }
    else { None }
}

pub fn directive(sim: &SimState, pond: PondId) -> PondDirective {
    sim.ponds.directives.get(&pond).copied()
        .filter(|_| directive_blocker(sim, pond).is_none()).unwrap_or_default()
}

pub fn clear_unavailable_directives(sim: &mut SimState) {
    let unavailable: Vec<_> = sim.ponds.directives.keys().filter(|&&id| directive_blocker(sim, id).is_some()).copied().collect();
    for id in unavailable { stop_management(sim, id); }
}

fn stop_management(sim: &mut SimState, pond: PondId) {
    sim.ponds.directives.remove(&pond);
    if let Some(o) = sim.ponds.orders.get_mut(&pond) { o.delegated.clear(); }
}

pub fn set_directive(sim: &mut SimState, pond: PondId, d: PondDirective) -> Result<(), SimError> {
    if !sim.ponds.water.contains_key(&pond) {
        return Err(SimError::InvalidCommand("no such pond".into()));
    }
    if d == PondDirective::None {
        stop_management(sim, pond);
    } else {
        if let Some(reason) = directive_blocker(sim, pond) {
            return Err(SimError::InvalidCommand(reason.into()));
        }
        sim.ponds.directives.insert(pond, d);
        sim.ponds.auto_assign.remove(&pond);
    }
    Ok(())
}

pub fn pond_water_cells(sim: &SimState, pond: PondId) -> Option<&HashSet<Cell>> {
    sim.ponds.flooded.get(&pond)
}

pub fn can_lead(sim: &SimState, pond: PondId, id: BeaverId) -> bool {
    sim.colony.beaver(id).is_some_and(|b| b.stage == Stage::Adult && pond_of_beaver(sim, id) == pond
        && b.lodge.is_some_and(|home| sim.ponds.anchors.contains_key(&home)) && !sim.ponds.away(id))
}

pub fn set_successor(sim: &mut SimState, pond: PondId, id: Option<BeaverId>) -> Result<(), SimError> {
    if id.is_some_and(|x| !can_lead(sim, pond, x) || sim.ponds.leaders.get(&pond) == Some(&x)) {
        return Err(SimError::InvalidCommand("Choose a different resident adult as successor".into()));
    }
    crate::economy::orders(sim, pond)?.successor = id;
    Ok(())
}

pub fn set_leader(sim: &mut SimState, pond: PondId, beaver: Option<BeaverId>) -> Result<(), SimError> {
    if !sim.ponds.water.contains_key(&pond) { return Err(SimError::InvalidCommand("No such pond".into())); }
    if let Some(id) = beaver {
        if !can_lead(sim, pond, id) { return Err(SimError::InvalidCommand("Choose a resident adult".into())); }
        appoint(sim, pond, id);
    } else {
        sim.ponds.leaders.remove(&pond);
        refresh_leaders(sim);
    }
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
    sim.ponds.water.iter().map(|(&id, &(water_cells, center))| {
        let lodges: Vec<BuildingId> = sim.buildings.buildings.iter()
            .filter(|b| b.is_home_ready() && pond_of_building(sim, b.id) == id)
            .map(|b| b.id).collect();
        let residents = sim.colony.beavers.iter().filter(|b| pond_of_beaver(sim, b.id) == id && !sim.ponds.away(b.id));
        let population = residents.clone().count();
        let workers = residents.filter(|b| b.can_work()).count();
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
    let best = Job::all().map(|job| b.skills[job]).fold(0.0, f32::max);
    b.experience + best + deeds + b.age_years() * 0.05
}

fn appoint(sim: &mut SimState, pond: PondId, id: BeaverId) {
    let old = sim.ponds.leaders.insert(pond, id);
    if old == Some(id) { return; }
    let orders = sim.ponds.orders.entry(pond).or_default();
    if let Some(old) = old { orders.succession.push((sim.time_days as u32, old, id)); }
    if orders.successor == Some(id) { orders.successor = None; }
}

fn refresh_leaders(sim: &mut SimState) {
    for pid in sim.ponds.water.keys().copied().collect::<Vec<_>>() {
        let heir = sim.ponds.orders.get(&pid).and_then(|o| o.successor).filter(|&id| can_lead(sim, pid, id));
        if let Some(o) = sim.ponds.orders.get_mut(&pid) {
            o.successor = heir;
            o.delegated.retain(|&id| sim.colony.beaver(id).is_some_and(|b| b.lodge.is_some_and(|home|
                sim.ponds.anchors.get(&home).is_some_and(|a| a.0 == pid))));
        }
        if sim.ponds.leaders.get(&pid).is_some_and(|&id| can_lead(sim, pid, id)) { continue; }
        let chosen = heir.or_else(|| sim.colony.beavers.iter().filter(|b| can_lead(sim, pid, b.id))
            .max_by(|a, b| leader_score(sim, a).total_cmp(&leader_score(sim, b)).then(b.id.cmp(&a.id))).map(|b| b.id));
        if let Some(id) = chosen { appoint(sim, pid, id); } else { sim.ponds.leaders.remove(&pid); }
    }
}

pub fn teach(sim: &mut SimState, dt: f32) {
    for (&pid, &leader) in &sim.ponds.leaders {
        let Some(plan) = sim.ponds.orders.get_mut(&pid) else { continue };
        let Some(heir) = plan.successor else { continue };
        let Some(teacher) = sim.colony.beaver(leader) else { continue };
        let Some(role) = teacher.current_job else { continue };
        let (skill, pos) = (teacher.skills[role], teacher.pos);
        let Some(pupil) = sim.colony.beavers.iter_mut().find(|b| b.id == heir && b.current_job == Some(role)) else { continue };
        if (pupil.pos.0 - pos.0).powi(2) + (pupil.pos.1 - pos.1).powi(2) > 25.0 || pupil.skills[role] >= skill { continue; }
        let gain = (dt * crate::colony::SKILL_GAIN * crate::growth::learn_x(pupil)).min(1.0);
        pupil.skills[role] += (skill - pupil.skills[role]) * gain;
        *plan.lessons.entry(heir).or_default() += dt;
    }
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
    refresh_territory(sim);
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
    for (&id, &pid) in &sim.ponds.beaver_pond {
        if !sim.ponds.away(id) { *counts.entry(pid).or_default() += 1; }
    }
    sim.ponds.populated = sim.ponds.beaver_pond.values().copied().collect();
    for &pid in sim.ponds.claims.keys() {
        let family = pid.dam().and_then(|id| crate::names::settling_family(sim, id));
        let h = sim.ponds.history.entry(pid).or_default();
        if h.founded.is_some() && !h.occupied && let Some(f) = &family {
            h.restorations.push((sim.time_days as u32, f.name.clone()));
        }
        h.occupied = family.is_some();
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
