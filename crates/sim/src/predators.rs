include!(concat!(env!("OUT_DIR"), "/predators_constants.rs"));

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg32;

use crate::agents::{Agent, Task};
use crate::buildings::{Building, BuildingId};
use crate::colony::{BeaverId, DeathCause};
use crate::nav::{Goal, NavGrid, Surface};
use crate::water::Cell;
use crate::SimState;

const ROOT2: f32 = std::f32::consts::SQRT_2;
const STRAIGHTEN_AHEAD: usize = 8;
const THREAT_MARGIN: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Prey {
    Beaver(BeaverId),
    Animal(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum WolfState {
    Roam,
    Pursue { prey: Prey, since: f64 },
    Attack { prey: Prey, until: f64 },
    Leave,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Wolf {
    pub id: u32,
    pub pos: (f32, f32),
    pub heading: f32,
    pub pace: f32,
    pub state: WolfState,
    pub arrived: f64,
    pub leave_by: f64,
    path: Vec<Cell>,
    rest_until: f64,
    #[serde(skip)] pub seen: bool,
    #[serde(skip)] pub track: crate::wildlife::Track,
    #[serde(skip)] last_seen: Option<((f32, f32), f64)>,
}

impl Wolf {
    pub fn route_left(&self) -> usize { self.path.len() }
    pub fn rest_until(&self) -> f64 { self.rest_until }
    pub fn cell(&self) -> Cell { (self.pos.0.max(0.0) as usize, self.pos.1.max(0.0) as usize) }
    fn face(&mut self, to: (f32, f32)) {
        let d = (to.0 - self.pos.0, to.1 - self.pos.1);
        if d.0.abs() + d.1.abs() > 1e-4 { self.heading = d.0.atan2(d.1); }
    }
}

#[derive(Clone, Debug, Default)]
struct SafetyCache {
    nav_key: Option<(u64, u64, u64, u64, u64)>,
    refuge_step: u64,
    w: usize,
    h: usize,
    refuge: Vec<bool>,
    wolves: Vec<(f32, f32)>,
    safe_region: Vec<u32>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Predators {
    rng: Pcg32,
    next_id: u32,
    pub wolves: Vec<Wolf>,
    pub spotted: bool,
    pub chance_per_day: f32,
    pub visits: u32,
    pub kills: u32,
    #[serde(skip)] pub alarms: Vec<BuildingId>,
    #[serde(skip)] given_up: Vec<(Prey, f64)>,
    #[serde(skip)] pub in_sight: bool,
    #[serde(skip)] safety: SafetyCache,
}

impl Predators {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Pcg32::seed_from_u64(seed ^ 0x3017_F00D), next_id: 1, wolves: Vec::new(), spotted: false,
            chance_per_day: WOLF_CHANCE_PER_DAY, visits: 0, kills: 0, alarms: Vec::new(),
            given_up: Vec::new(), in_sight: false, safety: SafetyCache::default(),
        }
    }
    pub fn wolf(&self, id: u32) -> Option<&Wolf> { self.wolves.iter().find(|w| w.id == id) }
    fn unit(&mut self) -> f32 { (self.rng.next_u32() >> 8) as f32 / (1u32 << 24) as f32 }
}

pub fn walkable(sim: &SimState, c: Cell) -> bool {
    matches!(sim.nav.surface_at(c), Some(Surface::Land | Surface::Thicket))
        && sim.water.depth.get(c.0, c.1).is_some_and(|&d| d <= WOLF_MAX_DEPTH)
}
pub(crate) fn centre(c: Cell) -> (f32, f32) { (c.0 as f32 + 0.5, c.1 as f32 + 0.5) }
pub(crate) fn dist(a: (f32, f32), b: (f32, f32)) -> f32 { ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() }

pub(crate) fn land_path(sim: &SimState, from: Cell, goal: impl Fn(Cell) -> bool, heur: impl Fn(Cell) -> f32, max_nodes: usize) -> Option<Vec<Cell>> {
    land_search(sim, from, goal, heur, max_nodes, false)
}
pub(crate) fn land_path_toward(sim: &SimState, from: Cell, goal: impl Fn(Cell) -> bool, heur: impl Fn(Cell) -> f32, max_nodes: usize) -> Vec<Cell> {
    land_search(sim, from, goal, heur, max_nodes, true).unwrap_or_default()
}

fn land_search(sim: &SimState, from: Cell, goal: impl Fn(Cell) -> bool, heur: impl Fn(Cell) -> f32, max_nodes: usize, partial: bool) -> Option<Vec<Cell>> {
    struct Scratch { stamp: u32, seen: Vec<u32>, g: Vec<u32>, parent: Vec<u32>, heap: BinaryHeap<Reverse<(u32, u32, u32)>> }
    thread_local! { static SCRATCH: std::cell::RefCell<Scratch> = const { std::cell::RefCell::new(Scratch { stamp: 0, seen: Vec::new(), g: Vec::new(), parent: Vec::new(), heap: BinaryHeap::new() }) }; }
    let (w, h) = (sim.nav.surface.width(), sim.nav.surface.height());
    let (len, start, key) = (w * h, from.1 * w + from.0, |f: f32| (f * 1000.0) as u32);
    SCRATCH.with(|sc| {
        let sc = &mut *sc.borrow_mut();
        if sc.seen.len() < len { sc.seen.resize(len, 0); sc.g.resize(len, 0); sc.parent.resize(len, 0); }
        sc.stamp = sc.stamp.wrapping_add(1);
        if sc.stamp == 0 { sc.seen.fill(0); sc.stamp = 1; }
        let stamp = sc.stamp;
        sc.heap.clear();
        (sc.seen[start], sc.g[start], sc.parent[start]) = (stamp, 0, start as u32);
        sc.heap.push(Reverse((key(heur(from)), 0, start as u32)));
        let route = |parent: &[u32], mut i: usize| {
            let mut out = Vec::new();
            while i != start { out.push((i % w, i / w)); i = parent[i] as usize; }
            out.reverse();
            out
        };
        let (mut nearest, mut expanded) = ((heur(from), start), 0);
        while let Some(Reverse((_, g, cur_u))) = sc.heap.pop() {
            let cur_i = cur_u as usize;
            if sc.g[cur_i] < g { continue; }
            let cur = (cur_i % w, cur_i / w);
            if goal(cur) { return Some(route(&sc.parent, cur_i)); }
            let left = heur(cur);
            if left < nearest.0 { nearest = (left, cur_i); }
            expanded += 1;
            if expanded > max_nodes { return partial.then(|| route(&sc.parent, nearest.1)); }
            for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                let (x, y) = (cur.0 as i32 + dx, cur.1 as i32 + dy);
                if x < 0 || y < 0 || x as usize >= w || y as usize >= h { continue; }
                let to = (x as usize, y as usize);
                let diag = dx != 0 && dy != 0;
                if !walkable(sim, to) || (diag && !(walkable(sim, (to.0, cur.1)) && walkable(sim, (cur.0, to.1)))) { continue; }
                let (to_i, ng) = (to.1 * w + to.0, g + key(if diag { ROOT2 } else { 1.0 }));
                if sc.seen[to_i] != stamp || ng < sc.g[to_i] {
                    (sc.seen[to_i], sc.g[to_i], sc.parent[to_i]) = (stamp, ng, cur_u);
                    sc.heap.push(Reverse((ng + key(heur(to)), ng, to_i as u32)));
                }
            }
        }
        None
    })
}

fn on_land(sim: &SimState, a: &Agent) -> bool {
    !a.inside && walkable(sim, a.cell)
}

pub(crate) fn path_within_reach(sim: &SimState, from: Cell, to: Cell, max_nodes: usize) -> Option<Vec<Cell>> {
    let t = centre(to);
    land_path(sim, from, |c| dist(centre(c), t) <= WOLF_CATCH, |c| (dist(centre(c), t) - WOLF_CATCH).max(0.0), max_nodes)
}

pub(crate) fn edge_gap(nav: &NavGrid, c: Cell) -> usize {
    c.0.min(c.1).min(nav.surface.width() - 1 - c.0).min(nav.surface.height() - 1 - c.1)
}

fn note(sim: &SimState, wolf: Option<&Wolf>, what: &str, detail: String) {
    if !crate::trace::enabled() { return; }
    let at = wolf.map_or(String::new(), |w| format!(" pos=({:.1},{:.1}) state={:?}", w.pos.0, w.pos.1, w.state));
    let home = crate::agents::colony_home(sim).map_or(String::new(), |h| format!(" home_dist={:.1}", wolf.map_or(0.0, |w| dist(w.pos, centre(h)))));
    crate::trace::event(format!("WOLF_{what} day={:.4} step={}{at}{home} {detail}", sim.time_days, sim.steps));
}

pub fn summon(sim: &mut SimState) -> bool {
    let (w, h) = (sim.nav.surface.width(), sim.nav.surface.height());
    if sim.predators.wolves.len() >= MAX_WOLVES || w < 3 || h < 3 { return false; }
    let beavers: Vec<(f32, f32)> = sim.agents.by_id.values().map(|a| centre(a.cell)).collect();
    let mut pick: Option<(f32, Cell)> = None;
    for _ in 0..400 {
        let c = (((w - 1) as f32 * sim.predators.unit()) as usize, ((h - 1) as f32 * sim.predators.unit()) as usize);
        if !walkable(sim, c) { continue; }
        let far = beavers.iter().map(|&b| dist(b, centre(c))).fold(f32::INFINITY, f32::min);
        if far >= WOLF_SPAWN_MIN_DIST { pick = Some((far, c)); break; }
        if pick.is_none_or(|(d, _)| far > d) { pick = Some((far, c)); }
    }
    let Some((_, at)) = pick else { return false };
    let now = sim.time_days;
    let p = &mut sim.predators;
    let id = p.next_id;
    p.next_id += 1;
    p.wolves.push(Wolf { id, pos: centre(at), heading: 0.0, pace: 0.0, state: WolfState::Roam, arrived: now, leave_by: now + WOLF_VISIT_DAYS, path: Vec::new(), rest_until: 0.0, seen: false, last_seen: None, track: Default::default() });
    p.visits += 1;
    note(sim, sim.predators.wolves.last(), "ARRIVED", format!("visit={} wolves={} leave_by={:.2}", sim.predators.visits, sim.predators.wolves.len(), now + WOLF_VISIT_DAYS));
    true
}

pub fn step(sim: &mut SimState, dt_days: f32, new_day: bool) {
    if sim.predators.wolves.len() < MAX_WOLVES && sim.time_days >= WOLF_GRACE_DAYS
        && new_day
        && sim.predators.unit() < sim.predators.chance_per_day.max(WOLF_CHANCE_PER_DAY)
    {
        summon(sim);
    }
    let mut wolves = std::mem::take(&mut sim.predators.wolves);
    wolves.retain_mut(|w| {
        let gone = act(sim, w, dt_days);
        if gone { note(sim, Some(w), "GONE", format!("kills_total={} arrived={:.2}", sim.predators.kills, w.arrived)); }
        !gone
    });
    sim.predators.wolves = wolves;
    look(sim);
}

pub fn beaver_sight(sim: &SimState, id: BeaverId) -> f32 {
    if let Some(a) = sim.agents.get(id) && a.sight > 0.0 { return a.sight; }
    crate::fog::BEAVER_SIGHT * sim.colony.beaver(id).map_or(1.0, crate::growth::sight_x)
}

pub fn lookout_sight(sim: &SimState, b: &Building) -> f32 {
    let keen = sim.work.place(b.id)
        .map(|p| p.slots.iter().filter(|s| s.role.duty() == crate::content::Duty::Watch)
            .filter_map(|s| s.beaver.and_then(|g| sim.colony.beaver(g)))
            .map(crate::growth::sight_x).fold(1.0f32, f32::max))
        .unwrap_or(1.0);
    LOOKOUT_SIGHT * keen
}

fn look(sim: &mut SimState) {
    let mut wolves = std::mem::take(&mut sim.predators.wolves);
    let sentries = |id: BuildingId| -> Vec<BeaverId> {
        sim.work.place(id).map(|p| p.slots.iter().filter(|s| s.role.duty() == crate::content::Duty::Watch).filter_map(|s| s.beaver).collect()).unwrap_or_default()
    };
    let watching: Vec<(BuildingId, (f32, f32), f32)> = if wolves.is_empty() { Vec::new() } else {
        sim.buildings.buildings.iter().filter(|b| on_watch(sim, b)).map(|b| (b.id, lookout_centre(b), lookout_sight(sim, b))).collect()
    };
    let alarms: Vec<BuildingId> = watching.iter().filter(|(_, at, s)| wolves.iter().any(|w| dist(*at, w.pos) <= *s)).map(|l| l.0).collect();
    let in_range = |id: BuildingId| sim.buildings.building(id).map_or(0, |b| {
        let (at, r) = (lookout_centre(b), lookout_sight(sim, b));
        sim.agents.by_id.values().filter(|a| !a.inside && dist(at, centre(a.cell)) <= r).count() as u32
    });
    let mut spotted: Vec<(BeaverId, u32, u32)> = Vec::new();
    for w in &mut wolves {
        let by_lookout = watching.iter().any(|(_, at, s)| dist(*at, w.pos) <= *s);
        w.seen = by_lookout || sim.agents.by_id.values().any(|a| sees(sim, a, w));
        if w.seen || (sim.predators.spotted && w.last_seen.is_none()) { w.last_seen = Some((w.pos, sim.time_days)); }
        if w.seen {
            let wid = w.id;
            spotted.extend(sim.agents.by_id.values().filter(|a| sees(sim, a, w)).map(|a| (a.id, wid, 0)));
            for &(id, _, _) in watching.iter().filter(|(_, at, s)| dist(*at, w.pos) <= *s) {
                let n = in_range(id);
                spotted.extend(sentries(id).into_iter().map(|g| (g, wid, n)));
            }
        }
    }
    for (id, wid, warned) in spotted {
        if sim.deeds.spotted(id, wid) && warned > 0 { sim.deeds.of(id).warned += warned; }
    }
    let now = sim.time_days;
    let p = &mut sim.predators;
    (p.alarms, p.in_sight, p.spotted, p.wolves) = (
        alarms,
        wolves.iter().any(|w| w.seen),
        wolves.iter().any(|w| w.last_seen.is_some_and(|(_, t)| now - t <= WOLF_SEEN_DAYS)),
        wolves,
    );
}

pub fn lookout_centre(b: &Building) -> (f32, f32) { b.centre() }

pub fn on_watch(sim: &SimState, b: &Building) -> bool {
    if !b.kind.watches() || !b.is_complete() { return false; }
    let reach = SENTRY_POST_REACH as usize;
    let at_post = |a: &Agent| !a.inside && b.cells().any(|c| c.0.abs_diff(a.cell.0).max(c.1.abs_diff(a.cell.1)) <= reach);
    sim.work.place(b.id).is_some_and(|p| p.slots.iter().any(|s| s.role.duty() == crate::content::Duty::Watch && s.beaver.and_then(|w| sim.agents.get(w)).is_some_and(at_post)))
}

pub fn seen(sim: &SimState) -> impl Iterator<Item = &Wolf> { sim.predators.wolves.iter().filter(|w| w.seen) }
pub fn nearest_seen(sim: &SimState) -> Option<&Wolf> {
    let home = crate::agents::colony_home(sim).map(centre);
    seen(sim).min_by(|a, b| home.map_or(0.0, |h| dist(a.pos, h)).total_cmp(&home.map_or(0.0, |h| dist(b.pos, h))))
}

pub fn refresh_safety(sim: &mut SimState) {
    if sim.predators.wolves.is_empty() {
        sim.predators.safety.wolves.clear();
        sim.predators.safety.safe_region.clear();
        return;
    }
    let (w, h) = (sim.nav.surface.width(), sim.nav.surface.height());
    let len = w * h;
    let nav_key = sim.nav.refresh_key();
    let need_refuge = sim.predators.safety.refuge.len() != len
        || sim.predators.safety.nav_key != nav_key
        || sim.steps.saturating_sub(sim.predators.safety.refuge_step) >= 24;
    if need_refuge {
        let surf = sim.nav.surface.as_slice();
        let depth = sim.water.depth.as_slice();
        let mut refuge = std::mem::take(&mut sim.predators.safety.refuge);
        refuge.clear();
        refuge.resize(len, false);
        let mut visited = vec![false; len];
        let mut comp = Vec::new();
        let mut stack = Vec::new();
        for i in 0..len {
            if matches!(surf[i], Surface::LodgeEntrance | Surface::LodgeInside | Surface::Dam | Surface::Lock) {
                refuge[i] = true;
                continue;
            }
            if visited[i] || !matches!(surf[i], Surface::Water | Surface::Canal) || depth[i] < REFUGE_MIN_DEPTH {
                continue;
            }
            comp.clear();
            visited[i] = true;
            stack.push(i);
            while let Some(cur) = stack.pop() {
                comp.push(cur);
                let (x, y) = (cur % w, cur / w);
                for n in [
                    (y > 0).then(|| cur - w),
                    (x > 0).then(|| cur - 1),
                    (x + 1 < w).then(|| cur + 1),
                    (y + 1 < h).then(|| cur + w),
                ].into_iter().flatten() {
                    if !visited[n] && matches!(surf[n], Surface::Water | Surface::Canal) && depth[n] >= REFUGE_MIN_DEPTH {
                        visited[n] = true;
                        stack.push(n);
                    }
                }
            }
            if comp.len() >= REFUGE_MIN_CELLS {
                for &idx in &comp { refuge[idx] = true; }
            }
        }
        let sc = &mut sim.predators.safety;
        (sc.w, sc.h, sc.nav_key, sc.refuge_step, sc.refuge) = (w, h, nav_key, sim.steps, refuge);
    }
    let seen_pos: Vec<(f32, f32)> = sim.predators.wolves.iter().filter(|w| w.seen).map(|w| w.pos).collect();
    if seen_pos.is_empty() {
        sim.predators.safety.wolves.clear();
        sim.predators.safety.safe_region.clear();
        return;
    }
    let need_region = need_refuge
        || sim.predators.safety.safe_region.len() != len
        || sim.predators.safety.wolves.len() != seen_pos.len()
        || sim.predators.safety.wolves.iter().zip(&seen_pos).any(|(a, b)| dist(*a, *b) >= 2.0);
    if need_region {
        let mut blocked = vec![false; len];
        let r = WOLF_SIGHT + THREAT_MARGIN - 2.0;
        let r2 = r * r;
        let ri = r.ceil() as i32;
        let refuge = &sim.predators.safety.refuge;
        for &(wx, wy) in &seen_pos {
            let (cx, cy) = (wx as i32, wy as i32);
            let (x0, x1) = ((cx - ri).max(0) as usize, (cx + ri).min(w as i32 - 1) as usize);
            let (y0, y1) = ((cy - ri).max(0) as usize, (cy + ri).min(h as i32 - 1) as usize);
            for y in y0..=y1 {
                let dy = y as f32 + 0.5 - wy;
                let dy2 = dy * dy;
                let row = y * w;
                for x in x0..=x1 {
                    let i = row + x;
                    if refuge[i] { continue; }
                    let dx = x as f32 + 0.5 - wx;
                    if dx * dx + dy2 <= r2 { blocked[i] = true; }
                }
            }
        }
        let mut regions = std::mem::take(&mut sim.predators.safety.safe_region);
        sim.nav.label_into(Some(&blocked), &mut regions);
        sim.predators.safety.safe_region = regions;
        sim.predators.safety.wolves = seen_pos;
    }
}

pub struct SafeFilter<'a> {
    w: usize,
    refuge: &'a [bool],
    wolves: [((f32, f32), f32); MAX_WOLVES],
    len: usize,
}

