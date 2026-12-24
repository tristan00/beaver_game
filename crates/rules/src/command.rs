use crate::{SimError, SimState, agents, buildings, canals, colony, dams, gates, jobs, maintenance, ponds, society, water};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DamGrowth {
    Raise,
    Widen,
    Extend,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Command {
    PlaceLine { kind: buildings::BuildingKind, cells: Vec<water::Cell> },
    GrowDam { dam: buildings::BuildingId, growth: DamGrowth, cells: Vec<water::Cell> },
    SetUpkeep { building: buildings::BuildingId, on: bool },
    Refit { building: buildings::BuildingId, refit: Option<maintenance::Refit> },
    GrowCanal { canal: buildings::BuildingId, growth: canals::CanalGrowth, cells: Vec<water::Cell> },
    PlaceArea { kind: buildings::BuildingKind, area: crate::work::Area },
    AddDamGate { dam: buildings::BuildingId, cell: water::Cell },
    AddSwitch { building: buildings::BuildingId, cell: water::Cell, mask: u8 },
    SetGate { building: buildings::BuildingId, cell: water::Cell, setting: gates::GateSetting },
    UpgradeLock { building: buildings::BuildingId, cell: water::Cell },
    RemoveGate { building: buildings::BuildingId, cell: water::Cell },
    Assign { who: Vec<colony::BeaverId>, to: Option<agents::Assignment>, #[serde(default)] queue: bool },
    PlaceSite { kind: buildings::BuildingKind, pos: (usize, usize) },
    StaffBuilding { building: buildings::BuildingId, delta: i32 },
    SetPaused { building: buildings::BuildingId, paused: bool },
    AdjustRole { #[serde(default)] pond: ponds::PondId, role: jobs::Job, delta: i32 },
    SetBalance { building: buildings::BuildingId, on: bool },
    TransferBuilding { building: buildings::BuildingId, pond: ponds::PondId },
    FillStore { store: buildings::BuildingId, on: bool },
    AnswerJoin { id: society::RequestId, answer: society::Answer, #[serde(default)] pond: Option<ponds::PondId> },
    CancelSite { building: buildings::BuildingId },
    SetAutoAssign { #[serde(default)] pond: ponds::PondId, on: bool },
    FoundPond { a: colony::BeaverId, b: colony::BeaverId, pos: water::Cell, food: u8, restore: Option<ponds::PondId> },
    RecallExpedition { lodge: buildings::BuildingId },
    SetSupply { pond: ponds::PondId, good: buildings::Good, policy: crate::economy::Policy },
    SetPondProject { pond: ponds::PondId, building: Option<buildings::BuildingId> },
    SetRoutine { pond: ponds::PondId, housing: bool, storage: bool },
    SetSuccessor { pond: ponds::PondId, beaver: Option<colony::BeaverId> },
    SetPondLeader { pond: ponds::PondId, beaver: Option<colony::BeaverId> },
    SetPondDirective { pond: ponds::PondId, directive: ponds::PondDirective },
    PairBeavers { a: colony::BeaverId, b: colony::BeaverId, lodge: buildings::BuildingId },
    MigrateFamily { family: colony::FamilyId, lodge: buildings::BuildingId },
    ExileBeaver { beaver: colony::BeaverId },
    PlaceField { seedbed: buildings::BuildingId, species: crate::fields::Species, cells: Vec<water::Cell> },
    RemoveField { field: crate::fields::FieldId },
    SetFieldHarvest { field: crate::fields::FieldId, harvest: crate::fields::HarvestAt },
}

impl SimState {
    pub fn apply(&mut self, cmd: Command) -> Result<(), SimError> {
        let predicted = self.client_commands.is_some().then(|| cmd.clone());
        let events = predicted.as_ref().map(|_| self.colony.events.clone());

        let busy = |id| self.ponds.expedition(id).is_some();
        if let Command::PairBeavers { lodge, .. } | Command::MigrateFamily { lodge, .. } = &cmd
            && !self.ponds.available_home(*lodge) {
            return Err(SimError::InvalidCommand("Send a household from the Ponds panel to resettle this lodge".into()));
        }
        let reserved = match &cmd {
            Command::PairBeavers { a, b, .. } => busy(*a) || busy(*b),
            Command::MigrateFamily { family, .. } => self.colony.beavers.iter().any(|v| v.family == *family && busy(v.id)),
            Command::Assign { who, .. } => who.iter().any(|&id| busy(id)),
            Command::ExileBeaver { beaver } => busy(*beaver),
            _ => false,
        };
        if reserved { return Err(SimError::InvalidCommand("Recall the expedition first".into())); }
        let res = self.apply_inner(cmd);
        crate::names::step(self);
        if let Some(events) = events { self.colony.events = events; }
        if let (Ok(()), Some(command)) = (&res, predicted) {
            self.client_commands.get_or_insert_with(Vec::new).push(command);
        }
        res
    }

    fn apply_inner(&mut self, cmd: Command) -> Result<(), SimError> {
        let res = match cmd {
            Command::PlaceLine { kind, cells } => if kind.is_dam() {
                dams::place(self, &cells).map(|_| ())
            } else if kind.placement() == crate::content::Placement::Line {
                canals::place(self, &cells).map(|_| ())
            } else {
                Err(SimError::InvalidCommand(format!("{} cannot be placed as a line", kind.name())))
            },
            Command::GrowDam { dam, growth, cells } => {
                let plan = match growth {
                    DamGrowth::Raise => dams::plan_raise(self, dam, &cells),
                    DamGrowth::Widen => dams::plan_widen(self, dam),
                    DamGrowth::Extend if cells.is_empty() => dams::plan_extend(self, dam),
                    DamGrowth::Extend => dams::plan_extend_to(self, dam, &cells),
                };
                dams::apply_plan(self, dam, plan.map_err(SimError::InvalidCommand)?)
            }
            Command::SetUpkeep { building, on } => {
                let b = self.buildings.buildings.iter_mut().find(|b| b.id == building)
                    .ok_or_else(|| SimError::InvalidCommand("no such building".into()))?;
                if let Some(d) = b.dam.as_deref_mut() { d.upkeep = on; Ok(()) }
                else if let Some(k) = b.canal.as_deref_mut() { k.upkeep = on; Ok(()) }
                else { Err(SimError::InvalidCommand("not a waterwork".into())) }
            }
            Command::Refit { building, refit: Some(refit) } => maintenance::order(self, building, refit),
            Command::Refit { building, refit: None } => maintenance::cancel(self, building).map(|_| ()),
            Command::GrowCanal { canal, growth, cells } => canals::grow(self, canal, growth, &cells),
            Command::PlaceArea { kind, area } => canals::place_area(self, kind, area).map(|_| ()),
            Command::AddDamGate { dam, cell } => {
                if canals::canal(self, dam).is_some() {
                    canals::add_gate(self, dam, cell)
                } else {
                    dams::add_gate(self, dam, cell)
                }
            }
            Command::AddSwitch { building, cell, mask } => {
                if canals::canal(self, building).is_some() {
                    canals::add_switch(self, building, cell, mask)
                } else {
                    dams::add_switch(self, building, cell, mask)
                }
            }
            Command::SetGate { building, cell, setting } => gates::set_gate(self, building, cell, setting),
            Command::UpgradeLock { building, cell } => crate::locks::order(self, building, cell),
            Command::RemoveGate { building, cell } => crate::gates::remove(self, building, cell),
            Command::Assign { who, to, queue } => apply_assign(self, who, to, queue),
            Command::PlaceSite { kind, pos } => self.place_site(kind, pos).map(|_| ()),
            Command::StaffBuilding { building, delta } => jobs::staff_building(self, building, delta),
            Command::SetPaused { building, paused } => jobs::set_paused(self, building, paused),
            Command::AdjustRole { pond, role, delta } => jobs::adjust_role(self, pond, role, delta),
            Command::SetAutoAssign { pond, on } => {
                ponds::set_auto_assign(self, pond, on);
                if on { jobs::auto_assign_pond(self, pond); }
                Ok(())
            }
            Command::CancelSite { building } => {
                if self.ponds.expeditions.contains_key(&building) { return crate::expedition::recall(self, building); }
                let r = self.cancel_site(building).map(|_| ());
                if r.is_ok() { ponds::invalidate(self); }
                r
            }
            Command::SetBalance { building, on } => {
                let ok = self.buildings.building(building).is_some_and(|b| b.is_complete() && b.kind.balances());
                if !ok {
                    return Err(SimError::InvalidCommand(format!("building {} cannot balance stores", building.0)));
                }
                if on { self.work.balanced.insert(building); } else { self.work.balanced.remove(&building); }
                Ok(())
            }
            Command::TransferBuilding { building, pond } => ponds::transfer(self, building, pond),
            Command::FillStore { store, on } => {
                let ok = self.buildings.building(store).is_some_and(|b| b.is_complete() && agents::is_store(b.kind));
                if !ok {
                    return Err(SimError::InvalidCommand(format!("building {} is not a finished store", store.0)));
                }
                if on { self.work.fills.insert(store); } else { self.work.fills.remove(&store); }
                Ok(())
            }
            Command::AnswerJoin { id, answer, pond } => {
                let homes: Vec<_> = self.buildings.buildings.iter()
                    .filter(|b| b.is_home_ready() && self.ponds.available_home(b.id)
                        && pond.is_none_or(|pid| ponds::pond_of_building(self, b.id) == pid))
                    .map(|b| b.id).collect();
                let r = self.society.answer(id, answer, &mut self.colony, &self.buildings.buildings, Some(&homes))
                    .map_err(|e| SimError::InvalidCommand(format!("{e:?}")));
                if r.is_ok() { ponds::invalidate(self); ponds::step(self); }
                r
            }
            Command::FoundPond { a, b, pos, food, restore } => crate::expedition::start(self, a, b, pos, food, restore),
            Command::RecallExpedition { lodge } => crate::expedition::recall(self, lodge),
            Command::SetSupply { pond, good, policy } => crate::economy::set_policy(self, pond, good, policy),
            Command::SetPondProject { pond, building } => {
                if building.is_some_and(|id| !crate::economy::eligible_project(self, pond, id)) {
                    return Err(SimError::InvalidCommand("Choose a local unfinished project".into()));
                }
                crate::economy::orders(self, pond)?.project = building;
                agents::wake_idle(self);
                Ok(())
            }
            Command::SetRoutine { pond, housing, storage } => {
                let plan = crate::economy::orders(self, pond)?;
                plan.housing = housing;
                plan.storage = storage;
                Ok(())
            }
            Command::SetSuccessor { pond, beaver } => ponds::set_successor(self, pond, beaver),
            Command::SetPondLeader { pond, beaver } => ponds::set_leader(self, pond, beaver),
            Command::SetPondDirective { pond, directive } => {
                ponds::set_directive(self, pond, directive)?;
                crate::pond_ai::step_pond(self, pond);
                Ok(())
            }
            Command::PairBeavers { a, b, lodge } => pair_beavers_internal(self, a, b, lodge),
            Command::MigrateFamily { family, lodge } => {
                let members = self.colony.migrate_family(family, lodge, &self.buildings.buildings)
                    .map_err(|e| SimError::InvalidCommand(format!("{e:?}")))?;
                relocate_agents(self, &members, lodge);
                ponds::invalidate(self);
                ponds::step(self);
                Ok(())
            }
            Command::ExileBeaver { beaver } => {
                self.work.vacate(beaver);
                self.colony.exile_beaver(beaver)
                    .map_err(|e| SimError::InvalidCommand(format!("{e:?}")))?;
                ponds::invalidate(self);
                ponds::step(self);
                Ok(())
            }
            Command::PlaceField { seedbed, species, cells } => crate::fields::place_field(self, seedbed, species, &cells).map(|_| ()),
            Command::RemoveField { field } => crate::fields::remove_field(self, field),
            Command::SetFieldHarvest { field, harvest } => crate::fields::set_harvest(self, field, harvest),
        };
        if res.is_ok() { agents::wake_idle(self); }
        res
    }
}

pub(crate) fn pair_beavers_internal(sim: &mut SimState, a: colony::BeaverId, b: colony::BeaverId, lodge: buildings::BuildingId) -> Result<(), SimError> {
    sim.colony.pair_beavers(a, b, lodge, &sim.buildings.buildings)
        .map_err(|e| SimError::InvalidCommand(format!("{e:?}")))?;
    relocate_agents(sim, &[a, b], lodge);
    ponds::invalidate(sim);
    ponds::step(sim);
    Ok(())
}

fn relocate_agents(sim: &mut SimState, members: &[colony::BeaverId], lodge: buildings::BuildingId) {
    let target = sim.buildings.building(lodge).map(|b| b.pos);
    let mut taken = std::collections::BTreeSet::new();
    for &id in members {
        sim.work.vacate(id);
        let goal = target.and_then(|t| {
            let from = sim.agents.get(id)?.cell;
            let c = agents::go_cell(sim, from, t, (taken.len() + 1).min(8), &taken)?;
            taken.insert(c);
            Some(agents::Assignment::Go(c))
        });
        sim.agents.assign(id, goal);
        if let Some(ag) = sim.agents.by_id.get_mut(&id) {
            ag.queue.clear();
            ag.path = None;
        }
    }
}

fn order_in_range(sim: &SimState, id: colony::BeaverId, order: agents::Assignment) -> bool {
    match order {
        agents::Assignment::Go(c) => agents::in_lodge_range(sim, id, c),
        agents::Assignment::Resource(rid, _) => sim.resources.get(rid).is_some_and(|r| agents::in_lodge_range(sim, id, r.cell)),
        agents::Assignment::Area(_, a) | agents::Assignment::Strata(_, a) => agents::in_lodge_range(sim, id, a.centre()),
        agents::Assignment::Work(b) | agents::Assignment::Build(Some(b)) | agents::Assignment::Mend(Some(b)) => agents::place_in_lodge_range(sim, id, b),
        agents::Assignment::Build(None) | agents::Assignment::Mend(None) | agents::Assignment::Farm => true,
    }
}

fn apply_assign(sim: &mut SimState, who: Vec<colony::BeaverId>, to: Option<agents::Assignment>, queue: bool) -> Result<(), SimError> {
    if let Some(kit) = who.iter().find(|id| to.is_some() && !matches!(to, Some(agents::Assignment::Go(_))) && sim.colony.beaver(**id).is_some_and(|b| !b.can_work())) {
        return Err(SimError::InvalidCommand(format!("beaver {} is too young to work", kit.0)));
    }
    if let Some(id) = who.iter().find(|id| !sim.agents.by_id.contains_key(id)) {
        return Err(SimError::InvalidCommand(format!("no agent {}", id.0)));
    }
    if let Some(agents::Assignment::Go(target)) = to && sim.nav.surface_at(target).is_none() {
        return Err(SimError::InvalidCommand("Move destination is outside the map".into()));
    }
    let Some(order) = to else {
        for id in who {
            jobs::take_control(sim, id);
            sim.work.vacate(id);
            sim.agents.assign(id, None);
        }
        return Ok(());
    };
    let mut destinations = std::collections::BTreeSet::new();
    let mut start_now = Vec::new();
    let mut to_queue = Vec::new();
    let mut last_err = None;
    for id in who {
        if !order_in_range(sim, id, order) {
            last_err = Some("Outside lodge range".into());
            continue;
        }
        if queue && (jobs::is_busy(sim, id) || sim.agents.get(id).is_some_and(|a| !a.queue.is_empty())) {
            to_queue.push(id);
            continue;
        }
        let a = match order {
            agents::Assignment::Go(target) => {
                let from = sim.agents.get(id).unwrap().cell;
                let Some(cell) = agents::go_cell(sim, from, target, (destinations.len() + 1).min(8), &destinations) else {
                    last_err = Some(format!("No reachable destination for beaver {}", id.0));
                    continue;
                };
                if !agents::in_lodge_range(sim, id, cell) {
                    last_err = Some("Outside lodge range".into());
                    continue;
                }
                destinations.insert(cell);
                agents::Assignment::Go(cell)
            }
            other => other,
        };
        start_now.push((id, a));
    }
    for &id in &to_queue {
        jobs::take_control(sim, id);
        sim.agents.by_id.get_mut(&id).expect("checked above").queue.push_back(order);
    }
    let mut placed = to_queue.len();
    for (id, a) in start_now {
        let mut ag = sim.agents.by_id.remove(&id).expect("checked above");
        let ok = agents::start_order(sim, &mut ag, a);
        if ok && !queue { ag.queue.clear(); }
        sim.agents.by_id.insert(id, ag);
        if ok {
            jobs::take_control(sim, id);
            placed += 1;
        } else {
            last_err = Some(match a {
                agents::Assignment::Work(b) => jobs::workplace_error_reason(sim, b),
                _ => format!("beaver {} cannot carry out {a:?}", id.0),
            });
        }
    }
    if placed > 0 || last_err.is_none() { Ok(()) } else { Err(SimError::InvalidCommand(last_err.unwrap())) }
}
