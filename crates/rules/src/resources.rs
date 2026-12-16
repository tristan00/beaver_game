use crate::ecology::HabitatMap;
use crate::fields::{Fields, Species};
pub use crate::tuning::resources::*;
use std::collections::{HashSet, VecDeque};

use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg32;

use crate::buildings::Good;
pub use crate::content::{Behaviour, ResourceKind};
use crate::water::Cell;
use crate::worldgen::World;

pub const SEEDLING_GROWN: f32 = 0.5;
pub const GROWTH_STEPS: u8 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct ResourceId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ResourceError { NoSuchResource, WrongKind, InvalidAmount, TooYoung }

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Resource {
    pub id: ResourceId, pub kind: ResourceKind, pub cell: Cell, pub amount: f32, pub max_amount: f32,
    pub branches: f32, pub bark: f32, #[serde(rename = "wet")]
    _wet: bool, pub age_days: f32, pub snag: bool,
    pub species: Option<crate::trees::Tree>, pub plant: Option<crate::plants::Plant>, pub seedling: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Boulder { pub cell: Cell, pub size: f32, pub seed: u32 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look { Tree(crate::forestry::TreeStage, u8), Felled(u8, bool), Fill(u8) }

fn fill(amount: f32, max_amount: f32, steps: f32) -> u8 {
    let full = (amount / max_amount.max(1e-3)).clamp(0.0, 1.0) * steps;
    let w = full as u8;
    w + (full > w as f32) as u8
}

impl Resource {
    pub fn growth(&self) -> f32 {
        use crate::forestry::{MATURE_AGE, YOUNG_AGE};
        if !self.kind.is_tree() || self.snag { return 0.0; }
        if self.age_days < YOUNG_AGE { (self.age_days / YOUNG_AGE).clamp(0.0, 0.999) }
        else if self.age_days < MATURE_AGE { ((self.age_days - YOUNG_AGE) / (MATURE_AGE - YOUNG_AGE)).clamp(0.0, 0.999) }
        else { 0.0 }
    }
    pub fn look(&self) -> Look {
        match self.kind.behaviour() {
            Behaviour::Tree => Look::Tree(self.stage().unwrap_or(crate::forestry::TreeStage::Mature), (self.growth() * GROWTH_STEPS as f32) as u8),
            Behaviour::Felled => Look::Felled(self.amount.ceil().clamp(0.0, 3.0) as u8, self.branches > 0.0),
            Behaviour::FoodPlant => Look::Fill(fill(self.amount, self.max_amount, self.kind.row().fill_steps as f32)),
        }
    }
    pub fn is_solid(&self) -> bool { self.kind.is_solid() && !(self.kind.is_tree() && self.stage() == Some(crate::forestry::TreeStage::Seedling)) }
    pub fn has_yield(&self) -> bool {
        match self.kind.behaviour() {
            Behaviour::Felled => self.amount > 0.0 || self.branches > 0.0 || self.bark > 0.0,
            Behaviour::Tree | Behaviour::FoodPlant => self.amount > 0.0,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Changes { dropped: u64, ids: VecDeque<ResourceId>, guessed: Option<u64> }

impl Changes {
    const KEPT: usize = 8192;
    fn note(&mut self, id: ResourceId) {
        self.ids.push_back(id);
        if self.ids.len() > Self::KEPT { self.ids.pop_front(); self.dropped += 1; }
    }
    fn noted(&self) -> u64 { self.dropped + self.ids.len() as u64 }
    pub fn count(&self) -> u64 { self.guessed.unwrap_or(self.noted()) }
    pub fn since(&self, count: u64) -> Option<impl Iterator<Item = ResourceId> + '_> {
        (count >= self.dropped && count <= self.noted()).then(|| self.ids.iter().skip((count - self.dropped) as usize).copied())
    }
    pub fn guesses(&self) -> impl Iterator<Item = ResourceId> + '_ {
        let from = self.guessed.map_or(self.ids.len(), |g| g.saturating_sub(self.dropped) as usize);
        self.ids.iter().skip(from).copied()
    }
    pub fn guess_ahead(&mut self) { self.guessed.get_or_insert(self.noted()); }
}

const BUCKET_SHIFT: usize = 4;

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ResourceWorld {
    items: Vec<Resource>,
    #[serde(skip)] changes: Changes,
    #[serde(skip)] buckets: Vec<Vec<u32>>,
    #[serde(skip)] bucket_cols: usize,
    #[serde(skip)] by_id: std::collections::HashMap<ResourceId, usize>,
    #[serde(skip)] non_trees: Vec<u32>,
    #[serde(skip)] sparse: Vec<u32>,
    #[serde(skip)] non_trees_valid: bool,
    #[serde(skip)] pending_days: f32,
    pub water_plants_seeded: bool,
    pub flora: String,
    pub boulders: Vec<Boulder>,
    next_id: u64,
    nav_revision: u64,
}

pub type Continuation = (Vec<Vec<u32>>, usize, Vec<u32>, Vec<u32>, bool, f32);

impl ResourceWorld {
    pub fn continuation(&self) -> Continuation {
        (self.buckets.clone(), self.bucket_cols, self.non_trees.clone(), self.sparse.clone(), self.non_trees_valid, self.pending_days)
    }

    pub fn restore_continuation(&mut self, c: Continuation) {
        (self.buckets, self.bucket_cols, self.non_trees, self.sparse, self.non_trees_valid, self.pending_days) = c;
    }
}

impl Clone for ResourceWorld {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            changes: self.changes.clone(),
            buckets: self.buckets.clone(),
            bucket_cols: self.bucket_cols,
            by_id: self.by_id.clone(),
            non_trees: self.non_trees.clone(),
            sparse: self.sparse.clone(),
            non_trees_valid: self.non_trees_valid,
            pending_days: self.pending_days,
            water_plants_seeded: self.water_plants_seeded,
            flora: self.flora.clone(),
            boulders: self.boulders.clone(),
            next_id: self.next_id,
            nav_revision: self.nav_revision,
        }
    }

    fn clone_from(&mut self, src: &Self) {
        self.items.clone_from(&src.items);
        self.changes.clone_from(&src.changes);
        self.buckets.clone_from(&src.buckets);
        self.bucket_cols = src.bucket_cols;
        self.by_id.clone_from(&src.by_id);
        self.non_trees.clone_from(&src.non_trees);
        self.sparse.clone_from(&src.sparse);
        self.non_trees_valid = src.non_trees_valid;
        self.pending_days = src.pending_days;
        self.water_plants_seeded = src.water_plants_seeded;
        self.flora.clone_from(&src.flora);
        if self.boulders.len() != src.boulders.len() {
            self.boulders.clone_from(&src.boulders);
        }
        self.next_id = src.next_id;
        self.nav_revision = src.nav_revision;
    }
}

fn is_water(world: &World, (x, y): Cell) -> bool {
    world.river.get(x, y).copied().unwrap_or(false) || world.lake.get(x, y).copied().unwrap_or(false) || world.lake_level.get(x, y).is_some_and(|l| l.is_finite())
}
fn near4((x, y): Cell) -> [Cell; 4] { [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] }
fn distance(a: Cell, b: Cell) -> f32 { ((a.0 as f32 - b.0 as f32).powi(2) + (a.1 as f32 - b.1 as f32).powi(2)).sqrt() }
fn pick_spaced(spots: &mut [(f32, Cell)], limit: usize, spacing: f32, avoid: &[(Cell, f32)], extra: impl Fn(Cell) -> bool) -> Vec<Cell> {
    spots.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut out = Vec::new();
    for &(_, c) in spots.iter() {
        if out.len() >= limit { break; }
        if extra(c) && out.iter().all(|&o| distance(c, o) >= spacing) && avoid.iter().all(|&(k, d)| distance(c, k) >= d) { out.push(c); }
    }
    out
}

pub fn is_bank(world: &World, cell: Cell) -> bool {
    world.moisture.in_bounds(cell.0, cell.1) && !is_water(world, cell)
        && near4(cell).iter().any(|&(nx, ny)| world.moisture.in_bounds(nx, ny) && is_water(world, (nx, ny)))
}
pub fn is_wet(world: &World, (x, y): Cell) -> bool {
    !is_water(world, (x, y)) && world.moisture.get(x, y).is_some_and(|&m| m >= WET_MOISTURE)
}

impl ResourceWorld {
    pub fn seeded(seed: u64, world: &World) -> Self {
        let mut rng = Pcg32::seed_from_u64(seed ^ 0x5E50_0C35);
        let mut out = Self::default();
        let mut unit = move || (rng.next_u32() >> 8) as f32 / (1u32 << 24) as f32;
        let n = world.size;
        out.bucket_cols = (n >> BUCKET_SHIFT) + 1;
        out.buckets = vec![Vec::new(); out.bucket_cols * out.bucket_cols];
        let treeless = |x, y| world.forest.get(x, y).is_some_and(Option::is_none);
        let reach = water_reach(world, BOULDER_WATER_REACH);
        let boulders = boulder_outcrops(world, &reach, &mut unit);
        let rocks: HashSet<Cell> = boulders.iter().map(|b| b.cell).collect();
        let upland = |c: Cell| !is_water(world, c) && !is_bank(world, c) && !is_wet(world, c) && treeless(c.0, c.1)
            && world.moisture.get(c.0, c.1).is_some_and(|&m| m >= crate::wetland::UPLAND_MOISTURE);
        for y in 0..n { for x in 0..n {
            let cell = (x, y);
            if rocks.contains(&cell) { continue; }
            if let Some(Some(sp)) = world.forest.get(x, y).copied() { out.add_tree(cell, crate::forestry::start_age(seed, cell), sp); }
            else if is_wet(world, cell) && unit() < PLANT_CHANCE { out.add(ResourceKind::food_plant(false), cell, PLANT_MAX); }
            else if upland(cell) && unit() < UPLAND_PLANT_CHANCE { out.add(ResourceKind::food_plant(false), cell, PLANT_MAX); }
        }}
        out.boulders = boulders;
        out
    }

    pub fn rebuild_index(&mut self) {
        let max_c = self.items.iter().map(|r| r.cell.0.max(r.cell.1)).max().unwrap_or(0);
        let cols = (max_c >> BUCKET_SHIFT) + 1;
        self.bucket_cols = cols;
        self.buckets.clear();
        self.buckets.resize(cols * cols, Vec::new());
        self.by_id.clear();
        self.by_id.reserve(self.items.len());
        self.non_trees.clear();
        self.sparse.clear();
        let tree = ResourceKind::tree();
        for (i, r) in self.items.iter().enumerate() {
            let b = (r.cell.1 >> BUCKET_SHIFT) * cols + (r.cell.0 >> BUCKET_SHIFT);
            self.buckets[b].push(i as u32);
            self.by_id.insert(r.id, i);
            if r.kind != tree {
                self.non_trees.push(i as u32);
                if !r.kind.is_food_plant() { self.sparse.push(i as u32); }
            }
        }
        self.non_trees_valid = true;
    }
    fn index_push(&mut self, i: usize, cell: Cell) {
        let (bx, by) = (cell.0 >> BUCKET_SHIFT, cell.1 >> BUCKET_SHIFT);
        if bx >= self.bucket_cols || by >= self.bucket_cols || self.buckets.len() != self.bucket_cols * self.bucket_cols {
            self.rebuild_index();
            return;
        }
        self.buckets[by * self.bucket_cols + bx].push(i as u32);
        self.by_id.insert(self.items[i].id, i);
        if self.non_trees_valid {
            if self.items[i].kind != ResourceKind::tree() {
                self.non_trees.push(i as u32);
                if !self.items[i].kind.is_food_plant() { self.sparse.push(i as u32); }
            }
        }
    }
    pub fn sparse_in(&self, min: Cell, max: Cell) -> Vec<&Resource> {
        if self.non_trees_valid {
            self.sparse.iter().filter_map(|&i| {
                let r = &self.items[i as usize];
                (r.cell.0 >= min.0 && r.cell.0 <= max.0 && r.cell.1 >= min.1 && r.cell.1 <= max.1).then_some(r)
            }).collect()
        } else {
            self.in_area(min, max).filter(|r| !r.kind.is_tree() && !r.kind.is_food_plant()).collect()
        }
    }
    pub fn in_area(&self, min: Cell, max: Cell) -> ResourceArea<'_> {
        if self.bucket_cols == 0 || self.buckets.len() != self.bucket_cols * self.bucket_cols {
            return ResourceArea::All(self.items.iter());
        }
        let cols = self.bucket_cols;
        let x0 = (min.0 >> BUCKET_SHIFT).min(cols - 1);
        let x1 = (max.0 >> BUCKET_SHIFT).min(cols - 1);
        let y0 = (min.1 >> BUCKET_SHIFT).min(cols - 1);
        let y1 = (max.1 >> BUCKET_SHIFT).min(cols - 1);
        ResourceArea::Buckets { items: &self.items, buckets: &self.buckets, cols, x0, x1, y1, bx: x0, by: y0, pos: 0 }
    }
    pub fn visit_rings(&self, from: Cell, min: Cell, max: Cell, mut visit: impl FnMut(&Resource) -> Option<f32>) {
        if self.bucket_cols == 0 || self.buckets.len() != self.bucket_cols * self.bucket_cols {
            for r in &self.items { visit(r); }
            return;
        }
        let cols = self.bucket_cols;
        let x0 = (min.0 >> BUCKET_SHIFT).min(cols - 1);
        let x1 = (max.0 >> BUCKET_SHIFT).min(cols - 1);
        let y0 = (min.1 >> BUCKET_SHIFT).min(cols - 1);
        let y1 = (max.1 >> BUCKET_SHIFT).min(cols - 1);
        let cx = (from.0 >> BUCKET_SHIFT).clamp(x0, x1);
        let cy = (from.1 >> BUCKET_SHIFT).clamp(y0, y1);
        let max_r = cx.abs_diff(x0).max(cx.abs_diff(x1)).max(cy.abs_diff(y0)).max(cy.abs_diff(y1));
        let bsize = (1usize << BUCKET_SHIFT) as f32;
        let mut bound = f32::INFINITY;
        for rad in 0..=max_r {
            if rad > 1 && (rad - 1) as f32 * bsize > bound {
                break;
            }
            let rx0 = cx.saturating_sub(rad).max(x0);
            let rx1 = (cx + rad).min(x1);
            let ry0 = cy.saturating_sub(rad).max(y0);
            let ry1 = (cy + rad).min(y1);
            for by in ry0..=ry1 {
                for bx in rx0..=rx1 {
                    if rad > 0 && bx != rx0 && bx != rx1 && by != ry0 && by != ry1 {
                        continue;
                    }
                    for &idx in &self.buckets[by * cols + bx] {
                        if let Some(b) = visit(&self.items[idx as usize]) {
                            bound = bound.min(b);
                        }
                    }
                }
            }
        }
    }
    fn index_of(&self, id: ResourceId) -> Option<usize> {
        if !self.by_id.is_empty() {
            self.by_id.get(&id).copied()
        } else {
            self.items.binary_search_by_key(&id, |r| r.id).ok().or_else(|| self.items.iter().position(|r| r.id == id))
        }
    }
    pub fn get(&self, id: ResourceId) -> Option<&Resource> { self.index_of(id).map(|i| &self.items[i]) }
    pub fn items(&self) -> &[Resource] { &self.items }
    pub fn changes(&self) -> &Changes { &self.changes }
    pub fn guess_ahead(&mut self) { self.changes.guess_ahead(); }
    pub fn nav_revision(&self) -> u64 { self.nav_revision }
    pub fn get_mut(&mut self, id: ResourceId) -> Result<&mut Resource, ResourceError> {
        let i = self.index_of(id).ok_or(ResourceError::NoSuchResource)?;
        self.changes.note(id);
        Ok(&mut self.items[i])
    }
    fn note_look(&mut self, i: usize, was: Look) { if self.items[i].look() != was { self.changes.note(self.items[i].id); } }
    pub fn each_mut(&mut self, mut f: impl FnMut(&mut Resource)) {
        for r in &mut self.items { let was = r.look(); f(r); if r.look() != was { self.changes.note(r.id); } }
    }
    pub fn keep(&mut self, mut keep: impl FnMut(&Resource) -> bool) {
        let before = self.items.len();
        let mut solid_gone = false;
        let changes = &mut self.changes;
        self.items.retain(|r| {
            let stays = keep(r);
            if !stays {
                changes.note(r.id);
                solid_gone |= r.is_solid();
            }
            stays
        });
        if solid_gone { self.nav_revision = self.nav_revision.wrapping_add(1); }
        if self.items.len() != before { self.rebuild_index(); }
    }
    pub fn remove_at(&mut self, i: usize) -> Resource {
        let last = self.items.len() - 1;
        let removed_id = self.items[i].id;
        let removed_cell = self.items[i].cell;
        let was_solid = self.items[i].is_solid();
        self.changes.note(removed_id);
        let r = self.items.swap_remove(i);
        if was_solid {
            self.nav_revision = self.nav_revision.wrapping_add(1);
        }
        let indexed = self.bucket_cols > 0 && self.buckets.len() == self.bucket_cols * self.bucket_cols && !self.by_id.is_empty();
        if indexed {
            self.by_id.remove(&removed_id);
            let cols = self.bucket_cols;
            let rb = (removed_cell.1 >> BUCKET_SHIFT) * cols + (removed_cell.0 >> BUCKET_SHIFT);
            if let Some(slot) = self.buckets.get_mut(rb).and_then(|v| v.iter().position(|&idx| idx as usize == i).map(|p| (v, p))) {
                slot.0.swap_remove(slot.1);
            }
            if i != last {
                let moved = &self.items[i];
                self.by_id.insert(moved.id, i);
                let mb = (moved.cell.1 >> BUCKET_SHIFT) * cols + (moved.cell.0 >> BUCKET_SHIFT);
                if let Some(entry) = self.buckets.get_mut(mb).and_then(|v| v.iter_mut().find(|idx| **idx as usize == last)) {
                    *entry = i as u32;
                }
            }
            if self.non_trees_valid {
                let patch = |v: &mut Vec<u32>| {
                    if let Some(p) = v.iter().position(|&x| x as usize == i) {
                        v.swap_remove(p);
                    }
                    if i != last {
                        if let Some(x) = v.iter_mut().find(|x| **x as usize == last) {
                            *x = i as u32;
                        }
                    }
                };
                patch(&mut self.non_trees);
                patch(&mut self.sparse);
            }
        } else {
            self.rebuild_index();
        }
        r
    }
    pub fn clear(&mut self) { self.keep(|_| false); }
    pub fn at(&self, cell: Cell) -> impl Iterator<Item = &Resource> { self.in_area(cell, cell).filter(move |r| r.cell == cell) }
    pub fn boulder_at(&self, cell: Cell) -> bool { self.boulders.iter().any(|b| b.cell == cell) }
    pub fn taken_cells(&self) -> impl Iterator<Item = Cell> + '_ { self.items.iter().map(|r| r.cell).chain(self.boulders.iter().map(|b| b.cell)) }

    pub fn fell(&mut self, id: ResourceId, work: f32) -> Result<bool, ResourceError> {
        if !work.is_finite() || work < 0.0 { return Err(ResourceError::InvalidAmount); }
        let i = self.index_of(id).ok_or(ResourceError::NoSuchResource)?;
        let was = self.items[i].look();
        let r = &mut self.items[i];
        if !r.kind.is_tree() { return Err(ResourceError::WrongKind); }
        let Some((logs, branches, bark)) = r.stage().and_then(|s| s.fell_yield(r.species.expect("tree species"))) else { return Err(ResourceError::TooYoung); };
        r.amount -= work;
        let felled = if r.amount <= 0.0 {
            (r.kind, r.amount, r.max_amount, r.branches, r.bark) = (ResourceKind::felled(), logs, logs, branches, bark);
            self.nav_revision = self.nav_revision.wrapping_add(1);
            self.non_trees_valid = false;
            true
        } else { false };
        self.note_look(i, was);
        Ok(felled)
    }

    pub fn strip(&mut self, id: ResourceId, want: f32) -> Result<(Good, f32), ResourceError> {
        if !want.is_finite() || want < 0.0 { return Err(ResourceError::InvalidAmount); }
        let i = self.index_of(id).ok_or(ResourceError::NoSuchResource)?;
        let was = self.items[i].look();
        let r = &mut self.items[i];
        if !r.kind.is_felled() { return Err(ResourceError::WrongKind); }
        let got = want.min(r.bark);
        r.bark -= got;
        self.note_look(i, was);
        Ok((Good::food(), got))
    }

    pub fn take(&mut self, id: ResourceId, want: f32) -> Option<(Good, f32)> {
        if !want.is_finite() || want <= 0.0 { return None; }
        let i = self.index_of(id)?;
        let was = self.items[i].look();
        let r = &mut self.items[i];
        let good = *r.kind.yields().first()?;
        let slot = if r.kind.is_felled() && r.amount <= 0.0 { &mut r.branches } else { &mut r.amount };
        let got = want.min(*slot);
        let out = if got > 0.0 {
            *slot -= got;
            Some((good, got))
        } else { None };
        self.note_look(i, was);
        self.remove_if_bare(id);
        out
    }

    pub fn remove_if_bare(&mut self, id: ResourceId) {
        let Some(i) = self.index_of(id) else { return };
        if self.items[i].kind.is_food_plant() && self.items[i].amount < PLANT_BARE {
            self.remove_at(i);
        }
    }

    pub fn bump_nav(&mut self) {
        self.nav_revision = self.nav_revision.wrapping_add(1);
    }

    pub fn step(&mut self, dt_days: f32, time_days: f64, fields: &Fields, habitat: HabitatMap<'_>) -> Result<(), ResourceError> {
        if !dt_days.is_finite() || dt_days < 0.0 { return Err(ResourceError::InvalidAmount); }
        self.pending_days += dt_days;
        if self.pending_days < 0.125 { return Ok(()); }
        let dt_days = std::mem::take(&mut self.pending_days);
        let growth = habitat.climate_growth(time_days - 0.5 * dt_days as f64);
        let mut gone = HashSet::new();
        let tree = ResourceKind::tree();
        if !self.non_trees_valid {
            self.non_trees.clear();
            self.sparse.clear();
            for (i, r) in self.items.iter().enumerate() {
                if r.kind != tree {
                    self.non_trees.push(i as u32);
                    if !r.kind.is_food_plant() { self.sparse.push(i as u32); }
                }
            }
            self.non_trees_valid = true;
        }
        let (items, changes, non_trees) = (&mut self.items, &mut self.changes, &self.non_trees);
        let mut grew = |r: &Resource, was: f32, grown_out: bool| {
            let steps = r.kind.row().fill_steps as f32;
            if grown_out || (r.amount.to_bits() != was.to_bits() && fill(was, r.max_amount, steps) != fill(r.amount, r.max_amount, steps)) { changes.note(r.id); }
        };
        for &idx in non_trees {
            let r = &mut items[idx as usize];
            if r.kind.is_food_plant() {
                let was = r.amount;
                let soil = plant_growth(habitat, fields, r);
                r.amount = plant_amount(r, soil, growth, dt_days);
                if soil.is_none() && r.amount < PLANT_BARE {
                    gone.insert(r.id);
                }
                let grown_out = r.seedling && r.amount >= SEEDLING_GROWN * r.max_amount;
                r.seedling &= !grown_out;
                grew(r, was, grown_out);
            } else if !r.has_yield() {
                gone.insert(r.id);
            }
        }
        if !gone.is_empty() { self.keep(|r| !gone.contains(&r.id)); }
        Ok(())
    }

    pub fn add(&mut self, kind: ResourceKind, cell: Cell, amount: f32) -> ResourceId {
        self.next_id += 1;
        if kind.is_solid() {
            self.nav_revision = self.nav_revision.wrapping_add(1);
        }
        let id = ResourceId(self.next_id);
        self.changes.note(id);
        self.items.push(Resource {
            id, kind, cell, amount, max_amount: amount,
            branches: 0.0, bark: 0.0, _wet: false, age_days: if kind.is_tree() { crate::forestry::DEFAULT_TREE_AGE } else { 0.0 },
            snag: false, species: None, plant: None, seedling: false,
        });
        let idx = self.items.len() - 1;
        self.index_push(idx, cell);
        id
    }

    pub fn add_tree(&mut self, cell: Cell, age_days: f32, species: crate::trees::Tree) -> ResourceId {
        let kind = ResourceKind::tree();
        self.next_id += 1;
        let age = age_days.max(0.0);
        if age >= crate::forestry::YOUNG_AGE {
            self.nav_revision = self.nav_revision.wrapping_add(1);
        }
        let id = ResourceId(self.next_id);
        let amount = FELL_WORK * species.spec().fell_work;
        self.changes.note(id);
        self.items.push(Resource {
            id, kind, cell, amount, max_amount: amount,
            branches: 0.0, bark: 0.0, _wet: false, age_days: age,
            snag: false, species: Some(species), plant: None, seedling: false,
        });
        let idx = self.items.len() - 1;
        self.index_push(idx, cell);
        id
    }
}