impl<'a> SafeFilter<'a> {
    pub fn for_beaver(sim: &'a SimState, who: BeaverId, sight: f32, from: Cell) -> Option<Self> {
        if sim.predators.wolves.is_empty() { return None; }
        let sight = if sight > 0.0 { sight } else { beaver_sight(sim, who) };
        let margin = if is_refuge_fast(sim, from) { THREAT_MARGIN } else { 0.0 };
        let seen_r = WOLF_SIGHT.max(sight) + margin;
        let self_r = sight + margin;
        let self_trigger = sight + THREAT_MARGIN;
        let (fx, fy) = centre(from);
        let mut wolves = [((0.0, 0.0), 0.0); MAX_WOLVES];
        let mut len = 0usize;
        for w in &sim.predators.wolves {
            if len >= MAX_WOLVES { break; }
            if w.seen {
                wolves[len] = (w.pos, seen_r * seen_r);
                len += 1;
            } else {
                let (dx, dy) = (w.pos.0 - fx, w.pos.1 - fy);
                if dx * dx + dy * dy <= self_trigger * self_trigger {
                    wolves[len] = (w.pos, self_r * self_r);
                    len += 1;
                }
            }
        }
        if len == 0 { return None; }
        let sc = &sim.predators.safety;
        let w = sim.nav.surface.width();
        let refuge = if sc.refuge.len() == w * sim.nav.surface.height() { sc.refuge.as_slice() } else { &[] };
        Some(Self { w, refuge, wolves, len })
    }

