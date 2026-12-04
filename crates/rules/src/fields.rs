pub use crate::tuning::fields::*;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use crate::buildings::{BuildingId, WET_DEPTH};
use crate::ecology::HabitatMap;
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
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Field {
    pub id: FieldId,
    pub seedbed: BuildingId,
    pub species: Species,
    pub cells: Vec<FieldCell>,
    pub tended: f32,
    #[serde(rename = "irrigated")]
    _irrigated: bool,
    #[serde(default)]
    pub harvest: HarvestAt,
}

impl Field {
    pub fn new(id: FieldId, seedbed: BuildingId, species: Species, cells: Vec<FieldCell>) -> Self {
        Self { id, seedbed, species, cells, tended: 0.0, _irrigated: false, harvest: HarvestAt::default() }
    }

    pub fn centre(&self) -> Cell {
        if self.cells.is_empty() { return (0, 0); }
        let (sx, sy) = self.cells.iter().fold((0usize, 0usize), |(ax, ay), c| (ax + c.cell.0, ay + c.cell.1));
        (sx / self.cells.len(), sy / self.cells.len())
    }

    fn cultivation(&self, cell: &FieldCell) -> f32 {
        let loam = if self.species.aquatic() { 0.0 } else { cell.loam };
        (1.0 + loam * LOAM_BONUS) * (1.0 + self.tended * TENDED_BONUS)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GrowthBreakdown {
    pub total: f32,
    pub suitable: usize,
    pub loam_avg: f32,
    pub tended: f32,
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

    pub fn cultivation(&self, cell: Cell, species: Species) -> f32 {
        self.at(cell)
            .filter(|(f, _)| f.species == species)
            .map_or(1.0, |(f, fc)| f.cultivation(fc))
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

pub fn step(sim: &mut SimState, dt_days: f32) {
    sim.fields.ensure_index();
    if dt_days == 0.0 { return; }
    let mut changed = false;
    for f in &mut sim.fields.items {
        f.tended = (f.tended - TENDED_DECAY_PER_DAY * dt_days).max(0.0);
        if f.species.aquatic() { continue; }
        for fc in &mut f.cells {
            let prev = (fc.loam * 4.0) as u8;
            fc.loam = (fc.loam - LOAM_DECAY_PER_DAY * dt_days).max(0.0);
            changed |= (fc.loam * 4.0) as u8 != prev;
        }
    }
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
    let habitat = HabitatMap::of(sim);
    if habitat.suits(sp, c) {
        if sp.is_tree() && habitat.moisture(c) < crate::resources::WET_MOISTURE {
            CellFit::Workable
        } else {
            CellFit::Ideal
        }
    } else if !sp.aquatic() && habitat.depth(c) < WET_DEPTH {
        CellFit::Workable
    } else {
        CellFit::Invalid
    }
}

pub fn can_plant(sim: &SimState, species: Species, cell: Cell) -> bool {
    HabitatMap::of(sim).suits(species, cell)
        && !sim.buildings.buildings.iter().any(|b| b.blocks_cell(cell))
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
    let cells = cells.into_iter().map(|cell| FieldCell { cell, loam: 0.0 }).collect();
    sim.fields.items.push(Field::new(id, seedbed, species, cells));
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

pub fn cell_breakdown(sim: &SimState, cell: Cell, species: Species) -> Option<GrowthBreakdown> {
    let (f, fc) = sim.fields.at(cell)?;
    (f.species == species).then(|| cell_growth(HabitatMap::of(sim), f, fc))
}

fn cell_growth(habitat: HabitatMap<'_>, f: &Field, fc: &FieldCell) -> GrowthBreakdown {
    let base = habitat.base_growth(f.species, fc.cell);
    GrowthBreakdown {
        total: base.unwrap_or_default() * f.cultivation(fc),
        suitable: usize::from(base.is_some()),
        loam_avg: fc.loam,
        tended: f.tended,
    }
}

pub fn growth_breakdown(sim: &SimState, f: &Field) -> GrowthBreakdown {
    let habitat = HabitatMap::of(sim);
    let mut summary = GrowthBreakdown { tended: f.tended, ..GrowthBreakdown::default() };
    for fc in &f.cells {
        let cell = cell_growth(habitat, f, fc);
        summary.total += cell.total;
        summary.suitable += cell.suitable;
        summary.loam_avg += cell.loam_avg;
    }
    let n = f.cells.len().max(1) as f32;
    summary.total /= n;
    summary.loam_avg /= n;
    summary
}
