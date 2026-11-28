include!(concat!(env!("OUT_DIR"), "/fog_constants.rs"));
use crate::water::Cell;

pub const EXPLORED: f32 = 0.5;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Fog {
    pub size: usize,
    pub seen: Vec<f32>,
    #[serde(skip)]
    sighted: std::collections::HashMap<crate::colony::BeaverId, (Cell, u16)>,
    #[serde(skip)]
    lookouts: std::collections::HashMap<crate::buildings::BuildingId, u16>,
    #[serde(skip)]
    pub revision: u64,
}

crate::grid::clone_fields!(Fog { size, seen, sighted, lookouts, revision });

impl Fog {
    pub fn unseen(size: usize) -> Fog {
        Fog { size, seen: vec![0.0; size * size], sighted: Default::default(), lookouts: Default::default(), revision: 0 }
    }
    pub fn clear(size: usize) -> Fog {
        Fog { size, seen: vec![1.0; size * size], sighted: Default::default(), lookouts: Default::default(), revision: 0 }
    }
    pub fn get(&self, c: Cell) -> f32 {
        if c.0 < self.size && c.1 < self.size { self.seen[c.1 * self.size + c.0] } else { 0.0 }
    }
    pub fn explored(&self, c: Cell) -> bool {
        self.get(c) >= EXPLORED
    }
    pub fn sight(&mut self, who: crate::colony::BeaverId, cell: Cell, radius: f32) {
        let key = (cell, (radius * 10.0).round() as u16);
        if self.sighted.get(&who) == Some(&key) {
            return;
        }
        self.reveal((cell.0 as f32 + 0.5, cell.1 as f32 + 0.5), radius);
        self.sighted.insert(who, key);
    }
    pub fn sight_lookout(&mut self, id: crate::buildings::BuildingId, centre: (f32, f32), radius: f32) {
        let key = (radius * 10.0).round() as u16;
        if self.lookouts.get(&id) == Some(&key) {
            return;
        }
        self.reveal(centre, radius);
        self.lookouts.insert(id, key);
    }

    pub fn reveal(&mut self, centre: (f32, f32), radius: f32) -> bool {
        if self.size == 0 {
            return false;
        }
        let r = radius + 2.0;
        let r2 = r * r;
        let (x0, x1) = ((centre.0 - r).floor().max(0.0) as usize, ((centre.0 + r).ceil().max(0.0) as usize).min(self.size - 1));
        let (y0, y1) = ((centre.1 - r).floor().max(0.0) as usize, ((centre.1 + r).ceil().max(0.0) as usize).min(self.size - 1));
        let mut changed = false;
        let size = self.size;
        for y in y0..=y1 {
            let dy = y as f32 + 0.5 - centre.1;
            let dy2 = dy * dy;
            let row = y * size;
            for x in x0..=x1 {
                let i = row + x;
                if self.seen[i] >= 1.0 {
                    continue;
                }
                let dx = x as f32 + 0.5 - centre.0;
                let d2 = dx * dx + dy2;
                if d2 >= r2 {
                    continue;
                }
                let v = ((r - d2.sqrt()) * 0.5).clamp(0.0, 1.0);
                if v > self.seen[i] {
                    self.seen[i] = v;
                    changed = true;
                }
            }
        }
        self.revision += changed as u64;
        changed
    }
}

fn mask<T: Copy>(g: &mut crate::Grid<T>, seen: &[f32], val: T) {
    for (v, &s) in g.as_mut_slice().iter_mut().zip(seen) {
        if s < EXPLORED { *v = val; }
    }
}

impl crate::SimState {
    pub fn redact_unexplored(&mut self) {
        self.seed = 0;
        self.world.seed = 0;
        let n = self.fog.size;
        let seen_slice = self.fog.seen.as_slice();
        mask(&mut self.height, seen_slice, 0.0);
        mask(&mut self.water.depth, seen_slice, 0.0);
        mask(&mut self.water.velocity, seen_slice, (0.0, 0.0));
        mask(&mut self.water.ice, seen_slice, 0.0);
        mask(&mut self.water.discharge, seen_slice, 0.0);
        mask(&mut self.water.riverbed, seen_slice, 0.0);
        mask(&mut self.water.channel, seen_slice, false);
        mask(&mut self.water.lake_level, seen_slice, 0.0);
        mask(&mut self.world.height, seen_slice, 0.0);
        mask(&mut self.world.surface, seen_slice, 0.0);
        mask(&mut self.world.flow_to, seen_slice, None);
        mask(&mut self.world.flow_acc, seen_slice, 0);
        mask(&mut self.world.river, seen_slice, false);
        mask(&mut self.world.river_flow, seen_slice, 0.0);
        mask(&mut self.world.lake, seen_slice, false);
        mask(&mut self.world.lake_level, seen_slice, 0.0);
        mask(&mut self.world.pond, seen_slice, false);
        mask(&mut self.world.forest, seen_slice, None);
        mask(&mut self.world.moisture, seen_slice, 0.0);
        mask(&mut self.world.slope, seen_slice, 0.0);
        mask(&mut self.nav.surface, seen_slice, crate::nav::Surface::Solid);
        let seen = |c: Cell| c.0 < n && c.1 < n && seen_slice[c.1 * n + c.0] >= EXPLORED;
        self.water.redact_hidden(seen);
        self.world.water_inputs.retain(|w| seen(w.cell));
        self.resources.keep(|r| seen(r.cell));
        self.resources.boulders.retain(|b| seen(b.cell));
        self.work.piles.items.retain(|p| seen(p.cell));
        self.wildlife.animals.retain(|a| seen((a.pos.0.max(0.0) as usize, a.pos.1.max(0.0) as usize)));
        self.predators.wolves.retain(|w| seen(w.cell()));
    }

    pub fn player_view(&self) -> Self {
        let mut view = self.clone();
        view.redact_unexplored();
        view
    }

    pub fn sync_player_view(&self, dst: &mut Self) {
        dst.clone_from(self);
        dst.redact_unexplored();
    }
}