    #[inline]
    pub fn allow(&self, sim: &SimState, c: Cell) -> bool {
        let (x, y) = (c.0 as f32 + 0.5, c.1 as f32 + 0.5);
        for &(pos, r2) in &self.wolves[..self.len] {
            let (dx, dy) = (x - pos.0, y - pos.1);
            if dx * dx + dy * dy <= r2 {
                return if !self.refuge.is_empty() { self.refuge[c.1 * self.w + c.0] } else { is_refuge(sim, c) };
            }
        }
        true
    }
}

pub fn has_threat(sim: &SimState, who: Option<BeaverId>, from: Cell) -> bool {
    if sim.predators.wolves.is_empty() { return false; }
    sim.predators.wolves.iter().any(|w| w.seen)
        || who.is_some_and(|id| {
            let r = beaver_sight(sim, id) + THREAT_MARGIN;
            let (fx, fy) = centre(from);
            sim.predators.wolves.iter().any(|w| {
                let (dx, dy) = (w.pos.0 - fx, w.pos.1 - fy);
                dx * dx + dy * dy <= r * r
            })
        })
}

pub fn may_reach_safe(sim: &SimState, from: Cell, targets: &[Cell]) -> bool {
    let sc = &sim.predators.safety;
    if sc.safe_region.len() != sc.w * sc.h || sc.safe_region.is_empty() {
        return sim.nav.may_reach(from, targets.iter().copied());
    }
    let r0 = sc.safe_region[from.1 * sc.w + from.0];
    if r0 == 0 { return sim.nav.may_reach(from, targets.iter().copied()); }
    targets.iter().any(|&(tx, ty)| sc.safe_region[ty * sc.w + tx] == r0)
}

