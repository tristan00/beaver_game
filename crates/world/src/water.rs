use crate::grid::{Grid, HeightGrid, WaterGrid};
use crate::worldgen::World;
use env::{BorderCondition, EnvConfig, EnvWorld, FaceControl, FaceDir};
use std::fmt;
pub use crate::tuning::water::*;

pub type Cell = (usize, usize);

const DAY_S: f64 = 86_400.0;
const WET_DEPTH: f32 = crate::tuning::buildings::WET_DEPTH;
const RIVERBED_WET: f32 = 0.005;

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Forcing {
    pub rain: f32,
    pub evaporation: f32,
    pub inflow: f32,
}

fn forcing_at(time: f64, sky: &crate::weather::Sky) -> Forcing {
    Forcing {
        rain: sky.at(time).rain,
        evaporation: sky.evaporation(time),
        inflow: sky.inflow(time),
    }
}

pub use crate::calendar::Season;

pub fn shore_step(depth: f32) -> u8 {
    (depth >= 0.005) as u8 + (depth >= 0.015) as u8 + (depth >= 0.025) as u8
}

pub const RIVERBED_STEPS: f32 = 16.0;
pub const DEPTH_STEP: f32 = 0.002;
pub const SPEED_STEP: f32 = 0.05;

#[derive(Debug, Default)]
struct Told {
    depth: crate::grid::Told<f32>,
    speed: crate::grid::Told<(f32, f32)>,
    riverbed: crate::grid::Told<f32>,
    wet: crate::grid::Due,
    bed: crate::grid::Due,
    on_request: bool,
}

const ICE_EVERY_DAYS: f64 = 0.25;
const FORCING_EVERY_S: f64 = 300.0;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WaterConfig {
    pub rain: f32,
    pub evaporation: f32,
    pub seepage: f32,
    pub dam_decay_per_day: f32,
    pub overtop_erosion: f32,
    pub overtop_depth: f32,
    pub ice_growth_per_day: f32,
    pub ice_melt_per_day: f32,
    pub open_edges: bool,
    pub manning: f32,
}

