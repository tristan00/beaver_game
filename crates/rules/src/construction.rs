use crate::{SimError, SimState, agents, buildings, maintenance, water};

impl SimState {
    pub fn unlocked(&self, kind: buildings::BuildingKind) -> Result<(), buildings::BuildError> {
        let spec = kind.spec();
        if kind.key() == "Earthworks" { return Err(buildings::BuildError::Blocked); }
        for &need in spec.requires.iter().chain(&spec.requires_all) {
            if !self.buildings.buildings.iter().any(|b| b.kind == need && self.finished(b)) {
                return Err(buildings::BuildError::Locked(need));
            }
        }
        if spec.requires_storage && !self.buildings.buildings.iter().any(|b| crate::agents::is_store(b.kind) && self.finished(b)) {
            return Err(buildings::BuildError::NeedsStorage);
        }
        if spec.requires_pop > 0 && self.colony.population() < spec.requires_pop {
            return Err(buildings::BuildError::LockedPop(spec.requires_pop));
        }
        Ok(())
    }

    pub fn finished(&self, b: &buildings::Building) -> bool {
        b.is_complete()
            && (b.dam.is_none() || !crate::dams::has_work_for(self, b.id, false))
            && b.canal.as_deref().is_none_or(|k| k.cells.iter().all(|c| c.done))
    }

    pub fn check_site(&self, kind: buildings::BuildingKind, pos: water::Cell) -> Result<(), buildings::BuildError> {
        self.check_ground_site(kind, pos)?;
        let (w, h) = kind.spec().footprint;
        if self.ponds.established() && self.ponds.cell_pond((pos.0 + w / 2, pos.1 + h / 2)) == crate::ponds::PondId::NONE {
            return Err(buildings::BuildError::OutOfReach);
        }
        Ok(())
    }

    pub(crate) fn check_ground_site(&self, kind: buildings::BuildingKind, pos: water::Cell) -> Result<(), buildings::BuildError> {
        use buildings::BuildError;
        self.unlocked(kind)?;
        let cells = buildings::Buildings::footprint(kind, pos);
        if cells.iter().any(|&(x, y)| x < self.fog.size && y < self.fog.size && !self.fog.explored((x, y))) {
            return Err(BuildError::Unexplored);
        }
        if cells.iter().any(|&c| crate::locks::reserved(self, c, None) || self.resources.boulder_at(c)) {
            return Err(BuildError::Blocked);
        }
        if kind.row().exposed && cells.iter().any(|&c| self.resources.at(c).any(|r| r.kind.is_solid())) {
            return Err(BuildError::Blocked);
        }
        let terrain = buildings::Terrain { depth: &self.water.depth };
        self.buildings.can_place_site(kind, pos, terrain)
    }

    pub fn place_site(&mut self, kind: buildings::BuildingKind, pos: (usize, usize)) -> Result<buildings::BuildingId, SimError> {
        match kind.placement() {
            crate::content::Placement::Line if kind.is_dam() => return crate::dams::place(self, &[pos]),
            crate::content::Placement::Line => return Err(SimError::InvalidCommand("draw a canal from water onto land".into())),
            crate::content::Placement::Rect => return Err(SimError::InvalidCommand("drag an area on land to dig".into())),
            crate::content::Placement::Field => return Err(SimError::InvalidCommand("pick a species to place a field".into())),
            crate::content::Placement::Site => {}
        }
        self.check_site(kind, pos).map_err(|e| SimError::InvalidCommand(e.to_string()))?;
        self.place_ground_site(kind, pos)
    }

    pub(crate) fn place_ground_site(&mut self, kind: buildings::BuildingKind, pos: water::Cell) -> Result<buildings::BuildingId, SimError> {
        let terrain = buildings::Terrain { depth: &self.water.depth };
        let id = self
            .buildings
            .place_site(kind, pos, terrain)
            .map_err(|e| SimError::InvalidCommand(e.to_string()))?;
        let spec = kind.spec();
        if self.buildings.building(id).is_some_and(|b| b.is_complete()) {
            let b = self.buildings.building(id).unwrap();
            self.work.add_complete(b).map_err(|e| SimError::InvalidCommand(format!("{e:?}")))?;
            self.buildings.update_capacity(buildings::Terrain { depth: &self.water.depth });
            crate::ponds::invalidate(self);
            agents::wake_idle(self);
            return Ok(id);
        }
        if let Err(e) = self.work.add_site(id, kind, &spec.cost, spec.work) {
            self.buildings.buildings.retain(|b| b.id != id);
            return Err(SimError::InvalidCommand(format!("{e:?}")));
        }
        Ok(id)
    }

