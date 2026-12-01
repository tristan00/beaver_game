include!(concat!(env!("OUT_DIR"), "/forestry_constants.rs"));
use std::collections::{HashSet, VecDeque};

use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg32;

use crate::grid::{Grid, VegetationGrid, WaterGrid};
use crate::resources::{Resource, ResourceId};
use crate::trees::Tree;
use crate::water::Cell;
use crate::{SimError, SimState};

const FLOOD_GRID_EVERY_DAYS: f32 = 0.25;
pub const COVER_STEPS: f32 = 64.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum TreeStage {
    Seedling,
    Young,
    Mature,
    Old,
    Snag,
}

impl TreeStage {
    pub const ALL: [TreeStage; 5] = [TreeStage::Seedling, TreeStage::Young, TreeStage::Mature, TreeStage::Old, TreeStage::Snag];

    pub fn of_age(age: f32) -> TreeStage {
        if age < YOUNG_AGE {
            TreeStage::Seedling
        } else if age < MATURE_AGE {
            TreeStage::Young
        } else if age < OLD_AGE {
            TreeStage::Mature
        } else {
            TreeStage::Old
        }
    }

    pub fn fell_yield(self, species: Tree) -> Option<(f32, f32, f32)> {
        let (logs, branches, bark) = match self {
            TreeStage::Seedling => return None,
            TreeStage::Young => (YOUNG_LOGS, YOUNG_BRANCHES, YOUNG_BARK),
            TreeStage::Mature => (crate::resources::TREE_LOGS, crate::resources::TREE_BRANCHES, crate::resources::TREE_BARK),
            TreeStage::Old => (OLD_LOGS, OLD_BRANCHES, OLD_BARK),
            TreeStage::Snag => (0.0, SNAG_BRANCHES, 0.0),
        };
        let sp = species.spec();
        Some((logs * sp.logs, branches * sp.branches, bark * sp.bark))
    }

    pub fn is_grown(self) -> bool {
        matches!(self, TreeStage::Young | TreeStage::Mature | TreeStage::Old)
    }
}

impl Resource {
    pub fn stage(&self) -> Option<TreeStage> {
        match self.kind {
            k if k.is_tree() && self.snag => Some(TreeStage::Snag),
            k if k.is_tree() => Some(TreeStage::of_age(self.age_days)),
            _ => None,
        }
    }

    pub fn is_seedling(&self) -> bool {
        if self.kind.is_tree() { self.stage() == Some(TreeStage::Seedling) } else { self.kind.is_food_plant() && self.seedling }
    }
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Forestry {
    pub history: VecDeque<(f64, usize)>,
    pub vegetation: VegetationGrid,
    pub flood_days: Grid<f32>,
    flood_pending_days: f32,
    #[serde(skip)]
    told: crate::grid::Own<crate::grid::Told<f32>>,
    #[serde(skip)]
    moisture: std::sync::Arc<Vec<f32>>,
    #[serde(skip)]
    moisture_nav: Option<u64>,
    #[serde(skip)]
    ecology_nav: Option<u64>,
    #[serde(skip)]
    surface_span: Option<(f32, f32)>,
    day: Option<i64>,
    rng: Pcg32,
}

crate::grid::clone_fields!(Forestry {
    history, vegetation, flood_days, flood_pending_days, told,
    moisture, moisture_nav, ecology_nav, surface_span, day, rng
});

impl Forestry {
    pub fn new(seed: u64, size: usize) -> Self {
        Forestry {
            history: VecDeque::new(),
            vegetation: Grid::new(size, size, 0.0),
            flood_days: Grid::new(size, size, 0.0),
            flood_pending_days: 0.0,
            told: Default::default(),
            moisture: Default::default(),
            moisture_nav: None,
            ecology_nav: None,
            surface_span: None,
            day: None,
            rng: Pcg32::seed_from_u64(seed ^ 0xF0E5_7E1D),
        }
    }

    pub fn set_forest(&mut self, density: &Grid<f32>) {
        let n = self.vegetation.width();
        if density.width() != n || density.height() != n { return; }
        for (cell, &d) in self.vegetation.cells_unmarked().iter_mut().zip(density.as_slice()) {
            *cell = d.clamp(0.0, 1.0);
        }
        self.told.0.note(&mut self.vegetation, None, |a, b| (a - b).abs() > 1.0 / COVER_STEPS);
    }

