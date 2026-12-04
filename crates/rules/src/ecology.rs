use crate::buildings::WET_DEPTH;
use crate::fields::{Fields, Species};
use crate::plants::{Habitat, Plant};
use crate::resources::WET_MOISTURE;
use crate::water::{Cell, Water};
use crate::wetland::{SHALLOW, STILL_VELOCITY, UPLAND_MOISTURE, WATER_PLANT_DEEP};
use crate::{Grid, SimState};

#[derive(Clone, Copy)]
pub struct HabitatMap<'a> {
    water: &'a Water,
    shade: &'a Grid<f32>,
}

impl<'a> HabitatMap<'a> {
    pub fn new(water: &'a Water, shade: &'a Grid<f32>) -> Self {
        Self { water, shade }
    }

    pub fn of(sim: &'a SimState) -> Self {
        Self::new(&sim.water, &sim.forestry.vegetation)
    }

    pub fn climate_growth(self, time: f64) -> f32 {
        self.water.sky.vegetation_growth(time)
    }

    pub fn depth(self, (x, y): Cell) -> f32 {
        self.water.depth.get(x, y).copied().unwrap_or(0.0)
    }

    fn index(self, (x, y): Cell) -> Option<usize> {
        let env = &self.water.env;
        (x < env.width && y < env.height).then(|| y * env.width + x)
    }

    pub fn moisture(self, c: Cell) -> f32 {
        if self.depth(c) > crate::tuning::ecology::FLOOD_DEPTH {
            1.0
        } else {
            self.index(c).map_or(0.0, |i| self.water.env.groundwater.moisture[i])
        }
    }

    pub fn fertility(self, c: Cell) -> f32 {
        self.index(c).map_or(0.5, |i| self.water.env.strata.surface_fertility(i))
    }

    pub fn is_shore(self, c: Cell) -> bool {
        let here = self.depth(c);
        here <= SHALLOW && self.water.depth.in_bounds(c.0, c.1)
            && !self.water.has_dam(c.0, c.1)
            && (here >= WET_DEPTH
                || [(c.0.wrapping_sub(1), c.1), (c.0 + 1, c.1), (c.0, c.1.wrapping_sub(1)), (c.0, c.1 + 1)]
                    .into_iter().any(|neighbor| self.depth(neighbor) >= WET_DEPTH))
    }

    fn slow(self, c: Cell, tolerance: f32) -> bool {
        let (vx, vy) = self.water.velocity.get(c.0, c.1).copied().unwrap_or_default();
        vx.hypot(vy) < STILL_VELOCITY * tolerance
    }

    pub fn still_water(self, c: Cell) -> bool {
        (WET_DEPTH..=WATER_PLANT_DEEP).contains(&self.depth(c))
            && !self.water.has_dam(c.0, c.1) && self.slow(c, 1.0)
    }

    pub fn plant_suits(self, p: Plant, c: Cell) -> bool {
        let spec = p.spec();
        let depth = self.depth(c);
        if !self.water.depth.in_bounds(c.0, c.1) || self.water.has_dam(c.0, c.1) {
            return false;
        }
        let shade = self.shade.get(c.0, c.1).copied().unwrap_or(0.0);
        match spec.habitat {
            Habitat::Water => (spec.min_depth.max(WET_DEPTH)..=spec.max_depth).contains(&depth) && self.slow(c, p.row().flow),
            Habitat::Shore => self.is_shore(c) && depth <= spec.max_depth && shade <= 0.25,
            Habitat::Meadow => {
                let m = self.moisture(c);
                depth < WET_DEPTH && shade <= 0.15
                    && (m >= WET_MOISTURE || self.is_shore(c) || (m >= UPLAND_MOISTURE && self.fertility(c) >= 0.62))
            }
            Habitat::Upland => depth < WET_DEPTH && shade <= 0.15
                && (UPLAND_MOISTURE..WET_MOISTURE).contains(&self.moisture(c)) && !self.is_shore(c),
        }
    }

    pub fn suits(self, species: Species, c: Cell) -> bool {
        match species {
            Species::Plant(p) => self.plant_suits(p, c),
            Species::Tree(t) => self.water.depth.in_bounds(c.0, c.1)
                && !self.water.has_dam(c.0, c.1) && self.depth(c) <= t.spec().max_depth,
        }
    }

    pub fn soil_growth(self, c: Cell, aquatic: bool) -> f32 {
        let moisture = if aquatic { 1.0 } else { crate::forestry::growth_for_moisture(self.moisture(c)) };
        moisture * crate::forestry::fertility_mul(self.fertility(c))
    }

    pub fn base_growth(self, species: Species, c: Cell) -> Option<f32> {
        self.suits(species, c).then(|| self.soil_growth(c, species.aquatic()))
    }

    pub fn growth(self, fields: &Fields, species: Species, c: Cell) -> Option<f32> {
        self.base_growth(species, c).map(|base| base * fields.cultivation(c, species))
    }
}
