pub use crate::tuning::canals::*;
use std::collections::{BTreeSet, HashMap, VecDeque};

use crate::agents::WorkKind;
use crate::buildings::{Building, BuildingId, BuildingKind, Status};
use crate::content::DigShape;
use crate::gates::{apply_across, cell_taken, check_cell_open, claimed_work, depth, finish_gate, ground, invalid, is_water as water_cell, push_history, surface, Gate, GateSetting};
use crate::water::Cell;
use crate::work::Area;
use crate::{SimError, SimState};

const EPS: f32 = 1e-3;
const APPROACH_CELLS: usize = 15;
pub const FILL_MUD_PER_STEP: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CanalCell { pub cell: Cell, pub target: f32, pub ground: f32, pub row: u8, pub done: bool }

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CanalDay {
    pub floatable: f32,
    #[serde(default)] pub wet_share: f32,
    #[serde(default)] pub mean_depth: f32,
    pub inflow: f32,
    pub outflow: f32,
    pub silted: f32,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CanalStatus {
    pub cells: usize, pub wet: usize, pub floatable: usize, pub dug: usize, pub silted: usize,
    pub mean_depth: f32, pub max_depth: f32, #[serde(default)] pub volume: f32,
    pub inflow: f32, pub outflow: f32, pub source_level: f32,
}
impl CanalStatus {
    pub fn floatable_share(&self) -> f32 { if self.cells == 0 { 0.0 } else { self.floatable as f32 / self.cells as f32 } }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Canal {
    pub cells: Vec<CanalCell>,
    pub source: Cell,
    pub gates: Vec<Gate>,
    pub through: bool,
    pub upkeep: bool,
    pub history: VecDeque<CanalDay>,
    pub status: Option<CanalStatus>,
    status_day: f64,
}
impl Canal {
    pub fn route(&self) -> impl Iterator<Item = &CanalCell> { self.cells.iter().filter(|c| c.row == 0) }
    pub fn width(&self) -> u8 { self.cells.iter().map(|c| c.row + 1).max().unwrap_or(1) }
    pub fn end(&self) -> Cell { self.route().last().map_or(self.source, |c| c.cell) }
    pub fn invalidate_status(&mut self) { self.status_day = f64::NEG_INFINITY; }
}

pub use crate::content::CanalGrowth;

pub fn is_water(sim: &SimState, c: Cell) -> bool { water_cell(sim, c) }
pub fn canal(sim: &SimState, id: BuildingId) -> Option<&Canal> { sim.buildings.building(id).and_then(|b| b.canal.as_deref()) }
pub fn canal_mut(sim: &mut SimState, id: BuildingId) -> Result<&mut Canal, SimError> {
    sim.buildings.buildings.iter_mut().find(|b| b.id == id).and_then(|b| b.canal.as_deref_mut()).ok_or_else(|| invalid("no such canal"))
}
pub fn end_drop(sim: &SimState, k: &Canal) -> Option<f32> {
    let level = k.status.as_ref()?.source_level;
    let end = k.end();
    (depth(sim, end) > crate::buildings::WET_DEPTH).then(|| (level - surface(sim, end)).max(0.0))
}
pub fn gate_owner(sim: &SimState, cell: Cell) -> Option<BuildingId> {
    sim.buildings.buildings.iter().find(|b| b.gates().iter().any(|g| g.cell == cell)).map(|b| b.id)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Plan {
    pub kind: BuildingKind,
    pub cells: Vec<CanalCell>, pub source: Cell, pub level: f32, pub through: bool,
    pub too_deep: Vec<Cell>, pub expected: Vec<f32>, pub gate: Cell,
}
impl Plan {
    pub fn visits(&self) -> usize { self.cells.iter().map(|c| visits_for(c.ground, c.target)).sum() }
    pub fn labour_days(&self) -> f32 { dig_days(self.kind, self.visits()) }
    pub fn mud(&self) -> f32 { self.visits() as f32 * MUD_PER_STEP }
    pub fn floatable_share(&self) -> f32 {
        if self.expected.is_empty() { 0.0 } else { self.expected.iter().filter(|&&d| d >= FLOAT_DEPTH).count() as f32 / self.expected.len() as f32 }
    }
}

fn visits_for(from: f32, target: f32) -> usize { ((from - target).abs() / DIG_STEP - EPS).ceil().max(0.0) as usize }
fn owned(sim: &SimState, c: Cell, except: Option<BuildingId>) -> bool { cell_taken(sim, c, except, true) }

fn water_building(sim: &SimState, c: Cell, except: Option<BuildingId>) -> Option<&Building> {
    sim.buildings.buildings.iter().find(|b| Some(b.id) != except && b.canal.is_some() && b.cells().any(|x| x == c))
}

pub fn plan_area(sim: &SimState, kind: BuildingKind, area: Area) -> Result<Plan, String> {
    let exc = kind.excavation().ok_or("Not an excavation")?;
    let min = (area.min.0.min(area.max.0), area.min.1.min(area.max.1));
    let max = (area.min.0.max(area.max.0), area.min.1.max(area.max.1));
    let (w, h) = (max.0 - min.0 + 1, max.1 - min.1 + 1);
    let count = w * h;
    let max_cells = exc.cell_limit();
    let max_cut = exc.cut_limit();
    if w < exc.min_side || h < exc.min_side || count < exc.min_cells {
        return Err(format!("Too small (min {} cells, at least {}×{})", exc.min_cells, exc.min_side, exc.min_side));
    }
    if count > max_cells {
        return Err(format!("Too large (max {max_cells} cells)"));
    }
    let mut coords = Vec::with_capacity(count);
    for y in min.1..=max.1 {
        for x in min.0..=max.0 {
            let c = (x, y);
            check_cell_open(sim, c, None, true)?;
            if !exc.allow_water && is_water(sim, c) {
                return Err("Dig on dry land beside water".into());
            }
            coords.push(c);
        }
    }
    let ref_g = if exc.raise {
        coords.iter().map(|&c| ground(sim, c)).fold(f32::NEG_INFINITY, f32::max)
    } else {
        coords.iter().map(|&c| ground(sim, c)).fold(f32::INFINITY, f32::min)
    };
    let target = if exc.raise { ref_g + exc.default_depth } else { ref_g - exc.default_depth };
    let (mut cells, mut too_deep) = (Vec::with_capacity(count), Vec::new());
    for cell in coords {
        let g = ground(sim, cell);
        if (g - target).abs() > max_cut + EPS {
            too_deep.push(cell);
        }
        let done = if exc.raise { g >= target - EPS } else { g <= target + EPS };
        cells.push(CanalCell { cell, target, ground: g, row: 0, done });
    }
    let anchor = cells[cells.len() / 2].cell;
    Ok(Plan { kind, cells, source: anchor, level: ref_g, through: false, too_deep, expected: Vec::new(), gate: anchor })
}

fn canal_water(sim: &SimState, c: Cell, except: Option<BuildingId>) -> bool {
    is_water(sim, c) || water_building(sim, c, except).is_some()
}

fn lock_structure(sim: &SimState, c: Cell, except: Option<BuildingId>) -> bool {
    crate::locks::all(sim).any(|l| Some(l.building) != except && (crate::locks::lock_cells(sim, &l).contains(&c) || crate::locks::wall_cells(sim, &l).contains(&c)))
}

pub fn canal_line(points: &[Cell]) -> Vec<Cell> {
    let path = crate::dams::line(points);
    let mut out = Vec::with_capacity(path.len() * 2);
    for (i, &c) in path.iter().enumerate() {
        if i > 0 {
            let prev = path[i - 1];
            if prev.0 != c.0 && prev.1 != c.1 {
                out.push((c.0, prev.1));
            }
        }
        out.push(c);
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|c| seen.insert(*c));
    out
}

fn check_canal_cell(sim: &SimState, c: Cell, except: Option<BuildingId>) -> Result<bool, String> {
    if !sim.water.depth.in_bounds(c.0, c.1) { return Err("off the map".into()); }
    if !sim.fog.explored(c) { return Err("Unexplored".into()); }
    if sim.resources.boulder_at(c) { return Err("a boulder is in the way".into()); }
    if water_building(sim, c, except).is_some() { return Ok(false); }
    let blocked = sim.buildings.buildings.iter().any(|b| Some(b.id) != except && b.cells().any(|x| x == c))
        || sim.water.dam_height.get(c.0, c.1).is_some_and(|h| *h > 0.0)
        || lock_structure(sim, c, except);
    if blocked { return Err("something is already built there".into()); }
    Ok(true)
}

fn profile(sim: &SimState, route: &[Cell], bed0: f32) -> Vec<f32> {
    let mut bed = bed0;
    route.iter().enumerate().map(|(i, &c)| {
        bed = if i > 0 { (bed - BED_FALL).min(ground(sim, c) - MIN_COVER) } else { bed.min(ground(sim, c) - MIN_COVER.min(INTAKE_BELOW_LEVEL)) };
        bed
    }).collect()
}

pub fn plan(sim: &SimState, drawn: &[Cell]) -> Result<Plan, String> { plan_from(sim, drawn, None) }

pub fn plan_from(sim: &SimState, drawn: &[Cell], extending: Option<BuildingId>) -> Result<Plan, String> {
    if drawn.len() < if extending.is_some() { 1 } else { 2 } { return Err("Draw from water onto land".into()); }
    if !drawn.windows(2).all(|w| w[0].0.abs_diff(w[1].0) + w[0].1.abs_diff(w[1].1) == 1) { return Err("A canal can't turn on a corner".into()); }
    let n = sim.height.width();
    if drawn.iter().any(|c| c.0 >= n || c.1 >= n) { return Err("Outside the map".into()); }
    let mut seen = BTreeSet::new();
    if !drawn.iter().all(|c| seen.insert(*c)) { return Err("A canal can't cross itself".into()); }
    if let Some(id) = extending && let Some(k) = canal(sim, id) && drawn.iter().any(|c| k.cells.iter().any(|o| o.cell == *c)) {
        return Err("A canal can't cross itself".into());
    }
    let wet = |c: Cell| canal_water(sim, c, extending);
    let (start, last) = match drawn.iter().position(|&c| !wet(c)) {
        Some(s) => (s, drawn.iter().rposition(|&c| !wet(c)).expect("one land cell")),
        None => {
            let shallow = |c: Cell| water_building(sim, c, extending).is_none() && depth(sim, c) < crate::raft_landing::RAFT_DEPTH;
            let s = drawn.iter().position(|&c| shallow(c)).ok_or("Draw onto land")?;
            let l = drawn.iter().rposition(|&c| shallow(c)).expect("shallow cell");
            (s, l)
        }
    };
    if start == 0 && extending.is_none() && !wet(drawn[0]) { return Err("Must start at water".into()); }
    let (mut route, through) = (drawn.to_vec(), last + 1 < drawn.len());
    let (source, level, bed0) = match extending.and_then(|id| canal(sim, id)) {
        Some(c) => {
            let end = c.route().last().copied().ok_or("Nothing to extend")?;
            if end.cell.0.abs_diff(route[0].0) + end.cell.1.abs_diff(route[0].1) != 1 { return Err("Draw on from the canal's end".into()); }
            (c.source, c.status.as_ref().map_or(surface(sim, c.source), |s| s.source_level), end.target - BED_FALL)
        }
        None => {
            let tap = drawn[start.saturating_sub(1)];
            if let Some(wb) = water_building(sim, tap, None) {
                let (src, level) = if depth(sim, tap) >= WET_DEPTH {
                    (tap, surface(sim, tap))
                } else if let Some(ok) = wb.canal.as_deref() {
                    (ok.source, ok.status.as_ref().map_or(surface(sim, ok.source), |st| st.source_level))
                } else {
                    (tap, surface(sim, drawn[0]))
                };
                (src, level, level - INTAKE_BELOW_LEVEL)
            } else {
                let level = surface(sim, drawn[0]);
                let bed0 = level - INTAKE_BELOW_LEVEL;
                let approach = approach_channel(sim, drawn[0], bed0, &drawn[1..]);
                let source = approach.first().copied().unwrap_or(drawn[0]);
                if !approach.is_empty() { route.splice(0..0, approach); }
                (source, level, bed0)
            }
        }
    };
    let shift = route.len() - drawn.len();
    let (start, last) = (start + shift, last + shift);
    let keep: Vec<bool> = route.iter().map(|&c| check_canal_cell(sim, c, extending)).collect::<Result<_, _>>()?;
    let kept_n = keep.iter().filter(|&&k| k).count();
    if kept_n == 0 { return Err("Draw onto land".into()); }
    if kept_n > MAX_CELLS { return Err(format!("Too long (max {MAX_CELLS} cells)")); }
    let mut targets = vec![bed0; start];
    targets.extend(profile(sim, &route[start..=last], bed0));
    let mut bed = *targets.last().expect("one land cell");
    for &c in &route[last + 1..] { bed = (bed - BED_FALL).min(ground(sim, c)); targets.push(bed); }
    let (mut cells, mut expected, mut too_deep) = (Vec::with_capacity(kept_n), Vec::with_capacity(kept_n), Vec::new());
    for ((&cell, &target), kept) in route.iter().zip(&targets).zip(keep) {
        if !kept { continue; }
        let g = ground(sim, cell);
        if g - target > MAX_CUT + EPS { too_deep.push(cell); }
        expected.push(if through { (level - target).clamp(0.0, 0.3) } else { (level - target).max(0.0) });
        cells.push(CanalCell { cell, target, ground: g, row: 0, done: g <= target + EPS });
    }
    let mut gate = cells.iter().find(|c| c.cell == route[start]).map_or(cells[0].cell, |c| c.cell);
    let route_cells: Vec<Cell> = cells.iter().map(|c| c.cell).collect();
    if let Some(gi) = route_cells.iter().position(|&c| c == gate) {
        let targets_map: HashMap<Cell, f32> = cells.iter().map(|c| (c.cell, c.target)).collect();
        let bed = |c: Cell| targets_map.get(&c).copied().unwrap_or_else(|| ground(sim, c) + sim.water.dam_height.get(c.0, c.1).copied().unwrap_or(0.0));
        if let Some(ti) = watertight_gate_idx(sim, &route_cells, gi, source, level, |c| vec![c], &bed) {
            gate = route_cells[ti];
        }
    }
    let kind = extending.and_then(|id| sim.buildings.building(id)).map_or_else(BuildingKind::canal, |b| b.kind);
    Ok(Plan { kind, cells, source, level, through, too_deep, expected, gate })
}

fn gate_bypassed(sim: &SimState, seed: Cell, next: Cell, blocked: &[Cell], level: f32, bed: &impl Fn(Cell) -> f32) -> bool {
    if blocked.contains(&next) { return false; }
    let (w, h) = (sim.height.width() as i64, sim.height.height() as i64);
    let pivot = blocked[0];
    let pass = |c: Cell| {
        !blocked.contains(&c)
            && c.0.abs_diff(pivot.0) <= 14
            && c.1.abs_diff(pivot.1) <= 14
            && bed(c) < level - 0.01
    };
    let mut seen = BTreeSet::new();
    let mut q = VecDeque::new();
    if !blocked.contains(&seed) {
        seen.insert(seed);
        q.push_back(seed);
    }
    while let Some(c) = q.pop_front() {
        if c == next { return true; }
        for dy in -1i64..=1 {
            for dx in -1i64..=1 {
                if dx == 0 && dy == 0 { continue; }
                let (nx, ny) = (c.0 as i64 + dx, c.1 as i64 + dy);
                if nx < 0 || ny < 0 || nx >= w || ny >= h { continue; }
                let m = (nx as usize, ny as usize);
                if seen.contains(&m) || !pass(m) { continue; }
                if dx != 0 && dy != 0 {
                    let (a, b) = ((m.0, c.1), (c.0, m.1));
                    let a_hi = blocked.contains(&a) || sim.water.dam_height.get(a.0, a.1).is_some_and(|&d| d > 0.0);
                    let b_hi = blocked.contains(&b) || sim.water.dam_height.get(b.0, b.1).is_some_and(|&d| d > 0.0);
                    if a_hi || b_hi {
                        let za = if blocked.contains(&a) { f32::INFINITY } else { bed(a) };
                        let zb = if blocked.contains(&b) { f32::INFINITY } else { bed(b) };
                        if za.min(zb) >= level - 0.01 { continue; }
                    }
                }
                seen.insert(m);
                q.push_back(m);
            }
        }
    }
    false
}

fn watertight_gate_idx(
    sim: &SimState,
    route: &[Cell],
    from: usize,
    source: Cell,
    level: f32,
    span_at: impl Fn(Cell) -> Vec<Cell>,
    bed: &impl Fn(Cell) -> f32,
) -> Option<usize> {
    if route.len() < 2 || from + 1 >= route.len() { return None; }
    let end = (from + 7).min(route.len() - 1);
    (from..end).find(|&i| {
        let up = if i > 0 { route[i - 1] } else { source };
        let span = span_at(route[i]);
        !gate_bypassed(sim, up, route[i + 1], &span, level, bed)
    })
}

fn span_for(k: &Canal, g: Cell) -> Vec<Cell> {
    std::iter::once(g).chain(k.cells.iter().filter(|c| c.row > 0 && c.cell.0.abs_diff(g.0) + c.cell.1.abs_diff(g.1) == 1).map(|c| c.cell)).collect()
}

pub fn seal_gate(sim: &mut SimState, id: BuildingId, cell: Cell) {
    let Some(k) = canal(sim, id) else { return };
    let Some(g) = k.gates.iter().find(|g| g.cell == cell).copied() else { return };
    if g.switch || g.lock != crate::gates::LockState::None || !g.built { return; }
    let route: Vec<Cell> = k.route().map(|c| c.cell).collect();
    let Some(gi) = route.iter().position(|&c| c == cell) else { return };
    if gi + 1 >= route.len() { return; }
    let level = k.status.as_ref().map_or(surface(sim, k.source), |st| st.source_level);
    let old_span = gate_cells(k, cell);
    let bed = |c: Cell| ground(sim, c) + if old_span.contains(&c) { 0.0 } else { sim.water.dam_height.get(c.0, c.1).copied().unwrap_or(0.0) };
    let up = if gi > 0 { route[gi - 1] } else { k.source };
    if !gate_bypassed(sim, up, route[gi + 1], &old_span, level, &bed) {
        return;
    }
    let Some(ti) = watertight_gate_idx(sim, &route, gi + 1, k.source, level, |c| span_for(k, c), &bed) else { return };
    let new_cell = route[ti];
    if k.gates.iter().any(|o| o.cell == new_cell) { return; }
    let Some(cc) = k.cells.iter().find(|c| c.cell == new_cell).copied() else { return };
    for c in old_span {
        let _ = sim.water.clear_structure(c);
    }
    if let Ok(k) = canal_mut(sim, id) {
        if let Some(gm) = k.gates.iter_mut().find(|o| o.cell == cell) {
            gm.cell = new_cell;
            gm.floor = cc.target;
            gm.top = gm.top.max(cc.ground).max(level + GATE_FREEBOARD);
        }
        k.invalidate_status();
    }
    let _ = apply_gate(sim, id, new_cell);
}

pub fn seal_gates(sim: &mut SimState) {
    let pairs: Vec<(BuildingId, Cell)> = sim.buildings.buildings.iter()
        .filter_map(|b| b.canal.as_deref().map(|k| (b.id, k)))
        .flat_map(|(id, k)| k.gates.iter().map(move |g| (id, g.cell)))
        .collect();
    for (id, cell) in pairs {
        seal_gate(sim, id, cell);
    }
}

fn approach_channel(sim: &SimState, from: Cell, bed: f32, avoid: &[Cell]) -> Vec<Cell> {
    if ground(sim, from) <= bed + EPS { return Vec::new(); }
    let n = sim.height.width() as i64;
    let (mut prev, mut queue) = (HashMap::from([(from, from)]), VecDeque::from([(from, 0usize)]));
    while let Some((c, d)) = queue.pop_front() {
        if c != from && ground(sim, c) <= bed + EPS {
            let (mut path, mut at) = (vec![c], c);
            while prev[&at] != from { at = prev[&at]; path.push(at); }
            return path;
        }
        if d >= APPROACH_CELLS { continue; }
        for (dx, dy) in [(1i64, 0), (-1, 0), (0, 1), (0, -1)] {
            let (x, y) = (c.0 as i64 + dx, c.1 as i64 + dy);
            if x < 0 || y < 0 || x >= n || y >= n { continue; }
            let m = (x as usize, y as usize);
            if !prev.contains_key(&m) && !avoid.contains(&m) && is_water(sim, m) && !owned(sim, m, None) {
                prev.insert(m, c);
                queue.push_back((m, d + 1));
            }
        }
    }
    Vec::new()
}

pub fn check(plan: &Plan) -> Result<(), String> {
    if plan.too_deep.is_empty() { return Ok(()); }
    let limit = plan.kind.excavation().map_or(MAX_CUT, |e| e.cut_limit());
    let over = plan.cells.iter().map(|c| (c.ground - c.target).abs() - limit).fold(0.0, f32::max);
    let why = if plan.kind.excavation().is_some_and(|e| e.raise) { "Slope" } else { "Land" };
    Err(format!("{why} {:.1} m past earthwork limit", (over * 10.0).ceil().max(1.0) / 10.0))
}

pub fn place(sim: &mut SimState, drawn: &[Cell]) -> Result<BuildingId, SimError> {
    place_line(sim, BuildingKind::canal(), drawn)
}

pub fn place_line(sim: &mut SimState, kind: BuildingKind, drawn: &[Cell]) -> Result<BuildingId, SimError> {
    sim.unlocked(kind).map_err(|e| invalid(e.to_string()))?;
    let p = plan(sim, drawn).map_err(invalid)?;
    check(&p).map_err(invalid)?;
    let first = *p.cells.iter().find(|c| c.cell == p.gate).expect("gate on route");
    insert_excavation(sim, kind, first.cell, p)
}

pub fn place_area(sim: &mut SimState, kind: BuildingKind, area: Area) -> Result<BuildingId, SimError> {
    sim.unlocked(kind).map_err(|e| invalid(e.to_string()))?;
    let p = plan_area(sim, kind, area).map_err(invalid)?;
    check(&p).map_err(invalid)?;
    insert_excavation(sim, kind, p.gate, p)
}

fn insert_excavation(sim: &mut SimState, kind: BuildingKind, pos: Cell, p: Plan) -> Result<BuildingId, SimError> {
    let id = BuildingId(sim.buildings.fresh_id());
    let mut b = Building::new(id, kind, pos, Status::Complete);
    b.canal = Some(Box::new(Canal { cells: p.cells, source: p.source, gates: Vec::new(), through: p.through, upkeep: true, history: VecDeque::new(), status: None, status_day: f64::NEG_INFINITY }));
    sim.work.add_complete(&b).map_err(|e| invalid(format!("{e:?}")))?;
    sim.buildings.buildings.push(b);
    Ok(id)
}

fn occupied(sim: &SimState, b: &Building, cell: Cell) -> bool {
    b.kind.allows_buildings_inside() && sim.buildings.buildings.iter().any(|o| o.id != b.id && o.cells().any(|c| c == cell))
}

fn cell_work(sim: &SimState, b: &Building, k: &Canal, c: &CanalCell) -> bool {
    if occupied(sim, b, c.cell) { return false; }
    let h = ground(sim, c.cell);
    let raise_site = c.target > c.ground + EPS;
    if !c.done {
        if h > c.target + EPS { return true; }
        h < c.target - EPS && (raise_site || b.kind.excavation().is_some_and(|e| e.raise || e.grow.contains(&CanalGrowth::Raise)))
    } else if k.upkeep {
        if raise_site { h < c.target - SILT_TOLERANCE } else { h > c.target + SILT_TOLERANCE }
    } else {
        false
    }
}

pub fn cell_raises(sim: &SimState, id: BuildingId, cell: Cell) -> bool {
    let Some(b) = sim.buildings.building(id) else { return false };
    let Some(k) = b.canal.as_deref() else { return false };
    let Some(c) = k.cells.iter().find(|c| c.cell == cell) else { return false };
    ground(sim, cell) < c.target - EPS && (c.target > c.ground + EPS || !c.done)
}

pub fn fill_left(sim: &SimState, id: BuildingId) -> f32 {
    let Some(b) = sim.buildings.building(id) else { return 0.0 };
    b.canal.iter().flat_map(|k| k.cells.iter().filter(|c| cell_work(sim, b, k, c)))
        .map(|c| (c.target - ground(sim, c.cell)).max(0.0) * FILL_MUD_PER_STEP / DIG_STEP).sum()
}

pub fn has_raise_work(sim: &SimState, id: BuildingId, upkeep: bool) -> bool {
    let Some(b) = sim.buildings.building(id) else { return false };
    let Some(k) = b.canal.as_deref() else { return false };
    k.cells.iter().any(|c| cell_task(sim, b, k, c, upkeep) && cell_raises(sim, id, c.cell))
}
fn cell_task(sim: &SimState, b: &Building, k: &Canal, c: &CanalCell, upkeep: bool) -> bool { cell_work(sim, b, k, c) && c.done == upkeep }
pub fn cell_needs_work(sim: &SimState, id: BuildingId, cell: Cell, upkeep: bool) -> bool {
    sim.buildings.building(id).and_then(|b| b.canal.as_deref().map(|k| (b, k))).is_some_and(|(b, k)| k.cells.iter().any(|c| c.cell == cell && cell_task(sim, b, k, c, upkeep)))
}
fn gate_pending(sim: &SimState, k: &Canal) -> bool {
    k.gates.iter().any(|g| !g.built || g.pending.is_some() || crate::locks::pending(sim, g.cell))
}
pub fn has_work_for(sim: &SimState, id: BuildingId, upkeep: bool) -> bool {
    sim.buildings.building(id).and_then(|b| b.canal.as_deref().map(|k| (b, k)))
        .is_some_and(|(b, k)| (!upkeep && gate_pending(sim, k)) || k.cells.iter().any(|c| cell_task(sim, b, k, c, upkeep)))
}
pub fn has_work(sim: &SimState, id: BuildingId) -> bool {
    sim.buildings.building(id).and_then(|b| b.canal.as_deref().map(|k| (b, k)))
        .is_some_and(|(b, k)| gate_pending(sim, k) || k.cells.iter().any(|c| cell_work(sim, b, k, c)))
}
pub fn claimed(sim: &SimState, id: BuildingId, except: crate::colony::BeaverId) -> Vec<Cell> {
    claimed_work(sim, id, except, &[WorkKind::Dig, WorkKind::Gate])
}

pub fn next_job(sim: &SimState, id: BuildingId, from: Cell, taken: &[Cell], upkeep: bool) -> Option<(Cell, bool)> {
    let b = sim.buildings.building(id)?;
    let k = b.canal.as_deref()?;
    let exc = b.kind.excavation()?;
    if exc.gates && !upkeep && let Some(g) = k.gates.iter().find(|g| crate::gates::visit_ready(sim, id, g) && !taken.contains(&g.cell) && !crate::predators::in_view(sim, g.cell)) {
        return Some((g.cell, true));
    }
    let open: Vec<&CanalCell> = k.cells.iter().filter(|c| !taken.contains(&c.cell) && cell_task(sim, b, k, c, upkeep) && !crate::predators::in_view(sim, c.cell)).collect();
    if exc.shape == DigShape::Rect {
        return open.into_iter()
            .min_by_key(|c| (c.cell.0.abs_diff(from.0) + c.cell.1.abs_diff(from.1), c.cell))
            .map(|c| (c.cell, false));
    }
    let is_gate = |c: Cell| k.gates.iter().any(|g| g.cell == c);
    open.iter().filter(|c| !c.done && !is_gate(c.cell)).max_by_key(|c| (c.row == 0, k.cells.iter().position(|o| o.cell == c.cell)))
        .or_else(|| open.iter().find(|c| is_gate(c.cell) && !c.done))
        .or_else(|| open.first())
        .map(|c| (c.cell, false))
}

pub fn dig(sim: &mut SimState, id: BuildingId, cell: Cell) -> Result<(), SimError> {
    let b = sim.buildings.building(id).ok_or_else(|| invalid("no such excavation"))?;
    let exc = b.kind.excavation().ok_or_else(|| invalid("not an excavation"))?;
    let c = *b.canal.as_deref().ok_or_else(|| invalid("no such excavation"))?.cells.iter().find(|c| c.cell == cell).ok_or_else(|| invalid("not a cell of this excavation"))?;
    let step = (ground(sim, cell) - c.target).min(DIG_STEP);
    if step <= EPS { mark_done(sim, id, cell); return Ok(()); }
    for t in sim.resources.at(cell).filter(|r| r.kind.is_tree()).map(|r| r.id).collect::<Vec<_>>() {
        if sim.resources.fell(t, f32::MAX / 4.0).is_err() {
            sim.resources.keep(|r| r.id != t);
        }
    }
    let dug = sim.water.dig_canal(&mut sim.height, &[cell], step, exc.mark_canal).map_err(|e| invalid(e.to_string()))?;
    spoil(sim, cell, dug);
    if exc.gates {
        let hit: Vec<Cell> = canal(sim, id).map(|k| k.gates.iter().filter(|g| g.built && gate_cells(k, g.cell).contains(&cell)).map(|g| g.cell).collect()).unwrap_or_default();
        for gc in hit { apply_gate(sim, id, gc)?; }
    }
    if ground(sim, cell) <= c.target + EPS { mark_done(sim, id, cell); }
    Ok(())
}

fn mark_done(sim: &mut SimState, id: BuildingId, cell: Cell) {
    if let Ok(k) = canal_mut(sim, id) {
        for c in k.cells.iter_mut().filter(|c| c.cell == cell) { c.done = true; }
        k.invalidate_status();
    }
}

pub fn flooded_cells(sim: &SimState, k: &Canal) -> Vec<Cell> {
    k.cells.iter().filter(|c| depth(sim, c.cell) >= WET_DEPTH).map(|c| c.cell).collect()
}

pub fn plan_gate(sim: &SimState, id: BuildingId, cell: Cell) -> Result<f32, String> {
    crate::gates::check_unlocked(sim)?;
    let b = sim.buildings.building(id).ok_or("no such canal")?;
    if !b.kind.excavation().is_some_and(|e| e.gates) { return Err("this excavation cannot take gates".into()); }
    let k = b.canal.as_deref().ok_or("no such canal")?;
    if !k.route().any(|c| c.cell == cell) { return Err("pick a cell along the canal".into()); }
    if k.gates.iter().any(|g| g.cell == cell) { return Err("already a gate".into()); }
    Ok(crate::content::content().works.gate.iter().map(|c| c.1).sum())
}

pub fn fill(
    sim: &mut SimState,
    id: BuildingId,
    cell: Cell,
    mud: f32,
    pond: crate::ponds::PondId,
    fresh: Option<crate::buildings::Producer>,
    use_kind: crate::buildings::Use,
) -> f32 {
    let Some(c) = canal(sim, id).and_then(|k| k.cells.iter().find(|c| c.cell == cell).copied()) else { return 0.0 };
    let need_dz = (c.target - ground(sim, cell)).max(0.0);
    if need_dz <= EPS { mark_done(sim, id, cell); return 0.0; }
    let share = (mud / FILL_MUD_PER_STEP).clamp(0.0, 1.0);
    let step = (DIG_STEP * share).min(need_dz);
    if step <= EPS || sim.water.raise_terrain(&mut sim.height, cell, world::env::Material::Mud, step).is_err() { return 0.0; }
    let used = (FILL_MUD_PER_STEP * (step / DIG_STEP)).min(mud);
    if let Some(g) = spoil_good() {
        sim.buildings.stores.book_delivery(pond, g, used, fresh, use_kind);
    }
    if ground(sim, cell) >= c.target - EPS { mark_done(sim, id, cell); }
    used
}

fn insert_opening(sim: &mut SimState, id: BuildingId, cell: Cell, switch_mask: Option<u8>) -> Result<(), SimError> {
    plan_gate(sim, id, cell).map_err(invalid)?;
    let (floor, top) = {
        let k = canal(sim, id).ok_or_else(|| invalid("no such canal"))?;
        let cc = k.cells.iter().find(|c| c.cell == cell).ok_or_else(|| invalid("not a cell of this canal"))?;
        let lvl = k.status.as_ref().map_or(surface(sim, k.source), |st| st.source_level).max(surface(sim, cell));
        (cc.target, cc.ground.max(lvl + GATE_FREEBOARD))
    };
    let g = match switch_mask {
        Some(m) => Gate::new_switch(cell, floor, top, m),
        None => Gate::new(cell, floor, top),
    };
    let k = canal_mut(sim, id)?;
    k.gates.push(g);
    k.invalidate_status();
    Ok(())
}

pub fn add_switch(sim: &mut SimState, id: BuildingId, cell: Cell, mask: u8) -> Result<(), SimError> {
    insert_opening(sim, id, cell, Some(mask))
}

pub fn add_gate(sim: &mut SimState, id: BuildingId, cell: Cell) -> Result<(), SimError> {
    insert_opening(sim, id, cell, None)
}

pub fn turn_gate(sim: &mut SimState, id: BuildingId, cell: Cell) -> Result<(), SimError> {
    let k = canal_mut(sim, id)?;
    let g = k.gates.iter_mut().find(|g| g.cell == cell).ok_or_else(|| invalid("no gate there"))?;
    finish_gate(g);
    apply_gate(sim, id, cell)?;
    seal_gate(sim, id, cell);
    Ok(())
}

pub fn gate_cells(k: &Canal, cell: Cell) -> Vec<Cell> {
    span_for(k, cell)
}

fn apply_gate(sim: &mut SimState, id: BuildingId, cell: Cell) -> Result<(), SimError> {
    let k = canal(sim, id).ok_or_else(|| invalid("no such canal"))?;
    let Some(g) = k.gates.iter().find(|g| g.cell == cell).copied() else { return Ok(()) };
    apply_across(sim, g, &gate_cells(k, cell))
}

fn apply_all_gates(sim: &mut SimState, id: BuildingId) -> Result<(), SimError> {
    let cells: Vec<Cell> = canal(sim, id).map(|k| k.gates.iter().filter(|g| g.built).map(|g| g.cell).collect()).unwrap_or_default();
    for cell in cells { apply_gate(sim, id, cell)?; }
    Ok(())
}

pub fn drop_gate(sim: &mut SimState, id: BuildingId, cell: Cell) -> Result<(), SimError> {
    let k = canal_mut(sim, id)?;
    k.gates.retain(|g| g.cell != cell);
    k.invalidate_status();
    Ok(())
}

fn spoil(sim: &mut SimState, cell: Cell, dug: [f32; 4]) {
    let n = sim.height.width() as i64;
    let best = (-1i64..=1).flat_map(|dy| (-1i64..=1).map(move |dx| (dx, dy)))
        .filter(|&d| d != (0, 0))
        .filter_map(|(dx, dy)| {
            let (x, y) = (cell.0 as i64 + dx, cell.1 as i64 + dy);
            (x >= 0 && y >= 0 && x < n && y < n).then_some((x as usize, y as usize))
        })
        .filter(|&c| !is_water(sim, c) && !sim.water.canal.get(c.0, c.1).copied().unwrap_or(false) && !owned(sim, c, None))
        .max_by(|&a, &b| ground(sim, a).total_cmp(&ground(sim, b)));
    let Some(bank) = best else { return };
    let area = sim.water.cell_m * sim.water.cell_m;
    for role in crate::jobs::Job::all() {
        let Some(st) = role.strata() else { continue };
        let units = dug[st.material.idx()] * area * 10.0;
        if units > 0.05 {
            sim.work.piles.drop_load(bank, st.good, units, sim.time_days, false);
        }
    }
}

pub fn grow(sim: &mut SimState, id: BuildingId, growth: CanalGrowth, cells: &[Cell]) -> Result<(), SimError> {
    let (new, through) = plan_growth(sim, id, growth, cells).map_err(invalid)?;
    let k = canal_mut(sim, id)?;
    k.cells = new;
    k.through |= through;
    k.invalidate_status();
    for g in &mut k.gates {
        if let Some(cc) = k.cells.iter().find(|c| c.cell == g.cell) { g.floor = cc.target; }
    }
    apply_all_gates(sim, id)?;
    Ok(())
}

pub fn plan_growth(sim: &SimState, id: BuildingId, growth: CanalGrowth, cells: &[Cell]) -> Result<(Vec<CanalCell>, bool), String> {
    let b = sim.buildings.building(id).ok_or("no such excavation")?;
    let exc = b.kind.excavation().ok_or("not an excavation")?;
    if !exc.grow.contains(&growth) { return Err("not supported".into()); }
    let k = b.canal.as_deref().ok_or("no such excavation")?;
    let max_cut = exc.cut_limit();
    let (mut out, mut through) = (k.cells.clone(), k.through);
    match growth {
        CanalGrowth::Deepen => {
            let mut any = false;
            for c in out.iter_mut().filter(|c| (cells.is_empty() || cells.contains(&c.cell)) && !occupied(sim, b, c.cell)) {
                let t = c.target - DIG_STEP;
                if c.ground - t <= max_cut + EPS { (c.target, c.done, any) = (t, false, true); }
            }
            if !any { return Err(format!("Already {max_cut} m deep")); }
        }
        CanalGrowth::Raise => {
            let mut any = false;
            for c in out.iter_mut().filter(|c| (cells.is_empty() || cells.contains(&c.cell)) && !occupied(sim, b, c.cell)) {
                let t = c.target + DIG_STEP;
                if t - c.ground <= max_cut + EPS { (c.target, c.done, any) = (t, false, true); }
            }
            if !any { return Err(format!("Already {max_cut} m high")); }
        }
        CanalGrowth::Raftable => {
            let raft_goal = crate::raft_landing::RAFT_DEPTH + SILT_TOLERANCE;
            let src_lvl = k.status.as_ref().map_or(surface(sim, k.source), |st| st.source_level);
            let dry_lvl = if depth(sim, k.end()) >= WET_DEPTH { src_lvl.min(surface(sim, k.end())) } else { src_lvl };
            let (mut any, mut need) = (false, false);
            for c in out.iter_mut().filter(|c| cells.is_empty() || cells.contains(&c.cell)) {
                let d = depth(sim, c.cell);
                if d >= crate::raft_landing::RAFT_DEPTH && ground(sim, c.cell) <= c.target + EPS { continue; }
                let w = if d >= WET_DEPTH { surface(sim, c.cell) } else { dry_lvl };
                if w - c.target >= raft_goal - EPS { continue; }
                need = true;
                let mut t = c.target;
                while w - t < raft_goal - EPS && c.ground - (t - DIG_STEP) <= max_cut + EPS {
                    t -= DIG_STEP;
                }
                if t < c.target - EPS { (c.target, c.done, any) = (t, false, true); }
            }
            if !any { return Err(if need { format!("Already {max_cut} m deep") } else { "Already raftable".into() }); }
        }
        CanalGrowth::Widen => {
            if k.width() as usize >= MAX_WIDTH { return Err("Already as wide as it goes".into()); }
            let route: Vec<CanalCell> = k.route().copied().collect();
            let side = |sign: i64| -> Vec<(CanalCell, Cell)> {
                route.iter().filter(|c| cells.is_empty() || cells.contains(&c.cell)).filter_map(|c| {
                    let i = route.iter().position(|o| o.cell == c.cell)?;
                    let (a, b) = (route[i.saturating_sub(1)].cell, route[(i + 1).min(route.len() - 1)].cell);
                    let (dx, dy) = (b.0 as i64 - a.0 as i64, b.1 as i64 - a.1 as i64);
                    let (px, py) = if dx.abs() >= dy.abs() { (0, dx.signum() * sign) } else { (-dy.signum() * sign, 0) };
                    let (x, y) = (c.cell.0 as i64 + px, c.cell.1 as i64 + py);
                    let n = (x as usize, y as usize);
                    (x >= 0 && y >= 0 && !out.iter().any(|o| o.cell == n) && !is_water(sim, n) && check_cell_open(sim, n, Some(id), true).is_ok()).then_some((*c, n))
                }).collect()
            };
            let (left, right) = (side(1), side(-1));
            let cost = |v: &[(CanalCell, Cell)]| v.iter().map(|(c, n)| ground(sim, *n) - c.target).sum::<f32>();
            let pick = if left.len() > right.len() || (left.len() == right.len() && cost(&left) <= cost(&right)) { left } else { right };
            if pick.is_empty() { return Err("No room beside the canal".into()); }
            for (c, n) in pick {
                if out.iter().any(|o| o.cell == n) { continue; }
                let g = ground(sim, n);
                let target = c.target.max(g - MAX_CUT);
                out.push(CanalCell { cell: n, target, ground: g, row: 1, done: g <= target + EPS });
            }
        }
        CanalGrowth::Extend => {
            let drawn: Vec<Cell> = cells.iter().copied().filter(|&c| c != k.end()).collect();
            let p = plan_from(sim, &drawn, Some(id))?;
            check(&p)?;
            if out.len() + p.cells.len() > MAX_CELLS * MAX_WIDTH { return Err(format!("Too long (max {MAX_CELLS} cells)")); }
            through |= p.through;
            out.extend(p.cells);
        }
    }
    Ok((out, through))
}

pub fn dig_days(kind: BuildingKind, visits: usize) -> f32 { visits as f32 * kind.spec().work / crate::work::LABOUR_PER_DAY }
pub fn growth_labour(sim: &SimState, id: BuildingId, growth: CanalGrowth, cells: &[Cell]) -> Result<f32, String> {
    let b = sim.buildings.building(id).ok_or("no such excavation")?;
    let total = |v: &[CanalCell]| -> usize { v.iter().filter(|c| !occupied(sim, b, c.cell)).map(|c| visits_for(ground(sim, c.cell), c.target)).sum() };
    let before = b.canal.as_deref().map_or(0, |k| total(&k.cells));
    let (after, _) = plan_growth(sim, id, growth, cells)?;
    Ok(dig_days(b.kind, total(&after).saturating_sub(before)))
}
pub fn gates_unlocked(sim: &SimState) -> bool { crate::gates::unlocked(sim) }
pub fn set_gate(sim: &mut SimState, id: BuildingId, cell: Cell, setting: GateSetting) -> Result<(), SimError> {
    let k = canal_mut(sim, id)?;
    let g = k.gates.iter_mut().find(|g| g.cell == cell).ok_or_else(|| invalid("no gate there"))?;
    crate::gates::request(g, setting)
}
pub fn spoil_good() -> Option<crate::buildings::Good> { crate::buildings::Good::all().find(|g| g.key() == "Mud") }

pub fn apply_lining(sim: &mut SimState, id: BuildingId) {
    let Some(b) = sim.buildings.building(id) else { return };
    if !b.pebbled { return; }
    let Some(k) = b.canal.as_deref() else { return };
    let cells: Vec<Cell> = k.cells.iter().map(|c| c.cell).collect();
    let mult = crate::maintenance::lasts(b.kind, crate::maintenance::Refit::Facing);
    sim.water.armor_canal_banks(&cells, mult * mult);
}

pub fn step(sim: &mut SimState) {
    let today = sim.time_days.floor();
    for id in sim.buildings.buildings.iter().filter(|b| b.canal.is_some()).map(|b| b.id).collect::<Vec<_>>() {
        sync_canal_state(sim, id);
        let Some(k) = canal(sim, id) else { continue };
        if k.status_day >= today { continue; }
        let gates: Vec<Cell> = k.gates.iter().map(|g| g.cell).collect();
        for gc in gates { seal_gate(sim, id, gc); }
        let Some(k) = canal(sim, id) else { continue };
        let (status, new_day) = (measure(sim, k), k.status_day.is_finite());
        let Ok(k) = canal_mut(sim, id) else { continue };
        if new_day {
            let wet_share = if status.cells == 0 { 0.0 } else { status.wet as f32 / status.cells as f32 };
            push_history(&mut k.history, HISTORY_DAYS, CanalDay { floatable: status.floatable_share(), wet_share, mean_depth: status.mean_depth, inflow: status.inflow, outflow: status.outflow, silted: status.silted as f32 });
        }
        (k.status, k.status_day) = (Some(status), today);
    }
}

fn sync_canal_state(sim: &mut SimState, id: BuildingId) {
    let Some(b) = sim.buildings.building(id) else { return };
    let Some(k) = b.canal.as_deref() else { return };
    let Some(exc) = b.kind.excavation() else { return };
    if exc.mark_canal {
        let filled: Vec<Cell> = k.cells.iter()
            .filter(|c| sim.water.canal.get(c.cell.0, c.cell.1) == Some(&true) && ground(sim, c.cell) >= c.ground - 0.05)
            .map(|c| c.cell)
            .collect();
        for c in filled {
            if let Some(m) = sim.water.canal.get_mut(c.0, c.1) {
                *m = false;
            }
        }
    }
    let Some(k) = canal(sim, id) else { return };
    let regate: Vec<Cell> = k.gates.iter()
        .filter(|g| g.built)
        .filter(|g| {
            gate_cells(k, g.cell).into_iter().any(|cc| {
                sim.water.gate.get(cc.0, cc.1) == Some(&false)
                    && k.cells.iter().any(|x| x.cell == cc && ground(sim, cc) < x.ground - EPS)
            })
        })
        .map(|g| g.cell)
        .collect();
    for gc in regate {
        let _ = apply_gate(sim, id, gc);
    }
}

fn measure(sim: &SimState, k: &Canal) -> CanalStatus {
    let mut s = CanalStatus { cells: k.cells.len(), source_level: surface(sim, k.source), ..Default::default() };
    let mut total = 0.0;
    for c in &k.cells {
        let (d, h) = (depth(sim, c.cell), ground(sim, c.cell));
        s.dug += usize::from(h < c.ground - EPS);
        s.silted += usize::from(c.done && h > c.target + SILT_TOLERANCE);
        if d >= WET_DEPTH { s.wet += 1; total += d; s.volume += d; }
        s.floatable += usize::from(d >= FLOAT_DEPTH);
        s.max_depth = s.max_depth.max(d);
    }
    s.mean_depth = if s.wet > 0 { total / s.wet as f32 } else { 0.0 };
    let q = |c: Cell| sim.water.discharge.get(c.0, c.1).copied().unwrap_or(0.0) * 86_400.0;
    let intake = k.gates.first().map_or_else(|| k.route().next().map_or(k.source, |c| c.cell), |g| g.cell);
    (s.inflow, s.outflow) = (q(intake), q(k.end()));
    s
}

pub fn health(sim: &SimState, k: &Canal) -> f32 {
    let done: Vec<&CanalCell> = k.cells.iter().filter(|c| c.done).collect();
    if done.is_empty() {
        1.0
    } else {
        done.iter().filter(|c| {
            let h = ground(sim, c.cell);
            if c.target > c.ground + EPS { h >= c.target - SILT_TOLERANCE } else { h <= c.target + SILT_TOLERANCE }
        }).count() as f32 / done.len() as f32
    }
}