pub fn may_reach_safe_beside(sim: &SimState, from: Cell, cells: &[Cell]) -> bool {
    let sc = &sim.predators.safety;
    if sc.safe_region.len() != sc.w * sc.h || sc.safe_region.is_empty() {
        return cells.iter().any(|&t| sim.nav.may_reach_beside(from, t));
    }
    let r0 = sc.safe_region[from.1 * sc.w + from.0];
    if r0 == 0 { return cells.iter().any(|&t| sim.nav.may_reach_beside(from, t)); }
    let (w, h) = (sc.w, sc.h);
    cells.iter().any(|&(tx, ty)| {
        (tx.abs_diff(from.0) + ty.abs_diff(from.1) <= 1)
            || (ty > 0 && sc.safe_region[(ty - 1) * w + tx] == r0)
            || (tx > 0 && sc.safe_region[ty * w + tx - 1] == r0)
            || (tx + 1 < w && sc.safe_region[ty * w + tx + 1] == r0)
            || (ty + 1 < h && sc.safe_region[(ty + 1) * w + tx] == r0)
    })
}

fn is_refuge_fast(sim: &SimState, c: Cell) -> bool {
    let sc = &sim.predators.safety;
    if sc.refuge.len() == sc.w * sc.h && c.0 < sc.w && c.1 < sc.h {
        return sc.refuge[c.1 * sc.w + c.0];
    }
    is_refuge(sim, c)
}

