pub use crate::tuning::fields::*;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use crate::buildings::{BuildingId, WET_DEPTH};
use crate::plants::Plant;
use crate::resources::Resource;
use crate::trees::Tree;
use crate::water::Cell;
use crate::{SimError, SimState};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Species {
    Tree(Tree),
    Plant(Plant),
}

fn hex_rgb(hex: u32) -> [f32; 3] {
    [((hex >> 16) & 0xff) as f32 / 255.0, ((hex >> 8) & 0xff) as f32 / 255.0, (hex & 0xff) as f32 / 255.0]
}

impl Species {
    pub fn name(self) -> &'static str {
        match self {
            Species::Tree(t) => t.name(),
            Species::Plant(p) => p.name(),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Species::Tree(t) => t.key(),
            Species::Plant(p) => p.key(),
        }
    }

    pub fn aquatic(self) -> bool {
        matches!(self, Species::Plant(p) if p.aquatic())
    }

    pub fn is_tree(self) -> bool {
        matches!(self, Species::Tree(_))
    }

    pub fn parse(s: &str) -> Option<Species> {
        Tree::all().find(|t| t.key().eq_ignore_ascii_case(s)).map(Species::Tree)
            .or_else(|| Plant::all().find(|p| p.key().eq_ignore_ascii_case(s)).map(Species::Plant))
    }

    pub fn colour(self) -> [f32; 3] {
        let hex = match self.key() {
            "Aspen" => 0xE5C142,
            "Willow" => 0x9BD14B,
            "Birch" => 0xD9E4C5,
            "Alder" => 0x3E8A6E,
            "Pine" => 0x2E7D54,
            "Maple" => 0xD95838,
            "Spruce" => 0x1E5648,
            "Beech" => 0xC77F3A,
            "Sedge" => 0x6FB55A,
            "CanaryGrass" => 0xD8B45A,
            "Meadowsweet" => 0xF2E8C9,
            "JoePye" => 0xC86FA8,
            "Raspberry" => 0xD8486A,
            "Horsetail" => 0x55B87B,
            "Cattail" => 0xA66238,
            "Arrowhead" => 0x68C9B8,
            "YellowLily" => 0xF5D23B,
            "WhiteLily" => 0xDCECF7,
            "Pondweed" => 0x34A8B8,
            _ => match self {
                Species::Tree(t) => t.row().look.leaves[1].0,
                Species::Plant(p) => {
                    let look = &p.row().look;
                    if look.flower != 0 { look.flower } else if look.leaf.0 != 0 { look.leaf.0 } else { 0x6FB55A }
                }
            },
        };
        hex_rgb(hex)
    }

    pub fn matches_resource(self, r: &Resource) -> bool {
        match self {
            Species::Tree(t) => r.kind.is_tree() && r.species == Some(t) && !r.snag,
            Species::Plant(p) => r.kind.is_food_plant() && r.plant == Some(p),
        }
    }

    pub fn of_resource(r: &Resource) -> Option<Species> {
        if r.kind.is_tree() && !r.snag {
            r.species.map(Species::Tree)
        } else if r.kind.is_food_plant() && r.amount > 0.0 {
            r.plant.map(Species::Plant)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct FieldId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellFit {
    Ideal,
    Workable,
    Invalid,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum HarvestAt {
    Early,
    #[default]
    Mature,
    Full,
    Never,
}

impl HarvestAt {
    pub const ALL: [HarvestAt; 4] = [HarvestAt::Early, HarvestAt::Mature, HarvestAt::Full, HarvestAt::Never];

    pub fn key(self) -> &'static str {
        match self {
            HarvestAt::Early => "early",
            HarvestAt::Mature => "mature",
            HarvestAt::Full => "full",
            HarvestAt::Never => "never",
        }
    }

    pub fn parse(s: &str) -> Option<HarvestAt> {
        Self::ALL.into_iter().find(|h| h.key().eq_ignore_ascii_case(s))
    }

    pub fn permits(self, species: Species, r: &Resource) -> bool {
        match (species, self) {
            (_, HarvestAt::Never) => false,
            (Species::Tree(_), HarvestAt::Early) => crate::forestry::cuttable(r, crate::forestry::YOUNG_AGE),
            (Species::Tree(_), HarvestAt::Mature) => crate::forestry::cuttable(r, crate::forestry::MATURE_AGE),
            (Species::Tree(_), HarvestAt::Full) => crate::forestry::cuttable(r, crate::forestry::OLD_AGE),
            (Species::Plant(_), HarvestAt::Early) => true,
            (Species::Plant(_), HarvestAt::Mature) => r.amount >= 0.75 * r.max_amount,
            (Species::Plant(_), HarvestAt::Full) => r.amount >= 0.95 * r.max_amount,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FieldCell {
    pub cell: Cell,
    pub loam: f32,
    #[serde(skip)]
    pub boost: f32,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Field {
    pub id: FieldId,
    pub seedbed: BuildingId,
    pub species: Species,
    pub cells: Vec<FieldCell>,
    pub tended: f32,
    pub irrigated: bool,
    #[serde(default)]
    pub harvest: HarvestAt,
}

impl Field {
    pub fn centre(&self) -> Cell {
        if self.cells.is_empty() { return (0, 0); }
        let (sx, sy) = self.cells.iter().fold((0usize, 0usize), |(ax, ay), c| (ax + c.cell.0, ay + c.cell.1));
        (sx / self.cells.len(), sy / self.cells.len())
    }

    pub fn avg_loam(&self) -> f32 {
        if self.cells.is_empty() { return 0.0; }
        self.cells.iter().map(|c| c.loam).sum::<f32>() / self.cells.len() as f32
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrowthBreakdown {
    pub total: f32,
    pub water_x: f32,
    pub loam_avg: f32,
    pub tended: f32,
    pub irrigated: bool,
    pub moist: bool,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Fields {
    pub items: Vec<Field>,
    pub stocks: BTreeMap<BuildingId, BTreeMap<Species, u16>>,
    next_id: u64,
    #[serde(skip)]
    by_cell: HashMap<Cell, (usize, usize)>,
    #[serde(skip)]
    pub revision: u64,
}

impl Fields {
    pub fn rebuild_index(&mut self) {
        self.by_cell.clear();
        for (fi, f) in self.items.iter().enumerate() {
            for (ci, fc) in f.cells.iter().enumerate() {
                self.by_cell.insert(fc.cell, (fi, ci));
            }
        }
    }

    fn ensure_index(&mut self) {
        if self.by_cell.is_empty() && !self.items.is_empty() {
            self.rebuild_index();
        }
    }

    pub fn get(&self, id: FieldId) -> Option<&Field> {
        self.items.iter().find(|f| f.id == id)
    }

    pub fn get_mut(&mut self, id: FieldId) -> Option<&mut Field> {
        self.items.iter_mut().find(|f| f.id == id)
    }

    pub fn at(&self, cell: Cell) -> Option<(&Field, &FieldCell)> {
        if let Some(&(fi, ci)) = self.by_cell.get(&cell) {
            return self.items.get(fi).and_then(|f| f.cells.get(ci).map(|c| (f, c)));
        }
        if self.by_cell.is_empty() && !self.items.is_empty() {
            for f in &self.items {
                if let Some(c) = f.cells.iter().find(|c| c.cell == cell) {
                    return Some((f, c));
                }
            }
        }
        None
    }

    pub fn field_at(&self, cell: Cell) -> Option<FieldId> {
        self.at(cell).map(|(f, _)| f.id)
    }

    pub fn of_seedbed(&self, seedbed: BuildingId) -> impl Iterator<Item = &Field> {
        self.items.iter().filter(move |f| f.seedbed == seedbed)
    }

    pub fn stock(&self, seedbed: BuildingId, sp: Species) -> u16 {
        self.stocks.get(&seedbed).and_then(|m| m.get(&sp)).copied().unwrap_or(0)
    }

    pub fn total_stock(&self, seedbed: BuildingId) -> u16 {
        self.stocks.get(&seedbed).map_or(0, |m| m.values().copied().sum())
    }

    pub fn seedbed_species(&self, seedbed: BuildingId) -> Vec<(Species, u16)> {
        let mut set: std::collections::BTreeSet<Species> = self.stocks.get(&seedbed).into_iter().flat_map(|m| m.keys().copied()).collect();
        set.extend(self.of_seedbed(seedbed).map(|f| f.species));
        set.into_iter().map(|sp| (sp, self.stock(seedbed, sp))).collect()
    }

    pub fn species_stock(&self, sp: Species) -> u16 {
        self.stocks.values().filter_map(|m| m.get(&sp).copied()).sum()
    }

    pub fn add_stock(&mut self, seedbed: BuildingId, sp: Species, n: u16) -> u16 {
        let room = (SEEDBED_CAPACITY as u16).saturating_sub(self.total_stock(seedbed));
        let add = n.min(room);
        if add > 0 {
            *self.stocks.entry(seedbed).or_default().entry(sp).or_insert(0) += add;
        }
        add
    }

    pub fn take_stock(&mut self, seedbed: BuildingId, sp: Species) -> bool {
        let Some(m) = self.stocks.get_mut(&seedbed) else { return false };
        let Some(v) = m.get_mut(&sp).filter(|v| **v > 0) else { return false };
        *v -= 1;
        if *v == 0 { m.remove(&sp); }
        true
    }

    pub fn tree_boost(&self, cell: Cell, tree: Tree) -> Option<f32> {
        let (f, fc) = self.at(cell)?;
        (f.species == Species::Tree(tree) && fc.boost > 0.0).then_some(fc.boost)
    }

    pub fn plant_boost(&self, cell: Cell, plant: Plant) -> Option<f32> {
        let (f, fc) = self.at(cell)?;
        (f.species == Species::Plant(plant) && fc.boost > 0.0).then_some(fc.boost)
    }

    pub fn is_irrigated_for(&self, cell: Cell, plant: Plant) -> bool {
        self.at(cell).is_some_and(|(f, _)| f.species == Species::Plant(plant) && f.irrigated)
    }

    pub fn allows_gather(&self, r: &Resource, continuing: bool) -> bool {
        if let Some((f, _)) = self.at(r.cell) && f.species.matches_resource(r) {
            return if continuing && r.kind.is_food_plant() {
                f.harvest != HarvestAt::Never
            } else {
                f.harvest.permits(f.species, r)
            };
        }
        !r.kind.is_tree() || crate::forestry::cuttable(r, crate::forestry::MATURE_AGE)
    }

    pub fn remove_field(&mut self, id: FieldId) -> bool {
        let before = self.items.len();
        self.items.retain(|f| f.id != id);
        if self.items.len() != before {
            self.rebuild_index();
            self.revision = self.revision.wrapping_add(1);
            true
        } else {
            false
        }
    }

    pub fn remove_seedbed(&mut self, seedbed: BuildingId) {
        self.stocks.remove(&seedbed);
        let before = self.items.len();
        self.items.retain(|f| f.seedbed != seedbed);
        if self.items.len() != before {
            self.rebuild_index();
            self.revision = self.revision.wrapping_add(1);
        }
    }
}

fn near4((x, y): Cell) -> [Cell; 4] {
    [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)]
}

pub fn touches_water(sim: &SimState, c: Cell) -> bool {
    near4(c).iter().any(|&(nx, ny)| sim.water.depth.get(nx, ny).is_some_and(|&d| d >= WET_DEPTH))
}

fn field_irrigated(sim: &SimState, f: &Field) -> bool {
    match f.species {
        Species::Plant(p) if p.aquatic() => {
            let max_d = p.spec().max_depth;
            let min_d = p.spec().min_depth.max(WET_DEPTH);
            let wet = f.cells.iter().filter(|fc| sim.water.depth.get(fc.cell.0, fc.cell.1).is_some_and(|&d| d >= min_d && d <= max_d)).count();
            wet * 2 >= f.cells.len().max(1)
        }
        _ => f.cells.iter().any(|fc| touches_water(sim, fc.cell)),
    }
}

fn cell_water_x(sim: &SimState, sp: Species, irrigated: bool, c: Cell) -> f32 {
    if sp.aquatic() {
        if irrigated { MOIST_GROWTH } else { DRY_GROWTH }
    } else if irrigated {
        IRRIGATED_GROWTH
    } else if crate::forestry::moisture_at(sim, c) >= crate::resources::WET_MOISTURE {
        MOIST_GROWTH
    } else {
        DRY_GROWTH
    }
}

fn cell_soil_x(sim: &SimState, sp: Species, c: Cell) -> f32 {
    if sp.aquatic() { 1.0 } else { 0.82 + 0.36 * crate::forestry::soil_fertility_at(sim, c) }
}

fn update_boosts(sim: &SimState, f: &mut Field) {
    let tended_x = 1.0 + f.tended * TENDED_BONUS;
    for fc in &mut f.cells {
        let wx = cell_water_x(sim, f.species, f.irrigated, fc.cell);
        let sx = cell_soil_x(sim, f.species, fc.cell);
        let loam_x = if f.species.aquatic() { 1.0 } else { 1.0 + fc.loam * LOAM_BONUS };
        fc.boost = wx * sx * loam_x * tended_x;
    }
}

fn refresh_field(sim: &SimState, f: &mut Field) -> bool {
    let was = f.irrigated;
    f.irrigated = field_irrigated(sim, f);
    update_boosts(sim, f);
    was != f.irrigated
}

pub fn step(sim: &mut SimState, dt_days: f32, new_day: bool) {
    sim.fields.ensure_index();
    if sim.fields.items.is_empty() {
        return;
    }
    let mut changed = false;
    let mut items = std::mem::take(&mut sim.fields.items);
    for f in &mut items {
        if dt_days > 0.0 {
            f.tended = (f.tended - TENDED_DECAY_PER_DAY * dt_days).max(0.0);
            if !f.species.aquatic() {
                for fc in &mut f.cells {
                    let prev = (fc.loam * 4.0) as u8;
                    fc.loam = (fc.loam - LOAM_DECAY_PER_DAY * dt_days).max(0.0);
                    if (fc.loam * 4.0) as u8 != prev { changed = true; }
                }
            }
        }
        if new_day || f.cells.first().is_some_and(|c| c.boost <= 0.0) {
            changed |= refresh_field(sim, f);
        } else {
            update_boosts(sim, f);
        }
    }
    sim.fields.items = items;
    if changed {
        sim.fields.revision = sim.fields.revision.wrapping_add(1);
    }
}

pub fn flora_species(sim: &SimState) -> (Vec<Tree>, Vec<Plant>, Vec<Plant>) {
    let map = if sim.resources.flora.is_empty() { "default" } else { sim.resources.flora.as_str() };
    let tmix = crate::trees::flora(map);
    let pmix = crate::plants::flora(map);
    let trees = Tree::all().filter(|t| {
        let m = tmix[t.index()];
        m.dry > 0.0 || m.wet > 0.0 || m.upland > 0.0 || m.open > 0.0
    }).collect();
    let land = Plant::all().filter(|p| !p.aquatic() && pmix[p.index()] > 0.0).collect();
    let water = Plant::all().filter(|p| p.aquatic() && pmix[p.index()] > 0.0).collect();
    (trees, land, water)
}

pub fn in_seedbed_range(sim: &SimState, seedbed: BuildingId, c: Cell) -> bool {
    let Some(b) = sim.buildings.building(seedbed) else { return false };
    let (w, h) = b.kind.spec().footprint;
    let ctr = (b.pos.0 + w / 2, b.pos.1 + h / 2);
    c.0.abs_diff(ctr.0).max(c.1.abs_diff(ctr.1)) <= FIELD_RANGE
}

pub fn completed_seedbeds(sim: &SimState) -> impl Iterator<Item = &crate::buildings::Building> {
    sim.buildings.buildings.iter().filter(|b| b.kind.is_seedbed() && b.is_complete())
}

pub fn seedbed_for_cells(sim: &SimState, cells: &[Cell]) -> Option<BuildingId> {
    if cells.is_empty() { return None; }
    let (sx, sy) = cells.iter().fold((0usize, 0usize), |(ax, ay), c| (ax + c.0, ay + c.1));
    let mid = (sx / cells.len(), sy / cells.len());
    completed_seedbeds(sim)
        .filter(|b| cells.iter().all(|&c| in_seedbed_range(sim, b.id, c)))
        .min_by_key(|b| {
            let (w, h) = b.kind.spec().footprint;
            let ctr = (b.pos.0 + w / 2, b.pos.1 + h / 2);
            (ctr.0.abs_diff(mid.0).pow(2) + ctr.1.abs_diff(mid.1).pow(2), b.id)
        })
        .map(|b| b.id)
}

pub fn cell_fit_any(sim: &SimState, sp: Species, c: Cell) -> CellFit {
    let Some(sb) = completed_seedbeds(sim).find(|b| in_seedbed_range(sim, b.id, c)).map(|b| b.id) else {
        return CellFit::Invalid;
    };
    cell_fit(sim, sb, sp, c)
}

pub fn box_area(a: Cell, b: Cell) -> crate::work::Area {
    crate::work::Area { min: (a.0.min(b.0), a.1.min(b.1)), max: (a.0.max(b.0), a.1.max(b.1)) }
}

pub fn box_cells(a: Cell, b: Cell) -> (usize, usize, Vec<Cell>) {
    let ar = box_area(a, b);
    let (w, h) = (ar.max.0 - ar.min.0 + 1, ar.max.1 - ar.min.1 + 1);
    let cells = if w * h <= MAX_FIELD_CELLS {
        (ar.min.1..=ar.max.1).flat_map(|y| (ar.min.0..=ar.max.0).map(move |x| (x, y))).collect()
    } else {
        Vec::new()
    };
    (w, h, cells)
}

pub fn check_box(sim: &SimState, sp: Species, a: Cell, b: Cell) -> Result<(BuildingId, Vec<Cell>), &'static str> {
    let (w, h, cells) = box_cells(a, b);
    if w * h < MIN_FIELD_CELLS { return Err("Too small"); }
    if w * h > MAX_FIELD_CELLS { return Err("Too large"); }
    let Some(sb) = seedbed_for_cells(sim, &cells) else { return Err("Out of seedbed range") };
    if cells.iter().any(|&c| cell_fit(sim, sb, sp, c) == CellFit::Invalid) { return Err("Blocked"); }
    Ok((sb, cells))
}

pub fn cell_fit(sim: &SimState, seedbed: BuildingId, sp: Species, c: Cell) -> CellFit {
    let n = sim.world.size;
    if c.0 >= n || c.1 >= n || !sim.fog.explored(c) || !in_seedbed_range(sim, seedbed, c) {
        return CellFit::Invalid;
    }
    if sim.fields.at(c).is_some()
        || sim.resources.boulder_at(c)
        || sim.water.has_dam(c.0, c.1)
        || sim.buildings.buildings.iter().any(|b| b.blocks_cell(c))
    {
        return CellFit::Invalid;
    }
    if let Species::Plant(p) = sp && p.aquatic() {
        return if crate::wetland::suits(sim, p, c) { CellFit::Ideal } else { CellFit::Invalid };
    }
    let dry = sim.water.depth.get(c.0, c.1).is_some_and(|&d| d < WET_DEPTH)
        && !sim.world.river.get(c.0, c.1).copied().unwrap_or(false)
        && !sim.world.lake.get(c.0, c.1).copied().unwrap_or(false);
    if !dry { return CellFit::Invalid; }
    let ideal = touches_water(sim, c) || match sp {
        Species::Tree(_) => crate::forestry::moisture_at(sim, c) >= crate::resources::WET_MOISTURE,
        Species::Plant(p) => crate::wetland::suits(sim, p, c),
    };
    if ideal { CellFit::Ideal } else { CellFit::Workable }
}

fn connected(cells: &[Cell]) -> bool {
    let Some(&first) = cells.first() else { return false };
    let set: HashSet<Cell> = cells.iter().copied().collect();
    let mut seen = HashSet::with_capacity(set.len());
    let mut q = VecDeque::new();
    seen.insert(first);
    q.push_back(first);
    while let Some(c) = q.pop_front() {
        for n in near4(c) {
            if set.contains(&n) && seen.insert(n) {
                q.push_back(n);
            }
        }
    }
    seen.len() == set.len()
}

pub fn place_field(sim: &mut SimState, seedbed: BuildingId, species: Species, raw_cells: &[Cell]) -> Result<FieldId, SimError> {
    let Some(b) = sim.buildings.building(seedbed) else {
        return Err(SimError::InvalidCommand("No such seedbed".into()));
    };
    if !b.kind.is_seedbed() || !b.is_complete() {
        return Err(SimError::InvalidCommand("Seedbed must be finished first".into()));
    }
    let mut cells = Vec::new();
    let mut seen = HashSet::new();
    for &c in raw_cells {
        if seen.insert(c) {
            cells.push(c);
        }
    }
    if cells.len() < MIN_FIELD_CELLS {
        return Err(SimError::InvalidCommand(format!("Field needs at least {MIN_FIELD_CELLS} cells")));
    }
    if cells.len() > MAX_FIELD_CELLS {
        return Err(SimError::InvalidCommand(format!("Field can be at most {MAX_FIELD_CELLS} cells")));
    }
    if cells.iter().any(|&c| cell_fit(sim, seedbed, species, c) == CellFit::Invalid) {
        return Err(SimError::InvalidCommand("Some field cells are blocked, wet, or out of range".into()));
    }
    if !connected(&cells) {
        return Err(SimError::InvalidCommand("Field cells must be connected".into()));
    }
    sim.fields.next_id += 1;
    let id = FieldId(sim.fields.next_id);
    let mut field = Field {
        id,
        seedbed,
        species,
        cells: cells.into_iter().map(|cell| FieldCell { cell, loam: 0.0, boost: 1.0 }).collect(),
        tended: 0.0,
        irrigated: false,
        harvest: HarvestAt::default(),
    };
    refresh_field(sim, &mut field);
    sim.fields.items.push(field);
    sim.fields.rebuild_index();
    sim.fields.revision = sim.fields.revision.wrapping_add(1);
    Ok(id)
}

pub fn set_harvest(sim: &mut SimState, id: FieldId, harvest: HarvestAt) -> Result<(), SimError> {
    let Some(f) = sim.fields.get_mut(id) else {
        return Err(SimError::InvalidCommand("No such field".into()));
    };
    f.harvest = harvest;
    Ok(())
}

pub fn remove_field(sim: &mut SimState, id: FieldId) -> Result<(), SimError> {
    if sim.fields.remove_field(id) {
        Ok(())
    } else {
        Err(SimError::InvalidCommand("No such field".into()))
    }
}

pub fn planted_count(sim: &SimState, f: &Field) -> usize {
    f.cells.iter().filter(|fc| sim.resources.at(fc.cell).any(|r| f.species.matches_resource(r))).count()
}

pub fn is_wild_source(sim: &SimState, sp: Species, r: &Resource) -> bool {
    sim.fog.explored(r.cell) && sim.fields.at(r.cell).is_none() && match sp {
        Species::Tree(t) => r.kind.is_tree() && r.species == Some(t) && r.stage() == Some(crate::forestry::TreeStage::Seedling),
        Species::Plant(p) => r.kind.is_food_plant() && r.plant == Some(p) && !r.seedling && r.amount >= 0.5 * r.max_amount,
    }
}

pub fn wild_count(sim: &SimState, sp: Species) -> usize {
    sim.resources.items().iter().filter(|r| is_wild_source(sim, sp, r)).count()
}

fn breakdown(water_x: f32, soil_x: f32, loam_avg: f32, tended: f32, irrigated: bool) -> GrowthBreakdown {
    let total = water_x * soil_x * (1.0 + loam_avg * LOAM_BONUS) * (1.0 + tended * TENDED_BONUS);
    let moist = !irrigated && water_x >= (MOIST_GROWTH + DRY_GROWTH) * 0.5;
    GrowthBreakdown { total, water_x, loam_avg, tended, irrigated, moist }
}

pub fn cell_breakdown(sim: &SimState, cell: Cell, sp: Species) -> Option<(FieldId, GrowthBreakdown)> {
    let (f, fc) = sim.fields.at(cell)?;
    if f.species != sp { return None; }
    let water_x = cell_water_x(sim, f.species, f.irrigated, cell);
    let soil_x = cell_soil_x(sim, f.species, cell);
    let loam_avg = if f.species.aquatic() { 0.0 } else { fc.loam };
    Some((f.id, breakdown(water_x, soil_x, loam_avg, f.tended, f.irrigated)))
}

pub fn growth_breakdown(sim: &SimState, f: &Field) -> GrowthBreakdown {
    let n = f.cells.len().max(1) as f32;
    let water_x = f.cells.iter().map(|fc| cell_water_x(sim, f.species, f.irrigated, fc.cell)).sum::<f32>() / n;
    let soil_x = f.cells.iter().map(|fc| cell_soil_x(sim, f.species, fc.cell)).sum::<f32>() / n;
    let loam_avg = if f.species.aquatic() { 0.0 } else { f.avg_loam() };
    breakdown(water_x, soil_x, loam_avg, f.tended, f.irrigated)
}