    pub fn cancel_site(&mut self, id: buildings::BuildingId) -> Result<Vec<buildings::Amount>, SimError> {
        let b = self.buildings.building(id).ok_or_else(|| SimError::InvalidCommand(format!("no building {}", id.0)))?;
        let (kind, pos, complete, works) = (b.kind, b.pos, b.is_complete(), b.dam.is_some() || b.canal.is_some());
        if self.maintenance.jobs.contains_key(&id) {
            maintenance::cancel(self, id)?;
        }
        if works {
            self.tear_down_works(id)?;
        } else if complete {
            self.remove_complete(id, kind, pos, false);
            return Ok(Vec::new());
        }
        let mut refunded = Vec::new();
        self.release_beavers(id);
        if let Some(i) = self.work.places.iter().position(|p| p.building == id) {
            let place = self.work.places.remove(i);
            for &(g, a) in place.site.as_ref().map(|s| s.delivered.as_slice()).unwrap_or(&[]) {
                if a > 0.0 {
                    let put = crate::supply::refund(self, crate::supply::Spot::building(id), pos, g, a);
                    refunded.push((g, put));
                }
            }
        }
        self.buildings.buildings.retain(|b| b.id != id);
        crate::gates::sync(self);
        self.fields.remove_seedbed(id);
        self.ponds.routes.retain(|&(a, b)| a != id && b != id);
        crate::supply::tidy(self);
        Ok(refunded)
    }

    fn tear_down_works(&mut self, id: buildings::BuildingId) -> Result<(), SimError> {
        let mut cells: Vec<crate::water::Cell> = crate::dams::dam(self, id).map(|d| d.cells.iter().map(|c| c.cell).collect()).unwrap_or_default();
        if let Some(k) = crate::canals::canal(self, id) {
            for g in k.gates.iter().filter(|g| g.built) {
                cells.extend(crate::gates::gate_cells(self, id, g.cell));
            }
        }
        for c in cells {
            self.water.clear_structure(c).map_err(|e| SimError::InvalidCommand(format!("{e:?}")))?;
        }
        Ok(())
    }

    pub(crate) fn refund_or_drop(&mut self, pond: crate::ponds::PondId, cell: crate::water::Cell, good: buildings::Good, amount: f32) -> f32 {
        let targets: Vec<buildings::BuildingId> = crate::stock::open_stores_in_pond(self, pond, good)
            .map(|b| b.id)
            .collect();
        let mut stored = 0.0;
        for id in targets {
            let left = amount - stored;
            if left <= crate::work::EPS { break; }
            let room = self.buildings.store_space(id, good);
            if room > crate::work::EPS {
                stored += self.buildings.stores.put_at(id, good, left.min(room)).unwrap_or(0.0);
            }
        }
        if amount - stored > crate::work::EPS {
            agents::drop_owned(self, cell, agents::Load::new(good, amount - stored, true), pond);
        }
        stored
    }

    fn remove_complete(&mut self, id: buildings::BuildingId, kind: buildings::BuildingKind, pos: crate::water::Cell, wrecked: bool) {
        let packing = self.ponds.expeditions.iter().filter_map(|(&home, e)|
            (e.phase == crate::expedition::Phase::Packing(id)).then_some(home)).collect::<Vec<_>>();
        for home in packing { let _ = crate::expedition::recall(self, home); }
        let (w, h) = kind.spec().footprint;
        let spot = (pos.0 + w / 2, pos.1 + h / 2);
        for g in buildings::Good::all() {
            let held = self.buildings.stores.inventory.at(id, g);
            let got = self.buildings.stores.take_from(id, g, held);
            if got > 0.0 {
                agents::drop_owned(self, spot, agents::Load::new(g, got, true), crate::ponds::pond_of_building(self, id));
            }
        }
        self.release_beavers(id);
        self.work.places.retain(|p| p.building != id);
        self.work.balanced.remove(&id);
        self.work.fills.remove(&id);
        self.maintenance.mending.remove(&id);
        self.buildings.buildings.retain(|b| b.id != id);
        crate::gates::sync(self);
        self.fields.remove_seedbed(id);
        self.ponds.routes.retain(|&(a, b)| a != id && b != id);
        crate::supply::tidy(self);
        if kind.is_home() {
            for b in self.colony.beavers.iter_mut().filter(|b| b.lodge == Some(id)) {
                b.lodge = None;
            }
            self.colony.house_homeless(&self.buildings.buildings, &self.ponds);
        }
        if wrecked {
            self.buildings.wrecked.insert(id);
        }
    }

    pub fn wreck(&mut self, id: buildings::BuildingId) {
        let Some(b) = self.buildings.building(id) else { return };
        let (kind, pos) = (b.kind, b.pos);
        if self.maintenance.jobs.contains_key(&id) {
            let _ = maintenance::cancel(self, id);
        }
        self.remove_complete(id, kind, pos, true);
    }

    pub fn release_beavers(&mut self, id: buildings::BuildingId) {
        let mut wake_ids: Vec<crate::colony::BeaverId> = Vec::new();
        if let Some(p) = self.work.places.iter_mut().find(|p| p.building == id) {
            for s in &mut p.slots {
                if let Some(w) = s.beaver.take() { wake_ids.push(w); }
            }
        }
        for ag in self.agents.by_id.values_mut() {
            if ag.clear_target(id) { wake_ids.push(ag.id); }
        }
        for w in wake_ids { agents::wake(self, w); }
    }
}