fn wolf_near_seen(sim: &SimState, c: Cell, margin: f32) -> bool {
    let r = WOLF_SIGHT + margin;
    let r2 = r * r;
    let (x, y) = centre(c);
    sim.predators.wolves.iter().any(|w| {
        if !w.seen { return false; }
        let (dx, dy) = (w.pos.0 - x, w.pos.1 - y);
        dx * dx + dy * dy <= r2
    })
}

fn wolf_near_beaver(sim: &SimState, ag: &Agent) -> bool {
    if sim.predators.wolves.is_empty() { return false; }
    let (x, y) = centre(ag.cell);
    let max_r2 = 64.0 * 64.0;
    if !sim.predators.wolves.iter().any(|w| { let (dx, dy) = (w.pos.0 - x, w.pos.1 - y); dx * dx + dy * dy <= max_r2 }) {
        return false;
    }
    let sight = if ag.sight > 0.0 { ag.sight } else { beaver_sight(sim, ag.id) };
    let seen_r2 = WOLF_SIGHT.max(sight).powi(2);
    let self_r2 = sight * sight;
    sim.predators.wolves.iter().any(|w| {
        let (dx, dy) = (w.pos.0 - x, w.pos.1 - y);
        let d2 = dx * dx + dy * dy;
        (w.seen && d2 <= seen_r2) || d2 <= self_r2
    })
}