pub enum ResourceArea<'a> {
    All(std::slice::Iter<'a, Resource>),
    Buckets { items: &'a [Resource], buckets: &'a [Vec<u32>], cols: usize, x0: usize, x1: usize, y1: usize, bx: usize, by: usize, pos: usize },
}

impl<'a> Iterator for ResourceArea<'a> {
    type Item = &'a Resource;
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            ResourceArea::All(it) => it.next(),
            ResourceArea::Buckets { items, buckets, cols, x0, x1, y1, bx, by, pos } => {
                while *by <= *y1 {
                    let b = &buckets[*by * *cols + *bx];
                    if *pos < b.len() {
                        let idx = b[*pos] as usize;
                        *pos += 1;
                        return items.get(idx);
                    }
                    *pos = 0;
                    if *bx < *x1 {
                        *bx += 1;
                    } else {
                        *bx = *x0;
                        *by += 1;
                    }
                }
                None
            }
        }
    }
}

fn water_reach(world: &World, max: usize) -> Vec<usize> {
    let (n, mut reach, mut q) = (world.size, vec![usize::MAX; world.size * world.size], VecDeque::new());
    for y in 0..n { for x in 0..n { if is_water(world, (x, y)) { reach[y * n + x] = 0; q.push_back((x, y)); } } }
    while let Some((x, y)) = q.pop_front() {
        let d = reach[y * n + x];
        if d >= max { continue; }
        for (nx, ny) in near4((x, y)) {
            if nx < n && ny < n && reach[ny * n + nx] == usize::MAX { reach[ny * n + nx] = d + 1; q.push_back((nx, ny)); }
        }
    }
    reach
}