    pub fn step_flood_days(&mut self, dt_days: f32, water: &WaterGrid) -> Result<(), SimError> {
        if !dt_days.is_finite() || dt_days < 0.0 {
            return Err(SimError::InvalidDt(dt_days));
        }
        let n = self.vegetation.width();
        if water.width() != n || water.height() != n {
            return Err(SimError::InvalidCommand(format!(
                "water grid {}x{} does not match forestry size {n}", water.width(), water.height())));
        }
        if dt_days == 0.0 { return Ok(()); }
        self.flood_pending_days += dt_days;
        if self.flood_pending_days < FLOOD_GRID_EVERY_DAYS { return Ok(()); }
        let due = std::mem::take(&mut self.flood_pending_days);
        let mut changed = false;
        for (fd, &depth) in self.flood_days.cells_raw().iter_mut().zip(water.as_slice()) {
            let next = if depth > crate::tuning::ecology::FLOOD_DEPTH { *fd + due } else if *fd > 0.0 { (*fd - crate::tuning::ecology::FLOOD_DAYS_DRAIN_RATE * due).max(0.0) } else { 0.0 };
            if next.to_bits() != fd.to_bits() {
                *fd = next;
                changed = true;
            }
        }
        if changed {
            self.flood_days.bump_data();
        }
        Ok(())
    }
}

pub fn start_age(seed: u64, cell: Cell) -> f32 {
    let mut h = seed ^ 0xA6E5_7A6E_u64 ^ ((cell.0 as u64) << 32) ^ (cell.1 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut next = || {
        h = h.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = h;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    };
    let (u, v) = (next(), next());
    if u < START_SEEDLING_SHARE {
        v * YOUNG_AGE
    } else if u < START_YOUNG_SHARE {
        YOUNG_AGE + v * (MATURE_AGE - YOUNG_AGE)
    } else if u < START_OLD_CUMULATIVE_SHARE {
        OLD_AGE + v * START_OLD_SPREAD_YEARS * crate::calendar::YEAR_DAYS as f32
    } else {
        MATURE_AGE + v * (START_MATURE_MAX_YEARS * crate::calendar::YEAR_DAYS as f32 - MATURE_AGE)
    }
}

pub fn drown_days(stage: TreeStage, species: Tree) -> f32 {
    let base = match stage {
        TreeStage::Seedling => SEEDLING_FLOOD_DAYS,
        TreeStage::Young => crate::tuning::ecology::DROWN_FLOOD_DAYS,
        TreeStage::Mature | TreeStage::Old | TreeStage::Snag => MATURE_DROWN_DAYS,
    };
    base * species.spec().flood
}

pub fn drowning(sim: &SimState, r: &Resource) -> Option<f32> {
    let sp = r.species?;
    let stage = r.stage().filter(|s| *s != TreeStage::Snag)?;
    let dp = sim.water.depth.get(r.cell.0, r.cell.1).copied().unwrap_or(0.0);
    if dp <= sp.spec().max_depth {
        return None;
    }
    let fd = sim.forestry.flood_days.get(r.cell.0, r.cell.1).copied().unwrap_or(0.0);
    Some((fd / drown_days(stage, sp)).clamp(0.0, 1.0))
}

pub fn moisture_at(sim: &SimState, cell: Cell) -> f32 {
    let n = sim.forestry.vegetation.width();
    if cell.0 < n && cell.1 < n && sim.forestry.moisture.len() == n * n {
        sim.forestry.moisture[cell.1 * n + cell.0]
    } else {
        sim.world.moisture.get(cell.0, cell.1).copied().unwrap_or(0.0)
    }
}

fn growth_for_moisture(m: f32) -> f32 {
    let t = ((m - DRY_MOISTURE) / (crate::resources::WET_MOISTURE - DRY_MOISTURE)).clamp(0.0, 1.0);
    DRY_GROWTH + (MOIST_GROWTH - DRY_GROWTH) * t
}

pub fn ground_growth(sim: &SimState, cell: Cell) -> f32 {
    growth_for_moisture(moisture_at(sim, cell))
}

pub fn days_to_next_stage(sim: &SimState, r: &Resource) -> Option<(TreeStage, f32)> {
    let sp = r.species?;
    let (next, at) = match r.stage()? {
        TreeStage::Seedling => (TreeStage::Young, YOUNG_AGE),
        TreeStage::Young => (TreeStage::Mature, MATURE_AGE),
        TreeStage::Mature => (TreeStage::Old, OLD_AGE),
        TreeStage::Old | TreeStage::Snag => return None,
    };
    let mult = sim.fields.tree_boost(r.cell, sp).unwrap_or_else(|| ground_growth(sim, r.cell));
    let rate = mult * sp.spec().growth;
    Some((next, (at - r.age_days).max(0.0) / rate.max(1e-3)))
}

pub fn clear_drowned(sim: &mut SimState) {
    let depth = &sim.water.depth;
    sim.resources.keep(|r| {
        !r.kind.is_tree() || r.species.is_none_or(|sp| depth.get(r.cell.0, r.cell.1).is_none_or(|d| *d <= sp.spec().max_depth))
    });
}

pub fn fellable(r: &Resource) -> bool {
    r.kind.is_tree() && r.stage() != Some(TreeStage::Seedling)
}

pub fn cuttable(r: &Resource, min_age: f32) -> bool {
    fellable(r) && (r.snag || r.age_days >= min_age)
}

pub fn init(sim: &mut SimState) {
    let n = sim.world.size;
    let f = &mut sim.forestry;
    if f.vegetation.width() != n || f.vegetation.height() != n {
        f.vegetation = Grid::new(n, n, 0.0);
        f.flood_days = Grid::new(n, n, 0.0);
    }
    f.day = Some(sim.time_days.floor() as i64);
    refresh_moisture(sim);
    derive_ecology(sim);
}

pub fn step(sim: &mut SimState, dt_days: f32) {
    let n = sim.world.size;
    if sim.forestry.moisture.len() != n * n {
        init(sim);
    }
    let _ = dt_days;
    let today = sim.time_days.floor() as i64;
    let last = *sim.forestry.day.get_or_insert(today);
    for d in last + 1..=today {
        daily(sim, d);
    }
    sim.forestry.day = Some(today.max(last));
}

fn chance(rng: &mut Pcg32, p: f32) -> bool {
    ((rng.next_u32() >> 8) as f32 / (1u32 << 24) as f32) < p
}

fn is_dry(sim: &SimState, cell: Cell) -> bool {
    sim.water.depth.get(cell.0, cell.1).is_some_and(|d| *d < crate::buildings::WET_DEPTH)
        && !sim.water.has_dam(cell.0, cell.1)
        && !sim.world.river.get(cell.0, cell.1).copied().unwrap_or(false)
        && !sim.world.lake.get(cell.0, cell.1).copied().unwrap_or(false)
}

fn canopy_counts(sim: &SimState) -> Vec<u8> {
    let n = sim.world.size;
    if n == 0 { return Vec::new(); }
    let r = 3usize;
    let mut tree = vec![0u8; n * n];
    for res in sim.resources.items().iter().filter(|res| res.stage().is_some_and(TreeStage::is_grown)) {
        if res.cell.0 < n && res.cell.1 < n {
            tree[res.cell.1 * n + res.cell.0] = 1;
        }
    }
    let mut across = vec![0u8; n * n];
    let mut pref = vec![0u16; n + 1];
    for y in 0..n {
        let row = y * n;
        for x in 0..n { pref[x + 1] = pref[x] + tree[row + x] as u16; }
        for x in 0..n { across[row + x] = (pref[(x + r).min(n - 1) + 1] - pref[x.saturating_sub(r)]) as u8; }
    }
    let mut out = vec![0u8; n * n];
    let mut col = vec![0u16; n];
    for y in 0..=r.min(n - 1) {
        let row = y * n;
        for x in 0..n { col[x] += across[row + x] as u16; }
    }
    for y in 0..n {
        let row = y * n;
        for x in 0..n { out[row + x] = col[x].min(255) as u8; }
        if y + r + 1 < n {
            let add = (y + r + 1) * n;
            for x in 0..n { col[x] += across[add + x] as u16; }
        }
        if y >= r {
            let sub = (y - r) * n;
            for x in 0..n { col[x] -= across[sub + x] as u16; }
        }
    }
    out
}

fn daily(sim: &mut SimState, day: i64) {
    refresh_moisture(sim);
    let growth = sim.water.sky.vegetation_growth(day as f64 - 0.5);
    let n = sim.world.size;
    let canopy = canopy_counts(sim);
    let mut gone: HashSet<ResourceId> = HashSet::new();
    let mut seeds: Vec<(Cell, Tree)> = Vec::new();
    let mut grown_changed = false;
    let depth = &sim.water.depth;
    let fields = &sim.fields;
    {
        let f = &mut sim.forestry;
        sim.resources.each_mut(|r| {
            if !r.kind.is_tree() {
                return;
            }
            let (x, y) = r.cell;
            let sp = r.species.expect("a tree has a species");
            let fd = f.flood_days.get(x, y).copied().unwrap_or(0.0);
            let dp = depth.get(x, y).copied().unwrap_or(0.0);
            if r.snag {
                r.age_days += 1.0;
                let rot = if dp > crate::tuning::ecology::FLOOD_DEPTH { SNAG_WATER_ROT_DAYS } else { SNAG_ROT_DAYS };
                if r.age_days >= rot {
                    gone.insert(r.id);
                }
                return;
            }
            let stage = TreeStage::of_age(r.age_days);
            if dp > sp.spec().max_depth && fd >= drown_days(stage, sp) {
                if matches!(stage, TreeStage::Seedling | TreeStage::Young) {
                    gone.insert(r.id);
                } else {
                    r.snag = true;
                    r.age_days = 0.0;
                }
                if stage.is_grown() { grown_changed = true; }
                return;
            }
            let nearby = if x < n && y < n { canopy[y * n + x] } else { 0 };
            let field_boost = fields.tree_boost(r.cell, sp);
            if growth > 0.0 {
                if field_boost.is_none() && stage == TreeStage::Seedling && nearby >= 3 && chance(&mut f.rng, SEEDLING_SHADE_DEATH * growth * (nearby - 2) as f32) {
                    gone.insert(r.id);
                    return;
                }
                let m = if x < n && y < n { f.moisture[y * n + x] } else { 0.5 };
                let mult = field_boost.unwrap_or_else(|| growth_for_moisture(m));
                r.age_days += growth * mult * sp.spec().growth;
            }
            let new_stage = TreeStage::of_age(r.age_days);
            if stage.is_grown() != new_stage.is_grown() {
                grown_changed = true;
            }
            let death = match new_stage {
                TreeStage::Old => OLD_DEATH_CHANCE,
                TreeStage::Mature => MATURE_DEATH_CHANCE,
                _ => 0.0,
            };
            if death > 0.0 && chance(&mut f.rng, death) {
                r.snag = true;
                r.age_days = 0.0;
                grown_changed = true;
                return;
            }
            if growth > 0.0 && matches!(new_stage, TreeStage::Mature | TreeStage::Old) && chance(&mut f.rng, SPREAD_CHANCE * growth) {
                let range = if chance(&mut f.rng, 0.45) { SPREAD_WIND_RANGE as i64 } else { 4 };
                let span = (2 * range + 1) as u32;
                let dx = (f.rng.next_u32() % span) as i64 - range;
                let dy = (f.rng.next_u32() % span) as i64 - range;
                let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                if (dx != 0 || dy != 0) && nx >= 0 && ny >= 0 && (nx as usize) < n && (ny as usize) < n {
                    seeds.push(((nx as usize, ny as usize), sp));
                }
            }
        });
    }
    if grown_changed {
        sim.resources.bump_nav();
    }
    if !gone.is_empty() {
        sim.resources.keep(|r| !gone.contains(&r.id));
    }
    if !seeds.is_empty() {
        let mut occupied = vec![false; n * n];
        for c in sim.resources.taken_cells() {
            if c.0 < n && c.1 < n { occupied[c.1 * n + c.0] = true; }
        }
        for b in &sim.buildings.buildings {
            for c in b.cells() {
                if c.0 < n && c.1 < n { occupied[c.1 * n + c.0] = true; }
            }
        }
        let flora = if sim.resources.flora.is_empty() { "default" } else { sim.resources.flora.as_str() };
        let mix = crate::trees::flora(flora);
        let (low, high) = *sim.forestry.surface_span.get_or_insert_with(|| {
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for &h in sim.world.surface.as_slice() {
                lo = lo.min(h);
                hi = hi.max(h);
            }
            (lo, hi)
        });
        let span_h = (high - low).max(1.0);
        for (c, sp) in seeds {
            let idx = c.1 * n + c.0;
            if !occupied[idx] && is_dry(sim, c) {
                let k = canopy[idx];
                let light = match k { 0 => 1.0, 1 => 0.30, 2 => 0.06, 3 => 0.015, _ => 0.003 };
                let m = moisture_at(sim, c);
                let slope = sim.world.slope.get(c.0, c.1).copied().unwrap_or(0.0);
                let height = ((sim.world.surface.get(c.0, c.1).copied().unwrap_or(low) - low) / span_h).clamp(0.0, 1.0);
                let h = crate::trees::Habitat { moisture: m, slope, height, cover: if k == 0 { 30 } else { 10 } };
                let fit = crate::trees::affinity(mix, sp, h);
                let germ = (light * fit * growth_for_moisture(m)).min(1.0);
                if chance(&mut sim.forestry.rng, germ) {
                    sim.resources.add_tree(c, 0.0, sp);
                    occupied[idx] = true;
                }
            }
        }
    }
    let today = day as f64;
    let nav_rev = sim.resources.nav_revision();
    if grown_changed || sim.forestry.ecology_nav != Some(nav_rev) {
        derive_ecology(sim);
        sim.forestry.ecology_nav = Some(nav_rev);
    }
    record_history(sim, today);
}

pub(crate) fn refresh_moisture(sim: &mut SimState) {
    let n = sim.world.size;
    if n == 0 {
        return;
    }
    let nav_rev = sim.water.nav_revision;
    if sim.forestry.moisture_nav == Some(nav_rev) && sim.forestry.moisture.len() == n * n {
        return;
    }
    sim.forestry.moisture_nav = Some(nav_rev);
    let (depth, river, lake) = (sim.water.depth.as_slice(), sim.world.river.as_slice(), sim.world.lake.as_slice());
    let cap = (MOIST_RANGE * 2) as u16;
    let mut dist = vec![cap; n * n];
    for i in 0..n * n {
        if depth.get(i).is_some_and(|d| *d > crate::tuning::ecology::FLOOD_DEPTH)
            || river.get(i).copied().unwrap_or(false)
            || lake.get(i).copied().unwrap_or(false)
        {
            dist[i] = 0;
        }
    }
    for y in 0..n {
        for x in 0..n {
            let i = y * n + x;
            let mut d = dist[i];
            if x > 0 { d = d.min(dist[i - 1].saturating_add(1)); }
            if y > 0 { d = d.min(dist[i - n].saturating_add(1)); }
            dist[i] = d;
        }
    }
    for y in (0..n).rev() {
        for x in (0..n).rev() {
            let i = y * n + x;
            let mut d = dist[i];
            if x + 1 < n { d = d.min(dist[i + 1].saturating_add(1)); }
            if y + 1 < n { d = d.min(dist[i + n].saturating_add(1)); }
            dist[i] = d;
        }
    }
    let cell_m = sim.world.cell_m.max(0.1);
    let base = sim.world.moisture.as_slice();
    let moisture: Vec<f32> = dist.iter().enumerate().map(|(i, &d)| {
        let b = base.get(i).copied().unwrap_or(0.0);
        if d == 0 {
            1.0
        } else if d < cap {
            b.max((0.25 + 0.70 * (-(d as f32) * cell_m / MOIST_REACH_M).exp()).min(1.0))
        } else {
            b
        }
    }).collect();
    sim.forestry.moisture = std::sync::Arc::new(moisture);
}

fn derive_ecology(sim: &mut SimState) {
    let n = sim.forestry.vegetation.width();
    if n == 0 {
        return;
    }
    let mut cover = vec![0.0f32; n * n];
    for r in sim.resources.items().iter().filter(|r| r.stage().is_some_and(TreeStage::is_grown)) {
        if r.cell.0 < n && r.cell.1 < n {
            cover[r.cell.1 * n + r.cell.0] = 1.0;
        }
    }
    let mut across = vec![0.0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            let mut sum = cover[y * n + x];
            if x > 0 { sum += cover[y * n + x - 1]; }
            if x + 1 < n { sum += cover[y * n + x + 1]; }
            across[y * n + x] = sum;
        }
    }
    let mut g = Grid::new(n, n, 0.0f32);
    let share = g.as_mut_slice();
    for y in 0..n {
        let tall = 1 + (y > 0) as u32 + (y + 1 < n) as u32;
        for x in 0..n {
            let wide = 1 + (x > 0) as u32 + (x + 1 < n) as u32;
            let mut sum = across[y * n + x];
            if y > 0 { sum += across[(y - 1) * n + x]; }
            if y + 1 < n { sum += across[(y + 1) * n + x]; }
            share[y * n + x] = sum / (tall * wide) as f32;
        }
    }
    sim.forestry.set_forest(&g);
}

pub fn colony_mature_trees(sim: &SimState) -> Option<usize> {
    let h = crate::agents::colony_home(sim)?;
    Some(
        sim.resources
            .items()
            .iter()
            .filter(|r| r.cell.0.abs_diff(h.0).max(r.cell.1.abs_diff(h.1)) <= WATCH_RADIUS)
            .filter(|r| matches!(r.stage(), Some(TreeStage::Mature | TreeStage::Old)))
            .count(),
    )
}

fn record_history(sim: &mut SimState, today: f64) {
    let Some(count) = colony_mature_trees(sim) else { return };
    let h = &mut sim.forestry.history;
    h.push_back((today, count));
    while h.front().is_some_and(|(d, _)| *d < today - FALLING_DAYS) {
        h.pop_front();
    }
}

pub fn forest_trend(sim: &SimState) -> Option<(usize, usize)> {
    let h = &sim.forestry.history;
    let (first, last) = (h.front()?, h.back()?);
    (last.0 - first.0 >= FALLING_DAYS - 0.5).then_some((first.1, last.1))
}

