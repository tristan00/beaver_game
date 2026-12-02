pub use crate::tuning::fog::*;
use crate::water::Cell;

pub const EXPLORED: f32 = 0.5;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Fog {
    pub size: usize,
    pub seen: Vec<f32>,
    #[serde(skip)]
    sighted: std::collections::HashMap<u64, (Cell, u16)>,
    #[serde(skip)]
    lookouts: std::collections::HashMap<u64, u16>,
    #[serde(skip)]
    pub revision: u64,
    #[serde(skip)]
    pub disabled: bool,
}

crate::grid::clone_fields!(Fog { size, seen, sighted, lookouts, revision, disabled });

impl Fog {
    pub fn unseen(size: usize) -> Fog {
        Fog {
            size,
            seen: vec![0.0; size * size],
            sighted: Default::default(),
            lookouts: Default::default(),
            revision: 0,
            disabled: false,
        }
    }

    pub fn set_disabled(&mut self, disabled: bool) {
        if self.disabled != disabled {
            self.disabled = disabled;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub fn get(&self, c: Cell) -> f32 {
        if c.0 < self.size && c.1 < self.size {
            self.seen[c.1 * self.size + c.0]
        } else {
            0.0
        }
    }

    pub fn explored(&self, c: Cell) -> bool {
        if c.0 < self.size && c.1 < self.size {
            self.disabled || self.seen[c.1 * self.size + c.0] >= EXPLORED
        } else {
            false
        }
    }

    pub fn sight_key(&mut self, who: u64, cell: Cell, radius: f32) {
        let key = (cell, (radius * 10.0).round() as u16);
        if self.sighted.get(&who) == Some(&key) {
            return;
        }
        self.reveal((cell.0 as f32 + 0.5, cell.1 as f32 + 0.5), radius);
        self.sighted.insert(who, key);
    }

    pub fn sight_lookout_key(&mut self, id: u64, centre: (f32, f32), radius: f32) {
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

    pub fn reveal_all(&mut self) {
        self.seen.fill(1.0);
        self.revision = self.revision.wrapping_add(1);
    }
}