pub fn in_view(sim: &SimState, c: Cell) -> bool {
    if !wolf_near_seen(sim, c, THREAT_MARGIN) || is_refuge_fast(sim, c) {
        return false;
    }
    let (x, y) = c;
    ![(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y.wrapping_sub(1))]
        .into_iter()
        .any(|n| is_refuge_fast(sim, n))
}

pub fn building_in_view(sim: &SimState, id: BuildingId) -> bool {
    if !sim.predators.wolves.iter().any(|w| w.seen) {
        return false;
    }
    if id == crate::agents::SUPPLIES {
        return sim.work.supplies.is_some_and(|c| in_view(sim, c));
    }
    let Some(b) = sim.buildings.building(id) else { return false };
    if b.kind.is_dam() || b.kind.is_canal() || b.kind.is_basin() {
        return false;
    }
    if !b.cells().any(|c| wolf_near_seen(sim, c, THREAT_MARGIN)) {
        return false;
    }
    let cells: Vec<Cell> = b.cells().collect();
    !cells.iter().any(|&(x, y)| {
        [(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y.wrapping_sub(1))]
            .into_iter()
            .any(|n| !cells.contains(&n) && is_refuge_fast(sim, n))
    })
}
pub fn in_sight(sim: &SimState) -> Option<(f32, f32)> { nearest_seen(sim).map(|w| w.pos) }
pub fn last_seen(sim: &SimState) -> Option<(f32, f32)> {
    let now = sim.time_days;
    sim.predators.wolves.iter().filter_map(|w| w.last_seen).filter(|(_, t)| now - t <= WOLF_SEEN_DAYS).max_by(|a, b| a.1.total_cmp(&b.1)).map(|l| l.0)
}

fn clear_line(sim: &SimState, a: (f32, f32), b: (f32, f32)) -> bool {
    let n = (dist(a, b) * 4.0).ceil().max(1.0) as usize;
    (0..=n).all(|i| {
        let t = i as f32 / n as f32;
        let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        x >= 0.0 && y >= 0.0 && walkable(sim, (x as usize, y as usize))
    })
}

pub(crate) fn walk_route(sim: &SimState, pos: &mut (f32, f32), heading: &mut f32, path: &mut Vec<Cell>, budget: f32) -> f32 {
    if let Some(k) = path.iter().take(STRAIGHTEN_AHEAD + 1).rposition(|&c| clear_line(sim, *pos, centre(c))) { path.drain(..k); }
    let (start, mut left) = (*pos, budget);
    while left > 1e-4 {
        let Some(&next) = path.first() else { break };
        let (t, d) = (centre(next), dist(*pos, centre(next)));
        if d <= left { *pos = t; left -= d; path.remove(0); }
        else { let k = left / d; *pos = (pos.0 + (t.0 - pos.0) * k, pos.1 + (t.1 - pos.1) * k); left = 0.0; }
    }
    let moved = dist(start, *pos);
    if moved > 1e-4 { *heading = (pos.0 - start.0).atan2(pos.1 - start.1); }
    moved
}

fn walk(sim: &SimState, w: &mut Wolf, speed: f32, dt: f32) {
    w.pace = walk_route(sim, &mut w.pos, &mut w.heading, &mut w.path, speed * dt) / dt.max(1e-6);
}

fn find_prey(sim: &SimState, wolf: &Wolf) -> Option<Prey> {
    if let Some(id) = sim.agents.by_id.values()
        .filter(|a| on_land(sim, a) && !sim.predators.given_up.iter().any(|&(p, u)| p == Prey::Beaver(a.id) && sim.time_days < u))
        .map(|a| (dist(centre(a.cell), wolf.pos), a.id))
        .filter(|(d, _)| *d <= WOLF_SIGHT)
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))).map(|(_, id)| id)
    {
        return Some(Prey::Beaver(id));
    }
    let skip: Vec<u32> = sim.predators.given_up.iter().filter(|g| sim.time_days < g.1)
        .filter_map(|g| match g.0 { Prey::Animal(id) => Some(id), _ => None }).collect();
    crate::wildlife::prey_for_wolf(sim, wolf.pos, WOLF_SIGHT, &skip).map(Prey::Animal)
}

fn prey_pos(sim: &SimState, prey: Prey) -> Option<(f32, f32)> {
    match prey {
        Prey::Beaver(id) => sim.agents.get(id).filter(|a| on_land(sim, a)).map(|a| centre(a.cell)),
        Prey::Animal(id) => sim.wildlife.get(id)
            .filter(|a| !matches!(a.doing, crate::wildlife::Doing::Leave | crate::wildlife::Doing::Caught))
            .filter(|a| walkable(sim, (a.pos.0.max(0.0) as usize, a.pos.1.max(0.0) as usize)))
            .map(|a| a.pos),
    }
}

fn pursue(sim: &SimState, wolf: &mut Wolf, dt: f32, since: f64, target_pos: Option<(f32, f32)>) -> Option<bool> {
    let p = target_pos.filter(|_| sim.time_days - since <= WOLF_CHARGE_DAYS)?;
    let cell = (p.0.max(0.0) as usize, p.1.max(0.0) as usize);
    wolf.path = path_within_reach(sim, wolf.cell(), cell, 6000)?;
    walk(sim, wolf, WOLF_CHARGE_PER_DAY, dt);
    if dist(wolf.pos, p) <= WOLF_CATCH {
        wolf.path.clear();
        wolf.face(p);
        return Some(true);
    }
    Some(false)
}

