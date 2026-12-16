pub use crate::tuning::nav::*;
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::colony::BeaverId;
use crate::grid::Grid;
use crate::water::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Surface {
    Land,
    Water,
    Canal,
    Dam,
    Solid,
    Thicket,
    LodgeEntrance,
    LodgeInside,
    Lock,
}

pub fn shared(s: Surface) -> bool {
    s != Surface::Solid
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Gait {
    Walk,
    Swim,
    Climb,
}

const COST_UNIT: f32 = 1000.0;

fn lane(s: Surface) -> Option<usize> {
    match NavGrid::step_cost(s) {
        Some((_, Gait::Swim)) => Some((s != Surface::Canal) as usize),
        _ => None,
    }
}

fn swim_cost(base: f32, drift: f32, pace: f32) -> f32 {
    if drift == 0.0 {
        return base;
    }
    let own = pace / base;
    pace / (own + drift / SWIM_COST).max(MIN_SWIM_SHARE * own)
}

pub fn lodge_entrance(pos: Cell) -> Cell {
    (pos.0 + 1, pos.1 + 3)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Path {
    pub steps: Vec<(Cell, Gait)>,
    pub cost: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Goal {
    Cell(Cell),
    Beside(Cell),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum NavError {
    NotAdjacent,
    OutOfBounds,
    Forbidden(Surface),
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct NavGrid {
    pub surface: Grid<Surface>,
    pub lodge: Grid<u32>,
    #[serde(skip)]
    region: Vec<u32>,
    #[serde(skip)]
    regions_ok: bool,
    #[serde(skip)]
    labelled: Vec<u8>,
    #[serde(skip)]
    labelled_lodge: Vec<u32>,
    #[serde(skip)]
    refresh_key: Option<(u64,u64,u64,u64,u64)>,
    #[serde(skip)]
    dry_surface: Vec<Surface>,
    #[serde(skip)]
    wet_surface: Vec<Surface>,
    #[serde(skip)]
    floating: Vec<bool>,
    #[serde(skip)]
    current: Vec<(f32, f32)>,
    #[serde(skip)]
    fastest: [f32; 2],
    #[serde(skip)]
    switches: Vec<u8>,
}

crate::grid::clone_fields!(NavGrid { surface, lodge, region, regions_ok, labelled, labelled_lodge, refresh_key, dry_surface, wet_surface, floating, current, fastest, switches });

pub type Continuation = (Vec<u32>, bool, Vec<u8>, Vec<u32>, Option<(u64, u64, u64, u64, u64)>, Vec<Surface>, Vec<Surface>, Vec<bool>, Vec<(f32, f32)>, [f32; 2], Vec<u8>);

impl NavGrid {
    pub fn continuation(&self) -> Continuation {
        (self.region.clone(), self.regions_ok, self.labelled.clone(), self.labelled_lodge.clone(), self.refresh_key,
            self.dry_surface.clone(), self.wet_surface.clone(), self.floating.clone(), self.current.clone(), self.fastest, self.switches.clone())
    }

    pub fn restore_continuation(&mut self, c: Continuation) {
        (self.region, self.regions_ok, self.labelled, self.labelled_lodge, self.refresh_key,
            self.dry_surface, self.wet_surface, self.floating, self.current, self.fastest, self.switches) = c;
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Scratch {
    stamp: u32,
    seen: Vec<u32>,
    closed: Vec<u32>,
    g: Vec<u32>,
    parent: Vec<u32>,
    heap: BinaryHeap<Reverse<u64>>,
}

impl Scratch {
    fn begin(&mut self, n: usize) {
        if self.seen.len() != n {
            self.seen = vec![0; n];
            self.closed = vec![0; n];
            self.g = vec![0; n];
            self.parent = vec![0; n];
            self.stamp = 0;
        }
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.seen.fill(0);
            self.closed.fill(0);
            self.stamp = 1;
        }
        self.heap.clear();
    }
    fn set(&mut self, i: usize, g: u32, parent: u32) {
        self.seen[i] = self.stamp;
        self.g[i] = g;
        self.parent[i] = parent;
    }
    fn best(&self, i: usize) -> Option<u32> {
        (self.seen[i] == self.stamp).then_some(self.g[i])
    }
    fn build(&self, goal: usize, start: usize, w: usize, surf: &[Surface]) -> Path {
        let mut steps = Vec::new();
        let mut i = goal;
        while i != start {
            let gait = NavGrid::step_cost(surf[i]).map_or(Gait::Walk, |(_, g)| g);
            steps.push(((i % w, i / w), gait));
            i = self.parent[i] as usize;
        }
        steps.reverse();
        Path { steps, cost: self.g[goal] as f32 / COST_UNIT }
    }
}

fn octile(dx: usize, dy: usize, min: u32) -> u32 {
    let (a, b) = (dx.max(dy) as f32, dx.min(dy) as f32);
    ((a + (std::f32::consts::SQRT_2 - 1.0) * b) * min as f32) as u32
}

pub fn lock_wait(from: Surface, to: Surface) -> f32 {
    if to == Surface::Lock && from != Surface::Lock { crate::locks::LOCK_WAIT_DAYS * crate::agents::MOVE_COST_PER_DAY } else { 0.0 }
}

pub fn step_length(from: Cell, to: Cell) -> f32 {
    if from.0 != to.0 && from.1 != to.1 { std::f32::consts::SQRT_2 } else { 1.0 }
}

fn pack(f: u32, i: usize) -> u64 {
    (f as u64) << 32 | i as u64
}

thread_local! {
    static SCRATCH: RefCell<Scratch> = RefCell::new(Scratch::default());
}

impl NavGrid {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            surface: Grid::new(width, height, Surface::Land),
            lodge: Grid::new(width, height, 0),
            region: Vec::new(),
            regions_ok: false,
            labelled: Vec::new(),
            labelled_lodge: Vec::new(),
            refresh_key: None,
            dry_surface: vec![Surface::Land;width*height],
            wet_surface: vec![Surface::Water;width*height],
            floating: vec![false;width*height],
            current: Vec::new(),
            fastest: [0.0; 2],
            switches: Vec::new(),
        }
    }

    fn switch_face_blocked(&self, a: Cell, b: Cell) -> bool {
        if self.switches.is_empty() { return false; }
        let w = self.surface.width();
        let dx = b.0 as isize - a.0 as isize;
        let dy = b.1 as isize - a.1 as isize;
        let (ba, bb) = match (dx, dy) {
            (0, -1) => (crate::water::SWITCH_N, crate::water::SWITCH_S),
            (1, 0) => (crate::water::SWITCH_E, crate::water::SWITCH_W),
            (0, 1) => (crate::water::SWITCH_S, crate::water::SWITCH_N),
            (-1, 0) => (crate::water::SWITCH_W, crate::water::SWITCH_E),
            _ => return false,
        };
        (self.switches[a.1 * w + a.0] & ba != 0) || (self.switches[b.1 * w + b.0] & bb != 0)
    }

    fn switch_blocked(&self, from: Cell, to: Cell) -> bool {
        if self.switches.is_empty() { return false; }
        if from.0 == to.0 || from.1 == to.1 {
            return self.switch_face_blocked(from, to);
        }
        let (c1, c2) = ((to.0, from.1), (from.0, to.1));
        (self.switch_face_blocked(from, c1) || self.switch_face_blocked(c1, to))
            && (self.switch_face_blocked(from, c2) || self.switch_face_blocked(c2, to))
    }

    fn min_step(&self) -> u32 {
        let cheapest = swim_cost(CANAL_COST, self.fastest[0], 1.0).min(swim_cost(SWIM_COST, self.fastest[1], 1.0));
        ((cheapest * COST_UNIT) as u32).saturating_sub(1).max(1)
    }

    fn search_step(&self) -> u32 {
        ((SWIM_COST * 0.9 * COST_UNIT) as u32).max(self.min_step())
    }

    pub fn minimum_cost(&self, steps: usize) -> f32 {
        (steps as u32).saturating_mul(self.min_step()) as f32 / COST_UNIT
    }

    fn current_of(&self, i: usize) -> (f32, f32) {
        self.current.get(i).copied().unwrap_or((0.0, 0.0))
    }

    fn take_currents(&mut self, water: &crate::water::Water, all: bool) {
        let v = water.velocity.as_slice();
        let scale = 1.0 / SWIM_SPEED_M_S;
        let speed2 = |c: (f32, f32)| c.0 * c.0 + c.1 * c.1;
        let surf = self.surface.as_slice();
        let mut top = [0.0f32; 2];
        if all || self.current.len() != v.len() || surf.len() != v.len() {
            self.current.clear();
            self.current.extend(v.iter().map(|&(x, y)| (x * scale, y * scale)));
            for (&c, &s) in self.current.iter().zip(surf) {
                if let Some(k) = lane(s) {
                    top[k] = top[k].max(speed2(c));
                }
            }
        } else {
            top = self.fastest.map(|f| f * f);
            for &i in water.current_changes() {
                let (x, y) = v[i as usize];
                self.current[i as usize] = (x * scale, y * scale);
            }
            for i in water.current_changes().iter().map(|&i| i as usize).chain(water.nav_cells.iter().copied()) {
                if let Some(k) = lane(surf[i]) {
                    top[k] = top[k].max(speed2(self.current[i]));
                }
            }
        }
        self.fastest = top.map(f32::sqrt);
    }

    pub fn label_regions(&mut self) {
        let class = |s: &Surface| match s {
            Surface::Solid => 1u8,
            Surface::LodgeInside => 2,
            Surface::LodgeEntrance => 3,
            Surface::Lock => 4,
            _ => 0,
        };
        let same = self.region.len() == self.labelled.len()
            && self.labelled.len() == self.surface.as_slice().len()
            && self.labelled.iter().zip(self.surface.as_slice()).all(|(&c, s)| c == class(s))
            && self.labelled_lodge.as_slice() == self.lodge.as_slice();
        if same {
            self.regions_ok = true;
            return;
        }
        self.labelled.clear();
        self.labelled.extend(self.surface.as_slice().iter().map(class));
        self.labelled_lodge.clear();
        self.labelled_lodge.extend_from_slice(self.lodge.as_slice());
        let mut region = std::mem::take(&mut self.region);
        self.label_into(None, &mut region);
        self.region = region;
        self.regions_ok = true;
    }

    pub fn label_into(&self, blocked: Option<&[bool]>, out: &mut Vec<u32>) {
        let (w, h) = (self.surface.width(), self.surface.height());
        let surf = self.surface.as_slice();
        out.clear();
        out.resize(w * h, 0);
        let is_blocked = |k: usize| blocked.is_some_and(|b| b[k]);
        let mut next = 0u32;
        let mut stack = Vec::new();
        for start in 0..w * h {
            if out[start] != 0 || surf[start] == Surface::Solid || is_blocked(start) {
                continue;
            }
            next += 1;
            out[start] = next;
            stack.push(start);
            while let Some(i) = stack.pop() {
                let (x, y) = (i % w, i / w);
                let nbrs = [
                    (y > 0).then(|| i - w),
                    (x > 0).then(|| i - 1),
                    (x + 1 < w).then(|| i + 1),
                    (y + 1 < h).then(|| i + w),
                    (y > 0 && x > 0).then(|| i - w - 1),
                    (y > 0 && x + 1 < w).then(|| i - w + 1),
                    (y + 1 < h && x > 0).then(|| i + w - 1),
                    (y + 1 < h && x + 1 < w).then(|| i + w + 1),
                ];
                for j in nbrs.into_iter().flatten() {
                    if out[j] != 0 || is_blocked(j) { continue; }
                    let to = (j % w, j / w);
                    if self.can_step_surf(surf[i], surf[j], (x, y), to)
                        && (to.0 == x || to.1 == y || (self.can_step_diag(surf, w, i, j, (x, y), to) && !is_blocked(y * w + to.0) && !is_blocked(to.1 * w + x)))
                    {
                        out[j] = next;
                        stack.push(j);
                    }
                }
            }
        }
    }

    pub fn refresh_key(&self) -> Option<(u64, u64, u64, u64, u64)> {
        self.refresh_key
    }

    fn can_step_diag(&self, surf: &[Surface], w: usize, i: usize, j: usize, from: Cell, to: Cell) -> bool {
        let open = |k: usize| Self::step_cost(surf[k]).is_some() && !matches!(surf[k], Surface::LodgeInside | Surface::LodgeEntrance);
        if !(open(i) && open(j)) {
            return false;
        }
        surf[i] == Surface::Lock || surf[j] == Surface::Lock || (open(from.1 * w + to.0) && open(to.1 * w + from.0))
    }

    pub fn can_move_step(&self, from: Cell, to: Cell) -> bool {
        let (w, surf) = (self.surface.width(), self.surface.as_slice());
        let (Some(a), Some(b)) = (self.surface_at(from), self.surface_at(to)) else { return false };
        if !self.can_step_surf(a, b, from, to) { return false; }
        from.0 == to.0 || from.1 == to.1 || self.can_step_diag(surf, w, from.1 * w + from.0, to.1 * w + to.0, from, to)
    }

    fn region_of(&self, c: Cell) -> u32 {
        self.region[c.1 * self.surface.width() + c.0]
    }

    fn start_regions(&self, from: Cell) -> [u32; 4] {
        let mut out = [0; 4];
        if self.region_of(from) != 0 {
            out[0] = self.region_of(from);
            return out;
        }
        for (k, n) in self.neighbours(from).into_iter().enumerate() {
            if let Some(n) = n.filter(|&n| self.can_step(from, n)) {
                out[k] = self.region_of(n);
            }
        }
        out
    }

    fn neighbours(&self, c: Cell) -> [Option<Cell>; 4] {
        let (w, h) = (self.surface.width(), self.surface.height());
        [
            (c.1 > 0).then(|| (c.0, c.1 - 1)),
            (c.0 > 0).then(|| (c.0 - 1, c.1)),
            (c.0 + 1 < w).then(|| (c.0 + 1, c.1)),
            (c.1 + 1 < h).then(|| (c.0, c.1 + 1)),
        ]
    }

    pub fn may_reach(&self, from: Cell, ends: impl IntoIterator<Item = Cell>) -> bool {
        if !self.regions_ok || self.surface_at(from).is_none() {
            return true;
        }
        let starts = self.start_regions(from);
        ends.into_iter().any(|e| self.surface_at(e).is_some() && self.region_of(e) != 0 && starts.contains(&self.region_of(e)))
    }

    pub fn floats(&self, c: Cell) -> bool {
        let w=self.surface.width();
        self.floating.get(c.1*w+c.0).copied().unwrap_or(false)
    }

    pub fn may_reach_beside(&self, from: Cell, target: Cell) -> bool {
        self.may_reach(from, self.neighbours(target).into_iter().flatten())
    }

    fn key(sim: &crate::SimState) -> (u64,u64,u64,u64,u64) {
        let mut buildings=0xcbf29ce484222325u64;
        for b in &sim.buildings.buildings {
            for value in [b.id.0,b.kind.index() as u64,b.pos.0 as u64,b.pos.1 as u64,b.is_complete() as u64] {
                buildings=(buildings^value).wrapping_mul(0x100000001b3);
            }
        }
        for l in crate::locks::built(sim) {
            buildings=(buildings^((l.cell.0 as u64)<<32|l.cell.1 as u64)).wrapping_mul(0x100000001b3);
        }
        (sim.water.nav_revision,sim.water.topology_revision,buildings,sim.resources.nav_revision(),0)
    }

    pub fn refresh(&mut self, sim: &mut crate::SimState) {
        let key=Self::key(sim);
        let static_key=|k:(u64,u64,u64,u64,u64)|(k.1,k.2,k.3,k.4);
        if self.refresh_key.is_some_and(|old|static_key(old)==static_key(key)) {
            if self.refresh_key!=Some(key) {
                let mut connectivity=false;
                let blocked=|s:Surface|matches!(s,Surface::Solid|Surface::LodgeInside|Surface::LodgeEntrance);
                for &i in &sim.water.nav_cells {
                    let next=self.surface_now(i,sim.water.depth.as_slice()[i],sim.water.ice.as_slice()[i]);
                    let old=self.surface.as_slice()[i];
                    connectivity|=blocked(old)!=blocked(next);
                    self.surface.as_mut_slice()[i]=next;
                }
                if connectivity {self.label_regions();}
            }
            self.refresh_key=Some(key);
            self.take_currents(&sim.water,false);
        } else {self.rebuild(sim);}
        sim.water.clear_navigation_changes();
    }

    pub fn rebuild(&mut self, sim: &crate::SimState) {
        let w=self.surface.width();
        self.lodge.as_mut_slice().fill(0);
        let (depth,dam,canal)=(sim.water.depth.as_slice(),sim.water.dam_height.as_slice(),sim.water.canal.as_slice());
        if self.dry_surface.len()!=depth.len() {
            self.dry_surface.resize(depth.len(),Surface::Land);
            self.wet_surface.resize(depth.len(),Surface::Water);
            self.floating.resize(depth.len(),false);
        }
        for i in 0..depth.len() {
            self.dry_surface[i]=if dam[i]>0.0 {Surface::Dam} else {Surface::Land};
            self.wet_surface[i]=if dam[i]>0.0 {Surface::Dam} else if canal[i] {Surface::Canal} else {Surface::Water};
            self.surface.as_mut_slice()[i]=if depth[i]>crate::buildings::WET_DEPTH {self.wet_surface[i]} else {self.dry_surface[i]};
            self.floating[i]=canal[i] && depth[i]>=crate::canals::FLOAT_DEPTH;
        }
        for b in &sim.buildings.buildings {
            match b.kind {
                k if k.is_waterworks() || k.row().exposed=>{}
                k if k.is_home() && b.is_complete()=>{
                    self.add_lodge(b.pos);
                    for (x,y) in b.cells().chain(std::iter::once(lodge_entrance(b.pos))) {
                        let i=y*w+x;
                        self.dry_surface[i]=self.surface.as_slice()[i];self.wet_surface[i]=self.surface.as_slice()[i];
                    }
                }
                _ if !b.is_complete()=>{}
                _=>for (x,y) in b.cells() {self.dry_surface[y*w+x]=Surface::Solid;self.wet_surface[y*w+x]=Surface::Solid;},
            }
        }
        for l in crate::locks::built(sim) {
            for c in crate::locks::wall_cells(sim,&l) {
                let i=c.1*w+c.0;
                if i<self.dry_surface.len() {self.dry_surface[i]=Surface::Solid;self.wet_surface[i]=Surface::Solid;}
            }
            for c in crate::locks::lock_cells(sim,&l) {
                let i=c.1*w+c.0;
                if i<self.dry_surface.len() {self.dry_surface[i]=Surface::Lock;self.wet_surface[i]=Surface::Lock;}
            }
        }
        for b in &sim.resources.boulders {
            let i=b.cell.1*w+b.cell.0;
            if i<self.dry_surface.len() && self.dry_surface[i]==Surface::Land {self.dry_surface[i]=Surface::Solid;}
        }
        for r in sim.resources.items().iter().filter(|r|r.is_solid()) {
            let i=r.cell.1*w+r.cell.0;
            if self.dry_surface[i]==Surface::Land {self.dry_surface[i]=if r.kind.is_tree() {Surface::Thicket} else {Surface::Solid};}
        }
        let ice=sim.water.ice.as_slice();
        for (i,&d) in depth.iter().enumerate() {self.surface.as_mut_slice()[i]=self.surface_now(i,d,ice[i]);}
        let had_sw = !self.switches.is_empty();
        let masks = sim.water.blocked_masks();
        if masks.is_empty() {
            self.switches.clear();
            if had_sw { self.labelled.clear(); }
        } else {
            self.switches.resize(depth.len(), 0);
            self.switches.fill(0);
            for (&(x, y), &mask) in &masks {
                let i = y * w + x;
                if i < self.switches.len() { self.switches[i] = mask; }
            }
            self.labelled.clear();
        }
        self.label_regions();self.refresh_key=Some(Self::key(sim));
        self.take_currents(&sim.water,true);
    }

    fn surface_now(&self, i: usize, depth: f32, ice: f32) -> Surface {
        let s = if depth > crate::buildings::WET_DEPTH { self.wet_surface[i] } else { self.dry_surface[i] };
        if ice >= crate::tuning::water::ICE_WALK_M && matches!(s, Surface::Water | Surface::Canal | Surface::Lock) { Surface::Land } else { s }
    }

    pub fn set(&mut self, cell: Cell, s: Surface) {
        if let Some(slot) = self.surface.get_mut(cell.0, cell.1) {
            let open = |s: Surface| !matches!(s, Surface::Solid | Surface::LodgeInside | Surface::LodgeEntrance);
            if !(open(*slot) && open(s)) {
                self.regions_ok = false;
            }
            *slot = s;
            if let (Some(k), Some(c)) = (lane(s), self.current.get(cell.1 * self.surface.width() + cell.0)) {
                self.fastest[k] = self.fastest[k].max(c.0.hypot(c.1));
            }
        }
    }

    pub fn add_lodge(&mut self, pos: Cell) {
        let id = (pos.1 * self.surface.width() + pos.0 + 1) as u32;
        for dy in 0..3 {
            for dx in 0..3 {
                self.set_lodge_cell((pos.0 + dx, pos.1 + dy), Surface::LodgeInside, id);
            }
        }
        self.set_lodge_cell(lodge_entrance(pos), Surface::LodgeEntrance, id);
    }

    pub fn set_lodge_cell(&mut self, cell: Cell, s: Surface, id: u32) {
        debug_assert!(id != 0 && matches!(s, Surface::LodgeInside | Surface::LodgeEntrance));
        self.set(cell, s);
        if let Some(slot) = self.lodge.get_mut(cell.0, cell.1) {
            *slot = id;
        }
    }

    pub fn move_cost(&self, from: Cell, to: Cell, pace: f32) -> Option<f32> {
        let (dx, dy) = (to.0 as f32 - from.0 as f32, to.1 as f32 - from.1 as f32);
        let len = step_length(from, to);
        let wait = lock_wait(self.surface_at(from)?, self.surface_at(to)?) * pace;
        Some(len * self.cost_toward(to, (dx / len, dy / len), pace)? + wait)
    }

    pub fn cost_toward(&self, to: Cell, dir: (f32, f32), pace: f32) -> Option<f32> {
        let (base, gait) = Self::step_cost(self.surface_at(to)?)?;
        if gait != Gait::Swim {
            return Some(base);
        }
        let c = self.current_of(to.1 * self.surface.width() + to.0);
        Some(swim_cost(base, c.0 * dir.0 + c.1 * dir.1, pace))
    }

    pub fn step_cost(to: Surface) -> Option<(f32, Gait)> {
        match to {
            Surface::Land | Surface::LodgeInside => Some((WALK_COST, Gait::Walk)),
            Surface::Water | Surface::LodgeEntrance => Some((SWIM_COST, Gait::Swim)),
            Surface::Canal => Some((CANAL_COST, Gait::Swim)),
            Surface::Dam => Some((CLIMB_COST, Gait::Climb)),
            Surface::Lock => Some((SWIM_COST, Gait::Swim)),
            Surface::Thicket => Some((THICKET_COST, Gait::Walk)),
            Surface::Solid => None,
        }
    }

    pub fn can_step(&self, from: Cell, to: Cell) -> bool {
        let (Some(a), Some(b)) = (self.surface_at(from), self.surface_at(to)) else { return false };
        self.can_step_surf(a, b, from, to)
    }

    fn can_step_surf(&self, a: Surface, b: Surface, from: Cell, to: Cell) -> bool {
        use Surface::*;
        if b == Solid {
            return false;
        }
        if !self.switches.is_empty() && self.switch_blocked(from, to) {
            return false;
        }
        let same_lodge = || self.lodge.get(from.0, from.1) == self.lodge.get(to.0, to.1);
        match (a, b) {
            (LodgeInside, LodgeInside) => same_lodge(),
            (LodgeEntrance, LodgeInside) => same_lodge() && to == (from.0, from.1 - 1),
            (LodgeInside, LodgeEntrance) => same_lodge() && from == (to.0, to.1 - 1),
            (LodgeInside, _) | (_, LodgeInside) => false,
            _ => true,
        }
    }

    pub fn find_path(&self, who: BeaverId, from: Cell, goal: Goal) -> Option<Path> {
        self.find_path_where(who, from, goal, |_| true)
    }

    pub fn find_path_where(&self, who: BeaverId, from: Cell, goal: Goal, allow: impl Fn(Cell) -> bool) -> Option<Path> {
        self.surface_at(from)?;
        let (target, beside) = match goal {
            Goal::Cell(c) => (c, false),
            Goal::Beside(c) => (c, true),
        };
        match (goal, self.surface_at(target)?) {
            (Goal::Cell(_), Surface::Solid) => return None,
            _ => {}
        }
        let connected = if beside { self.may_reach_beside(from, target) } else { from == target || self.may_reach(from, [target]) };
        let free = |c: Cell| self.surface_at(c).is_some_and(|s| s != Surface::Solid) && allow(c);
        let open_end = if beside { self.neighbours(target).into_iter().flatten().any(free) } else { from == target || free(target) };
        if !connected || !open_end {
            return None;
        }
        let is_goal = |c: Cell| {
            if beside { c.0.abs_diff(target.0) + c.1.abs_diff(target.1) == 1 } else { c == target }
        };
        let min = self.search_step();
        let heur = |c: Cell| octile(c.0.abs_diff(target.0), c.1.abs_diff(target.1), min).saturating_sub(beside as u32 * min);
        self.search(who, from, is_goal, allow, heur)
    }

    pub fn find_path_beside_any(&self, who: BeaverId, from: Cell, targets: &[Cell]) -> Option<Path> {
        self.find_path_beside_any_where(who, from, targets, |_| true)
    }

    pub fn find_path_beside_any_where(&self, who: BeaverId, from: Cell, targets: &[Cell], allow: impl Fn(Cell) -> bool) -> Option<Path> {
        self.surface_at(from)?;
        if targets.is_empty() || !targets.iter().any(|&t| self.may_reach_beside(from, t)) {
            return None;
        }
        let free = |c: Cell| self.surface_at(c).is_some_and(|s| s != Surface::Solid) && allow(c);
        if !targets.iter().any(|&t| self.neighbours(t).into_iter().flatten().any(free)) {
            return None;
        }
        let (x0, x1) = (targets.iter().map(|t| t.0).min()?, targets.iter().map(|t| t.0).max()?);
        let (y0, y1) = (targets.iter().map(|t| t.1).min()?, targets.iter().map(|t| t.1).max()?);
        let is_goal = |c: Cell| targets.iter().any(|t| c.0.abs_diff(t.0) + c.1.abs_diff(t.1) == 1);
        let min = self.search_step();
        let heur = |c: Cell| {
            let dx = if c.0 < x0 { x0 - c.0 } else { c.0.saturating_sub(x1) };
            let dy = if c.1 < y0 { y0 - c.1 } else { c.1.saturating_sub(y1) };
            octile(dx, dy, min).saturating_sub(min)
        };
        self.search(who, from, is_goal, allow, heur)
    }

    pub fn find_path_onto_any(&self, who: BeaverId, from: Cell, cells: &[Cell]) -> Option<Path> {
        self.find_path_onto_any_where(who, from, cells, |_| true)
    }

    pub fn find_path_onto_any_where(&self, who: BeaverId, from: Cell, cells: &[Cell], allow: impl Fn(Cell) -> bool) -> Option<Path> {
        self.surface_at(from)?;
        if cells.contains(&from) {
            return Some(Path { steps: Vec::new(), cost: 0.0 });
        }
        let free = |c: &&Cell| self.surface_at(**c).is_some_and(|s| s != Surface::Solid) && allow(**c);
        let ends: Vec<Cell> = cells.iter().filter(free).copied().collect();
        if ends.is_empty() || !self.may_reach(from, ends.iter().copied()) {
            return None;
        }
        let (x0, x1) = (ends.iter().map(|t| t.0).min()?, ends.iter().map(|t| t.0).max()?);
        let (y0, y1) = (ends.iter().map(|t| t.1).min()?, ends.iter().map(|t| t.1).max()?);
        let min = self.search_step();
        let heur = |c: Cell| {
            let dx = if c.0 < x0 { x0 - c.0 } else { c.0.saturating_sub(x1) };
            let dy = if c.1 < y0 { y0 - c.1 } else { c.1.saturating_sub(y1) };
            octile(dx, dy, min)
        };
        self.search(who, from, |c| ends.contains(&c), allow, heur)
    }

    fn search(&self, _who: BeaverId, from: Cell, is_goal: impl Fn(Cell) -> bool, allow: impl Fn(Cell) -> bool, heur: impl Fn(Cell) -> u32) -> Option<Path> {
        let (w, h) = (self.surface.width(), self.surface.height());
        let surf = self.surface.as_slice();
        let start = from.1 * w + from.0;

        SCRATCH.with(|sc| {
            let sc = &mut *sc.borrow_mut();
            sc.begin(w * h);
            let stamp = sc.stamp;
            sc.set(start, 0, u32::MAX);
            sc.heap.push(Reverse(pack(heur(from), start)));
            while let Some(Reverse(key)) = sc.heap.pop() {
                let i = key as u32 as usize;
                if sc.closed[i] == stamp {
                    continue;
                }
                sc.closed[i] = stamp;
                let g = sc.g[i];
                let (x, y) = (i % w, i / w);
                let cur = (x, y);
                if is_goal(cur) {
                    return Some(sc.build(i, start, w, surf));
                }
                let si = surf[i];
                let nbrs = [
                    (y > 0).then(|| (i - w, x, y - 1, false)),
                    (x > 0).then(|| (i - 1, x - 1, y, false)),
                    (x + 1 < w).then(|| (i + 1, x + 1, y, false)),
                    (y + 1 < h).then(|| (i + w, x, y + 1, false)),
                    (y > 0 && x > 0).then(|| (i - w - 1, x - 1, y - 1, true)),
                    (y > 0 && x + 1 < w).then(|| (i - w + 1, x + 1, y - 1, true)),
                    (y + 1 < h && x > 0).then(|| (i + w - 1, x - 1, y + 1, true)),
                    (y + 1 < h && x + 1 < w).then(|| (i + w + 1, x + 1, y + 1, true)),
                ];
                for (j, tx, ty, diagonal) in nbrs.into_iter().flatten() {
                    if sc.closed[j] == stamp {
                        continue;
                    }
                    let sj = surf[j];
                    let Some((c, gait)) = Self::step_cost(sj) else { continue };
                    let to = (tx, ty);
                    if !allow(to) {
                        continue;
                    }
                    if !self.switches.is_empty() && self.switch_blocked(cur, to) {
                        continue;
                    }
                    if (matches!(si, Surface::LodgeInside | Surface::LodgeEntrance) || matches!(sj, Surface::LodgeInside | Surface::LodgeEntrance))
                        && !self.can_step_surf(si, sj, cur, to)
                    {
                        continue;
                    }
                    if diagonal && (!self.can_step_diag(surf, w, i, j, cur, to) || !allow((to.0, cur.1)) || !allow((cur.0, to.1))) {
                        continue;
                    }
                    let len = if diagonal { std::f32::consts::SQRT_2 } else { 1.0 };
                    let c = if gait == Gait::Swim {
                        let v = self.current_of(j);
                        swim_cost(c, (v.0 * (tx as f32 - x as f32) + v.1 * (ty as f32 - y as f32)) / len, 1.0)
                    } else {
                        c
                    };
                    let c = c * len + lock_wait(si, sj);
                    let ng = g + (c * COST_UNIT).round() as u32;
                    if sc.best(j).is_none_or(|old| ng < old) {
                        sc.set(j, ng, i as u32);
                        sc.heap.push(Reverse(pack(ng + heur(to), j)));
                    }
                }
            }
            None
        })
    }

    pub fn advance(&mut self, _who: BeaverId, from: Cell, to: Cell) -> Result<(), NavError> {
        if from == to || from.0.abs_diff(to.0) > 1 || from.1.abs_diff(to.1) > 1 {
            return Err(NavError::NotAdjacent);
        }
        let (Some(a), Some(b)) = (self.surface_at(from), self.surface_at(to)) else {
            return Err(NavError::OutOfBounds);
        };
        if !self.can_step_surf(a, b, from, to) {
            return Err(NavError::Forbidden(b));
        }
        Ok(())
    }

    pub fn surface_at(&self, cell: Cell) -> Option<Surface> {
        self.surface.get(cell.0, cell.1).copied()
    }
}