fn boulder_outcrops(world: &World, reach: &[usize], unit: &mut impl FnMut() -> f32) -> Vec<Boulder> {
    let n = world.size;
    let dry = |c: Cell| !is_water(world, c) && !is_bank(world, c) && world.moisture.get(c.0, c.1).is_some_and(|&m| m < WET_MOISTURE);
    let mut spots = Vec::new();
    for y in (6..n.saturating_sub(6)).step_by(3) {
        for x in (6..n.saturating_sub(6)).step_by(3) {
            if dry((x, y)) && reach[y * n + x] <= BOULDER_WATER_REACH {
                spots.push((world.height.get(x, y).copied().unwrap_or(0.0) + 20.0 * world.slope.get(x, y).copied().unwrap_or(0.0) + 4.0 * unit(), (x, y)));
            }
        }
    }
    let centres = pick_spaced(&mut spots, BOULDER_OUTCROPS, BOULDER_SPACING, &[], |_| true);
    let mut boulders = Vec::new();
    for c in centres {
        let mut rocks = Vec::new();
        let span = BOULDERS_PER_OUTCROP.end() - BOULDERS_PER_OUTCROP.start() + 1;
        let count = BOULDERS_PER_OUTCROP.start() + ((unit() * span as f32) as usize).min(span - 1);
        for k in 0..count * 3 {
            if rocks.len() >= count { break; }
            let cell = if k == 0 { c } else {
                let (a, d) = (unit() * std::f32::consts::TAU, 1.0 + unit() * 1.4);
                ((c.0 as f32 + a.cos() * d).round() as usize, (c.1 as f32 + a.sin() * d).round() as usize)
            };
            if cell.0 < n && cell.1 < n && dry(cell) && !rocks.contains(&cell) {
                rocks.push(cell);
                boulders.push(Boulder { cell, size: if k == 0 { 1.2 + 0.5 * unit() } else { 0.55 + 0.6 * unit() }, seed: (unit() * 65535.0) as u32 });
            }
        }
    }
    boulders
}