fn act(sim: &mut SimState, wolf: &mut Wolf, dt: f32) -> bool {
    let now = sim.time_days;
    wolf.pace = 0.0;
    match wolf.state {
        WolfState::Roam => {
            if now >= wolf.leave_by {
                wolf.state = WolfState::Leave;
                wolf.path = land_path(sim, wolf.cell(), |c| edge_gap(&sim.nav, c) == 0, |c| edge_gap(&sim.nav, c) as f32, 40_000).unwrap_or_default();
                note(sim, Some(wolf), "LEAVING", format!("route_cells={}", wolf.path.len()));
                return wolf.path.is_empty();
            }
            if let Some(prey) = find_prey(sim, wolf) {
                note(sim, Some(wolf), "PURSUE", format!("prey={prey:?}"));
                (wolf.state, wolf.path) = (WolfState::Pursue { prey, since: now }, Vec::new());
                if let Prey::Beaver(id) = prey && let Some(a) = sim.agents.by_id.get_mut(&id) { (a.path, a.task) = (None, Task::Idle); }
                return false;
            }
            if wolf.path.is_empty() && now >= wolf.rest_until {
                wolf.path = roam_goal(sim, wolf);
                if wolf.path.is_empty() {
                    wolf.rest_until = now + WOLF_STUCK_WAIT_DAYS;
                    note(sim, Some(wolf), "STUCK", format!("waits until {:.2}", wolf.rest_until));
                }
            }
            walk(sim, wolf, WOLF_ROAM_PER_DAY, dt);
            false
        }
        WolfState::Pursue { prey, since } => {
            match pursue(sim, wolf, dt, since, prey_pos(sim, prey)) {
                Some(true) => {
                    note(sim, Some(wolf), "CAUGHT", format!("prey={prey:?}"));
                    if let Prey::Animal(id) = prey { crate::wildlife::catch(sim, id); }
                    wolf.state = WolfState::Attack { prey, until: now + WOLF_KILL_DAYS };
                }
                Some(false) => {}
                None => {
                    note(sim, Some(wolf), "GAVE_UP", format!("prey={prey:?}"));
                    sim.predators.given_up.retain(|&(p, u)| p != prey && now < u);
                    sim.predators.given_up.push((prey, now + WOLF_STUCK_WAIT_DAYS));
                    (wolf.state, wolf.path) = (WolfState::Roam, Vec::new());
                    if let Prey::Beaver(id) = prey && let Some(a) = sim.agents.by_id.get_mut(&id) { (a.path, a.task) = (None, Task::Idle); }
                }
            }
            false
        }
        WolfState::Attack { prey, until } if now + 1e-9 >= until => {
            match prey {
                Prey::Beaver(id) => {
                    let killed = sim.colony.kill(id, DeathCause::Predator);
                    if killed { sim.predators.kills += 1; }
                    note(sim, Some(wolf), "KILLED", format!("target={} killed={killed}", id.0));
                }
                Prey::Animal(id) => {
                    crate::wildlife::kill(sim, id);
                    note(sim, Some(wolf), "KILLED", format!("animal={id}"));
                }
            }
            (wolf.state, wolf.path) = (WolfState::Roam, Vec::new());
            false
        }
        WolfState::Attack { .. } => false,
        WolfState::Leave => {
            if wolf.path.is_empty() { return true; }
            walk(sim, wolf, WOLF_ROAM_PER_DAY, dt);
            false
        }
    }
}

fn roam_goal(sim: &mut SimState, wolf: &Wolf) -> Vec<Cell> {
    let ((w, h), here) = ((sim.nav.surface.width(), sim.nav.surface.height()), wolf.cell());
    for _ in 0..6 {
        let (u, v) = (sim.predators.unit(), sim.predators.unit());
        let c = (
            (here.0 as f32 + (u * 2.0 - 1.0) * WOLF_WANDER_RADIUS).clamp(0.0, (w - 1) as f32) as usize,
            (here.1 as f32 + (v * 2.0 - 1.0) * WOLF_WANDER_RADIUS).clamp(0.0, (h - 1) as f32) as usize,
        );
        if walkable(sim, c) && c != here {
            let p = land_path_toward(sim, here, |x| x == c, |x| dist(centre(x), centre(c)), WOLF_ROAM_SEARCH);
            if !p.is_empty() { return p; }
        }
    }
    Vec::new()
}

fn is_deep_water(sim: &SimState, c: Cell) -> bool {
    matches!(sim.nav.surface_at(c), Some(Surface::Water | Surface::Canal))
        && sim.water.depth.get(c.0, c.1).is_some_and(|&d| d >= REFUGE_MIN_DEPTH)
}

