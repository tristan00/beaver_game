use crate::grid::{Grid, HeightGrid};
use crate::tuning::water::WATER_PER_CATCHMENT_CELL;
use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg32;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};
use std::fmt;

pub const OPEN_WATER: u8 = 80;
pub const TREE_COVER: u8 = 10;
const MIN_SIZE: usize = 32;
const MOISTURE_REACH_M: f32 = 15.0;
const RIPARIAN_CLEAR_M: f32 = 6.0;
const TREES_PER_M2: [(u8, f32); 5] = [(10, 0.06), (20, 0.025), (90, 0.012), (30, 0.002), (100, 0.002)];
pub const INFLOW_WALL_M: f32 = 64.0;

pub use crate::trees::Tree;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum WorldError {
    InvalidSize(usize),
    GenerationFailed { seed: u64, reason: String },
}

impl fmt::Display for WorldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WorldError::InvalidSize(s) => write!(f, "invalid world size {s} (minimum {MIN_SIZE})"),
            WorldError::GenerationFailed { seed, reason } => write!(f, "world generation failed for seed {seed}: {reason}"),
        }
    }
}
impl std::error::Error for WorldError {}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct World {
    pub seed: u64,
    pub size: usize,
    pub cell_m: f32,
    #[serde(default)]
    pub sea_level_m: f32,
    #[serde(default = "env::ClimateProfile::boreal_continental")]
    pub climate: env::ClimateProfile,
    pub height: HeightGrid,
    pub surface: HeightGrid,
    pub flow_to: Grid<Option<usize>>,
    pub flow_acc: Grid<u32>,
    pub river: Grid<bool>,
    pub river_flow: Grid<f32>,
    pub lake: Grid<bool>,
    pub lake_level: Grid<f32>,
    pub pond: Grid<bool>,
    pub water_inputs: Vec<WaterInput>,
    pub moisture: Grid<f32>,
    pub slope: Grid<f32>,
    pub forest: Grid<Option<Tree>>,
    #[serde(skip)]
    pub initial_env: Option<env::EnvWorld>,
}

impl Clone for World {
    fn clone(&self) -> Self {
        Self {
            seed: self.seed,
            size: self.size,
            cell_m: self.cell_m,
            sea_level_m: self.sea_level_m,
            climate: self.climate,
            height: self.height.clone(),
            surface: self.surface.clone(),
            flow_to: self.flow_to.clone(),
            flow_acc: self.flow_acc.clone(),
            river: self.river.clone(),
            river_flow: self.river_flow.clone(),
            lake: self.lake.clone(),
            lake_level: self.lake_level.clone(),
            pond: self.pond.clone(),
            water_inputs: self.water_inputs.clone(),
            moisture: self.moisture.clone(),
            slope: self.slope.clone(),
            forest: self.forest.clone(),
            initial_env: self.initial_env.clone(),
        }
    }

    fn clone_from(&mut self, src: &Self) {
        if self.seed == src.seed
            && self.size == src.size
            && self.height.origin() == src.height.origin()
            && self.initial_env.is_none()
            && src.initial_env.is_none()
        {
            return;
        }
        self.seed = src.seed;
        self.size = src.size;
        self.cell_m = src.cell_m;
        self.sea_level_m = src.sea_level_m;
        self.climate = src.climate;
        self.height.clone_from(&src.height);
        self.surface.clone_from(&src.surface);
        self.flow_to.clone_from(&src.flow_to);
        self.flow_acc.clone_from(&src.flow_acc);
        self.river.clone_from(&src.river);
        self.river_flow.clone_from(&src.river_flow);
        self.lake.clone_from(&src.lake);
        self.lake_level.clone_from(&src.lake_level);
        self.pond.clone_from(&src.pond);
        self.water_inputs.clone_from(&src.water_inputs);
        self.moisture.clone_from(&src.moisture);
        self.slope.clone_from(&src.slope);
        self.forest.clone_from(&src.forest);
        self.initial_env.clone_from(&src.initial_env);
    }
}

