use crate::primitives::{BorderCondition, FaceControl, FaceDir, SurfaceMod};
use crate::strata::Strata;
use std::sync::Arc;

pub const G: f32 = 9.81;
const TILE: usize = 8;
const WET_EPS: f32 = 1.0e-6;

#[inline]
pub fn ice_load(liquid: f32, ice: f32) -> f32 {
    if liquid > WET_EPS {
        crate::climate::ICE_DENSITY_RATIO * ice
    } else {
        0.0
    }
}

#[inline]
pub fn pressure_head(bed: f32, liquid: f32, ice: f32) -> f32 {
    bed + (liquid + ice_load(liquid, ice))
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Waterfall {
    pub origin_x: usize,
    pub origin_y: usize,
    pub landing_x: usize,
    pub landing_y: usize,
    pub dir: FaceDir,
    pub crest_z: f32,
    pub landing_z: f32,
    pub drop_m: f32,
    pub throw_m: f32,
    pub discharge_m3_s: f32,
    pub impact_speed_m_s: f32,
    pub impact_power_w: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WaterMetrics {
    #[serde(skip)]
    pub advanced_s: f64,
    pub substeps: usize,
    pub active_cells: usize,
    pub waterfall_count: usize,
    pub max_depth: f32,
    pub max_speed: f32,
    pub max_dh_dt: f32,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Water {
    pub width: usize,
    pub height: usize,
    pub cell_m: f32,
    pub threads: usize,
    pub h: Vec<f32>,
    pub qx: Vec<f32>,
    pub qy: Vec<f32>,
    pub vx: Vec<f32>,
    pub vy: Vec<f32>,
    pub shear: Vec<f32>,
    pub plunge_power: Vec<f32>,
    pub whitewater: Vec<f32>,
    pub fx_ctrl: Arc<Vec<FaceControl>>,
    pub fy_ctrl: Arc<Vec<FaceControl>>,
    pub surface_mod: Vec<SurfaceMod>,
    pub border_west: Vec<BorderCondition>,
    pub border_east: Vec<BorderCondition>,
    pub border_north: Vec<BorderCondition>,
    pub border_south: Vec<BorderCondition>,
    pub q_west: Vec<f32>,
    pub q_east: Vec<f32>,
    pub q_north: Vec<f32>,
    pub q_south: Vec<f32>,
    pub waterfalls: Vec<Waterfall>,
    pub cum_inflow_m3: f64,
    pub cum_outflow_m3: f64,
    pub last_metrics: WaterMetrics,
    tile_cols: usize,
    tile_rows: usize,
    tile_has_ctrl: Vec<u8>,
    #[serde(skip)]
    pub(crate) scratch: crate::solver::SolverScratch,
}

impl Clone for Water {
    fn clone(&self) -> Self {
        Self {
            width: self.width,
            height: self.height,
            cell_m: self.cell_m,
            threads: self.threads,
            h: self.h.clone(),
            qx: self.qx.clone(),
            qy: self.qy.clone(),
            vx: self.vx.clone(),
            vy: self.vy.clone(),
            shear: self.shear.clone(),
            plunge_power: self.plunge_power.clone(),
            whitewater: self.whitewater.clone(),
            fx_ctrl: self.fx_ctrl.clone(),
            fy_ctrl: self.fy_ctrl.clone(),
            surface_mod: self.surface_mod.clone(),
            border_west: self.border_west.clone(),
            border_east: self.border_east.clone(),
            border_north: self.border_north.clone(),
            border_south: self.border_south.clone(),
            q_west: self.q_west.clone(),
            q_east: self.q_east.clone(),
            q_north: self.q_north.clone(),
            q_south: self.q_south.clone(),
            waterfalls: self.waterfalls.clone(),
            cum_inflow_m3: self.cum_inflow_m3,
            cum_outflow_m3: self.cum_outflow_m3,
            last_metrics: self.last_metrics,
            tile_cols: self.tile_cols,
            tile_rows: self.tile_rows,
            tile_has_ctrl: self.tile_has_ctrl.clone(),
            scratch: crate::solver::SolverScratch::default(),
        }
    }

    fn clone_from(&mut self, src: &Self) {
        self.width = src.width;
        self.height = src.height;
        self.cell_m = src.cell_m;
        self.threads = src.threads;
        self.h.clone_from(&src.h);
        self.qx.clone_from(&src.qx);
        self.qy.clone_from(&src.qy);
        self.vx.clone_from(&src.vx);
        self.vy.clone_from(&src.vy);
        self.shear.clone_from(&src.shear);
        self.plunge_power.clone_from(&src.plunge_power);
        self.whitewater.clone_from(&src.whitewater);
        self.fx_ctrl = src.fx_ctrl.clone();
        self.fy_ctrl = src.fy_ctrl.clone();
        self.surface_mod.clone_from(&src.surface_mod);
        self.border_west.clone_from(&src.border_west);
        self.border_east.clone_from(&src.border_east);
        self.border_north.clone_from(&src.border_north);
        self.border_south.clone_from(&src.border_south);
        self.q_west.clone_from(&src.q_west);
        self.q_east.clone_from(&src.q_east);
        self.q_north.clone_from(&src.q_north);
        self.q_south.clone_from(&src.q_south);
        self.waterfalls.clone_from(&src.waterfalls);
        self.cum_inflow_m3 = src.cum_inflow_m3;
        self.cum_outflow_m3 = src.cum_outflow_m3;
        self.last_metrics = src.last_metrics;
        self.tile_cols = src.tile_cols;
        self.tile_rows = src.tile_rows;
        self.tile_has_ctrl.clone_from(&src.tile_has_ctrl);
        self.scratch = crate::solver::SolverScratch::default();
    }
}

impl Water {
    pub fn new(width: usize, height: usize, cell_m: f32) -> Self {
        let n = width * height;
        let xm = width.saturating_sub(1);
        let ym = height.saturating_sub(1);
        let tile_cols = width.div_ceil(TILE);
        let tile_rows = height.div_ceil(TILE);
        let nt = tile_cols * tile_rows;
        Self {
            width,
            height,
            cell_m,
            threads: 1,
            h: vec![0.0; n],
            qx: vec![0.0; xm * height],
            qy: vec![0.0; width * ym],
            vx: vec![0.0; n],
            vy: vec![0.0; n],
            shear: vec![0.0; n],
            plunge_power: vec![0.0; n],
            whitewater: vec![0.0; n],
            fx_ctrl: Arc::new(vec![FaceControl::open(cell_m); xm * height]),
            fy_ctrl: Arc::new(vec![FaceControl::open(cell_m); width * ym]),
            surface_mod: vec![SurfaceMod::default(); n],
            border_west: vec![BorderCondition::Open; height],
            border_east: vec![BorderCondition::Open; height],
            border_north: vec![BorderCondition::Open; width],
            border_south: vec![BorderCondition::Open; width],
            q_west: vec![0.0; height],
            q_east: vec![0.0; height],
            q_north: vec![0.0; width],
            q_south: vec![0.0; width],
            waterfalls: Vec::new(),
            cum_inflow_m3: 0.0,
            cum_outflow_m3: 0.0,
            last_metrics: WaterMetrics::default(),
            tile_cols,
            tile_rows,
            tile_has_ctrl: vec![0; nt],
            scratch: crate::solver::SolverScratch::default(),
        }
    }

    pub fn set_face_control(&mut self, x: usize, y: usize, dir: FaceDir, ctrl: FaceControl) {
        let xm = self.width.saturating_sub(1);
        let mut mark_tile = None;
        match dir {
            FaceDir::East if x + 1 < self.width && y < self.height => {
                Arc::make_mut(&mut self.fx_ctrl)[y * xm + x] = ctrl;
                mark_tile = Some((x / TILE, y / TILE));
            }
            FaceDir::West if x > 0 && x < self.width && y < self.height => {
                Arc::make_mut(&mut self.fx_ctrl)[y * xm + (x - 1)] = ctrl;
                mark_tile = Some(((x - 1) / TILE, y / TILE));
            }
            FaceDir::South if x < self.width && y + 1 < self.height => {
                Arc::make_mut(&mut self.fy_ctrl)[y * self.width + x] = ctrl;
                mark_tile = Some((x / TILE, y / TILE));
            }
            FaceDir::North if x < self.width && y > 0 && y < self.height => {
                Arc::make_mut(&mut self.fy_ctrl)[(y - 1) * self.width + x] = ctrl;
                mark_tile = Some((x / TILE, (y - 1) / TILE));
            }
            _ => {}
        }
        if let Some((tx, ty)) = mark_tile {
            self.recompute_tile_ctrl(tx, ty);
        }
    }

    fn recompute_tile_ctrl(&mut self, tx: usize, ty: usize) {
        let w = self.width;
        let ht = self.height;
        if w < 2 || ht < 2 {
            return;
        }
        let xm = w - 1;
        let ym = ht - 1;
        let x0 = tx * TILE;
        let y0 = ty * TILE;
        let mut any = false;
        'x_loop: for y in y0..(y0 + TILE).min(ht) {
            let frow = y * xm;
            for x in x0..(x0 + TILE).min(xm) {
                if !self.fx_ctrl[frow + x].is_default() {
                    any = true;
                    break 'x_loop;
                }
            }
        }
        if !any {
            'y_loop: for y in y0..(y0 + TILE).min(ym) {
                let row = y * w;
                for x in x0..(x0 + TILE).min(w) {
                    if !self.fy_ctrl[row + x].is_default() {
                        any = true;
                        break 'y_loop;
                    }
                }
            }
        }
        self.tile_has_ctrl[ty * self.tile_cols + tx] = any as u8;
    }

    pub fn get_face_control(&self, x: usize, y: usize, dir: FaceDir) -> FaceControl {
        let xm = self.width.saturating_sub(1);
        match dir {
            FaceDir::East if x + 1 < self.width && y < self.height => self.fx_ctrl[y * xm + x],
            FaceDir::West if x > 0 && x < self.width && y < self.height => self.fx_ctrl[y * xm + (x - 1)],
            FaceDir::South if x < self.width && y + 1 < self.height => self.fy_ctrl[y * self.width + x],
            FaceDir::North if x < self.width && y > 0 && y < self.height => self.fy_ctrl[(y - 1) * self.width + x],
            _ => FaceControl::open(self.cell_m),
        }
    }

    pub fn set_all_borders(&mut self, cond: BorderCondition) {
        self.border_west.fill(cond);
        self.border_east.fill(cond);
        self.border_north.fill(cond);
        self.border_south.fill(cond);
    }

    pub fn set_border_closed(&mut self, x: usize, y: usize) {
        if x == 0 && y < self.height && matches!(self.border_west[y], BorderCondition::Open) {
            self.border_west[y] = BorderCondition::Closed;
        }
        if x + 1 == self.width && y < self.height && matches!(self.border_east[y], BorderCondition::Open) {
            self.border_east[y] = BorderCondition::Closed;
        }
        if y == 0 && x < self.width && matches!(self.border_north[x], BorderCondition::Open) {
            self.border_north[x] = BorderCondition::Closed;
        }
        if y + 1 == self.height && x < self.width && matches!(self.border_south[x], BorderCondition::Open) {
            self.border_south[x] = BorderCondition::Closed;
        }
    }

    pub fn set_border_inflow(&mut self, x: usize, y: usize, q_m3_s: f32) {
        let wall_r = 2usize;
        if x == 0 && y < self.height {
            for dy in y.saturating_sub(wall_r)..=(y + wall_r).min(self.height - 1) {
                if matches!(self.border_west[dy], BorderCondition::Open) {
                    self.border_west[dy] = BorderCondition::Closed;
                }
            }
            self.border_west[y] = BorderCondition::Inflow(q_m3_s);
        } else if x + 1 == self.width && y < self.height {
            for dy in y.saturating_sub(wall_r)..=(y + wall_r).min(self.height - 1) {
                if matches!(self.border_east[dy], BorderCondition::Open) {
                    self.border_east[dy] = BorderCondition::Closed;
                }
            }
            self.border_east[y] = BorderCondition::Inflow(q_m3_s);
        } else if y == 0 && x < self.width {
            for dx in x.saturating_sub(wall_r)..=(x + wall_r).min(self.width - 1) {
                if matches!(self.border_north[dx], BorderCondition::Open) {
                    self.border_north[dx] = BorderCondition::Closed;
                }
            }
            self.border_north[x] = BorderCondition::Inflow(q_m3_s);
        } else if y + 1 == self.height && x < self.width {
            for dx in x.saturating_sub(wall_r)..=(x + wall_r).min(self.width - 1) {
                if matches!(self.border_south[dx], BorderCondition::Open) {
                    self.border_south[dx] = BorderCondition::Closed;
                }
            }
            self.border_south[x] = BorderCondition::Inflow(q_m3_s);
        }
    }

    pub fn total_volume_m3(&self) -> f64 {
        let area = (self.cell_m as f64) * (self.cell_m as f64);
        let s: f64 = self.h.iter().map(|&v| v as f64).sum();
        s * area
    }

    pub fn border_slices(&self) -> [&[BorderCondition]; 4] {
        [&self.border_west, &self.border_east, &self.border_north, &self.border_south]
    }

    pub fn step(&mut self, strata: &Strata, ice_m: &[f32], inflow_scale: f32, dt_total: f64) -> WaterMetrics {
        if !dt_total.is_finite() || dt_total <= 0.0 || self.width < 2 || self.height < 2 {
            return WaterMetrics { advanced_s: 0.0, ..self.last_metrics };
        }
        let metrics = crate::solver::step(self, strata, ice_m, inflow_scale, dt_total);
        self.last_metrics = metrics;
        metrics
    }
}