impl Default for WaterConfig {
    fn default() -> Self {
        Self {
            rain: RAIN,
            evaporation: EVAPORATION,
            seepage: SEEPAGE,
            dam_decay_per_day: DAM_DECAY_PER_DAY,
            overtop_erosion: OVERTOP_EROSION,
            overtop_depth: OVERTOP_DEPTH,
            ice_growth_per_day: ICE_GROWTH_PER_DAY,
            ice_melt_per_day: ICE_MELT_PER_DAY,
            open_edges: true,
            manning: MANNING_CHANNEL,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Source {
    pub x: usize,
    pub y: usize,
    pub rate: f32,
    pub seasonality: f32,
}

pub fn sources_for(world: &World) -> Vec<Source> {
    world
        .water_inputs
        .iter()
        .map(|inp| Source {
            x: inp.cell.0,
            y: inp.cell.1,
            rate: inp.rate,
            seasonality: 1.0,
        })
        .collect()
}

pub fn spill_head(q: f32, crest: f32) -> f32 {
    (q.max(0.0) / (WEIR * crest.max(1e-3))).powf(2.0 / 3.0)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum WaterError {
    OutOfBounds { x: usize, y: usize },
    NoCells,
    InvalidValue { what: &'static str, value: f32 },
    NoDam { x: usize, y: usize },
}

impl fmt::Display for WaterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfBounds { x, y } => write!(f, "cell ({x}, {y}) is outside the map"),
            Self::NoCells => write!(f, "no cells given"),
            Self::InvalidValue { what, value } => write!(f, "invalid {what}: {value} (must be finite and > 0)"),
            Self::NoDam { x, y } => write!(f, "no dam at ({x}, {y})"),
        }
    }
}

impl std::error::Error for WaterError {}

#[inline]
pub fn ordered_f32(v: f32) -> u32 {
    let b = v.to_bits();
    if b & 0x8000_0000 == 0 {
        b ^ 0x8000_0000
    } else {
        !b
    }
}

pub const SHOW_MIN_M: f32 = 0.003;
pub const LONE_FILM_M: f32 = 0.02;
pub const DAM_FILM_M: f32 = 0.12;
pub const SWITCH_N: u8 = 1 << 0;
pub const SWITCH_E: u8 = 1 << 1;
pub const SWITCH_S: u8 = 1 << 2;
pub const SWITCH_W: u8 = 1 << 3;
pub const SWITCH_ALL: u8 = SWITCH_N | SWITCH_E | SWITCH_S | SWITCH_W;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Water {
    pub env: EnvWorld,
    pub depth: WaterGrid,
    pub ice: Grid<f32>,
    pub dam_height: Grid<f32>,
    pub dam_integrity: Grid<f32>,
    pub dam_durability: Grid<f32>,
    pub canal: Grid<bool>,
    pub gate: Grid<bool>,
    pub closed_edge: Grid<bool>,
    pub width: Grid<f32>,
    pub riverbed: Grid<f32>,
    pub discharge: Grid<f32>,
    pub velocity: Grid<(f32, f32)>,
    pub lake_level: Grid<f32>,
    pub sources: Vec<Source>,
    pub config: WaterConfig,
    pub time_days: f64,
    pub cell_m: f32,
    pub physics_seconds: f64,
    pub revision: u64,
    pub nav_revision: u64,
    pub topology_revision: u64,
    pub nav_cells: Vec<usize>,
    nav_marked: Vec<bool>,
    n: usize,
    base_inflows: Vec<(usize, usize, f32)>,
    dam_cells: Vec<u32>,
    #[serde(default)]
    env_dam_z: Vec<f32>,
    #[serde(default)]
    pub switches: std::collections::BTreeMap<Cell, (u8, f32)>,
    #[serde(skip)]
    gate_faces: std::collections::BTreeMap<(Cell, Cell), (f32, bool, f32)>,
    pub ice_any: bool,
    since_ice: f64,
    hyd_accum: f32,
    topology_dirty: bool,
    bed_version: Option<(u64, u64)>,
    #[serde(skip)]
    env_height_dirty: bool,
    #[serde(skip)]
    pub shore: Grid<u8>,
    #[serde(skip)]
    told: crate::grid::Own<Told>,
    #[serde(skip)]
    current_cells: Vec<u32>,
    #[serde(skip)]
    current_marked: Vec<bool>,
    #[serde(skip)]
    pub sky: crate::weather::Sky,
    #[serde(skip)]
    cached_forcing: Option<(u64, Forcing)>,
}

impl Clone for Water {
    fn clone(&self) -> Self {
        Self {
            env: self.env.clone(),
            depth: self.depth.clone(),
            ice: self.ice.clone(),
            dam_height: self.dam_height.clone(),
            dam_integrity: self.dam_integrity.clone(),
            dam_durability: self.dam_durability.clone(),
            canal: self.canal.clone(),
            gate: self.gate.clone(),
            closed_edge: self.closed_edge.clone(),
            width: self.width.clone(),
            riverbed: self.riverbed.clone(),
            discharge: self.discharge.clone(),
            velocity: self.velocity.clone(),
            lake_level: self.lake_level.clone(),
            sources: self.sources.clone(),
            config: self.config.clone(),
            time_days: self.time_days,
            cell_m: self.cell_m,
            physics_seconds: self.physics_seconds,
            revision: self.revision,
            nav_revision: self.nav_revision,
            topology_revision: self.topology_revision,
            nav_cells: self.nav_cells.clone(),
            nav_marked: self.nav_marked.clone(),
            n: self.n,
            base_inflows: self.base_inflows.clone(),
            dam_cells: self.dam_cells.clone(),
            env_dam_z: self.env_dam_z.clone(),
            switches: self.switches.clone(),
            gate_faces: self.gate_faces.clone(),
            ice_any: self.ice_any,
            since_ice: self.since_ice,
            hyd_accum: self.hyd_accum,
            topology_dirty: self.topology_dirty,
            bed_version: self.bed_version,
            env_height_dirty: self.env_height_dirty,
            shore: self.shore.clone(),
            told: Default::default(),
            current_cells: Vec::new(),
            current_marked: Vec::new(),
            sky: self.sky,
            cached_forcing: self.cached_forcing,
        }
    }

    fn clone_from(&mut self, src: &Self) {
        self.env.clone_from(&src.env);
        self.depth.clone_from(&src.depth);
        self.ice.clone_from(&src.ice);
        self.dam_height.clone_from(&src.dam_height);
        self.dam_integrity.clone_from(&src.dam_integrity);
        self.dam_durability.clone_from(&src.dam_durability);
        self.canal.clone_from(&src.canal);
        self.gate.clone_from(&src.gate);
        self.closed_edge.clone_from(&src.closed_edge);
        self.width.clone_from(&src.width);
        self.riverbed.clone_from(&src.riverbed);
        self.discharge.clone_from(&src.discharge);
        self.velocity.clone_from(&src.velocity);
        self.lake_level.clone_from(&src.lake_level);
        self.sources.clone_from(&src.sources);
        self.config.clone_from(&src.config);
        self.time_days = src.time_days;
        self.cell_m = src.cell_m;
        self.physics_seconds = src.physics_seconds;
        self.revision = src.revision;
        self.nav_revision = src.nav_revision;
        self.topology_revision = src.topology_revision;
        self.nav_cells.clone_from(&src.nav_cells);
        if self.nav_marked.len() != src.nav_marked.len() || !src.nav_cells.is_empty() {
            self.nav_marked.clone_from(&src.nav_marked);
        }
        self.n = src.n;
        self.base_inflows.clone_from(&src.base_inflows);
        self.dam_cells.clone_from(&src.dam_cells);
        self.env_dam_z.clone_from(&src.env_dam_z);
        self.switches.clone_from(&src.switches);
        self.gate_faces.clone_from(&src.gate_faces);
        self.ice_any = src.ice_any;
        self.since_ice = src.since_ice;
        self.hyd_accum = src.hyd_accum;
        self.topology_dirty = src.topology_dirty;
        self.bed_version = src.bed_version;
        self.env_height_dirty = src.env_height_dirty;
        self.shore.clone_from(&src.shore);
        self.sky = src.sky;
        self.cached_forcing = src.cached_forcing;
    }
}

impl Water {
    fn depth_at(&self, x: i32, y: i32) -> f32 {
        let (w, h) = (self.depth.width() as i32, self.depth.height() as i32);
        self.depth.as_slice()[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize]
    }

    pub fn lone_film(&self, x: i32, y: i32) -> bool {
        let h = self.depth_at(x, y);
        h < LONE_FILM_M
            && [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)]
                .iter()
                .all(|&(dx, dy)| self.depth_at(x + dx, y + dy) <= SHOW_MIN_M)
    }

    pub fn dam_film(&self, x: i32, y: i32) -> bool {
        let (cx, cy) = (x.max(0) as usize, y.max(0) as usize);
        self.depth_at(x, y) < DAM_FILM_M
            && self.dam_height.get(cx, cy).is_some_and(|&d| d > 0.0)
            && !self.gate.get(cx, cy).copied().unwrap_or(false)
    }

    pub fn shown(&self, x: i32, y: i32) -> bool {
        self.depth_at(x, y) > SHOW_MIN_M && !self.lone_film(x, y) && !self.dam_film(x, y)
    }

    pub fn new(size: usize) -> Self {
        let n = size.max(1);
        let mut cfg = EnvConfig::default();
        cfg.cell_m = 1.0;
        cfg.threads = 1;
        let ew = EnvWorld::from_dem(n, n, &vec![3.0f32; n * n], cfg);
        Self::from_env_parts(ew, 1.0, crate::weather::Sky::for_seed(1), Vec::new(), Vec::new())
    }

    pub fn from_env_parts(
        ew: EnvWorld,
        cell_m: f32,
        sky: crate::weather::Sky,
        sources: Vec<Source>,
        base_inflows: Vec<(usize, usize, f32)>,
    ) -> Self {
        let n = ew.width;
        let nn = n * n;
        let mut depth = Grid::new(n, n, 0.0);
        let mut velocity = Grid::new(n, n, (0.0, 0.0));
        let mut discharge = Grid::new(n, n, 0.0);
        let mut shore = Grid::new(n, n, 0u8);
        let mut riverbed = Grid::new(n, n, 0.0f32);
        {
            let ds = depth.as_mut_slice();
            let vs = velocity.as_mut_slice();
            let qs = discharge.as_mut_slice();
            let sh = shore.as_mut_slice();
            let rb = riverbed.as_mut_slice();
            for i in 0..nn {
                let d = ew.water.h[i];
                let vx = ew.water.vx[i];
                let vy = ew.water.vy[i];
                ds[i] = d;
                vs[i] = (vx, vy);
                qs[i] = d * vx.hypot(vy) * cell_m;
                sh[i] = shore_step(d);
                if d > RIVERBED_WET {
                    rb[i] = (d * 3.0).clamp(0.35, 1.0);
                }
            }
        }
        Self {
            env: ew,
            depth,
            ice: Grid::new(n, n, 0.0),
            dam_height: Grid::new(n, n, 0.0),
            dam_integrity: Grid::new(n, n, 0.0),
            dam_durability: Grid::new(n, n, 1.0),
            canal: Grid::new(n, n, false),
            gate: Grid::new(n, n, false),
            closed_edge: Grid::new(n, n, false),
            width: Grid::new(n, n, 0.0),
            riverbed,
            discharge,
            velocity,
            lake_level: Grid::new(n, n, f32::NAN),
            sources,
            config: WaterConfig::default(),
            time_days: 0.0,
            cell_m,
            physics_seconds: 0.0,
            revision: 1,
            nav_revision: 1,
            topology_revision: 1,
            nav_cells: Vec::new(),
            nav_marked: vec![false; nn],
            n,
            base_inflows,
            dam_cells: Vec::new(),
            env_dam_z: vec![0.0; nn],
            switches: std::collections::BTreeMap::new(),
            gate_faces: std::collections::BTreeMap::new(),
            ice_any: false,
            since_ice: 0.0,
            hyd_accum: 0.0,
            topology_dirty: false,
            bed_version: None,
            env_height_dirty: false,
            shore,
            told: Default::default(),
            current_cells: Vec::new(),
            current_marked: Vec::new(),
            sky,
            cached_forcing: None,
        }
    }

    pub fn from_world(world: &World) -> Self {
        let n = world.size;
        let cell_m = world.cell_m;
        let cell_area = (cell_m * cell_m).max(0.25);
        let sky = crate::weather::Sky::for_seed(world.seed);
        let sources = sources_for(world);
        let base_inflows: Vec<(usize, usize, f32)> = world
            .water_inputs
            .iter()
            .filter(|i| i.kind == crate::worldgen::InputKind::Inflow)
            .map(|i| (i.cell.0, i.cell.1, i.rate * cell_area / DAY_S as f32))
            .collect();
        let ew = match &world.initial_env {
            Some(e) => e.clone(),
            None => {
                let mut cfg = EnvConfig::default();
                cfg.cell_m = cell_m;
                cfg.climate = world.climate;
                cfg.seed = world.seed;
                cfg.start_day = 90.0;
                cfg.morph_scale = 1.0;
                cfg.threads = std::thread::available_parallelism().map(|t| t.get().clamp(2, 4)).unwrap_or(2);
                let mut e = EnvWorld::from_dem(n, n, world.height.as_slice(), cfg);
                e.set_all_borders(BorderCondition::Open);
                for &(ix, iy, q) in &base_inflows {
                    e.set_border_inflow(ix, iy, q);
                }
                e
            }
        };
        let mut w = Self::from_env_parts(ew, cell_m, sky, sources, base_inflows);
        let inflows: Vec<(usize, usize, f32)> = world
            .water_inputs
            .iter()
            .filter(|i| i.kind == crate::worldgen::InputKind::Inflow)
            .map(|i| (i.cell.0, i.cell.1, 1.0))
            .collect();
        for (c, closed) in w
            .closed_edge
            .as_mut_slice()
            .iter_mut()
            .zip(crate::worldgen::inflow_walls(n, cell_m, &inflows))
        {
            *c = closed;
        }
        w.lake_level = world.lake_level.clone();
        w.bed_version = Some(world.height.version());
        w
    }

    pub fn canonical(&mut self) {}

    pub fn season(&self) -> Season {
        Season::at(self.time_days)
    }

    pub fn forcing(&self) -> Forcing {
        forcing_at(self.time_days, &self.sky)
    }

    pub fn forcing_cached(&mut self) -> Forcing {
        let bucket = (self.time_days * DAY_S / FORCING_EVERY_S).floor() as u64;
        if let Some((b, f)) = self.cached_forcing {
            if b == bucket {
                return f;
            }
        }
        let t = bucket as f64 * FORCING_EVERY_S / DAY_S;
        let f = forcing_at(t, &self.sky);
        self.cached_forcing = Some((bucket, f));
        f
    }

    pub fn downstream(&self, x: usize, y: usize) -> Option<Cell> {
        let n = self.n;
        if x >= n || y >= n {
            return None;
        }
        let (u, v) = self.velocity.as_slice()[y * n + x];
        if (u * u + v * v).sqrt() < 1.0e-4 {
            return None;
        }
        let m = u.abs().max(v.abs());
        let (dx, dy) = ((u / m).round() as i64, (v / m).round() as i64);
        let (tx, ty) = (x as i64 + dx, y as i64 + dy);
        (tx >= 0 && ty >= 0 && (tx as usize) < n && (ty as usize) < n).then_some((tx as usize, ty as usize))
    }

    pub fn has_dam(&self, x: usize, y: usize) -> bool {
        self.dam_height.get(x, y).is_some_and(|&h| h > 0.0)
    }

    pub fn check(&self, x: usize, y: usize) -> Result<usize, WaterError> {
        if self.depth.in_bounds(x, y) {
            Ok(y * self.depth.width() + x)
        } else {
            Err(WaterError::OutOfBounds { x, y })
        }
    }

    pub fn check_cells(&self, cells: &[Cell]) -> Result<Vec<usize>, WaterError> {
        if cells.is_empty() {
            return Err(WaterError::NoCells);
        }
        cells.iter().map(|&(x, y)| self.check(x, y)).collect()
    }

    pub fn check_positive(what: &'static str, value: f32) -> Result<(), WaterError> {
        if value.is_finite() && value > 0.0 {
            Ok(())
        } else {
            Err(WaterError::InvalidValue { what, value })
        }
    }

    fn ensure_env_dam_z(&mut self) {
        let nn = self.n * self.n;
        if self.env_dam_z.len() != nn {
            self.env_dam_z = self.dam_height.as_slice().to_vec();
        }
    }

    fn sync_faces_around(&mut self, cell: Cell) {
        let open = FaceControl::open(self.cell_m);
        let n = self.n;
        let mine = self.switches.get(&cell).copied();
        let dirs = [
            (SWITCH_N, SWITCH_S, FaceDir::North, (0isize, -1isize)),
            (SWITCH_E, SWITCH_W, FaceDir::East, (1, 0)),
            (SWITCH_S, SWITCH_N, FaceDir::South, (0, 1)),
            (SWITCH_W, SWITCH_E, FaceDir::West, (-1, 0)),
        ];
        for (bit_a, bit_b, dir, (dx, dy)) in dirs {
            let mut fc = open;
            let mut crest = f32::NEG_INFINITY;
            let mut aperture = 1.0f32;
            if let Some((m, z)) = mine && m & bit_a != 0 {
                crest = crest.max(z);
                aperture = 0.0;
            }
            let (nx, ny) = (cell.0 as isize + dx, cell.1 as isize + dy);
            if nx >= 0 && ny >= 0 && (nx as usize) < n && (ny as usize) < n {
                let other = (nx as usize, ny as usize);
                if let Some((m, z)) = self.switches.get(&other).copied() && m & bit_b != 0 {
                    crest = crest.max(z);
                    aperture = 0.0;
                }
                if let Some(&(z, _, opening)) = self.gate_faces.get(&(cell.min(other), cell.max(other))) {
                    crest = crest.max(z);
                    aperture = aperture.min(opening);
                }
            }
            if crest.is_finite() {
                fc.crest_z = crest;
                fc.aperture = aperture;
            }
            self.env.set_face_control(cell.0, cell.1, dir, fc);
        }
    }

    pub fn set_switch(&mut self, cell: Cell, blocked_mask: u8, top_z: f32) -> Result<(), WaterError> {
        let _ = self.check(cell.0, cell.1)?;
        let mask = blocked_mask & SWITCH_ALL;
        if !top_z.is_finite() {
            return Err(WaterError::InvalidValue { what: "switch crest", value: top_z });
        }
        self.switches.insert(cell, (mask, top_z));
        self.sync_faces_around(cell);
        self.revision = self.revision.wrapping_add(1);
        self.nav_revision = self.nav_revision.wrapping_add(1);
        self.topology_revision = self.topology_revision.wrapping_add(1);
        self.topology_dirty = true;
        Ok(())
    }

    pub fn clear_switch(&mut self, cell: Cell) -> Result<(), WaterError> {
        let _ = self.check(cell.0, cell.1)?;
        if self.switches.remove(&cell).is_some() {
            self.sync_faces_around(cell);
            self.revision = self.revision.wrapping_add(1);
            self.nav_revision = self.nav_revision.wrapping_add(1);
            self.topology_revision = self.topology_revision.wrapping_add(1);
            self.topology_dirty = true;
        }
        Ok(())
    }

    pub fn sync_switches(&mut self) {
        let items: std::collections::BTreeSet<Cell> = self.switches.keys().copied()
            .chain(self.gate_faces.keys().flat_map(|&(a, b)| [a, b])).collect();
        for c in items {
            self.sync_faces_around(c);
        }
    }

    pub fn set_gate_faces(&mut self, faces: std::collections::BTreeMap<(Cell, Cell), (f32, bool, f32)>) {
        if self.gate_faces == faces { return; }
        let cells: std::collections::BTreeSet<_> = self.gate_faces.keys().chain(faces.keys()).flat_map(|&(a, b)| [a, b]).collect();
        self.gate_faces = faces;
        for c in cells { self.sync_faces_around(c); }
        self.revision = self.revision.wrapping_add(1);
        self.nav_revision = self.nav_revision.wrapping_add(1);
        self.topology_revision = self.topology_revision.wrapping_add(1);
        self.topology_dirty = true;
    }

    pub fn switch_mask(&self, cell: Cell) -> u8 {
        self.switches.get(&cell).map_or(0, |&(m, _)| m)
    }

    pub fn blocked_masks(&self) -> std::collections::BTreeMap<Cell, u8> {
        let mut masks: std::collections::BTreeMap<_, _> = self.switches.iter().map(|(&c, &(m, _))| (c, m)).collect();
        for (&(a, b), &(_, blocked, _)) in &self.gate_faces {
            if !blocked { continue; }
            let (ma, mb) = if a.0 == b.0 { (SWITCH_S, SWITCH_N) } else { (SWITCH_E, SWITCH_W) };
            *masks.entry(a).or_default() |= ma;
            *masks.entry(b).or_default() |= mb;
        }
        masks
    }

    pub fn face_blocked(&self, a: Cell, b: Cell) -> bool {
        if self.gate_faces.get(&(a.min(b), a.max(b))).is_some_and(|&(_, blocked, _)| blocked) { return true; }
        if self.switches.is_empty() {
            return false;
        }
        let dx = b.0 as isize - a.0 as isize;
        let dy = b.1 as isize - a.1 as isize;
        if dx.abs() + dy.abs() != 1 {
            return false;
        }
        let (ba, bb) = match (dx, dy) {
            (0, -1) => (SWITCH_N, SWITCH_S),
            (1, 0) => (SWITCH_E, SWITCH_W),
            (0, 1) => (SWITCH_S, SWITCH_N),
            (-1, 0) => (SWITCH_W, SWITCH_E),
            _ => return false,
        };
        (self.switch_mask(a) & ba != 0) || (self.switch_mask(b) & bb != 0)
    }

    fn apply_dam_z(&mut self, i: usize, new_h: f32) {
        self.ensure_env_dam_z();
        let old_h = self.env_dam_z[i];
        let dh = new_h - old_h;
        let x = i % self.n;
        let y = i / self.n;
        self.sync_faces_around((x, y));
        if dh.abs() <= 1.0e-6 {
            return;
        }
        self.env.shift_bedrock(x, y, dh);
        self.env_dam_z[i] = new_h;
        self.env.water.surface_mod[i].root_binding = if new_h > 0.0 { 100.0 } else { 1.0 };
        if dh > 0.0 {
            let trapped = self.env.water.h[i];
            if trapped > 0.0 {
                let new_crest = self.env.strata.z[i];
                let n = self.n;
                let mut neighbors = [0usize; 4];
                let mut count = 0usize;
                let mut best_surf = f32::NEG_INFINITY;
                for j in neighbours4(n, i) {
                    if self.dam_height.as_slice()[j] <= 0.0 {
                        let sj = self.env.strata.z[j] + self.env.water.h[j];
                        if sj > best_surf {
                            best_surf = sj;
                        }
                        neighbors[count] = j;
                        count += 1;
                    }
                }
                if count == 0 {
                    for j in neighbours4(n, i) {
                        if self.env.strata.z[j] < new_crest {
                            neighbors[count] = j;
                            count += 1;
                        }
                    }
                }
                let keep = (best_surf - new_crest).max(0.0).min(trapped);
                let push = trapped - keep;
                if push > 0.0 {
                    if count > 0 {
                        let share = push / count as f32;
                        for &j in &neighbors[..count] {
                            self.env.water.h[j] += share;
                        }
                    } else {
                        let area = (self.cell_m as f64) * (self.cell_m as f64);
                        self.env.cum_manual_water_m3 -= push as f64 * area;
                    }
                    self.env.water.h[i] = keep;
                }
                if self.env.water.h[i] <= WET_EPS {
                    self.env.water.vx[i] = 0.0;
                    self.env.water.vy[i] = 0.0;
                    self.velocity[i] = (0.0, 0.0);
                }
                self.depth[i] = self.env.water.h[i];
            }
        }
    }

    fn track_dam_cell(&mut self, i: usize) {
        let u = i as u32;
        if !self.dam_cells.contains(&u) {
            self.dam_cells.push(u);
        }
    }

    pub fn raise_dam(&mut self, cells: &[(Cell, f32)]) -> Result<(), WaterError> {
        let only: Vec<Cell> = cells.iter().map(|c| c.0).collect();
        let idx = self.check_cells(&only)?;
        for &(_, h) in cells {
            Self::check_positive("dam height", h)?;
        }
        let mut changed = false;
        let mut repaired = false;
        for (i, &(_, h)) in idx.into_iter().zip(cells) {
            if h > self.dam_height.as_slice()[i] {
                self.dam_height[i] = h;
                self.apply_dam_z(i, h);
                changed = true;
            }
            if self.dam_integrity.as_slice()[i] != 1.0 {
                self.dam_integrity[i] = 1.0;
                repaired = true;
            }
            self.track_dam_cell(i);
        }
        if changed || repaired {
            self.revision = self.revision.wrapping_add(1);
            self.topology_dirty = true;
        }
        if changed {
            self.nav_revision = self.nav_revision.wrapping_add(1);
            self.topology_revision = self.topology_revision.wrapping_add(1);
        }
        Ok(())
    }

    pub fn clear_structure(&mut self, cell: Cell) -> Result<(), WaterError> {
        let i = self.check(cell.0, cell.1)?;
        let had_switch = self.switches.remove(&cell).is_some();
        if self.dam_height.as_slice()[i] <= 0.0 && !self.gate.as_slice()[i] && !had_switch {
            return Ok(());
        }
        self.dam_height[i] = 0.0;
        self.dam_integrity[i] = 0.0;
        self.gate[i] = false;
        self.apply_dam_z(i, 0.0);
        self.revision = self.revision.wrapping_add(1);
        self.nav_revision = self.nav_revision.wrapping_add(1);
        self.topology_revision = self.topology_revision.wrapping_add(1);
        self.topology_dirty = true;
        Ok(())
    }

    pub fn set_gate(&mut self, cell: Cell, height: f32) -> Result<(), WaterError> {
        let i = self.check(cell.0, cell.1)?;
        if !height.is_finite() || height < 0.0 {
            return Err(WaterError::InvalidValue { what: "gate height", value: height });
        }
        let was = (self.dam_height.as_slice()[i], self.gate.as_slice()[i]);
        if was == (height, true) {
            return Ok(());
        }
        self.dam_height[i] = height;
        self.dam_integrity[i] = if height > 0.0 { 1.0 } else { 0.0 };
        self.gate[i] = true;
        self.track_dam_cell(i);
        self.apply_dam_z(i, height);
        self.revision = self.revision.wrapping_add(1);
        self.nav_revision = self.nav_revision.wrapping_add(1);
        self.topology_revision = self.topology_revision.wrapping_add(1);
        self.topology_dirty = true;
        Ok(())
    }

    pub fn unset_gate(&mut self, cell: Cell) -> Result<(), WaterError> {
        let i = self.check(cell.0, cell.1)?;
        if !self.gate.as_slice()[i] {
            return Ok(());
        }
        self.gate[i] = false;
        let h = self.dam_height.as_slice()[i];
        self.apply_dam_z(i, h);
        self.revision = self.revision.wrapping_add(1);
        self.nav_revision = self.nav_revision.wrapping_add(1);
        self.topology_revision = self.topology_revision.wrapping_add(1);
        self.topology_dirty = true;
        Ok(())
    }

    pub fn armor_canal_banks(&mut self, cells: &[Cell], root_binding: f32) {
        let n = self.n;
        let bind = root_binding.max(1.0);
        for &(x, y) in cells {
            if x >= n || y >= n {
                continue;
            }
            let i = y * n + x;
            self.env.water.surface_mod[i].root_binding = self.env.water.surface_mod[i].root_binding.max(bind);
            for j in neighbours4(n, i) {
                self.env.water.surface_mod[j].root_binding = self.env.water.surface_mod[j].root_binding.max(bind);
            }
        }
    }

    pub fn sync_env_to_height(&mut self, height: &mut HeightGrid) {
        if !self.env_height_dirty {
            return;
        }
        self.env_height_dirty = false;
        self.ensure_env_dam_z();
        let nn = self.n * self.n;
        for i in 0..nn {
            let env_bed = self.env.strata.z[i] - self.env_dam_z[i];
            if (env_bed - height.as_slice()[i]).abs() > 5.0e-4 {
                height[i] = env_bed;
            }
        }
        self.bed_version = Some(height.version());
    }

    pub fn harvest_strata(&mut self, height: &mut HeightGrid, cell: Cell, material: env::Material, dz: f32) -> f32 {
        if cell.0 >= self.n || cell.1 >= self.n || !dz.is_finite() || dz <= 0.0 {
            return 0.0;
        }
        self.ensure_env_dam_z();
        let taken = self.env.harvest_material(cell.0, cell.1, material, dz);
        if taken > 0.0 {
            let i = cell.1 * self.n + cell.0;
            height[i] = self.env.strata.z[i] - self.env_dam_z[i];
            self.bed_version = Some(height.version());
        }
        taken
    }

    pub fn dig_canal(&mut self, height: &mut HeightGrid, cells: &[Cell], depth: f32, mark_canal: bool) -> Result<[f32; 4], WaterError> {
        assert_eq!(height.width(), self.depth.width(), "terrain size must match water size");
        let idx = self.check_cells(cells)?;
        Self::check_positive("excavation depth", depth)?;
        self.revision = self.revision.wrapping_add(1);
        self.nav_revision = self.nav_revision.wrapping_add(1);
        self.topology_revision = self.topology_revision.wrapping_add(1);
        self.topology_dirty = true;
        let mut total = [0.0f32; 4];
        for (i, &(x, y)) in idx.into_iter().zip(cells) {
            height[i] -= depth;
            let target_z = height[i];
            let cur_z = self.env.strata.z[i];
            if cur_z > target_z + 1.0e-4 {
                let got = self.env.excavate(x, y, cur_z - target_z);
                for k in 0..4 {
                    total[k] += got[k];
                }
                self.env.lower_bedrock_to(x, y, target_z);
            }
            if self.dam_height.as_slice()[i] <= 0.0 && self.env.water.surface_mod[i].root_binding < 4.0 {
                self.env.water.surface_mod[i].root_binding = 1.0;
            }
            if mark_canal {
                self.canal[i] = true;
            }
            self.riverbed[i] = 1.0;
        }
        self.bed_version = Some(height.version());
        Ok(total)
    }

    pub fn raise_terrain(&mut self, height: &mut HeightGrid, cell: Cell, material: env::Material, dz: f32) -> Result<(), WaterError> {
        let i = self.check(cell.0, cell.1)?;
        Self::check_positive("earthwork lift", dz)?;
        self.ensure_env_dam_z();
        self.env.deposit(cell.0, cell.1, material, dz);
        if self.dam_height.as_slice()[i] <= 0.0 && self.env.water.surface_mod[i].root_binding < 4.0 {
            self.env.water.surface_mod[i].root_binding = 1.0;
        }
        height[i] = self.env.strata.z[i] - self.env_dam_z[i];
        self.bed_version = Some(height.version());
        self.revision = self.revision.wrapping_add(1);
        self.nav_revision = self.nav_revision.wrapping_add(1);
        self.topology_revision = self.topology_revision.wrapping_add(1);
        self.topology_dirty = true;
        Ok(())
    }

    pub fn sync_canopy_binding(&mut self, cover: &[f32]) {
        let nn = self.n * self.n;
        if cover.len() != nn {
            return;
        }
        let dam = self.dam_height.as_slice();
        let mods = &mut self.env.water.surface_mod;
        for i in 0..nn {
            if dam[i] > 0.0 || mods[i].root_binding >= 4.0 {
                continue;
            }
            mods[i].root_binding = 1.0 + 1.5 * cover[i].clamp(0.0, 1.0);
        }
    }

    pub fn clear_navigation_changes(&mut self) {
        for &i in &self.nav_cells {
            self.nav_marked[i] = false;
        }
        self.nav_cells.clear();
        for &i in &self.current_cells {
            if (i as usize) < self.current_marked.len() {
                self.current_marked[i as usize] = false;
            }
        }
        self.current_cells.clear();
    }

    pub fn current_changes(&self) -> &[u32] {
        &self.current_cells
    }

    fn sync_height_to_env(&mut self, height: &HeightGrid) {
        let ver = height.version();
        if self.bed_version == Some(ver) {
            return;
        }
        self.ensure_env_dam_z();
        let hs = height.as_slice();
        let mut any = false;
        for i in 0..self.n * self.n {
            let dz = (hs[i] + self.env_dam_z[i]) - self.env.strata.z[i];
            if dz.abs() > 1.0e-4 {
                self.env.shift_bedrock(i % self.n, i / self.n, dz);
                any = true;
            }
        }
        if any {
            self.topology_dirty = true;
        }
        self.bed_version = Some(ver);
    }

    pub fn step_hydraulics(&mut self, height: &HeightGrid, seconds: f64) {
        if seconds <= 0.0 || !seconds.is_finite() {
            return;
        }
        self.sync_height_to_env(height);
        let inflow_scale = self.forcing_cached().inflow.clamp(0.45, 2.2);
        for &(ix, iy, q0) in &self.base_inflows {
            self.env.set_border_inflow(ix, iy, q0 * inflow_scale);
        }
        self.env.water.step(&self.env.strata, &self.env.climate.ice_m, 1.0, seconds);
        self.physics_seconds += seconds;
        self.publish();
    }

    pub fn refresh(&mut self, height: &HeightGrid) {
        self.sync_height_to_env(height);
        self.publish();
    }

    fn publish(&mut self) {
        let n = self.n;
        let nn = n * n;
        let cell_m = self.cell_m;
        if self.shore.width() != n {
            self.shore = Grid::new(n, n, 0u8);
        }
        if self.nav_marked.len() != nn {
            self.nav_marked = vec![false; nn];
        }
        if self.current_marked.len() != nn {
            self.current_marked = vec![false; nn];
        }
        let h_src = &self.env.water.h;
        let vx_src = &self.env.water.vx;
        let vy_src = &self.env.water.vy;
        let (d_cells, mut d_marks) = self.depth.cells_and_marks();
        let (v_cells, mut v_marks) = self.velocity.cells_and_marks();
        let (sh_cells, mut sh_marks) = self.shore.cells_and_marks();
        let (rb_cells, mut rb_marks) = self.riverbed.cells_and_marks();
        let q_cells = self.discharge.as_mut_slice();
        let mut any_depth = false;
        for y in 0..n {
            let row = y * n;
            for x in 0..n {
                let i = row + x;
                let h = h_src[i];
                let was = d_cells[i];
                if (h - was).abs() > 1.0e-5 {
                    d_cells[i] = h;
                    if (h / DEPTH_STEP).round() != (was / DEPTH_STEP).round() {
                        d_marks.at(x, y);
                        any_depth = true;
                    }
                    let raft_depth = crate::tuning::raft_landing::RAFT_DEPTH;
                    if (was > WET_DEPTH) != (h > WET_DEPTH) || (was >= raft_depth) != (h >= raft_depth) {
                        self.nav_revision = self.nav_revision.wrapping_add(1);
                        if !self.nav_marked[i] {
                            self.nav_marked[i] = true;
                            self.nav_cells.push(i);
                        }
                    }
                    let st = shore_step(h);
                    if sh_cells[i] != st {
                        sh_cells[i] = st;
                        sh_marks.at(x, y);
                    }
                    if h > RIVERBED_WET {
                        let tgt = (h * 3.0).clamp(0.35, 1.0);
                        if tgt > rb_cells[i] + 0.05 {
                            rb_cells[i] = tgt;
                            rb_marks.at(x, y);
                        }
                    }
                }
                let (vx, vy) = (vx_src[i], vy_src[i]);
                let ov = v_cells[i];
                if (vx - ov.0).abs() > SPEED_STEP || (vy - ov.1).abs() > SPEED_STEP {
                    v_cells[i] = (vx, vy);
                    v_marks.at(x, y);
                    if !self.current_marked[i] {
                        self.current_marked[i] = true;
                        self.current_cells.push(i as u32);
                    }
                }
                q_cells[i] = h * vx.hypot(vy) * cell_m;
            }
        }
        if any_depth {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub fn step(&mut self, height: &HeightGrid, dt_days: f32) {
        if dt_days <= 0.0 || !dt_days.is_finite() {
            return;
        }
        self.sync_height_to_env(height);
        self.time_days += dt_days as f64;
        self.hyd_accum += dt_days;
        let cadence = if self.n >= 512 { 0.50 } else if self.n >= 256 { 0.25 } else { 0.10 };
        let dirty_cadence = if self.n >= 256 { 0.25 } else { 0.0 };
        if self.hyd_accum >= cadence || (self.topology_dirty && self.hyd_accum >= dirty_cadence) {
            let dirty = self.topology_dirty;
            let step_d = self.hyd_accum.max(dt_days);
            self.hyd_accum = 0.0;
            self.topology_dirty = false;
            let inflow_scale = self.forcing_cached().inflow.clamp(0.45, 2.2);
            for &(ix, iy, q0) in &self.base_inflows {
                self.env.set_border_inflow(ix, iy, q0 * inflow_scale);
            }
            let dt_s = step_d as f64 * (365.0 / crate::calendar::YEAR_DAYS) * env::climate::DAY_S;
            let steady = !dirty && self.env.water.last_metrics.max_dh_dt < 0.006;
            let max_hyd = if self.n >= 256 {
                if dirty {
                    5.0
                } else if !self.dam_cells.is_empty() {
                    if steady { 3.0 } else { 4.5 }
                } else if steady {
                    2.5
                } else {
                    3.5
                }
            } else if dirty {
                4.0
            } else {
                2.0
            };
            if max_hyd >= dt_s {
                self.env.step(dt_s);
            } else {
                self.env.step_macro(dt_s, max_hyd);
            }
            self.env_height_dirty = true;
            self.physics_seconds += max_hyd.min(dt_s);
            self.publish();
        }
        self.since_ice += dt_days as f64;
        if self.since_ice >= ICE_EVERY_DAYS {
            let idt = self.since_ice as f32;
            self.since_ice = 0.0;
            self.update_ice(idt);
        }
        self.update_dams(height, dt_days);
    }

    pub fn note_on_request(&mut self) {
        self.told.0.on_request = true;
    }

    pub fn note_changes(&mut self) {
        let told = &mut self.told.0;
        let _ = (&mut told.depth, &mut told.speed, &mut told.riverbed, &mut told.wet, &mut told.bed);
    }

    pub fn ice_cover(&self, x: usize, y: usize) -> f32 {
        self.ice.get(x, y).map_or(0.0, |t| (t / ICE_COVER_M).min(1.0))
    }

    fn update_ice(&mut self, dt_days: f32) {
        let air = self.sky.at(self.time_days).ground_c;
        if air >= 0.0 && !self.ice_any {
            return;
        }
        let (mut any, mut changed) = (false, false);
        let mut firm: Vec<usize> = Vec::new();
        let depth = self.depth.as_slice();
        let velocity = self.velocity.as_slice();
        let (cells, mut marks) = self.ice.cells_and_marks();
        for (i, ((ice, &d), v)) in cells.iter_mut().zip(depth).zip(velocity).enumerate() {
            if d <= WET_EPS && *ice == 0.0 {
                continue;
            }
            let still = (1.0 - v.0.hypot(v.1) / ICE_OPEN_SPEED).clamp(0.0, 1.0);
            let now = if d <= WET_EPS {
                0.0
            } else if air < 0.0 && still > 0.0 {
                (*ice + ICE_STEFAN * -air / (*ice + ICE_SEED_M) * still * dt_days).min(MAX_ICE)
            } else {
                let thaw = ICE_MELT_PER_DEGREE_DAY * air.max(0.0) + ICE_FLOW_MELT * (1.0 - still);
                (*ice - thaw * dt_days).max(0.0)
            };
            let now = if now < 1e-4 { 0.0 } else { now };
            if (now >= ICE_WALK_M) != (*ice >= ICE_WALK_M) {
                firm.push(i);
            }
            changed |= now != *ice;
            any |= now > 0.0;
            *ice = now;
        }
        if changed {
            marks.all();
        }
        self.ice_any = any;
        if !firm.is_empty() {
            self.nav_revision = self.nav_revision.wrapping_add(1);
            for i in firm {
                if !self.nav_marked[i] {
                    self.nav_marked[i] = true;
                    self.nav_cells.push(i);
                }
            }
        }
    }

    pub fn dam_cell_wear(&self, height: &HeightGrid, i: usize) -> (f32, f32) {
        let w = self.n;
        let (terrain, dam, depth) = (height.as_slice(), self.dam_height.as_slice(), self.depth.as_slice());
        let surface = |k: usize| if depth[k] > WET_EPS { terrain[k] + dam[k] + depth[k] } else { f32::NEG_INFINITY };
        let (x, y) = (i % w, i / w);
        let crest = terrain[i] + dam[i];
        let mut top = surface(i);
        for (ok, j) in [
            (x > 0, i.wrapping_sub(1)),
            (x + 1 < w, i + 1),
            (y > 0, i.wrapping_sub(w)),
            (y + 1 < w, i + w),
        ] {
            if ok {
                top = top.max(surface(j));
            }
        }
        let over = (top - crest - self.config.overtop_depth).max(0.0);
        let hold = self.dam_durability.as_slice()[i].max(1.0);
        (self.config.dam_decay_per_day / hold, self.config.overtop_erosion * over / hold)
    }

    fn update_dams(&mut self, height: &HeightGrid, dt: f32) {
        if self.dam_cells.is_empty() {
            return;
        }
        let mut broken = Vec::new();
        let cells: Vec<usize> = self
            .dam_cells
            .iter()
            .map(|&i| i as usize)
            .filter(|&i| self.dam_height.as_slice()[i] > 0.0 && !self.gate.as_slice()[i])
            .collect();
        for i in cells {
            let (age, top) = self.dam_cell_wear(height, i);
            let integ = &mut self.dam_integrity[i];
            *integ -= (age + top) * dt;
            if *integ <= 0.0 {
                broken.push(i);
            }
        }
        if !broken.is_empty() {
            self.nav_revision = self.nav_revision.wrapping_add(1);
            self.topology_revision = self.topology_revision.wrapping_add(1);
            self.topology_dirty = true;
            for i in broken {
                self.dam_height[i] = 0.0;
                self.dam_integrity[i] = 0.0;
                self.apply_dam_z(i, 0.0);
            }
        }
    }
}

pub fn neighbours4(n: usize, i: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % n, i / n);
    [(x > 0).then(|| i - 1), (x + 1 < n).then(|| i + 1), (y > 0).then(|| i - n), (y + 1 < n).then(|| i + n)]
        .into_iter()
        .flatten()
}

pub fn neighbours8(n: usize, i: usize) -> impl Iterator<Item = usize> {
    let (x, y) = ((i % n) as isize, (i / n) as isize);
    let m = n as isize;
    (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| (dx, dy))).filter_map(move |(dx, dy)| {
        let (nx, ny) = (x + dx, y + dy);
        ((dx, dy) != (0, 0) && (0..m).contains(&nx) && (0..m).contains(&ny)).then_some((ny * m + nx) as usize)
    })
}

pub fn corner(bed: &[f32], dammed: impl Fn(usize) -> bool, n: usize, i: usize, j: usize) -> f32 {
    let (a, b) = ((i / n) * n + j % n, (j / n) * n + i % n);
    if i % n == j % n || i / n == j / n || !(dammed(a) || dammed(b)) {
        f32::NEG_INFINITY
    } else {
        bed[a].min(bed[b])
    }
}