impl World {
    pub fn downstream(&self, x: usize, y: usize) -> Option<(usize, usize)> {
        self.flow_to.get(x, y).copied().flatten().map(|i| (i % self.size, i / self.size))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum InputKind {
    Inflow,
    Baseflow,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WaterInput {
    pub cell: (usize, usize),
    pub catchment: u32,
    pub kind: InputKind,
    pub rate: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct RealMap<'a> {
    pub cell_m: f32,
    pub inflows: &'a [(usize, usize, f32)],
    pub cover: Option<&'a [u8]>,
    pub flora: &'a str,
    pub climate: env::ClimateProfile,
    pub sea_level_m: f32,
}

struct Lattice {
    cells: usize,
    vals: Vec<f32>,
}

impl Lattice {
    fn new(seed: u64, cells: usize) -> Self {
        let mut rng = Pcg32::seed_from_u64(seed);
        let side = cells + 1;
        Self {
            cells,
            vals: (0..side * side).map(|_| (rng.next_u32() >> 8) as f32 / (1u32 << 24) as f32).collect(),
        }
    }

    fn sample(&self, u: f32, v: f32) -> f32 {
        let side = self.cells + 1;
        let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
        let (fx, fy) = (u.max(0.0) * self.cells as f32, v.max(0.0) * self.cells as f32);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (tx, ty) = (smooth(fx - x0 as f32), smooth(fy - y0 as f32));
        let at = |x: usize, y: usize| self.vals[y.min(self.cells) * side + x.min(self.cells)];
        let top = at(x0, y0) + (at(x0 + 1, y0) - at(x0, y0)) * tx;
        let bot = at(x0, y0 + 1) + (at(x0 + 1, y0 + 1) - at(x0, y0 + 1)) * tx;
        top + (bot - top) * ty
    }
}

struct Fbm(Vec<Lattice>);

impl Fbm {
    fn new(seed: u64, base_cells: usize, octaves: u32) -> Self {
        Fbm((0..octaves).map(|o| Lattice::new(seed.wrapping_add(o as u64 * 0x9E37_79B9), base_cells << o)).collect())
    }
    fn sample(&self, u: f32, v: f32) -> f32 {
        let (mut sum, mut amp, mut norm) = (0.0, 1.0, 0.0);
        for l in &self.0 {
            sum += amp * l.sample(u, v);
            norm += amp;
            amp *= 0.5;
        }
        sum / norm
    }
}

fn neighbours4(i: usize, n: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % n, i / n);
    [(x > 0).then(|| i - 1), (x + 1 < n).then(|| i + 1), (y > 0).then(|| i - n), (y + 1 < n).then(|| i + n)]
        .into_iter()
        .flatten()
}

fn grid_from<T: Clone>(n: usize, data: Vec<T>) -> Grid<T> {
    let mut g = Grid::new(n, n, data[0].clone());
    g.as_mut_slice().clone_from_slice(&data);
    g
}

fn hash01(seed: u64, i: usize) -> f32 {
    let mut h = seed ^ (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

pub fn inflow_discharge(km2: f32, runoff_mm: f32) -> f32 {
    let q_real = km2 * 1.0e6 * (runoff_mm / 1000.0) / (env::climate::YEAR_DAYS * env::climate::DAY_S) as f32;
    (1.65 * q_real.max(1.0e-4).powf(0.38)).clamp(0.22, 0.95)
}

pub fn inflow_walls(n: usize, cell_m: f32, inflows: &[(usize, usize, f32)]) -> Vec<bool> {
    let wall = ((INFLOW_WALL_M / cell_m.max(0.5)).round().max(12.0) as usize).min(n / 3) as isize;
    let mut closed = vec![false; n * n];
    let border = |x: isize, y: isize| {
        (0..n as isize).contains(&x)
            && (0..n as isize).contains(&y)
            && (x == 0 || y == 0 || x == n as isize - 1 || y == n as isize - 1)
    };
    for &(x, y, _) in inflows.iter().filter(|&&(x, y, _)| x < n && y < n) {
        for cy in y as isize - wall..=y as isize + wall {
            for cx in x as isize - wall..=x as isize + wall {
                if border(cx, cy) {
                    closed[cy as usize * n + cx as usize] = true;
                }
            }
        }
    }
    closed
}

pub fn inflow_rate(km2: f32, cell_m: f32) -> f32 {
    WATER_PER_CATCHMENT_CELL * km2.max(0.0) * 1.0e6 / (cell_m * cell_m)
}

fn prune_isolated_puddles(ew: &mut env::EnvWorld, min_cells: usize) {
    let w = ew.width;
    let h = ew.height;
    let n = w * h;
    let mut seen = vec![false; n];
    let mut comp = Vec::new();
    let mut stack = Vec::new();
    for start in 0..n {
        if seen[start] || ew.water.h[start] <= 0.01 {
            continue;
        }
        comp.clear();
        stack.clear();
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            comp.push(i);
            let x = i % w;
            let y = i / w;
            if x > 0 && !seen[i - 1] && ew.water.h[i - 1] > 0.01 {
                seen[i - 1] = true;
                stack.push(i - 1);
            }
            if x + 1 < w && !seen[i + 1] && ew.water.h[i + 1] > 0.01 {
                seen[i + 1] = true;
                stack.push(i + 1);
            }
            if y > 0 && !seen[i - w] && ew.water.h[i - w] > 0.01 {
                seen[i - w] = true;
                stack.push(i - w);
            }
            if y + 1 < h && !seen[i + w] && ew.water.h[i + w] > 0.01 {
                seen[i + w] = true;
                stack.push(i + w);
            }
        }
        if comp.len() < min_cells {
            for &i in &comp {
                ew.water.h[i] = 0.0;
                ew.water.vx[i] = 0.0;
                ew.water.vy[i] = 0.0;
            }
        }
    }
}

fn sort_initial_strata(ew: &mut env::EnvWorld, seed: u64) {
    use env::strata::ACTIVE_TARGET_M;
    use env::Material;
    let n = ew.width;
    let total = n * ew.height;
    let mut is_fast = vec![false; total];
    let mut is_wet = vec![false; total];
    for i in 0..total {
        let h = ew.water.h[i];
        if h >= 0.02 {
            is_wet[i] = true;
            if h >= 0.03 && ew.water.vx[i].hypot(ew.water.vy[i]) >= 0.08 {
                is_fast[i] = true;
            }
        }
    }
    for i in 0..total {
        let tot = ew.strata.total_soil(i);
        if tot <= 1.0e-5 {
            continue;
        }
        let near_fast = neighbours4(i, n).any(|j| is_fast[j]);
        let near_wet = neighbours4(i, n).any(|j| is_wet[j]);
        let (fracs, order) = if is_fast[i] {
            let g = (0.18 + 0.10 * hash01(seed ^ 0x4752_4156, i)).min(0.45);
            ([g, 0.34, 0.28, (1.0 - g - 0.62).max(0.0)], [Material::Gravel, Material::Sand, Material::Clay, Material::Mud])
        } else if near_fast && hash01(seed ^ 0x4241_5253, i) < 0.45 {
            let g = 0.14 + 0.08 * hash01(seed ^ 0x4752_4157, i);
            ([g, 0.30, 0.30, (1.0 - g - 0.60).max(0.0)], [Material::Gravel, Material::Sand, Material::Mud, Material::Clay])
        } else if is_wet[i] || near_wet || ew.groundwater.moisture[i] >= 0.58 {
            ([0.04, 0.20, 0.34, 0.42], [Material::Mud, Material::Clay, Material::Sand, Material::Gravel])
        } else {
            ([0.06, 0.32, 0.44, 0.18], [Material::Clay, Material::Sand, Material::Mud, Material::Gravel])
        };
        let mut rem = ACTIVE_TARGET_M.min(tot);
        for m in order {
            let mi = m.idx();
            let avail = tot * fracs[mi];
            let take = avail.min(rem);
            ew.strata.active[mi][i] = take;
            ew.strata.sub[mi][i] = avail - take;
            rem -= take;
        }
        ew.strata.recompute_z(i);
    }
}

fn condition_and_seed_channels(
    heights: &mut [f32],
    w: usize,
    h: usize,
    cell_m: f32,
    runoff_mm: f32,
    inflows: &[(usize, usize, f32)],
) -> (Vec<f32>, Vec<f32>, Vec<Option<usize>>, Vec<u32>) {
    #[derive(Copy, Clone, PartialEq)]
    struct Node {
        z: f32,
        idx: u32,
    }
    impl Eq for Node {}
    impl Ord for Node {
        fn cmp(&self, other: &Self) -> Ordering {
            other.z.total_cmp(&self.z)
        }
    }
    impl PartialOrd for Node {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    let n = w * h;
    let closed = inflow_walls(w, cell_m, inflows);
    let mut visited = vec![false; n];
    let mut filled = vec![0.0f32; n];
    let mut drain_to = vec![None::<usize>; n];
    let mut order = Vec::with_capacity(n);
    let mut heap = BinaryHeap::with_capacity(w * 4 + h * 4);

    for x in 0..w {
        for y in [0, h - 1] {
            let i = y * w + x;
            if !closed[i] && !visited[i] {
                visited[i] = true;
                filled[i] = heights[i];
                heap.push(Node { z: heights[i], idx: i as u32 });
            }
        }
    }
    for y in 1..h.saturating_sub(1) {
        for x in [0, w - 1] {
            let i = y * w + x;
            if !closed[i] && !visited[i] {
                visited[i] = true;
                filled[i] = heights[i];
                heap.push(Node { z: heights[i], idx: i as u32 });
            }
        }
    }

    let dirs: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];
    while let Some(Node { z, idx }) = heap.pop() {
        let i = idx as usize;
        order.push(i);
        let x = (i % w) as i32;
        let y = (i / w) as i32;
        for &(ox, oy) in &dirs {
            let nx = x + ox;
            let ny = y + oy;
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            let ni = ny as usize * w + nx as usize;
            if visited[ni] {
                continue;
            }
            visited[ni] = true;
            drain_to[ni] = Some(i);
            let nz = heights[ni].max(z + 1.0e-4);
            filled[ni] = nz;
            heap.push(Node { z: nz, idx: ni as u32 });
        }
    }

    let mut acc = vec![1u32; n];
    for &i in order.iter().rev() {
        if let Some(t) = drain_to[i] {
            acc[t] = acc[t].saturating_add(acc[i]);
        }
    }

    let mut q_path = vec![0.0f32; n];
    let mut paths: Vec<Vec<usize>> = Vec::with_capacity(inflows.len());
    let cell_km2 = cell_m * cell_m / 1.0e6;
    for &(ix, iy, km2) in inflows {
        if ix >= w || iy >= h || km2 <= 0.0 {
            continue;
        }
        let q = inflow_discharge(km2, runoff_mm);
        let extra = (km2 / cell_km2).round() as u32;
        let mut path = Vec::new();
        let mut cur = Some(iy * w + ix);
        let mut guard = 0usize;
        while let Some(u) = cur {
            if guard >= n {
                break;
            }
            path.push(u);
            q_path[u] += q;
            acc[u] = acc[u].saturating_add(extra);
            cur = drain_to[u];
            guard += 1;
        }
        paths.push(path);
    }

    let mut thalweg_wse = vec![f32::NAN; n];
    for path in &paths {
        let mut prev_wse = f32::INFINITY;
        for &u in path {
            let wse = filled[u].min(prev_wse - 2.0e-4);
            prev_wse = wse;
            if thalweg_wse[u].is_nan() || wse < thalweg_wse[u] {
                thalweg_wse[u] = wse;
            }
        }
    }

    let orig_heights = heights.to_vec();
    let mut depth = vec![0.0f32; n];
    let mut river_seed = vec![false; n];

    for path in &paths {
        for &u in path {
            let q = q_path[u];
            let wse = thalweg_wse[u];
            let h_ch = (0.20 + 0.16 * (q / 0.25).max(1.0).ln()).clamp(0.20, 0.42);
            let bed_z = wse - h_ch - 0.06;
            let rad = 2i32;
            let ux = (u % w) as i32;
            let uy = (u / w) as i32;
            for dy in -rad..=rad {
                for dx in -rad..=rad {
                    let nx = ux + dx;
                    let ny = uy + dy;
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let dist = ((dx * dx + dy * dy) as f32).sqrt();
                    if dist > rad as f32 + 0.25 {
                        continue;
                    }
                    let ni = ny as usize * w + nx as usize;
                    let bank_lift = if dist < 0.5 {
                        0.0
                    } else if dist <= 1.15 {
                        0.35 * (h_ch + 0.06)
                    } else if dist <= 1.6 {
                        0.68 * (h_ch + 0.06)
                    } else {
                        0.92 * (h_ch + 0.06)
                    };
                    let target_z = bed_z + bank_lift;
                    if heights[ni] > target_z {
                        heights[ni] = target_z;
                    }
                    let d = (wse - heights[ni]).clamp(0.0, 2.2);
                    if d > depth[ni] {
                        depth[ni] = d;
                    }
                    if d >= 0.04 {
                        river_seed[ni] = true;
                    }
                }
            }
        }
    }

    let mut lake_queue = VecDeque::new();
    let mut in_basin = vec![false; n];
    for i in 0..n {
        if river_seed[i] && filled[i] - orig_heights[i] >= 0.12 {
            in_basin[i] = true;
            lake_queue.push_back(i);
        }
    }
    while let Some(u) = lake_queue.pop_front() {
        for ni in neighbours4(u, w) {
            if !in_basin[ni] && filled[ni] - orig_heights[ni] >= 0.12 {
                in_basin[ni] = true;
                lake_queue.push_back(ni);
            }
        }
    }
    for i in 0..n {
        if in_basin[i] {
            let d = (filled[i] - heights[i]).clamp(0.0, 2.5);
            if d > depth[i] {
                depth[i] = d;
            }
        }
    }

    (depth, filled, drain_to, acc)
}

pub fn from_heights(seed: u64, size: usize, mut raw: Vec<f32>, map: &RealMap) -> Result<World, WorldError> {
    let n = size;
    if n < MIN_SIZE || raw.len() != n * n || raw.iter().any(|h| !h.is_finite()) || map.cover.is_some_and(|c| c.len() != n * n) {
        return Err(WorldError::InvalidSize(n));
    }
    let fail = |reason: String| WorldError::GenerationFailed { seed, reason };
    let cell_m = map.cell_m;
    let runoff_mm = map.climate.annual_runoff_mm().max(150.0);

    let (init_depth, surface, flow, acc) = condition_and_seed_channels(&mut raw, n, n, cell_m, runoff_mm, map.inflows);

    let mut cfg = env::EnvConfig::default();
    cfg.cell_m = cell_m;
    cfg.climate = map.climate;
    cfg.seed = seed;
    cfg.start_day = crate::weather::START_DAY;
    cfg.morph_scale = 1.0;
    cfg.enable_weather = true;
    cfg.enable_groundwater = true;
    cfg.enable_erosion = true;
    cfg.threads = std::thread::available_parallelism().map(|t| t.get().clamp(2, 4)).unwrap_or(2);

    let mut env_world = env::EnvWorld::from_dem(n, n, &raw, cfg);
    env_world.set_all_borders(env::BorderCondition::Open);
    for m in &mut env_world.water.surface_mod {
        m.extra_manning = 0.025;
        m.root_binding = 2.4;
    }

    let closed = inflow_walls(n, cell_m, map.inflows);
    for y in 0..n {
        for x in 0..n {
            if closed[y * n + x] {
                env_world.set_border_closed(x, y);
            }
        }
    }

    let mut inputs = Vec::with_capacity(map.inflows.len() * 5);
    let cell_area = (cell_m * cell_m).max(0.25);
    let cell_km2 = cell_area / 1.0e6;
    for &(ix, iy, km2) in map.inflows.iter().filter(|&&(x, y, km2)| x < n && y < n && km2 > 0.0) {
        let q_total = inflow_discharge(km2, runoff_mm);
        let extra = (km2 / cell_km2).round() as u32;
        let mut cands: Vec<(usize, usize, f32)> = Vec::new();
        if ix == 0 || ix + 1 == n {
            for dy in -2i32..=2 {
                let ny = (iy as i32 + dy).clamp(1, n as i32 - 2) as usize;
                cands.push((ix, ny, raw[ny * n + ix]));
            }
        } else {
            for dx in -2i32..=2 {
                let nx = (ix as i32 + dx).clamp(1, n as i32 - 2) as usize;
                cands.push((nx, iy, raw[iy * n + nx]));
            }
        }
        let z_min = cands.iter().map(|c| c.2).fold(f32::INFINITY, f32::min);
        let mut weights = Vec::with_capacity(cands.len());
        let mut w_sum = 0.0f32;
        for &(cx, cy, cz) in &cands {
            let dz = (cz - z_min).max(0.0);
            if dz <= 0.45 {
                let wt = (0.50 - dz).max(0.05);
                weights.push((cx, cy, wt));
                w_sum += wt;
            }
        }
        if w_sum <= 0.0 {
            env_world.set_border_inflow(ix, iy, q_total);
            inputs.push(WaterInput {
                cell: (ix, iy),
                catchment: extra,
                kind: InputKind::Inflow,
                rate: q_total * env::climate::DAY_S as f32 / cell_area,
            });
        } else {
            for (cx, cy, wt) in weights {
                let q = q_total * (wt / w_sum);
                env_world.set_border_inflow(cx, cy, q);
                inputs.push(WaterInput {
                    cell: (cx, cy),
                    catchment: ((extra as f32) * (wt / w_sum)).round() as u32,
                    kind: InputKind::Inflow,
                    rate: q * env::climate::DAY_S as f32 / cell_area,
                });
            }
        }
    }

    for y in 0..n {
        let row = y * n;
        for x in 0..n {
            let d = init_depth[row + x];
            if d > 0.01 {
                env_world.add_surface_water(x, y, d);
            }
        }
    }

    env_world.equilibrate_river(600.0);
    prune_isolated_puddles(&mut env_world, 24);
    env_world.groundwater.equilibrate_with_surface(&env_world.strata, &env_world.water.h);
    sort_initial_strata(&mut env_world, seed);
    env_world.groundwater.equilibrate_with_surface(&env_world.strata, &env_world.water.h);
    env_world.reset_conservation_baseline();

    let height = env_world.strata.z.clone();
    let mut river = vec![false; n * n];
    let mut lake = vec![false; n * n];
    let mut river_flow = vec![0.0f32; n * n];
    let lake_level = vec![f32::NAN; n * n];
    let pond = vec![false; n * n];
    for i in 0..n * n {
        let d = env_world.water.h[i];
        if d >= 0.05 {
            let spd = env_world.water.vx[i].hypot(env_world.water.vy[i]);
            if spd >= 0.03 {
                river[i] = true;
                river_flow[i] = d * spd * cell_m;
            } else {
                lake[i] = true;
            }
        }
    }
    if river.iter().filter(|r| **r).count() < 20 {
        return Err(fail("fewer than 20 river cells".into()));
    }

    let at = |x: isize, y: isize| height[(y.clamp(0, n as isize - 1) as usize) * n + x.clamp(0, n as isize - 1) as usize];
    let slope: Vec<f32> = (0..n * n)
        .map(|i| {
            let (x, y) = ((i % n) as isize, (i / n) as isize);
            let (gx, gy) = ((at(x + 1, y) - at(x - 1, y)) / (2.0 * cell_m), (at(x, y + 1) - at(x, y - 1)) / (2.0 * cell_m));
            (gx * gx + gy * gy).sqrt()
        })
        .collect();

    let mut dist = vec![u32::MAX; n * n];
    let mut queue: VecDeque<usize> = (0..n * n).filter(|&i| river[i] || lake[i]).collect();
    queue.iter().for_each(|&i| dist[i] = 0);
    while let Some(i) = queue.pop_front() {
        for j in neighbours4(i, n) {
            if dist[j] == u32::MAX {
                dist[j] = dist[i] + 1;
                queue.push_back(j);
            }
        }
    }

    let wet = Fbm::new(seed ^ 0x3E7, 5, 4);
    let amplitude = height.iter().copied().fold(1.0f32, f32::max);
    let low = (0..n * n).filter(|&i| !lake[i] && !river[i]).map(|i| height[i]).fold(f32::INFINITY, f32::min);
    let high = (0..n * n).filter(|&i| !lake[i] && !river[i]).map(|i| height[i]).fold(f32::NEG_INFINITY, f32::max);
    let mix = crate::trees::flora(map.flora);
    let (mut moisture, mut forest) = (vec![0f32; n * n], vec![None; n * n]);
    for i in 0..n * n {
        let (u, v) = ((i % n) as f32 / n as f32, (i / n) as f32 / n as f32);
        let near = if dist[i] == u32::MAX { 0.0 } else { (-(dist[i] as f32) * cell_m / MOISTURE_REACH_M).exp() };
        moisture[i] = if lake[i] {
            1.0
        } else {
            (0.30 + 0.55 * near + 0.5 * (wet.sample(u, v) - 0.5) - 0.25 * height[i] / amplitude - 0.25 * slope[i].min(1.0)).clamp(0.0, 1.0)
        };
        if lake[i] || river[i] || env_world.water.h[i] >= 0.03 || (dist[i] as f32) * cell_m < RIPARIAN_CLEAR_M {
            continue;
        }
        let class = map.cover.map_or(10, |c| c[i]);
        let per_m2 = TREES_PER_M2.iter().find(|(c, _)| *c == class).map_or(0.0, |t| t.1);
        if hash01(seed, i) < per_m2 * cell_m * cell_m {
            let habitat = crate::trees::Habitat {
                moisture: moisture[i],
                slope: slope[i],
                height: (height[i] - low) / (high - low).max(1.0),
                cover: class,
            };
            forest[i] = Some(crate::trees::choose(mix, habitat, hash01(seed ^ 0x5452_4545, i)));
        }
    }

    Ok(World {
        seed,
        size: n,
        cell_m,
        sea_level_m: map.sea_level_m,
        climate: map.climate,
        height: grid_from(n, height),
        surface: grid_from(n, surface),
        flow_to: grid_from(n, flow),
        flow_acc: grid_from(n, acc),
        river: grid_from(n, river),
        river_flow: grid_from(n, river_flow),
        lake: grid_from(n, lake),
        lake_level: grid_from(n, lake_level),
        pond: grid_from(n, pond),
        water_inputs: inputs,
        moisture: grid_from(n, moisture),
        slope: grid_from(n, slope),
        forest: grid_from(n, forest),
        initial_env: Some(env_world),
    })
}
