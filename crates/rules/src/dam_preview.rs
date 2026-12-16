pub use crate::tuning::dam_preview::*;
use crate::buildings::{Amount, BuildingId, BuildingKind};
use crate::water::Cell;
use std::collections::HashSet;

pub fn loads_for(sim: &crate::SimState, cells: &[Cell], heights: &[f32]) -> usize {
    let spans = crate::dams::spans(cells);
    cells.iter().zip(heights).zip(spans).map(|((&c, &h), w)| {
        let have = sim.water.dam_height.get(c.0, c.1).copied().unwrap_or(0.0);
        ((h - have).max(0.0) / crate::dams::STEP_HEIGHT * w - 1e-3).ceil().max(0.0) as usize
    }).sum()
}

pub fn cost_for(sim: &crate::SimState, cells: &[Cell], heights: &[f32]) -> (Vec<Amount>, f32) {
    let loads = loads_for(sim, cells, heights) as f32;
    let cost = BuildingKind::dam().spec().cost.iter().map(|&(g, a)| (g, a * loads)).filter(|c| c.1 > 1e-3).collect();
    (cost, BuildingKind::dam().spec().work * loads)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DamPreview {
    pub level: f32,
    pub rise: f32,
    pub flooded: Vec<Cell>,
    pub flooded_trees: usize,
    pub flooded_buildings: Vec<BuildingId>,
    pub cost: Vec<Amount>,
    pub crest: f32,
    pub spill_at: Option<Cell>,
    pub pressure: f32,
    pub fill_days: f32,
    pub inflow: f32,
    pub pond_loss: f32,
}

impl DamPreview {
    pub fn fills(&self, margin: f32) -> bool {
        self.inflow >= margin * self.pond_loss
    }
}

pub fn preview(sim: &crate::SimState, cells: &[Cell], height: f32) -> Option<DamPreview> {
    preview_heights(sim, cells, &vec![height; cells.len()])
}

struct Ground {
    level: f32,
    crest: f32,
    spill_at: Option<Cell>,
    flooded: Vec<Cell>,
    in_pond: Vec<bool>,
    watershed: Vec<bool>,
}

fn wall(cells: &[Cell], heights: &[f32]) -> Option<(Vec<Cell>, Vec<f32>)> {
    let unique: HashSet<&Cell> = cells.iter().collect();
    if unique.len() != cells.len() || heights.len() != cells.len() {
        return None;
    }
    let (cells, heights): (Vec<Cell>, Vec<f32>) = cells.iter().copied().zip(heights.iter().copied()).filter(|p| p.1 > 0.0).unzip();
    (!cells.is_empty()).then_some((cells, heights))
}

fn ground(sim: &crate::SimState, cells: &[Cell], heights: &[f32]) -> Option<Ground> {
    let still = StillPond::behind(sim, cells, heights).ok()?;
    let (w, h) = (sim.height.width(), sim.height.height());
    let idx = |&(x, y): &Cell| y * w + x;
    let flooded: Vec<Cell> = still.flooded_cells();
    let mut in_pond = vec![false; w * h];
    flooded.iter().for_each(|c| in_pond[idx(c)] = true);
    let terrain = sim.height.as_slice();
    let flow_to = sim.world.flow_to.as_slice();
    let has_flow = flow_to.len() == w * h;
    let drains_to = |i: usize| {
        if has_flow {
            if let Some(d) = flow_to[i] {
                return Some(d);
            }
        }
        crate::water::neighbours8(w, i)
            .filter(|&j| terrain[j] < terrain[i])
            .min_by(|&a, &b| terrain[a].total_cmp(&terrain[b]))
    };
    let mut seen = vec![false; w * h];
    let mut stack: Vec<usize> = cells.iter().map(idx).collect();
    stack.extend(flooded.iter().map(idx));
    for &i in &stack { seen[i] = true; }
    while let Some(i) = stack.pop() {
        for n in crate::water::neighbours8(w, i) {
            if !seen[n] && drains_to(n).is_some_and(|d| seen[d]) {
                seen[n] = true;
                stack.push(n);
            }
        }
    }
    Some(Ground { level: still.level, crest: still.crest, spill_at: still.spill_at, flooded, in_pond, watershed: seen })
}

pub fn preview_heights(sim: &crate::SimState, cells: &[Cell], heights: &[f32]) -> Option<DamPreview> {
    let (cells, heights) = wall(cells, heights)?;
    estimate(sim, &cells, &heights, &ground(sim, &cells, &heights)?)
}

type GroundKey = (u64, u64, (u64, u64), (u64, u64), Vec<Cell>, Vec<u32>);
const GROUNDS_KEPT: usize = 12;

thread_local! {
    static GROUNDS: std::cell::RefCell<Vec<(GroundKey, std::rc::Rc<Ground>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn preview_heights_kept(sim: &crate::SimState, cells: &[Cell], heights: &[f32]) -> Option<DamPreview> {
    let (cells, heights) = wall(cells, heights)?;
    let ground = kept_ground(sim, &cells, &heights)?;
    estimate(sim, &cells, &heights, &ground)
}

fn kept_ground(sim: &crate::SimState, cells: &[Cell], heights: &[f32]) -> Option<std::rc::Rc<Ground>> {
    let key: GroundKey = (sim.instance, sim.water.topology_revision, sim.height.version(), sim.water.dam_height.version(), cells.to_vec(), heights.iter().map(|h| h.to_bits()).collect());
    let kept = GROUNDS.with(|g| {
        let mut g = g.borrow_mut();
        let at = g.iter().position(|(k, _)| *k == key)?;
        let entry = g.remove(at);
        let ground = entry.1.clone();
        g.push(entry);
        Some(ground)
    });
    let ground = match kept {
        Some(ground) => ground,
        None => {
            let ground = std::rc::Rc::new(ground(sim, cells, heights)?);
            GROUNDS.with(|g| {
                let mut g = g.borrow_mut();
                if g.len() >= GROUNDS_KEPT {
                    g.remove(0);
                }
                g.push((key, ground.clone()));
            });
            ground
        }
    };
    Some(ground)
}

fn estimate(sim: &crate::SimState, cells: &[Cell], heights: &[f32], ground: &Ground) -> Option<DamPreview> {
    let (w, h) = (sim.height.width(), sim.height.height());
    let idx = |&(x, y): &Cell| y * w + x;
    let seen = &ground.watershed;
    let in_pond = ground.in_pond.clone();
    let under = |c: &Cell| c.0 < w && c.1 < h && in_pond[idx(c)];

    let flooded_trees = sim.resources.items().iter()
        .filter(|r| r.kind.is_tree() && under(&r.cell)).count();
    let flooded_buildings = sim.buildings.buildings.iter()
        .filter(|b| b.cells().any(|c| under(&c))).map(|b| b.id).collect();

    let terrain = sim.height.as_slice();
    let (water, dams) = (sim.water.depth.as_slice(), sim.water.dam_height.as_slice());
    let by_cell: std::collections::HashMap<Cell, f32> = cells.iter().copied().zip(heights.iter().copied()).collect();
    let crest = |c: &Cell| terrain[idx(c)] + by_cell[c];
    let low = cells.iter().min_by(|a, b| crest(a).total_cmp(&crest(b)))?;
    let rise = (ground.level - (terrain[idx(low)] + dams[idx(low)] + water[idx(low)])).max(0.0);

    let forcing = sim.water.forcing();
    let pressure: f32 = sim.water.sources.iter().filter(|s| seen[s.y * w + s.x])
        .map(|s| s.rate * (1.0 + s.seasonality * (forcing.inflow - 1.0)).max(0.0)).sum();

    let cfg = &sim.water.config;
    let (fed, ice) = (sim.world.lake.as_slice(), sim.water.ice.as_slice());
    let loss_at = |i: usize| if fed[i] { 0.0 } else { forcing.evaporation * (1.0 - (ice[i] / crate::tuning::water::ICE_COVER_M).min(1.0)) + cfg.seepage };
    let in_pond: Vec<bool> = {
        let mut v = in_pond;
        cells.iter().for_each(|c| v[idx(c)] = true);
        v
    };
    let lost_on_way: f32 = (0..w * h).filter(|&i| seen[i] && !in_pond[i] && water[i] > crate::water::WET_EPS).map(loss_at).sum();
    let inflow = (pressure - lost_on_way).max(0.0);
    let pond_loss: f32 = ground.flooded.iter().map(idx).map(loss_at).sum();

    let missing: f32 = ground.flooded.iter().map(idx)
        .map(|i| (ground.level - terrain[i] - dams[i] - water[i]).max(0.0)).sum();
    let net = inflow - 0.5 * pond_loss;
    let fill_days = if missing <= 0.0 { 0.0 } else if inflow > pond_loss && net > 0.0 { missing / net } else { f32::INFINITY };

    Some(DamPreview {
        level: ground.level,
        rise,
        flooded: ground.flooded.clone(),
        flooded_trees,
        flooded_buildings,
        cost: cost_for(sim, cells, heights).0,
        crest: ground.crest,
        spill_at: ground.spill_at,
        pressure,
        fill_days,
        inflow,
        pond_loss,
    })
}

pub fn drowned_by(sim: &crate::SimState, then: impl Fn(usize, usize) -> f32) -> Vec<BuildingId> {
    let now = |x: usize, y: usize| sim.water.depth.get(x, y).copied().unwrap_or(0.0);
    let max = crate::buildings::MAX_BUILDING_DEPTH;
    sim.buildings.buildings.iter()
        .filter(|b| !b.kind.is_waterworks())
        .filter(|b| crate::buildings::footprint_depth(b.kind, b.pos, now) <= max && crate::buildings::footprint_depth(b.kind, b.pos, |x, y| then(x, y).max(now(x, y))) > max)
        .map(|b| b.id)
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Settled {
    pub rise: f32,
    pub flooded: Vec<Cell>,
    pub level: f32,
    pub depths: Vec<f32>,
}

pub fn settle(water: crate::water::Water, height: &crate::grid::HeightGrid, cells: &[Cell], heights: &[f32]) -> Option<Settled> {
    let pairs: Vec<(Cell, f32)> = cells.iter().copied().zip(heights.iter().copied())
        .filter(|&(c, h)| h > water.dam_height.get(c.0, c.1).copied().unwrap_or(0.0))
        .collect();
    if pairs.is_empty() {
        return None;
    }
    let mut without = water.clone();
    let mut with = water;
    let branch_threads = (with.env.water.threads / 2).max(1);
    without.env.water.threads = branch_threads;
    with.env.water.threads = branch_threads;
    with.raise_dam(&pairs).ok()?;
    with.refresh(height);
    let mut elapsed = 0.0f64;
    let mut last: Option<(f32, usize)> = None;
    loop {
        let step_s = SETTLE_CHUNK_S.min(SETTLE_MAX_S - elapsed);
        std::thread::scope(|sc| {
            sc.spawn(|| without.step_hydraulics(height, step_s));
            with.step_hydraulics(height, step_s);
        });
        elapsed += step_s;
        let pond = pond(&with, &without, height, cells);
        let still = last.is_some_and(|(lr, la)| {
            (pond.rise - lr).abs() < SETTLE_STILL_M
                && pond.flooded.len().abs_diff(la) <= (la / 25).max(4)
        });
        if still || elapsed >= SETTLE_MAX_S - 1e-6 {
            return Some(pond);
        }
        last = Some((pond.rise, pond.flooded.len()));
    }
}

fn pond(with: &crate::water::Water, without: &crate::water::Water, height: &crate::grid::HeightGrid, cells: &[Cell]) -> Settled {
    let n = height.width();
    let (ground, on, off) = (height.as_slice(), with.depth.as_slice(), without.depth.as_slice());
    let mut seen = vec![false; n * n];
    cells.iter().for_each(|c| seen[c.1 * n + c.0] = true);
    let mut stack: Vec<usize> = cells.iter().flat_map(|c| crate::water::neighbours8(n, c.1 * n + c.0)).collect();
    let mut out = Settled { rise: 0.0, flooded: Vec::new(), level: f32::NEG_INFINITY, depths: Vec::new() };
    while let Some(i) = stack.pop() {
        let change = on[i] - off[i];
        if seen[i] || change.abs() <= POND_RISE_M {
            continue;
        }
        seen[i] = true;
        stack.extend(crate::water::neighbours8(n, i));
        if change > 0.0 && on[i] > crate::water::WET_EPS {
            out.rise = out.rise.max(change);
            out.level = out.level.max(ground[i] + on[i]);
            out.flooded.push((i % n, i / n));
            out.depths.push(on[i]);
        }
    }
    out
}

const SETTLE_CHUNK_S: f64 = 15.0;
const SETTLE_STILL_M: f32 = 0.01;
const SETTLE_MAX_S: f64 = 120.0;
const POND_RISE_M: f32 = 0.02;

fn dam_sides<'a>(state: &'a crate::SimState, cells: &'a [Cell], idx: &'a [usize]) -> Option<impl Fn(usize, usize) -> i32 + 'a> {
    let water = &state.water;
    let depth = water.depth.as_slice();
    let n = state.height.width();
    let at = move |i: usize| ((i % n) as i64, (i / n) as i64);
    let adj = |a: Cell, b: Cell| a.0.abs_diff(b.0).max(a.1.abs_diff(b.1)) == 1;
    let tangent = move |k: usize| {
        let cur = cells[k];
        let a = if k > 0 && adj(cells[k - 1], cur) { cells[k - 1] } else { cur };
        let b = if k + 1 < cells.len() && adj(cells[k + 1], cur) { cells[k + 1] } else { cur };
        (b.0 as i64 - a.0 as i64, b.1 as i64 - a.1 as i64)
    };
    let raw = move |k: usize, m: usize| {
        let (t, c, p) = (tangent(k), at(idx[k]), at(m));
        (t.0 * (p.1 - c.1) - t.1 * (p.0 - c.0)).signum() as i32
    };
    let vel = water.velocity.as_slice();
    let terrain = state.height.as_slice();
    let surface = |i: usize| terrain[i] + water.dam_height.as_slice()[i] + depth[i].max(0.0);
    let (mut dam_flow, mut adj_flow) = (0.0f32, 0.0f32);
    let (mut neg, mut pos) = ((0.0f32, 0usize), (0.0f32, 0usize));
    for (k, &i) in idx.iter().enumerate() {
        let t = tangent(k);
        if depth[i] > crate::water::WET_EPS {
            let v = vel[i];
            dam_flow += t.0 as f32 * v.1 - t.1 as f32 * v.0;
        }
        for m in crate::water::neighbours8(n, i).filter(|&m| depth[m] > crate::water::WET_EPS && !idx.contains(&m)) {
            let v = vel[m];
            adj_flow += t.0 as f32 * v.1 - t.1 as f32 * v.0;
            match raw(k, m) {
                s if s < 0 => { neg.0 += surface(m); neg.1 += 1; }
                s if s > 0 => { pos.0 += surface(m); pos.1 += 1; }
                _ => {}
            }
        }
    }
    let head = match (neg.1 > 0, pos.1 > 0) {
        (true, false) => 1.0,
        (false, true) => -1.0,
        (true, true) => neg.0 / neg.1 as f32 - pos.0 / pos.1 as f32,
        (false, false) => 0.0,
    };
    let sign = if dam_flow.abs() > 1e-4 { dam_flow }
        else if head.abs() > 0.05 { head }
        else if adj_flow.abs() > 1e-4 { adj_flow }
        else if head.abs() > 1e-3 { head }
        else { return None }.signum() as i32;
    Some(move |k: usize, m: usize| raw(k, m) * sign)
}

pub struct StillPond {
    n: usize,
    flooded: Vec<usize>,
    pub level: f32,
    pub crest: f32,
    pub spill_at: Option<Cell>,
}

impl StillPond {
    pub fn flooded_cells(&self) -> Vec<Cell> {
        self.flooded.iter().map(|&i| (i % self.n, i / self.n)).collect()
    }

    pub fn behind(state: &crate::SimState, cells: &[Cell], heights: &[f32]) -> Result<StillPond, crate::water::WaterError> {
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;
        let water = &state.water;
        let idx = water.check_cells(cells)?;
        if heights.len() != cells.len() {
            return Err(crate::water::WaterError::NoCells);
        }
        for &hh in heights {
            crate::water::Water::check_positive("dam height", hh)?;
        }
        let terrain = state.height.as_slice();
        let n = state.height.width();
        let mut bed: Vec<f32> = terrain.iter().zip(water.dam_height.as_slice()).map(|(t, d)| t + d).collect();
        let mut is_new = vec![false; n * n];
        for (&i, &hh) in idx.iter().zip(heights) {
            bed[i] = terrain[i] + hh.max(water.dam_height.as_slice()[i]);
            is_new[i] = true;
        }
        let crest = idx.iter().map(|&i| bed[i]).fold(f32::INFINITY, f32::min);
        let dams = water.dam_height.as_slice();
        let sill = |i: usize, j: usize| bed[i].max(bed[j]).max(crate::water::corner(&bed, |k| is_new[k] || dams[k] > 0.0, n, i, j));
        let drains_to = |i: usize| crate::water::neighbours8(n, i).filter(|&j| terrain[j] < terrain[i]).min_by(|&a, &b| terrain[a].total_cmp(&terrain[b]).then(a.cmp(&b)));
        let side = (idx.len() > 1).then(|| dam_sides(state, cells, &idx)).flatten();
        let mut seeds: Vec<usize> = Vec::new();
        let mut below = vec![false; n * n];
        let mut any_below = false;
        match &side {
            Some(side) => {
                for (k, &d) in idx.iter().enumerate() {
                    for m in crate::water::neighbours8(n, d).filter(|&m| !is_new[m]) {
                        match side(k, m) {
                            s if s < 0 && (drains_to(m) == Some(d) || water.depth.as_slice()[m] > crate::water::WET_EPS) => seeds.push(m),
                            s if s > 0 => {
                                below[m] = true;
                                any_below = true;
                            }
                            _ => {}
                        }
                    }
                }
                seeds.sort_unstable();
                seeds.dedup();
            }
            None => {
                seeds = idx.iter().flat_map(|&d| crate::water::neighbours8(n, d).filter(move |&m| drains_to(m) == Some(d))).filter(|&m| !is_new[m]).collect();
                for m in idx.iter().filter_map(|&d| drains_to(d)).filter(|&m| !is_new[m]) {
                    below[m] = true;
                    any_below = true;
                }
            }
        }
        let (mut spill_level, mut spill_at) = (f32::INFINITY, None);
        if !seeds.is_empty() && any_below {
            let mut best = vec![f32::INFINITY; n * n];
            let mut saddle = vec![usize::MAX; n * n];
            let mut heap = BinaryHeap::new();
            let key = |l: f32, i: usize| Reverse(((l.max(-1.0e6) * 1000.0) as i64, i));
            for &s in &seeds {
                (best[s], saddle[s]) = (bed[s], s);
                heap.push(key(bed[s], s));
            }
            while let Some(Reverse((_, i))) = heap.pop() {
                let l = best[i];
                if l >= crest {
                    break;
                }
                if below[i] {
                    (spill_level, spill_at) = (l, Some(saddle[i]));
                    break;
                }
                for m in crate::water::neighbours8(n, i).filter(|&m| !is_new[m]) {
                    let nl = l.max(sill(i, m));
                    if nl < best[m] {
                        best[m] = nl;
                        saddle[m] = if nl > l { m } else { saddle[i] };
                        heap.push(key(nl, m));
                    }
                }
            }
        }
        let level = crest.min(spill_level);
        let spill_at = spill_at.filter(|_| spill_level < crest).map(|i| (i % n, i / n));
        let mut seen = vec![false; n * n];
        let mut stack: Vec<usize> = seeds.iter().copied().filter(|&m| bed[m] < level).collect();
        stack.iter().for_each(|&m| seen[m] = true);
        let mut flooded = Vec::new();
        while let Some(i) = stack.pop() {
            flooded.push(i);
            for m in crate::water::neighbours8(n, i) {
                if !seen[m] && !is_new[m] && sill(i, m) < level {
                    seen[m] = true;
                    stack.push(m);
                }
            }
        }
        flooded.sort_unstable();
        Ok(StillPond { n, flooded, level, crest, spill_at })
    }
}
