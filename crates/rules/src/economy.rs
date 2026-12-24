use std::collections::{BTreeMap, BTreeSet};
use crate::agents::{self, Dest, Task};
use crate::buildings::{BuildingId, Good};
use crate::colony::BeaverId;
use crate::ponds::{self, PondId, pond_of_building};
use crate::supply::{self, Spot};
use crate::{SimError, SimState, raft_landing, stock, work::EPS};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    Retain,
    Share,
    Import,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Policy {
    pub mode: Mode,
    pub reserve: u32,
    pub priority: Option<PondId>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Orders {
    pub goods: BTreeMap<Good, Policy>,
    pub project: Option<BuildingId>,
    pub housing: bool,
    pub storage: bool,
    pub routine: Option<BuildingId>,
    pub successor: Option<BeaverId>,
    pub delegated: BTreeSet<BeaverId>,
    pub lessons: BTreeMap<BeaverId, f32>,
    pub succession: Vec<(u32, BeaverId, BeaverId)>,
    pub first_delivery: Option<(u32, BeaverId, PondId, Good)>,
    pub delivered: BTreeMap<Good, f32>,
    pub received: BTreeMap<Good, f32>,
}

pub fn policy(sim: &SimState, pond: PondId, good: Good) -> Policy {
    sim.ponds.orders.get(&pond).and_then(|o| o.goods.get(&good)).copied().unwrap_or_default()
}

pub fn orders(sim: &mut SimState, pond: PondId) -> Result<&mut Orders, SimError> {
    if !ponds::is_settled(sim, pond) { return Err(crate::gates::invalid("Choose a settled pond")); }
    Ok(sim.ponds.orders.entry(pond).or_default())
}

pub fn set_policy(sim: &mut SimState, pond: PondId, good: Good, policy: Policy) -> Result<(), SimError> {
    if let Some(other) = policy.priority
        && (policy.mode != Mode::Share || other == pond || !ponds::is_settled(sim, other)) {
        return Err(crate::gates::invalid("Choose a different destination for surplus"));
    }
    let goods = &mut orders(sim, pond)?.goods;
    if policy == Policy::default() { goods.remove(&good); } else { goods.insert(good, policy); }
    agents::wake_idle(sim);
    Ok(())
}

pub fn eligible_project(sim: &SimState, pond: PondId, id: BuildingId) -> bool {
    pond_of_building(sim, id) == pond && !sim.ponds.expeditions.contains_key(&id)
        && sim.buildings.building(id).is_some_and(|b| !sim.finished(b) || supply::is_site(sim, Spot::building(id))
            || b.gates().iter().any(|g| !supply::needs(sim, Spot::cell(id, g.cell)).is_empty()))
}

pub fn project(sim: &SimState, pond: PondId) -> Option<BuildingId> {
    sim.ponds.orders.get(&pond)?.project.filter(|&id| eligible_project(sim, pond, id))
}

pub fn materials(sim: &SimState, site: BuildingId, good: Good) -> f32 {
    let Some(b) = sim.buildings.building(site) else { return 0.0 };
    if sim.work.place(site).is_some_and(|p| p.paused) { return 0.0; }
    let mut amount = supply::missing(sim, Spot::building(site), good);
    for gate in b.gates() { amount += supply::missing(sim, Spot::cell(site, gate.cell), good); }
    if b.dam.is_some() && good == crate::dams::material() {
        amount += crate::dams::loads_left(sim, site) as f32 * crate::dams::sticks_per_step();
    }
    if b.canal.is_some() && Some(good) == crate::canals::spoil_good() {
        amount += crate::canals::fill_left(sim, site);
    }
    amount
}

pub fn target(sim: &SimState, pond: PondId, good: Good) -> f32 {
    policy(sim, pond, good).reserve as f32 + project(sim, pond).map_or(0.0, |id| materials(sim, id, good))
}

pub fn aboard(sim: &SimState, to: BuildingId, good: Good) -> f32 {
    sim.agents.by_id.values().filter_map(|a| match (&a.task, a.load) {
        (Task::Raft { to: t, leg: 3 | 4, .. }, Some(l)) if *t == to && l.good == good => Some(l.amount),
        _ => None,
    }).sum()
}

pub fn incoming(sim: &SimState, pond: PondId, good: Good) -> f32 {
    sim.agents.by_id.values().filter_map(|a| match (&a.task, a.load) {
        (Task::Raft { to, leg: 3 | 4, .. }, Some(l)) if l.good == good && pond_of_building(sim, *to) == pond => Some(l.amount),
        _ => None,
    }).sum()
}

pub fn shortfall(sim: &SimState, pond: PondId, good: Good) -> f32 {
    let local: f32 = sim.agents.by_id.values().filter_map(|a| {
        let l = a.load?;
        (l.good == good && !matches!(a.task, Task::Raft { .. }) && agents::load_pond(sim, a.id) == pond).then_some(l.amount)
    }).sum();
    (target(sim, pond, good) - ponds::pond_stock(sim, pond, good).0 - local - incoming(sim, pond, good)).max(0.0)
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Shipment {
    pub from: BuildingId,
    pub to: BuildingId,
    pub good: Good,
    pub amount: f32,
    pub ready: f32,
    pub priority: bool,
}

impl Shipment {
    pub fn staffed(&self, sim: &SimState) -> bool {
        raft_landing::route_staffed(sim, self.from) || raft_landing::route_staffed(sim, self.to)
    }

    pub fn loading(&self, sim: &SimState) -> bool {
        sim.agents.by_id.values().any(|a| matches!(a.task, Task::Raft { from, to, good, leg: 0..=2, .. }
            if (from, to, good) == (self.from, self.to, self.good)))
    }
}

pub fn spare(sim: &SimState, loads: &[Shipment], store: BuildingId, good: Good) -> f32 {
    let staged: f32 = loads.iter().filter(|s| s.from == store && s.good == good).map(|s| s.ready).sum();
    (sim.buildings.stores.stock_of(store, good) - staged).max(0.0)
}

pub fn import_wait(sim: &SimState, loads: &[Shipment], pond: PondId, good: Good) -> Option<&'static str> {
    if policy(sim, pond, good).mode != Mode::Import || shortfall(sim, pond, good) <= EPS
        || loads.iter().any(|a| a.good == good && pond_of_building(sim, a.to) == pond) { return None; }
    let mut suppliers = sim.ponds.orders.keys().copied().filter(|&p| sim.ponds.has_residents(p)
        && policy(sim, p, good).mode == Mode::Share).peekable();
    if suppliers.peek().is_none() { return Some("No supplier"); }
    let surplus: Vec<_> = suppliers.filter(|&p| ponds::pond_stored(sim, p, good).0 > target(sim, p, good) + EPS).collect();
    if surplus.is_empty() { return Some("No surplus"); }
    let mut docks = stock::open_stores_in_pond(sim, pond, good).filter(|b| b.kind.docks_rafts()).peekable();
    if docks.peek().is_none() { return Some("No usable landing"); }
    if !docks.any(|b| sim.buildings.store_space(b.id, good) > aboard(sim, b.id, good) + EPS) { return Some("No receiving space"); }
    let link = sim.ponds.routes.iter().any(|&(a, b)| {
        let (from, to) = if pond_of_building(sim, b) == pond { (a, b) } else { (b, a) };
        pond_of_building(sim, to) == pond && surplus.contains(&pond_of_building(sim, from)) && raft_landing::route_operational(sim, from, to)
    });
    Some(if link { "Awaiting allocation" } else { "No open route" })
}

pub fn shipments(sim: &SimState) -> Vec<Shipment> {
    let mut out = Vec::new();
    if sim.ponds.routes.is_empty() || sim.ponds.orders.is_empty() { return out; }
    for good in Good::all() {
        let mut sources = BTreeMap::new();
        let mut sinks = BTreeMap::new();
        for (&pond, orders) in &sim.ponds.orders {
            if !sim.ponds.has_residents(pond) { continue; }
            match orders.goods.get(&good).map(|p| p.mode) {
                Some(Mode::Share) => {
                    let free = ponds::pond_stored(sim, pond, good).0 - target(sim, pond, good);
                    if free > EPS { sources.insert(pond, free); }
                }
                Some(Mode::Import) => {
                    let need = shortfall(sim, pond, good);
                    if need > EPS { sinks.insert(pond, need); }
                }
                _ => {}
            }
        }
        if sources.is_empty() || sinks.is_empty() { continue; }
        let mut pairs = Vec::new();
        for &(a, b) in &sim.ponds.routes {
            for (from, to) in [(a, b), (b, a)] {
                let (p, q) = (pond_of_building(sim, from), pond_of_building(sim, to));
                if !sources.contains_key(&p) || !sinks.contains_key(&q) || !raft_landing::route_operational(sim, from, to)
                    || ![from, to].iter().all(|&id| sim.buildings.building(id).is_some_and(|b| agents::accepts(b.kind, good) && stock::store_accessible(sim, b))) { continue; }
                let priority = policy(sim, p, good).priority == Some(q);
                let staffed = raft_landing::route_staffed(sim, from) || raft_landing::route_staffed(sim, to);
                let stocked = sim.buildings.stores.stock_of(from, good) > EPS;
                pairs.push((!priority, !staffed, !stocked, p, q, from, to));
            }
        }
        pairs.sort_unstable();
        let mut staged = BTreeMap::<BuildingId, f32>::new();
        let mut inbound = BTreeMap::<BuildingId, f32>::new();
        for (ordinary, _, _, p, q, from, to) in pairs {
            let at = staged.entry(from).or_default();
            let held = inbound.entry(to).or_insert_with(|| aboard(sim, to, good));
            let stock = sim.buildings.stores.stock_of(from, good);
            let amount = sources[&p].min(sinks[&q]).min(sim.buildings.store_space(to, good) - *held)
                .min(stock + sim.buildings.store_space(from, good) - *at);
            if amount <= EPS { continue; }
            let ready = (stock - *at).clamp(0.0, amount);
            *at += amount;
            *held += amount;
            *sources.get_mut(&p).unwrap() -= amount;
            *sinks.get_mut(&q).unwrap() -= amount;
            out.push(Shipment { from, to, good, amount, ready, priority: !ordinary });
        }
    }
    out
}

pub fn dispatch(sim: &SimState, dock: BuildingId) -> Option<Shipment> {
    shipments(sim).into_iter().filter(|s| (s.from == dock || s.to == dock) && s.ready > EPS && !s.loading(sim))
        .max_by(|a, b| a.priority.cmp(&b.priority).then(a.ready.total_cmp(&b.ready)))
}

pub fn staging(sim: &SimState, loads: &[Shipment], dock: BuildingId, good: Good) -> f32 {
    let need: f32 = loads.iter().filter(|s| s.from == dock && s.good == good).map(|s| s.amount - s.ready).sum();
    (need - agents::promised(sim, Dest::Store(dock), good, None)).max(0.0)
}