pub fn plant_growth(habitat: HabitatMap<'_>, fields: &Fields, r: &Resource) -> Option<f32> {
    if let Some(p) = r.plant {
        return habitat.growth(fields, Species::Plant(p), r.cell);
    }
    let suitable = if r.kind.aquatic() {
        habitat.still_water(r.cell)
    } else {
        habitat.depth(r.cell) < crate::buildings::WET_DEPTH
            && (habitat.is_shore(r.cell) || habitat.moisture(r.cell) >= WET_MOISTURE)
    };
    suitable.then(|| habitat.soil_growth(r.cell, r.kind.aquatic()))
}

fn plant_amount(r: &Resource, soil: Option<f32>, climate: f32, dt: f32) -> f32 {
    let Some(soil) = soil else {
        return r.amount * (-WINTER_PLANT_DECAY_PER_DAY * dt).exp();
    };
    let (regrow, keep) = match r.plant {
        Some(p) => (p.spec().regrow, p.spec().keep),
        None if r.kind.aquatic() => (WATER_PLANT_REGROW_PER_DAY, 0.0),
        None => (PLANT_REGROW_PER_DAY, 0.0),
    };
    let gain = regrow * climate * soil;
    let decay = WINTER_PLANT_DECAY_PER_DAY * (1.0 - climate);
    let amount = if decay > 1e-7 {
        let loss = -(-decay * dt).exp_m1();
        r.amount + loss * (gain / decay + keep * r.max_amount - r.amount)
    } else {
        r.amount + gain * dt
    };
    amount.clamp(0.0, r.max_amount)
}

pub fn plant_forecast(sim: &crate::SimState, r: &Resource) -> (f32, Option<f32>, f32) {
    let habitat = HabitatMap::of(sim);
    let soil = plant_growth(habitat, &sim.fields, r);
    let climate = habitat.climate_growth(sim.time_days + 0.5);
    let amount = plant_amount(r, soil, climate, 1.0);
    let amount = if soil.is_none() && amount < PLANT_BARE { 0.0 } else { amount };
    (amount - r.amount, soil, climate)
}
