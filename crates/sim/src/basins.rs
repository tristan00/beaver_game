include!(concat!(env!("OUT_DIR"), "/basins_constants.rs"));
use std::collections::VecDeque;

use crate::agents::WorkKind;
use crate::buildings::{Building, BuildingId, BuildingKind, Status};
use crate::gates::{cell_taken, check_cell_open, claimed_work, depth, ground, invalid, is_water, push_history};
use crate::water::Cell;
use crate::work::Area;
use crate::{SimError, SimState};

const EPS: f32 = 1e-3;
const SILT_SETTLES_EVERY_DAYS: f64 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BasinCell { pub cell: Cell, pub target: f32, pub ground: f32, pub silt: f32, pub done: bool }

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BasinDay { pub wet_share: f32, pub mean_depth: f32, pub silted: f32 }

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BasinStatus {
    pub cells: usize,
    pub wet: usize,
    pub dug: usize,
    pub silted: usize,
    pub mean_depth: f32,
    pub max_depth: f32,
    pub volume: f32,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Basin {
    pub cells: Vec<BasinCell>,
    pub upkeep: bool,
    pub history: VecDeque<BasinDay>,
    pub status: Option<BasinStatus>,
    status_day: f64,
}

impl Basin {
    pub(crate) fn invalidate_status(&mut self) { self.status_day = f64::NEG_INFINITY; }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub cells: Vec<BasinCell>,
    pub too_deep: Vec<Cell>,
}

impl Plan {
    pub fn visits(&self) -> usize { self.cells.iter().map(|c| visits_for(c.ground, c.target)).sum() }
    pub fn labour_days(&self) -> f32 { dig_days(self.visits()) }
    pub fn mud(&self) -> f32 { self.visits() as f32 * MUD_PER_STEP }
}

fn visits_for(from: f32, target: f32) -> usize { ((from - target).max(0.0) / DIG_STEP - EPS).ceil().max(0.0) as usize }
pub fn dig_days(visits: usize) -> f32 { visits as f32 * DIG_WORK / crate::work::LABOUR_PER_DAY }

pub fn basin(sim: &SimState, id: BuildingId) -> Option<&Basin> {
    sim.buildings.building(id).and_then(|b| b.basin.as_deref())
}

pub(crate) fn basin_mut(sim: &mut SimState, id: BuildingId) -> Result<&mut Basin, SimError> {
    sim.buildings.buildings.iter_mut().find(|b| b.id == id).and_then(|b| b.basin.as_deref_mut()).ok_or_else(|| invalid("no such dug pond"))
}

pub fn plan(sim: &SimState, area: Area) -> Result<Plan, String> {
    let min = (area.min.0.min(area.max.0), area.min.1.min(area.max.1));
    let max = (area.min.0.max(area.max.0), area.min.1.max(area.max.1));
    let (w, h) = (max.0 - min.0 + 1, max.1 - min.1 + 1);
    let count = w * h;
    if w < 3 || h < 3 || count < MIN_CELLS {
        return Err(format!("Too small (min {MIN_CELLS} cells, at least 3×3)"));
    }
    if count > MAX_CELLS {
        return Err(format!("Too large (max {MAX_CELLS} cells)"));
    }
    let mut coords = Vec::with_capacity(count);
    for y in min.1..=max.1 {
        for x in min.0..=max.0 {
            let c = (x, y);
            check_cell_open(sim, c, None, true)?;
            if is_water(sim, c) {
                return Err("Dig on dry land beside water".into());
            }
            coords.push(c);
        }
    }
    let min_g = coords.iter().map(|&c| ground(sim, c)).fold(f32::INFINITY, f32::min);
    let target = min_g - DEFAULT_DEPTH;
    let mut too_deep = Vec::new();
    let mut cells = Vec::with_capacity(count);
    for cell in coords {
        let g = ground(sim, cell);
        if g - target > MAX_CUT + EPS {
            too_deep.push(cell);
        }
        cells.push(BasinCell { cell, target, ground: g, silt: 0.0, done: g <= target + EPS });
    }
    Ok(Plan { cells, too_deep })
}

pub fn check(p: &Plan) -> Result<(), String> {
    if p.too_deep.is_empty() { return Ok(()); }
    let over = p.cells.iter().map(|c| c.ground - c.target - MAX_CUT).fold(0.0, f32::max);
    Err(format!("Land {:.1} m too high", (over * 10.0).ceil().max(1.0) / 10.0))
}

pub fn place(sim: &mut SimState, area: Area) -> Result<BuildingId, SimError> {
    sim.unlocked(BuildingKind::basin()).map_err(|e| invalid(e.to_string()))?;
    let p = plan(sim, area).map_err(invalid)?;
    check(&p).map_err(invalid)?;
    let anchor = p.cells[p.cells.len() / 2].cell;
    let id = BuildingId(sim.buildings.fresh_id());
    let mut b = Building::new(id, BuildingKind::basin(), anchor, Status::Complete);
    b.basin = Some(Box::new(Basin {
        cells: p.cells,
        upkeep: true,
        history: VecDeque::new(),
        status: None,
        status_day: f64::NEG_INFINITY,
    }));
    sim.work.add_complete(&b).map_err(|e| invalid(format!("{e:?}")))?;
    sim.buildings.buildings.push(b);
    Ok(id)
}

fn occupied(sim: &SimState, cell: Cell) -> bool {
    sim.buildings.buildings.iter().any(|b| !b.kind.is_basin() && b.cells().any(|c| c == cell))
}

fn cell_work(sim: &SimState, k: &Basin, c: &BasinCell) -> bool {
    if occupied(sim, c.cell) { return false; }
    let h = ground(sim, c.cell);
    if !c.done { h > c.target + EPS } else { k.upkeep && h > c.target + SILT_TOLERANCE }
}

fn cell_task(sim: &SimState, k: &Basin, c: &BasinCell, upkeep: bool) -> bool {
    cell_work(sim, k, c) && c.done == upkeep
}

pub fn cell_needs_work(sim: &SimState, id: BuildingId, cell: Cell, upkeep: bool) -> bool {
    basin(sim, id).is_some_and(|k| k.cells.iter().any(|c| c.cell == cell && cell_task(sim, k, c, upkeep)))
}

pub fn has_work_for(sim: &SimState, id: BuildingId, upkeep: bool) -> bool {
    basin(sim, id).is_some_and(|k| k.cells.iter().any(|c| cell_task(sim, k, c, upkeep)))
}

pub fn has_work(sim: &SimState, id: BuildingId) -> bool {
    basin(sim, id).is_some_and(|k| k.cells.iter().any(|c| cell_work(sim, k, c)))
}

pub fn claimed(sim: &SimState, id: BuildingId, except: crate::colony::BeaverId) -> Vec<Cell> {
    claimed_work(sim, id, except, &[WorkKind::Dig])
}

pub fn next_job(sim: &SimState, id: BuildingId, from: Cell, taken: &[Cell], upkeep: bool) -> Option<Cell> {
    let k = basin(sim, id)?;
    k.cells.iter()
        .filter(|c| !taken.contains(&c.cell) && cell_task(sim, k, c, upkeep) && !crate::predators::in_view(sim, c.cell))
        .min_by_key(|c| (c.cell.0.abs_diff(from.0) + c.cell.1.abs_diff(from.1), c.cell))
        .map(|c| c.cell)
}

pub fn dig(sim: &mut SimState, id: BuildingId, cell: Cell) -> Result<(), SimError> {
    let c = *basin(sim, id).ok_or_else(|| invalid("no such dug pond"))?.cells.iter().find(|c| c.cell == cell).ok_or_else(|| invalid("not a cell of this dug pond"))?;
    let step = (ground(sim, cell) - c.target).min(DIG_STEP);
    if step <= EPS { mark_done(sim, id, cell); return Ok(()); }
    for t in sim.resources.at(cell).filter(|r| r.kind.is_tree()).map(|r| r.id).collect::<Vec<_>>() {
        if sim.resources.fell(t, f32::MAX / 4.0).is_err() {
            if let Some(r) = sim.resources.get(t) { crate::resources::note("GONE", r, format_args!("why=cleared for a dug pond")); }
            sim.resources.keep(|r| r.id != t);
        }
    }
    sim.water.dig_basin(&mut sim.height, &[cell], step).map_err(|e| invalid(e.to_string()))?;
    spoil(sim, cell, MUD_PER_STEP * step / DIG_STEP);
    if ground(sim, cell) <= c.target + EPS { mark_done(sim, id, cell); }
    Ok(())
}

fn mark_done(sim: &mut SimState, id: BuildingId, cell: Cell) {
    if let Ok(k) = basin_mut(sim, id) {
        for c in k.cells.iter_mut().filter(|c| c.cell == cell) { (c.done, c.silt) = (true, 0.0); }
        k.invalidate_status();
    }
}

fn spoil(sim: &mut SimState, cell: Cell, mud: f32) {
    let n = sim.height.width() as i64;
    let best = (-1i64..=1).flat_map(|dy| (-1i64..=1).map(move |dx| (dx, dy)))
        .filter(|&d| d != (0, 0))
        .filter_map(|(dx, dy)| {
            let (x, y) = (cell.0 as i64 + dx, cell.1 as i64 + dy);
            (x >= 0 && y >= 0 && x < n && y < n).then_some((x as usize, y as usize))
        })
        .filter(|&c| !is_water(sim, c) && !sim.water.canal.get(c.0, c.1).copied().unwrap_or(false) && !cell_taken(sim, c, None, true))
        .max_by(|&a, &b| ground(sim, a).total_cmp(&ground(sim, b)));
    let Some(bank) = best else { return };
    let kind = crate::content::content().roles.spoil;
    let near = sim.resources.items().iter().find(|r| r.kind == kind && r.cell.0.abs_diff(bank.0) <= 1 && r.cell.1.abs_diff(bank.1) <= 1).map(|r| r.id);
    match near.and_then(|id| sim.resources.get_mut(id).ok()) {
        Some(r) => { r.amount += mud; r.max_amount += mud; }
        None => { sim.resources.add(kind, bank, mud); }
    }
}

pub fn deepen_labour(sim: &SimState, id: BuildingId) -> Result<f32, String> {
    let k = basin(sim, id).ok_or("no such dug pond")?;
    let mut extra = 0usize;
    for c in &k.cells {
        if occupied(sim, c.cell) { continue; }
        let t = c.target - DIG_STEP;
        if c.ground - t <= MAX_CUT + EPS {
            extra += visits_for(ground(sim, c.cell), t).saturating_sub(visits_for(ground(sim, c.cell), c.target));
        }
    }
    if extra == 0 { return Err(format!("Already {MAX_CUT} m deep")); }
    Ok(dig_days(extra))
}

pub fn deepen(sim: &mut SimState, id: BuildingId) -> Result<(), SimError> {
    let _ = deepen_labour(sim, id).map_err(invalid)?;
    let free: Vec<Cell> = basin(sim, id).map(|k| k.cells.iter().filter(|c| !occupied(sim, c.cell)).map(|c| c.cell).collect()).unwrap_or_default();
    let k = basin_mut(sim, id)?;
    for c in &mut k.cells {
        if !free.contains(&c.cell) { continue; }
        let t = c.target - DIG_STEP;
        if c.ground - t <= MAX_CUT + EPS {
            c.target = t;
            c.done = false;
        }
    }
    k.invalidate_status();
    Ok(())
}

pub fn flooded_cells(sim: &SimState, k: &Basin) -> Vec<Cell> {
    k.cells.iter().filter(|c| depth(sim, c.cell) >= WET_DEPTH).map(|c| c.cell).collect()
}

pub fn silt_per_day(sim: &SimState, b: &Building, c: Cell) -> f32 {
    let (u, v) = sim.water.velocity.get(c.0, c.1).copied().unwrap_or((0.0, 0.0));
    let running = depth(sim, c) > WET_DEPTH && u.hypot(v) > 0.02;
    let faced = if b.pebbled { crate::maintenance::lasts(b.kind, crate::maintenance::Refit::Facing) } else { 1.0 };
    SILT_PER_DAY * if running { SILT_RUNNING_FACTOR } else { 1.0 } / faced
}

pub fn step(sim: &mut SimState, dt: f32) {
    let today = sim.time_days.floor();
    for id in sim.buildings.buildings.iter().filter(|b| b.basin.is_some()).map(|b| b.id).collect::<Vec<_>>() {
        silt(sim, id, dt);
        let Some(k) = basin(sim, id) else { continue };
        if k.status_day >= today { continue; }
        let (status, new_day) = (measure(sim, k), k.status_day.is_finite());
        let Ok(k) = basin_mut(sim, id) else { continue };
        if new_day {
            let wet_share = if status.cells == 0 { 0.0 } else { status.wet as f32 / status.cells as f32 };
            push_history(&mut k.history, HISTORY_DAYS, BasinDay { wet_share, mean_depth: status.mean_depth, silted: status.silted as f32 });
        }
        (k.status, k.status_day) = (Some(status), today);
    }
}

fn silt(sim: &mut SimState, id: BuildingId, dt: f32) {
    let settle = (sim.time_days / SILT_SETTLES_EVERY_DAYS).floor() > ((sim.time_days - dt as f64) / SILT_SETTLES_EVERY_DAYS).floor();
    let Some(b) = sim.buildings.building(id) else { return };
    let Some(k) = b.basin.as_deref() else { return };
    let (mut fills, mut silts) = (Vec::new(), Vec::with_capacity(k.cells.len()));
    for c in &k.cells {
        if occupied(sim, c.cell) || ground(sim, c.cell) >= c.ground - EPS { silts.push(c.silt); continue; }
        let mut s = c.silt + silt_per_day(sim, b, c.cell) * dt;
        if settle && s >= SILT_STEP {
            let steps = (s / SILT_STEP).floor();
            fills.push((c.cell, SILT_STEP * steps, c.ground));
            s -= SILT_STEP * steps;
        }
        silts.push(s);
    }
    if let Ok(k) = basin_mut(sim, id) { for (c, s) in k.cells.iter_mut().zip(silts) { c.silt = s; } }
    for (cell, amount, g) in fills { let _ = sim.water.silt_basin(&mut sim.height, cell, amount, g); }
}

fn measure(sim: &SimState, k: &Basin) -> BasinStatus {
    let mut s = BasinStatus { cells: k.cells.len(), ..Default::default() };
    let mut total = 0.0;
    for c in &k.cells {
        let (d, h) = (depth(sim, c.cell), ground(sim, c.cell));
        s.dug += usize::from(h < c.ground - EPS);
        s.silted += usize::from(c.done && h > c.target + SILT_TOLERANCE);
        if d >= WET_DEPTH {
            s.wet += 1;
            total += d;
            s.volume += d;
        }
        s.max_depth = s.max_depth.max(d);
    }
    s.mean_depth = if s.wet > 0 { total / s.wet as f32 } else { 0.0 };
    s
}

pub fn health(sim: &SimState, k: &Basin) -> f32 {
    let done: Vec<&BasinCell> = k.cells.iter().filter(|c| c.done).collect();
    if done.is_empty() { 1.0 } else { done.iter().filter(|c| ground(sim, c.cell) <= c.target + SILT_TOLERANCE).count() as f32 / done.len() as f32 }
}