fn is_safe_water(sim: &SimState, c: Cell) -> bool {
    if !is_deep_water(sim, c) { return false; }
    let (w, h) = (sim.nav.surface.width(), sim.nav.surface.height());
    let mut seen = [c; REFUGE_MIN_CELLS];
    let (mut len, mut head) = (1usize, 0usize);
    while head < len && len < REFUGE_MIN_CELLS {
        let cur = seen[head];
        head += 1;
        for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
            let (x, y) = (cur.0 as i32 + dx, cur.1 as i32 + dy);
            if x < 0 || y < 0 || x as usize >= w || y as usize >= h { continue; }
            let n = (x as usize, y as usize);
            if is_deep_water(sim, n) && !seen[..len].contains(&n) {
                seen[len] = n;
                len += 1;
                if len >= REFUGE_MIN_CELLS { return true; }
            }
        }
    }
    len >= REFUGE_MIN_CELLS
}

pub fn is_refuge(sim: &SimState, c: Cell) -> bool {
    matches!(sim.nav.surface_at(c), Some(Surface::LodgeEntrance | Surface::LodgeInside | Surface::Dam | Surface::Lock))
        || is_safe_water(sim, c)
}

fn nearest_water(sim: &SimState, from: Cell) -> Option<Cell> {
    struct Bfs { stamp: u32, seen: Vec<u32>, queue: VecDeque<Cell> }
    thread_local! { static BFS: std::cell::RefCell<Bfs> = const { std::cell::RefCell::new(Bfs { stamp: 0, seen: Vec::new(), queue: VecDeque::new() }) }; }
    let (w, h) = (sim.nav.surface.width(), sim.nav.surface.height());
    BFS.with(|cell| {
        let bfs = &mut *cell.borrow_mut();
        if bfs.seen.len() < w * h { bfs.seen.resize(w * h, 0); }
        bfs.stamp = bfs.stamp.wrapping_add(1);
        if bfs.stamp == 0 { bfs.seen.fill(0); bfs.stamp = 1; }
        let stamp = bfs.stamp;
        bfs.queue.clear();
        bfs.seen[from.1 * w + from.0] = stamp;
        bfs.queue.push_back(from);
        while let Some(c) = bfs.queue.pop_front() {
            if is_refuge_fast(sim, c) { return Some(c); }
            for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                let (x, y) = (c.0 as i32 + dx, c.1 as i32 + dy);
                if x < 0 || y < 0 || x as usize >= w || y as usize >= h { continue; }
                let to = (x as usize, y as usize);
                let i = to.1 * w + to.0;
                if bfs.seen[i] != stamp && sim.nav.can_move_step(c, to) {
                    bfs.seen[i] = stamp;
                    bfs.queue.push_back(to);
                }
            }
        }
        None
    })
}

fn sees(sim: &SimState, a: &Agent, wolf: &Wolf) -> bool {
    if a.inside { return false; }
    let s = if a.sight > 0.0 { a.sight } else { beaver_sight(sim, a.id) };
    let (dx, dy) = (a.cell.0 as f32 + 0.5 - wolf.pos.0, a.cell.1 as f32 + 0.5 - wolf.pos.1);
    dx * dx + dy * dy <= s * s
}

pub fn flee(sim: &mut SimState, ag: &mut Agent, dt: f32) -> bool {
    if sim.predators.wolves.is_empty() && sim.agents.fleeing.is_empty() {
        return false;
    }
    if sim.predators.wolves.iter().any(|w| matches!(w.state, WolfState::Attack { prey: Prey::Beaver(target), .. } if target == ag.id)) {
        ag.path = None;
        ag.trail.clear();
        return true;
    }
    if let Task::Watch { lookout } = ag.task
        && sim.buildings.building(lookout).is_some_and(|b| b.cells().any(|c| c.0.abs_diff(ag.cell.0).max(c.1.abs_diff(ag.cell.1)) <= SENTRY_POST_REACH as usize))
    {
        sim.agents.fleeing.remove(&ag.id);
        return false;
    }
    if ag.inside || is_refuge_fast(sim, ag.cell) || !wolf_near_beaver(sim, ag) {
        if sim.agents.fleeing.remove(&ag.id) { (ag.path, ag.task) = (None, Task::Idle); }
        return false;
    }
    let started = sim.agents.fleeing.insert(ag.id);
    if started || !matches!(ag.task, Task::Idle | Task::Rest) {
        (ag.path, ag.task) = (None, Task::Idle);
        if started { ag.next_home_probe = 0.0; }
    }
    ag.trail.clear();
    if !ag.path.as_ref().and_then(|p| p.steps.last()).is_some_and(|s| is_refuge_fast(sim, s.0)) { ag.path = None; }
    if ag.path.is_none() && sim.time_days < ag.next_home_probe { return false; }
    let (load, boost) = (ag.load.take(), dt * crate::agents::MOVE_COST_PER_DAY * (FLEE_PACE - 1.0));
    ag.step_frac += boost;
    let went = crate::agents::walk_raw(sim, ag, dt, |sim, ag| sim.nav.find_path(ag.id, ag.cell, Goal::Cell(nearest_water(sim, ag.cell)?)));
    if went.is_none() {
        ag.step_frac -= boost;
        ag.next_home_probe = sim.time_days + crate::STEP_DAYS as f64 * 8.0;
    }
    ag.load = load;
    if is_refuge_fast(sim, ag.cell) {
        sim.agents.fleeing.remove(&ag.id);
        (ag.path, ag.task) = (None, Task::Idle);
    }
    went.is_some()
}
