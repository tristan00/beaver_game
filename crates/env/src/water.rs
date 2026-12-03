use crate::primitives::{BorderCondition, FaceControl, FaceDir, SurfaceMod};
use crate::strata::Strata;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

struct SpinBarrier {
    n: usize,
    count: AtomicUsize,
    epoch: AtomicUsize,
    poisoned: AtomicBool,
}

impl SpinBarrier {
    fn new(n: usize) -> Self {
        Self {
            n,
            count: AtomicUsize::new(0),
            epoch: AtomicUsize::new(0),
            poisoned: AtomicBool::new(false),
        }
    }

    #[inline]
    fn poison(&self) {
        self.poisoned.store(true, Ordering::Release);
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }

    #[inline]
    fn wait(&self) -> bool {
        if self.poisoned.load(Ordering::Acquire) {
            return false;
        }
        let g = self.epoch.load(Ordering::Acquire);
        if self.count.fetch_add(1, Ordering::AcqRel) + 1 == self.n {
            self.count.store(0, Ordering::Relaxed);
            self.epoch.store(g.wrapping_add(1), Ordering::Release);
        } else {
            let mut spins = 0u32;
            while self.epoch.load(Ordering::Acquire) == g {
                if self.poisoned.load(Ordering::Acquire) {
                    return false;
                }
                if spins < 2048 {
                    std::hint::spin_loop();
                    spins += 1;
                } else {
                    std::thread::yield_now();
                }
            }
        }
        !self.poisoned.load(Ordering::Acquire)
    }
}

struct PoisonGuard<'a>(&'a SpinBarrier);
impl Drop for PoisonGuard<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.poison();
        }
    }
}

struct SyncMutPtr<T>(*mut T);
impl<T> Clone for SyncMutPtr<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for SyncMutPtr<T> {}
unsafe impl<T> Send for SyncMutPtr<T> {}
unsafe impl<T> Sync for SyncMutPtr<T> {}

impl<T> SyncMutPtr<T> {
    #[inline]
    fn as_ptr(self) -> *mut T {
        self.0
    }
    #[inline]
    unsafe fn write(self, idx: usize, val: T) {
        unsafe { *self.0.add(idx) = val; }
    }
    #[inline]
    unsafe fn read(self, idx: usize) -> T
    where
        T: Copy,
    {
        unsafe { *self.0.add(idx) }
    }
}

pub const G: f32 = 9.81;
const G_SQRT: f32 = 3.13209195;
const TILE: usize = 8;
const MAX_THROW_CELLS: usize = 16;
const WET_EPS: f32 = 1.0e-6;
const WEIR_CD: f32 = 0.544;
const WF_CREST_MIN: f32 = 0.004;
const THETA: f32 = 0.88;
const ONE_M_THETA: f32 = 0.12;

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
    pub substeps: usize,
    pub active_cells: usize,
    pub waterfall_count: usize,
    pub max_depth: f32,
    pub max_speed: f32,
    pub max_dh_dt: f32,
}

#[derive(Clone, Debug)]
struct NappeTransfer {
    u: usize,
    l: usize,
    dir: FaceDir,
    crest_z: f32,
    landing_z: f32,
    drop_m: f32,
    throw_m: f32,
    q: f32,
    impact_speed: f32,
    impact_power: f32,
}

#[derive(Clone, Copy)]
struct FluxCtx<'a> {
    w: usize,
    ht: usize,
    xm: usize,
    ym: usize,
    tc: usize,
    dx: f32,
    g_dt: f32,
    g_dt_inv_dx: f32,
    fall_min: f32,
    z: &'a [f32],
    h: &'a [f32],
    n_sq: &'a [f32],
    fx_ctrl: &'a [FaceControl],
    fy_ctrl: &'a [FaceControl],
    tile_has_ctrl: &'a [u8],
    qx_prev: &'a [f32],
    qy_prev: &'a [f32],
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
    #[serde(skip)]
    tile_act: Vec<u8>,
    #[serde(skip)]
    tile_list: Vec<usize>,
    #[serde(skip)]
    tile_next_list: Vec<usize>,
    tile_has_ctrl: Vec<u8>,
    #[serde(skip)]
    qx_prev: Vec<f32>,
    #[serde(skip)]
    qy_prev: Vec<f32>,
    #[serde(skip)]
    n_sq_eff: Vec<f32>,
    #[serde(skip)]
    out_sum: Vec<f32>,
    #[serde(skip)]
    cell_scale: Vec<f32>,
    #[serde(skip)]
    nappes: Vec<NappeTransfer>,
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
            tile_act: Vec::new(),
            tile_list: Vec::new(),
            tile_next_list: Vec::new(),
            tile_has_ctrl: self.tile_has_ctrl.clone(),
            qx_prev: Vec::new(),
            qy_prev: Vec::new(),
            n_sq_eff: Vec::new(),
            out_sum: Vec::new(),
            cell_scale: Vec::new(),
            nappes: Vec::new(),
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
            tile_act: vec![0; nt],
            tile_list: Vec::with_capacity(nt),
            tile_next_list: Vec::with_capacity(nt),
            tile_has_ctrl: vec![0; nt],
            qx_prev: vec![0.0; xm * height],
            qy_prev: vec![0.0; width * ym],
            n_sq_eff: vec![0.001; n],
            out_sum: vec![0.0; n],
            cell_scale: vec![1.0; n],
            nappes: Vec::new(),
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
        let x1_x = (x0 + TILE).min(xm);
        let y1 = (y0 + TILE).min(ht);
        let mut any = false;
        'x_loop: for y in y0..y1 {
            let frow = y * xm;
            for x in x0..x1_x {
                if !self.fx_ctrl[frow + x].is_default() {
                    any = true;
                    break 'x_loop;
                }
            }
        }
        if !any {
            let x1 = (x0 + TILE).min(w);
            let y1_y = (y0 + TILE).min(ym);
            'y_loop: for y in y0..y1_y {
                let row = y * w;
                for x in x0..x1 {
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

    #[inline]
    fn fall_threshold(&self) -> f32 {
        (0.80 * self.cell_m).max(0.40)
    }

    fn ensure_scratch(&mut self) {
        let w = self.width;
        let ht = self.height;
        let n = w * ht;
        if self.n_sq_eff.len() != n {
            let xm = w.saturating_sub(1);
            let ym = ht.saturating_sub(1);
            let nt = self.tile_cols * self.tile_rows;
            self.tile_act.resize(nt, 0);
            self.tile_list.reserve(nt);
            self.tile_next_list.reserve(nt);
            self.qx_prev.resize(xm * ht, 0.0);
            self.qy_prev.resize(w * ym, 0.0);
            self.n_sq_eff.resize(n, 0.001);
            self.out_sum.resize(n, 0.0);
            self.cell_scale.resize(n, 1.0);
        }
    }

    #[inline]
    fn eff_manning(&self, strata: &Strata, ice_m: &[f32], i: usize) -> f32 {
        let base = strata.bed_manning(i) + self.surface_mod[i].extra_manning;
        let ice = ice_m[i];
        if ice > 0.01 {
            base * (1.0 + 0.35 * (ice / 0.15).min(1.0))
        } else {
            base
        }
    }

    pub fn step(&mut self, strata: &Strata, ice_m: &[f32], inflow_scale: f32, dt_total: f64) -> WaterMetrics {
        if dt_total <= 0.0 || self.width < 2 || self.height < 2 {
            return self.last_metrics;
        }
        self.ensure_scratch();
        let n = self.width * self.height;
        for i in 0..n {
            let nm = self.eff_manning(strata, ice_m, i);
            self.n_sq_eff[i] = nm * nm;
        }
        if self.threads > 1 && self.tile_rows >= 4 {
            self.step_parallel(strata, inflow_scale, dt_total)
        } else {
            self.step_serial(strata, inflow_scale, dt_total)
        }
    }

    #[inline]
    fn activate_tile_halo(&mut self, tx: usize, ty: usize) {
        let y0 = ty.saturating_sub(1);
        let y1 = (ty + 1).min(self.tile_rows - 1);
        let x0 = tx.saturating_sub(1);
        let x1 = (tx + 1).min(self.tile_cols - 1);
        for ny in y0..=y1 {
            let row = ny * self.tile_cols;
            for nx in x0..=x1 {
                let tid = row + nx;
                if self.tile_act[tid] == 0 {
                    self.tile_act[tid] = 1;
                    self.tile_list.push(tid);
                }
            }
        }
    }

    fn seed_active_tiles_full(&mut self) -> f32 {
        let w = self.width;
        let ht = self.height;
        let xm = w - 1;
        let ym = ht - 1;
        let tc = self.tile_cols;
        let tr = self.tile_rows;
        let prev = std::mem::take(&mut self.tile_list);
        self.tile_act.fill(0);
        let mut max_h = 0.0f32;
        for ty in 0..tr {
            let y0 = ty * TILE;
            let y1 = (y0 + TILE).min(ht);
            for tx in 0..tc {
                let x0 = tx * TILE;
                let x1 = (x0 + TILE).min(w);
                let mut wet = false;
                for y in y0..y1 {
                    let row = y * w;
                    for x in x0..x1 {
                        let hv = self.h[row + x];
                        if hv > WET_EPS {
                            wet = true;
                            if hv > max_h {
                                max_h = hv;
                            }
                        }
                    }
                }
                if wet {
                    self.activate_tile_halo(tx, ty);
                }
            }
        }
        self.activate_border_source_tiles();
        for &tid in &prev {
            if self.tile_act[tid] == 0 {
                zero_tile_q_slices(
                    tid,
                    tc,
                    w,
                    ht,
                    xm,
                    ym,
                    &mut self.qx,
                    &mut self.qx_prev,
                    &mut self.qy,
                    &mut self.qy_prev,
                );
            }
        }
        max_h
    }

    fn activate_border_source_tiles(&mut self) {
        let w = self.width;
        let ht = self.height;
        for y in 0..ht {
            if matches!(self.border_west[y], BorderCondition::Inflow(_) | BorderCondition::FixedStage(_)) {
                self.activate_tile_halo(0, y / TILE);
            }
            if matches!(self.border_east[y], BorderCondition::Inflow(_) | BorderCondition::FixedStage(_)) {
                self.activate_tile_halo((w - 1) / TILE, y / TILE);
            }
        }
        for x in 0..w {
            if matches!(self.border_north[x], BorderCondition::Inflow(_) | BorderCondition::FixedStage(_)) {
                self.activate_tile_halo(x / TILE, 0);
            }
            if matches!(self.border_south[x], BorderCondition::Inflow(_) | BorderCondition::FixedStage(_)) {
                self.activate_tile_halo(x / TILE, (ht - 1) / TILE);
            }
        }
    }

    fn step_serial(&mut self, strata: &Strata, inflow_scale: f32, dt_total: f64) -> WaterMetrics {
        let w = self.width;
        let ht = self.height;
        let xm = w - 1;
        let ym = ht - 1;
        let dx = self.cell_m;
        let inv_dx = 1.0 / dx;
        let area = dx * dx;
        let z = &strata.z;
        let fall_min = self.fall_threshold();
        let tc = self.tile_cols;

        let mut max_h = self.seed_active_tiles_full();
        let mut rem = dt_total;
        let mut substeps = 0usize;
        let mut max_dh_dt = 0.0f32;
        let max_substeps = 200_000usize;
        let mut landed_tiles: Vec<(usize, usize)> = Vec::with_capacity(64);
        let mut prev_tiles: Vec<usize> = Vec::with_capacity(self.tile_list.len());

        while rem > 1.0e-9 && substeps < max_substeps {
            let c_wave = (G * max_h.max(0.05)).sqrt();
            let dt_cfl = (0.45 * dx / c_wave).clamp(0.005, 1.5) as f64;
            let dt64 = rem.min(dt_cfl);
            let dt = dt64 as f32;
            rem -= dt64;
            substeps += 1;
            let is_last = rem <= 1.0e-9 || substeps >= max_substeps;

            std::mem::swap(&mut self.qx, &mut self.qx_prev);
            std::mem::swap(&mut self.qy, &mut self.qy_prev);

            self.nappes.clear();
            let g_dt = G * dt;
            let ctx = FluxCtx {
                w,
                ht,
                xm,
                ym,
                tc,
                dx,
                g_dt,
                g_dt_inv_dx: g_dt * inv_dx,
                fall_min,
                z,
                h: &self.h,
                n_sq: &self.n_sq_eff,
                fx_ctrl: &self.fx_ctrl,
                fy_ctrl: &self.fy_ctrl,
                tile_has_ctrl: &self.tile_has_ctrl,
                qx_prev: &self.qx_prev,
                qy_prev: &self.qy_prev,
            };

            let qx_p = SyncMutPtr(self.qx.as_mut_ptr());
            let qy_p = SyncMutPtr(self.qy.as_mut_ptr());
            for &tid in &self.tile_list {
                compute_tile_fluxes(&ctx, tid, qx_p, qy_p, &mut self.nappes);
            }

            compute_border_fluxes(
                w,
                ht,
                dx,
                inflow_scale,
                z,
                &self.h,
                &self.border_west,
                &self.border_east,
                &self.border_north,
                &self.border_south,
                &mut self.q_west,
                &mut self.q_east,
                &mut self.q_north,
                &mut self.q_south,
            );

            for np in &self.nappes {
                self.out_sum[np.u] += np.q;
            }

            let inv_dt_area = 0.95 * area / dt;
            let scale_p = SyncMutPtr(self.cell_scale.as_mut_ptr());
            let mut any_clamped = false;
            for &tid in &self.tile_list {
                if compute_tile_scale(
                    w,
                    ht,
                    xm,
                    ym,
                    tc,
                    tid,
                    inv_dt_area,
                    &self.h,
                    &self.qx,
                    &self.qy,
                    &self.q_west,
                    &self.q_east,
                    &self.q_north,
                    &self.q_south,
                    &self.out_sum,
                    scale_p,
                ) {
                    any_clamped = true;
                }
            }
            for np in &self.nappes {
                self.out_sum[np.u] = 0.0;
            }

            if any_clamped {
                for &tid in &self.tile_list {
                    clamp_tile_fluxes(w, ht, xm, ym, tc, tid, &self.cell_scale, qx_p, qy_p);
                }
            }

            let dt_over_area = dt / area;
            let inv_area = 1.0 / area;
            max_h = 0.0;
            if is_last {
                max_dh_dt = 0.0;
            }
            self.tile_next_list.clear();
            let h_p = SyncMutPtr(self.h.as_mut_ptr());
            for &tid in &self.tile_list {
                let (wet, tmh, tdh) = update_tile_h(
                    w,
                    ht,
                    xm,
                    ym,
                    tc,
                    tid,
                    dt_over_area,
                    inv_area,
                    is_last,
                    &self.qx,
                    &self.qy,
                    h_p,
                );
                if wet {
                    self.tile_next_list.push(tid);
                }
                if tmh > max_h {
                    max_h = tmh;
                }
                if tdh > max_dh_dt {
                    max_dh_dt = tdh;
                }
            }

            landed_tiles.clear();
            for nappe in &mut self.nappes {
                let qs = if any_clamped { nappe.q * self.cell_scale[nappe.u] } else { nappe.q };
                nappe.q = qs;
                nappe.impact_power = 1000.0 * G * qs * nappe.drop_m;
                let dh = qs * dt_over_area;
                self.h[nappe.u] = (self.h[nappe.u] - dh).max(0.0);
                self.h[nappe.l] += dh;
                if self.h[nappe.l] > max_h {
                    max_h = self.h[nappe.l];
                }
                landed_tiles.push(((nappe.l % w) / TILE, (nappe.l / w) / TILE));
            }

            apply_border_fluxes(
                w,
                ht,
                any_clamped,
                dt_over_area,
                dt64,
                &self.q_west,
                &self.q_east,
                &self.q_north,
                &self.q_south,
                &self.cell_scale,
                &mut self.h,
                &mut max_h,
                &mut self.cum_inflow_m3,
                &mut self.cum_outflow_m3,
            );

            if (substeps & 15) == 0 {
                prev_tiles.clear();
                prev_tiles.extend_from_slice(&self.tile_list);
                for &tid in &self.tile_list {
                    self.tile_act[tid] = 0;
                }
                self.tile_list.clear();
                for idx_t in 0..self.tile_next_list.len() {
                    let tid = self.tile_next_list[idx_t];
                    self.activate_tile_halo(tid % tc, tid / tc);
                }
                for &(ltx, lty) in &landed_tiles {
                    self.activate_tile_halo(ltx, lty);
                }
                self.activate_border_source_tiles();
                for &tid in &prev_tiles {
                    if self.tile_act[tid] == 0 {
                        zero_tile_q_slices(
                            tid,
                            tc,
                            w,
                            ht,
                            xm,
                            ym,
                            &mut self.qx,
                            &mut self.qx_prev,
                            &mut self.qy,
                            &mut self.qy_prev,
                        );
                    }
                }
            } else {
                for idx_t in 0..self.tile_next_list.len() {
                    let tid = self.tile_next_list[idx_t];
                    self.activate_tile_halo(tid % tc, tid / tc);
                }
                for &(ltx, lty) in &landed_tiles {
                    self.activate_tile_halo(ltx, lty);
                }
            }
        }

        let active_cells = self.tile_list.len() * TILE * TILE;
        let metrics = self.finalize_diagnostics(strata, substeps, active_cells, max_dh_dt);
        self.last_metrics = metrics;
        metrics
    }

    fn step_parallel(&mut self, strata: &Strata, inflow_scale: f32, dt_total: f64) -> WaterMetrics {
        let w = self.width;
        let ht = self.height;
        let xm = w - 1;
        let ym = ht - 1;
        let dx = self.cell_m;
        let inv_dx = 1.0 / dx;
        let area = dx * dx;
        let inv_area = 1.0 / area;
        let z = &strata.z;
        let fall_min = self.fall_threshold();
        let tc = self.tile_cols;
        let tr = self.tile_rows;
        let n_threads = self.threads.min(tr).max(1);

        let initial_max_h = self.seed_active_tiles_full();
        let mut row_buckets: Vec<Vec<usize>> = vec![Vec::new(); tr];
        let mut prev_tiles: Vec<usize> = Vec::with_capacity(self.tile_list.len());
        let mut max_h_shared = initial_max_h;
        let mut rem_shared = dt_total;
        let mut dt_shared = 0.0f32;
        let mut dt64_shared = 0.0f64;
        let mut substeps_shared = 0usize;
        let mut is_last_shared = false;
        let mut max_dh_dt_shared = 0.0f32;
        let done_flag = AtomicBool::new(false);
        let any_clamped_flag = AtomicBool::new(false);
        let any_nappe_flag = AtomicBool::new(false);
        let buf_flip_flag = AtomicBool::new(false);
        let active_tiles_final = AtomicUsize::new(0);

        let barrier = SpinBarrier::new(n_threads);
        let h_ptr = SyncMutPtr(self.h.as_mut_ptr());
        let qx_a_ptr = SyncMutPtr(self.qx.as_mut_ptr());
        let qy_a_ptr = SyncMutPtr(self.qy.as_mut_ptr());
        let qx_b_ptr = SyncMutPtr(self.qx_prev.as_mut_ptr());
        let qy_b_ptr = SyncMutPtr(self.qy_prev.as_mut_ptr());
        let scale_ptr = SyncMutPtr(self.cell_scale.as_mut_ptr());
        let out_ptr = SyncMutPtr(self.out_sum.as_mut_ptr());
        let qw_ptr = SyncMutPtr(self.q_west.as_mut_ptr());
        let qe_ptr = SyncMutPtr(self.q_east.as_mut_ptr());
        let qn_ptr = SyncMutPtr(self.q_north.as_mut_ptr());
        let qs_ptr = SyncMutPtr(self.q_south.as_mut_ptr());

        let n_sq = &self.n_sq_eff;
        let fx_ctrl = &self.fx_ctrl;
        let fy_ctrl = &self.fy_ctrl;
        let tile_has_ctrl = &self.tile_has_ctrl;
        let b_west = &self.border_west;
        let b_east = &self.border_east;
        let b_north = &self.border_north;
        let b_south = &self.border_south;

        let mut thread_nappes: Vec<Vec<NappeTransfer>> = vec![Vec::new(); n_threads];
        let mut thread_wet: Vec<Vec<usize>> = vec![Vec::new(); n_threads];
        let mut thread_max_h: Vec<f32> = vec![0.0; n_threads];
        let mut thread_max_dh: Vec<f32> = vec![0.0; n_threads];
        let mut thread_tile_ranges: Vec<Vec<usize>> = vec![Vec::new(); n_threads];

        let assign_ranges = |tl: &[usize], rb: &mut [Vec<usize>], ranges: &mut [Vec<usize>]| {
            for b in rb.iter_mut() {
                b.clear();
            }
            for &tid in tl {
                rb[tid / tc].push(tid);
            }
            let per = tl.len().div_ceil(n_threads).max(1);
            for r in ranges.iter_mut() {
                r.clear();
            }
            let mut cur_w = 0usize;
            let mut acc = 0usize;
            for ty in 0..tr {
                if rb[ty].is_empty() {
                    continue;
                }
                if acc >= per && cur_w + 1 < n_threads {
                    cur_w += 1;
                    acc = 0;
                }
                ranges[cur_w].extend_from_slice(&rb[ty]);
                acc += rb[ty].len();
            }
        };
        assign_ranges(&self.tile_list, &mut row_buckets, &mut thread_tile_ranges);
        let max_substeps = 200_000usize;
        if rem_shared <= 1.0e-9 {
            done_flag.store(true, Ordering::Relaxed);
            active_tiles_final.store(self.tile_list.len(), Ordering::Relaxed);
        } else {
            let c_wave = (G * max_h_shared.max(0.05)).sqrt();
            let dt_cfl = (0.45 * dx / c_wave).clamp(0.005, 1.5) as f64;
            let dt64 = rem_shared.min(dt_cfl);
            dt64_shared = dt64;
            dt_shared = dt64 as f32;
            rem_shared -= dt64;
            substeps_shared = 1;
            is_last_shared = rem_shared <= 1.0e-9 || substeps_shared >= max_substeps;
        }

        let t_nappes_ptr = SyncMutPtr(thread_nappes.as_mut_ptr());
        let t_wet_ptr = SyncMutPtr(thread_wet.as_mut_ptr());
        let t_max_h_ptr = SyncMutPtr(thread_max_h.as_mut_ptr());
        let t_max_dh_ptr = SyncMutPtr(thread_max_dh.as_mut_ptr());
        let t_ranges_ptr = SyncMutPtr(thread_tile_ranges.as_mut_ptr());
        let max_h_ptr = SyncMutPtr(&mut max_h_shared as *mut f32);
        let max_dh_ptr = SyncMutPtr(&mut max_dh_dt_shared as *mut f32);
        let rem_ptr = SyncMutPtr(&mut rem_shared as *mut f64);
        let dt_ptr = SyncMutPtr(&mut dt_shared as *mut f32);
        let dt64_ptr = SyncMutPtr(&mut dt64_shared as *mut f64);
        let sub_ptr = SyncMutPtr(&mut substeps_shared as *mut usize);
        let last_ptr = SyncMutPtr(&mut is_last_shared as *mut bool);
        let tile_act_ptr = SyncMutPtr(self.tile_act.as_mut_ptr());
        let tile_list_ptr = SyncMutPtr(&mut self.tile_list as *mut Vec<usize>);
        let prev_tiles_ptr = SyncMutPtr(&mut prev_tiles as *mut Vec<usize>);
        let nappes_main_ptr = SyncMutPtr(&mut self.nappes as *mut Vec<NappeTransfer>);
        let cum_in_ptr = SyncMutPtr(&mut self.cum_inflow_m3 as *mut f64);
        let cum_out_ptr = SyncMutPtr(&mut self.cum_outflow_m3 as *mut f64);
        let row_buckets_ptr = SyncMutPtr(&mut row_buckets as *mut Vec<Vec<usize>>);

        std::thread::scope(|s| {
            let run_worker = |worker_id: usize| {
                let barrier = &barrier;
                let done_flag = &done_flag;
                let any_clamped_flag = &any_clamped_flag;
                let any_nappe_flag = &any_nappe_flag;
                let buf_flip_flag = &buf_flip_flag;
                let active_tiles_final = &active_tiles_final;
                let _guard = PoisonGuard(barrier);
                    while !done_flag.load(Ordering::Acquire) {
                        let dt = unsafe { dt_ptr.read(0) };
                        let is_last = unsafe { last_ptr.read(0) };
                        let g_dt = G * dt;
                        let flip = buf_flip_flag.load(Ordering::Acquire);
                        let (qx_prev_ptr, qx_ptr, qy_prev_ptr, qy_ptr) = if !flip {
                            (qx_a_ptr, qx_b_ptr, qy_a_ptr, qy_b_ptr)
                        } else {
                            (qx_b_ptr, qx_a_ptr, qy_b_ptr, qy_a_ptr)
                        };

                        {
                            let my_tiles = unsafe { &*t_ranges_ptr.as_ptr().add(worker_id) };
                            let my_nappes = unsafe { &mut *t_nappes_ptr.as_ptr().add(worker_id) };
                            my_nappes.clear();
                            let h_ro = unsafe { std::slice::from_raw_parts(h_ptr.as_ptr() as *const f32, w * ht) };
                            let qxp_ro = unsafe { std::slice::from_raw_parts(qx_prev_ptr.as_ptr() as *const f32, xm * ht) };
                            let qyp_ro = unsafe { std::slice::from_raw_parts(qy_prev_ptr.as_ptr() as *const f32, w * ym) };
                            let ctx = FluxCtx {
                                w,
                                ht,
                                xm,
                                ym,
                                tc,
                                dx,
                                g_dt,
                                g_dt_inv_dx: g_dt * inv_dx,
                                fall_min,
                                z,
                                h: h_ro,
                                n_sq,
                                fx_ctrl,
                                fy_ctrl,
                                tile_has_ctrl,
                                qx_prev: qxp_ro,
                                qy_prev: qyp_ro,
                            };
                            for &tid in my_tiles {
                                compute_tile_fluxes(&ctx, tid, qx_ptr, qy_ptr, my_nappes);
                            }
                            if !my_nappes.is_empty() {
                                any_nappe_flag.store(true, Ordering::Relaxed);
                            }
                            if worker_id == 0 {
                                let qw_m = unsafe { std::slice::from_raw_parts_mut(qw_ptr.as_ptr(), ht) };
                                let qe_m = unsafe { std::slice::from_raw_parts_mut(qe_ptr.as_ptr(), ht) };
                                let qn_m = unsafe { std::slice::from_raw_parts_mut(qn_ptr.as_ptr(), w) };
                                let qs_m = unsafe { std::slice::from_raw_parts_mut(qs_ptr.as_ptr(), w) };
                                compute_border_fluxes(
                                    w, ht, dx, inflow_scale, z, h_ro, b_west, b_east, b_north, b_south, qw_m, qe_m, qn_m, qs_m,
                                );
                            }
                        }
                        if !barrier.wait() {
                            return;
                        }

                        if any_nappe_flag.load(Ordering::Acquire) {
                            if worker_id == 0 {
                                unsafe {
                                    let nm = &mut *nappes_main_ptr.as_ptr();
                                    nm.clear();
                                    for wid in 0..n_threads {
                                        for np in &*t_nappes_ptr.as_ptr().add(wid) {
                                            let cur = out_ptr.read(np.u);
                                            out_ptr.write(np.u, cur + np.q);
                                            nm.push(np.clone());
                                        }
                                    }
                                }
                            }
                            if !barrier.wait() {
                                return;
                            }
                        } else if worker_id == 0 {
                            unsafe { (*nappes_main_ptr.as_ptr()).clear(); }
                        }

                        {
                            let my_tiles = unsafe { &*t_ranges_ptr.as_ptr().add(worker_id) };
                            let inv_dt_area = 0.95 * area / dt;
                            let h_ro = unsafe { std::slice::from_raw_parts(h_ptr.as_ptr() as *const f32, w * ht) };
                            let qx_ro = unsafe { std::slice::from_raw_parts(qx_ptr.as_ptr() as *const f32, xm * ht) };
                            let qy_ro = unsafe { std::slice::from_raw_parts(qy_ptr.as_ptr() as *const f32, w * ym) };
                            let qw_ro = unsafe { std::slice::from_raw_parts(qw_ptr.as_ptr() as *const f32, ht) };
                            let qe_ro = unsafe { std::slice::from_raw_parts(qe_ptr.as_ptr() as *const f32, ht) };
                            let qn_ro = unsafe { std::slice::from_raw_parts(qn_ptr.as_ptr() as *const f32, w) };
                            let qs_ro = unsafe { std::slice::from_raw_parts(qs_ptr.as_ptr() as *const f32, w) };
                            let out_ro = unsafe { std::slice::from_raw_parts(out_ptr.as_ptr() as *const f32, w * ht) };
                            let mut local_clamped = false;
                            for &tid in my_tiles {
                                if compute_tile_scale(
                                    w, ht, xm, ym, tc, tid, inv_dt_area, h_ro, qx_ro, qy_ro, qw_ro, qe_ro, qn_ro, qs_ro, out_ro, scale_ptr,
                                ) {
                                    local_clamped = true;
                                }
                            }
                            if local_clamped {
                                any_clamped_flag.store(true, Ordering::Relaxed);
                            }
                        }
                        if !barrier.wait() {
                            return;
                        }

                        let any_clamped = any_clamped_flag.load(Ordering::Acquire);
                        if any_clamped {
                            {
                                let my_tiles = unsafe { &*t_ranges_ptr.as_ptr().add(worker_id) };
                                let scale_ro = unsafe { std::slice::from_raw_parts(scale_ptr.as_ptr() as *const f32, w * ht) };
                                for &tid in my_tiles {
                                    clamp_tile_fluxes(w, ht, xm, ym, tc, tid, scale_ro, qx_ptr, qy_ptr);
                                }
                            }
                            if !barrier.wait() {
                                return;
                            }
                        }

                        let dt_over_area = dt / area;
                        {
                            let my_tiles = unsafe { &*t_ranges_ptr.as_ptr().add(worker_id) };
                            let my_wet = unsafe { &mut *t_wet_ptr.as_ptr().add(worker_id) };
                            my_wet.clear();
                            let qx_ro = unsafe { std::slice::from_raw_parts(qx_ptr.as_ptr() as *const f32, xm * ht) };
                            let qy_ro = unsafe { std::slice::from_raw_parts(qy_ptr.as_ptr() as *const f32, w * ym) };
                            let mut my_max_h = 0.0f32;
                            let mut my_max_dh = 0.0f32;
                            for &tid in my_tiles {
                                let (wet, tmh, tdh) = update_tile_h(
                                    w, ht, xm, ym, tc, tid, dt_over_area, inv_area, is_last, qx_ro, qy_ro, h_ptr,
                                );
                                if wet {
                                    my_wet.push(tid);
                                }
                                if tmh > my_max_h {
                                    my_max_h = tmh;
                                }
                                if tdh > my_max_dh {
                                    my_max_dh = tdh;
                                }
                            }
                            unsafe {
                                t_max_h_ptr.write(worker_id, my_max_h);
                                t_max_dh_ptr.write(worker_id, my_max_dh);
                            }
                        }
                        if !barrier.wait() {
                            return;
                        }

                        if worker_id == 0 {
                            unsafe {
                                let dt64 = dt64_ptr.read(0);
                                let mut gm = 0.0f32;
                                let mut gdh = 0.0f32;
                                for wid in 0..n_threads {
                                    let v = t_max_h_ptr.read(wid);
                                    if v > gm { gm = v; }
                                    let d = t_max_dh_ptr.read(wid);
                                    if d > gdh { gdh = d; }
                                }
                                if is_last {
                                    max_dh_ptr.write(0, gdh);
                                }
                                let scale_ro = std::slice::from_raw_parts(scale_ptr.as_ptr() as *const f32, w * ht);
                                let qw_ro = std::slice::from_raw_parts(qw_ptr.as_ptr() as *const f32, ht);
                                let qe_ro = std::slice::from_raw_parts(qe_ptr.as_ptr() as *const f32, ht);
                                let qn_ro = std::slice::from_raw_parts(qn_ptr.as_ptr() as *const f32, w);
                                let qs_ro = std::slice::from_raw_parts(qs_ptr.as_ptr() as *const f32, w);
                                let h_mut = std::slice::from_raw_parts_mut(h_ptr.as_ptr(), w * ht);
                                let nm = &mut *nappes_main_ptr.as_ptr();
                                for np in nm.iter_mut() {
                                    out_ptr.write(np.u, 0.0);
                                    let qs = if any_clamped { np.q * scale_ro[np.u] } else { np.q };
                                    np.q = qs;
                                    np.impact_power = 1000.0 * G * qs * np.drop_m;
                                    let dh = qs * dt_over_area;
                                    h_mut[np.u] = (h_mut[np.u] - dh).max(0.0);
                                    h_mut[np.l] += dh;
                                    if h_mut[np.l] > gm { gm = h_mut[np.l]; }
                                }
                                let mut cin = cum_in_ptr.read(0);
                                let mut cout = cum_out_ptr.read(0);
                                apply_border_fluxes(
                                    w, ht, any_clamped, dt_over_area, dt64, qw_ro, qe_ro, qn_ro, qs_ro, scale_ro, h_mut, &mut gm, &mut cin, &mut cout,
                                );
                                cum_in_ptr.write(0, cin);
                                cum_out_ptr.write(0, cout);
                                max_h_ptr.write(0, gm);

                                let subs = sub_ptr.read(0);
                                let tl = &mut *tile_list_ptr.as_ptr();
                                let old_len = tl.len();
                                let mut tiles_changed = false;
                                let activate_halo = |tx: usize, ty: usize, tl: &mut Vec<usize>| {
                                    let y0 = ty.saturating_sub(1);
                                    let y1 = (ty + 1).min(tr - 1);
                                    let x0 = tx.saturating_sub(1);
                                    let x1 = (tx + 1).min(tc - 1);
                                    for ny in y0..=y1 {
                                        for nx in x0..=x1 {
                                            let tid = ny * tc + nx;
                                            if tile_act_ptr.read(tid) == 0 {
                                                tile_act_ptr.write(tid, 1);
                                                tl.push(tid);
                                            }
                                        }
                                    }
                                };
                                if (subs & 15) == 0 {
                                    let pt = &mut *prev_tiles_ptr.as_ptr();
                                    pt.clear();
                                    pt.extend_from_slice(tl);
                                    for &tid in tl.iter() {
                                        tile_act_ptr.write(tid, 0);
                                    }
                                    tl.clear();
                                    for y in 0..ht {
                                        if matches!(b_west[y], BorderCondition::Inflow(_) | BorderCondition::FixedStage(_)) {
                                            activate_halo(0, y / TILE, tl);
                                        }
                                        if matches!(b_east[y], BorderCondition::Inflow(_) | BorderCondition::FixedStage(_)) {
                                            activate_halo((w - 1) / TILE, y / TILE, tl);
                                        }
                                    }
                                    for x in 0..w {
                                        if matches!(b_north[x], BorderCondition::Inflow(_) | BorderCondition::FixedStage(_)) {
                                            activate_halo(x / TILE, 0, tl);
                                        }
                                        if matches!(b_south[x], BorderCondition::Inflow(_) | BorderCondition::FixedStage(_)) {
                                            activate_halo(x / TILE, (ht - 1) / TILE, tl);
                                        }
                                    }
                                    for wid in 0..n_threads {
                                        for &tid in &*t_wet_ptr.as_ptr().add(wid) {
                                            activate_halo(tid % tc, tid / tc, tl);
                                        }
                                    }
                                    for np in nm.iter() {
                                        activate_halo((np.l % w) / TILE, (np.l / w) / TILE, tl);
                                    }
                                    let qx_a = std::slice::from_raw_parts_mut(qx_a_ptr.as_ptr(), xm * ht);
                                    let qx_b = std::slice::from_raw_parts_mut(qx_b_ptr.as_ptr(), xm * ht);
                                    let qy_a = std::slice::from_raw_parts_mut(qy_a_ptr.as_ptr(), w * ym);
                                    let qy_b = std::slice::from_raw_parts_mut(qy_b_ptr.as_ptr(), w * ym);
                                    for &tid in pt.iter() {
                                        if tile_act_ptr.read(tid) == 0 {
                                            zero_tile_q_slices(tid, tc, w, ht, xm, ym, qx_a, qx_b, qy_a, qy_b);
                                        }
                                    }
                                    tiles_changed = true;
                                } else {
                                    for wid in 0..n_threads {
                                        for &tid in &*t_wet_ptr.as_ptr().add(wid) {
                                            activate_halo(tid % tc, tid / tc, tl);
                                        }
                                    }
                                    for np in nm.iter() {
                                        activate_halo((np.l % w) / TILE, (np.l / w) / TILE, tl);
                                    }
                                    if tl.len() != old_len {
                                        tiles_changed = true;
                                    }
                                }

                                let rem = rem_ptr.read(0);
                                if rem <= 1.0e-9 || subs >= max_substeps {
                                    done_flag.store(true, Ordering::Release);
                                    active_tiles_final.store(tl.len(), Ordering::Relaxed);
                                } else {
                                    let c_wave = (G * gm.max(0.05)).sqrt();
                                    let dt_cfl = (0.45 * dx / c_wave).clamp(0.005, 1.5) as f64;
                                    let dt64_n = rem.min(dt_cfl);
                                    let rem_next = rem - dt64_n;
                                    let subs_next = subs + 1;
                                    dt64_ptr.write(0, dt64_n);
                                    dt_ptr.write(0, dt64_n as f32);
                                    rem_ptr.write(0, rem_next);
                                    sub_ptr.write(0, subs_next);
                                    last_ptr.write(0, rem_next <= 1.0e-9 || subs_next >= max_substeps);
                                    any_clamped_flag.store(false, Ordering::Relaxed);
                                    any_nappe_flag.store(false, Ordering::Relaxed);
                                    buf_flip_flag.store(!flip, Ordering::Relaxed);
                                    if tiles_changed {
                                        let rb = &mut *row_buckets_ptr.as_ptr();
                                        let ranges = std::slice::from_raw_parts_mut(t_ranges_ptr.as_ptr(), n_threads);
                                        assign_ranges(tl, rb, ranges);
                                    }
                                }
                            }
                        }
                        if !barrier.wait() {
                            return;
                        }
                    }
            };
            for worker_id in 1..n_threads {
                s.spawn(move || run_worker(worker_id));
            }
            run_worker(0);
        });

        if (substeps_shared & 1) == 1 {
            std::mem::swap(&mut self.qx, &mut self.qx_prev);
            std::mem::swap(&mut self.qy, &mut self.qy_prev);
        }

        let active_cells = active_tiles_final.load(Ordering::Relaxed) * TILE * TILE;
        let metrics = self.finalize_diagnostics(strata, substeps_shared, active_cells, max_dh_dt_shared);
        self.last_metrics = metrics;
        metrics
    }

    fn finalize_diagnostics(
        &mut self,
        strata: &Strata,
        substeps: usize,
        active_cells: usize,
        max_dh_dt: f32,
    ) -> WaterMetrics {
        let w = self.width;
        let ht = self.height;
        let xm = w - 1;
        let dx = self.cell_m;
        let area = dx * dx;
        let z = &strata.z;
        self.plunge_power.fill(0.0);
        self.whitewater.fill(0.0);
        self.waterfalls.clear();

        for n in &self.nappes {
            if n.q > 1.0e-5 {
                let wf = Waterfall {
                    origin_x: n.u % w,
                    origin_y: n.u / w,
                    landing_x: n.l % w,
                    landing_y: n.l / w,
                    dir: n.dir,
                    crest_z: n.crest_z,
                    landing_z: n.landing_z,
                    drop_m: n.drop_m,
                    throw_m: n.throw_m,
                    discharge_m3_s: n.q,
                    impact_speed_m_s: n.impact_speed,
                    impact_power_w: n.impact_power,
                };
                self.waterfalls.push(wf);
                self.plunge_power[n.l] += n.impact_power / area;
                self.whitewater[n.l] = (self.whitewater[n.l] + (n.impact_power / (area * 120.0)).min(1.0)).min(1.0);
                self.whitewater[n.u] = self.whitewater[n.u].max(0.45);
            }
        }

        let mut max_depth = 0.0f32;
        let mut max_speed = 0.0f32;
        let face_vel = |q: f32, za: f32, ha: f32, zb: f32, hb: f32, fc: FaceControl| -> (f32, bool) {
            if q.abs() <= 1.0e-8 {
                return (0.0, false);
            }
            let (hu, eta_u) = if za + ha >= zb + hb { (ha, za + ha) } else { (hb, zb + hb) };
            let zf = za.max(zb).max(fc.crest_z);
            let h_over = (eta_u - zf).max(0.0);
            let hf = if h_over > 0.01 && fc.opening_h > 0.0 {
                (h_over + fc.opening_h.min(hu)).max(0.02)
            } else if h_over > 0.01 {
                h_over
            } else if fc.opening_h > 0.0 {
                fc.opening_h.min(hu).max(0.02)
            } else {
                hu.max(0.02)
            };
            let w_eff = if h_over > 0.01 || fc.opening_h > 0.0 {
                fc.aperture.max(0.1) * dx
            } else {
                dx
            };
            let v = q / (w_eff * hf);
            (v.clamp(-8.0, 8.0), true)
        };

        for y in 0..ht {
            let row = y * w;
            let frow = y * xm;
            for x in 0..w {
                let i = row + x;
                let hv = self.h[i];
                if hv <= WET_EPS {
                    self.vx[i] = 0.0;
                    self.vy[i] = 0.0;
                    self.shear[i] = 0.0;
                    continue;
                }
                if hv > max_depth {
                    max_depth = hv;
                }
                let mut vx_sum = 0.0f32;
                let mut vx_cnt = 0.0f32;
                if x > 0 {
                    let fi = frow + x - 1;
                    let (v, ok) = face_vel(self.qx[fi], z[i - 1], self.h[i - 1], z[i], hv, self.fx_ctrl[fi]);
                    if ok {
                        vx_sum += v;
                        vx_cnt += 1.0;
                    }
                }
                if x < xm {
                    let fi = frow + x;
                    let (v, ok) = face_vel(self.qx[fi], z[i], hv, z[i + 1], self.h[i + 1], self.fx_ctrl[fi]);
                    if ok {
                        vx_sum += v;
                        vx_cnt += 1.0;
                    }
                }
                let mut vy_sum = 0.0f32;
                let mut vy_cnt = 0.0f32;
                if y > 0 {
                    let fi = i - w;
                    let (v, ok) = face_vel(self.qy[fi], z[i - w], self.h[i - w], z[i], hv, self.fy_ctrl[fi]);
                    if ok {
                        vy_sum += v;
                        vy_cnt += 1.0;
                    }
                }
                if y + 1 < ht {
                    let fi = i;
                    let (v, ok) = face_vel(self.qy[fi], z[i], hv, z[i + w], self.h[i + w], self.fy_ctrl[fi]);
                    if ok {
                        vy_sum += v;
                        vy_cnt += 1.0;
                    }
                }
                let vx = if vx_cnt > 0.0 { vx_sum / vx_cnt } else { 0.0 };
                let vy = if vy_cnt > 0.0 { vy_sum / vy_cnt } else { 0.0 };
                let sp = vx.hypot(vy);
                if sp > max_speed {
                    max_speed = sp;
                }
                self.vx[i] = vx;
                self.vy[i] = vy;
                let h_eff = hv.max(0.02);
                let n2_grain = self.n_sq_eff[i].min(0.026 * 0.026);
                let tau_flow = 1000.0 * G * n2_grain * sp * sp / h_eff.cbrt();
                self.shear[i] = tau_flow;
                if hv > 0.08 && sp > 0.75 {
                    let fr = sp / (G * hv).sqrt();
                    if fr > 0.78 {
                        self.whitewater[i] = self.whitewater[i].max(((fr - 0.78) / 0.55).clamp(0.0, 1.0));
                    }
                }
            }
        }

        WaterMetrics {
            substeps,
            active_cells,
            waterfall_count: self.waterfalls.len(),
            max_depth,
            max_speed,
            max_dh_dt,
        }
    }
}

#[inline]
fn zero_tile_q_slices(
    tid: usize,
    tc: usize,
    w: usize,
    ht: usize,
    xm: usize,
    ym: usize,
    qx: &mut [f32],
    qx_prev: &mut [f32],
    qy: &mut [f32],
    qy_prev: &mut [f32],
) {
    let tx = tid % tc;
    let ty = tid / tc;
    let x0 = tx * TILE;
    let y0 = ty * TILE;
    let x1_x = (x0 + TILE).min(xm);
    let y1 = (y0 + TILE).min(ht);
    for y in y0..y1 {
        let frow = y * xm;
        qx[frow + x0..frow + x1_x].fill(0.0);
        qx_prev[frow + x0..frow + x1_x].fill(0.0);
    }
    let x1 = (x0 + TILE).min(w);
    let y1_y = (y0 + TILE).min(ym);
    for y in y0..y1_y {
        let row = y * w;
        qy[row + x0..row + x1].fill(0.0);
        qy_prev[row + x0..row + x1].fill(0.0);
    }
}

#[inline]
fn eval_face_flux(
    ctx: &FluxCtx<'_>,
    a: usize,
    b: usize,
    dir_ab: FaceDir,
    dir_ba: FaceDir,
    has_ctrl: bool,
    fc: FaceControl,
    q_prev: f32,
    q_avg: f32,
    nappes: &mut Vec<NappeTransfer>,
) -> f32 {
    let ha = ctx.h[a];
    let hb = ctx.h[b];
    if ha <= WET_EPS && hb <= WET_EPS {
        return 0.0;
    }
    let za = ctx.z[a];
    let zb = ctx.z[b];
    let eta_a = za + ha;
    let eta_b = zb + hb;

    if !has_ctrl {
        let z_f = za.max(zb);
        let (u, dir, eta_u, eta_d) = if eta_a >= eta_b {
            (a, dir_ab, eta_a, eta_b)
        } else {
            (b, dir_ba, eta_b, eta_a)
        };
        let h_crest = eta_u - z_f;
        if h_crest <= WET_EPS {
            return 0.0;
        }
        let nat_fall = (1.35 * ctx.dx).max(0.95);
        if (za - zb).abs() >= nat_fall && h_crest > 0.02 && eta_d < z_f {
            let drop_m = z_f - eta_d;
            if drop_m >= nat_fall {
                let nappe = trace_waterfall_free(ctx, u, dir, z_f, h_crest, 1.0);
                nappes.push(nappe);
                return 0.0;
            }
        }
        let q_blend = THETA * q_prev + ONE_M_THETA * q_avg;
        let n2 = 0.5 * (ctx.n_sq[a] + ctx.n_sq[b]);
        let denom_h = (h_crest * h_crest) * fast_cbrt(h_crest);
        let fric = ctx.g_dt_inv_dx * n2 * q_prev.abs() / denom_h.max(1.0e-9);
        let qn = (q_blend - ctx.g_dt * h_crest * (eta_b - eta_a)) / (1.0 + fric);
        let q_cap = ctx.dx * h_crest * (1.25 * G_SQRT * h_crest.sqrt()).min(8.0);
        return qn.clamp(-q_cap, q_cap);
    }

    let z_f = za.max(zb).max(fc.crest_z);
    let (u, dir, eta_u, eta_d) = if eta_a >= eta_b {
        (a, dir_ab, eta_a, eta_b)
    } else {
        (b, dir_ba, eta_b, eta_a)
    };
    let h_crest = (eta_u - z_f).max(0.0);
    let q_extra = if fc.is_default() {
        0.0
    } else {
        compute_sub_crest_flux(fc, ctx.dx, za, zb, eta_a, eta_b, ha, hb)
    };
    let req_fall = if fc.is_default() {
        (1.35 * ctx.dx).max(0.95)
    } else {
        ctx.fall_min
    };
    let req_crest = if fc.is_default() { 0.02 } else { WF_CREST_MIN };
    if fc.aperture > 0.0 && h_crest > req_crest && eta_d < z_f {
        let drop_m = z_f - eta_d;
        if drop_m >= req_fall {
            let nappe = trace_waterfall_free(ctx, u, dir, z_f, h_crest, fc.aperture);
            nappes.push(nappe);
            return q_extra;
        }
    }
    let q_surf = if fc.aperture <= 0.0 || h_crest <= WET_EPS {
        0.0
    } else {
        let w_eff = fc.aperture * ctx.dx;
        let q_sp = q_prev - q_extra;
        let q_blend = THETA * q_sp + ONE_M_THETA * (q_avg - q_extra);
        let n2 = 0.5 * (ctx.n_sq[a] + ctx.n_sq[b]);
        let denom_h = (h_crest * h_crest) * fast_cbrt(h_crest);
        let fric = ctx.g_dt * n2 * q_sp.abs() / (w_eff * denom_h.max(1.0e-9));
        let mut qn = (q_blend - ctx.g_dt_inv_dx * h_crest * w_eff * (eta_b - eta_a)) / (1.0 + fric);
        let q_cap = w_eff * h_crest * (1.25 * G_SQRT * h_crest.sqrt()).min(8.0);
        if fc.crest_z > za.max(zb) {
            let q_weir = WEIR_CD * w_eff * G_SQRT * h_crest * h_crest.sqrt();
            qn = qn.clamp(-q_weir, q_weir);
        }
        qn.clamp(-q_cap, q_cap)
    };
    q_surf + q_extra
}

fn compute_tile_fluxes(
    ctx: &FluxCtx<'_>,
    tid: usize,
    qx_out: SyncMutPtr<f32>,
    qy_out: SyncMutPtr<f32>,
    nappes: &mut Vec<NappeTransfer>,
) {
    let tx = tid % ctx.tc;
    let ty = tid / ctx.tc;
    let has_ctrl = ctx.tile_has_ctrl[tid] != 0;
    let x0 = tx * TILE;
    let y0 = ty * TILE;
    let x1_x = (x0 + TILE).min(ctx.xm);
    let y1 = (y0 + TILE).min(ctx.ht);

    for y in y0..y1 {
        let row = y * ctx.w;
        let frow = y * ctx.xm;
        for x in x0..x1_x {
            let fi = frow + x;
            let a = row + x;
            let q_prev = ctx.qx_prev[fi];
            let q_avg = face_avg_x(ctx.qx_prev, ctx.xm, x, y, q_prev);
            let fc = if has_ctrl { ctx.fx_ctrl[fi] } else { FaceControl::open(ctx.dx) };
            let q = eval_face_flux(ctx, a, a + 1, FaceDir::East, FaceDir::West, has_ctrl, fc, q_prev, q_avg, nappes);
            unsafe { qx_out.write(fi, q); }
        }
    }

    let x1 = (x0 + TILE).min(ctx.w);
    let y1_y = (y0 + TILE).min(ctx.ym);
    for y in y0..y1_y {
        let row = y * ctx.w;
        for x in x0..x1 {
            let a = row + x;
            let q_prev = ctx.qy_prev[a];
            let q_avg = face_avg_y(ctx.qy_prev, ctx.w, ctx.ym, x, y, q_prev);
            let fc = if has_ctrl { ctx.fy_ctrl[a] } else { FaceControl::open(ctx.dx) };
            let q = eval_face_flux(ctx, a, a + ctx.w, FaceDir::South, FaceDir::North, has_ctrl, fc, q_prev, q_avg, nappes);
            unsafe { qy_out.write(a, q); }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_border_fluxes(
    w: usize,
    ht: usize,
    dx: f32,
    inflow_scale: f32,
    z: &[f32],
    h: &[f32],
    b_west: &[BorderCondition],
    b_east: &[BorderCondition],
    b_north: &[BorderCondition],
    b_south: &[BorderCondition],
    q_west: &mut [f32],
    q_east: &mut [f32],
    q_north: &mut [f32],
    q_south: &mut [f32],
) {
    for y in 0..ht {
        let i_w = y * w;
        q_west[y] = border_flux(b_west[y], z[i_w], h[i_w], dx, inflow_scale);
        let i_e = y * w + (w - 1);
        q_east[y] = border_flux(b_east[y], z[i_e], h[i_e], dx, inflow_scale);
    }
    for x in 0..w {
        q_north[x] = border_flux(b_north[x], z[x], h[x], dx, inflow_scale);
        let i_s = (ht - 1) * w + x;
        q_south[x] = border_flux(b_south[x], z[i_s], h[i_s], dx, inflow_scale);
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_tile_scale(
    w: usize,
    ht: usize,
    xm: usize,
    ym: usize,
    tc: usize,
    tid: usize,
    inv_dt_area: f32,
    h: &[f32],
    qx: &[f32],
    qy: &[f32],
    q_west: &[f32],
    q_east: &[f32],
    q_north: &[f32],
    q_south: &[f32],
    out_sum: &[f32],
    scale_out: SyncMutPtr<f32>,
) -> bool {
    let tx = tid % tc;
    let ty = tid / tc;
    let x0 = tx * TILE;
    let y0 = ty * TILE;
    let x1 = (x0 + TILE).min(w);
    let y1 = (y0 + TILE).min(ht);
    let mut clamped = false;
    for y in y0..y1 {
        let row = y * w;
        let frow = y * xm;
        for x in x0..x1 {
            let i = row + x;
            let mut out = out_sum[i];
            if x > 0 {
                let ql = qx[frow + x - 1];
                if ql < 0.0 { out -= ql; }
            } else if q_west[y] > 0.0 {
                out += q_west[y];
            }
            if x < xm {
                let qr = qx[frow + x];
                if qr > 0.0 { out += qr; }
            } else if q_east[y] > 0.0 {
                out += q_east[y];
            }
            if y > 0 {
                let qu = qy[i - w];
                if qu < 0.0 { out -= qu; }
            } else if q_north[x] > 0.0 {
                out += q_north[x];
            }
            if y < ym {
                let qd = qy[i];
                if qd > 0.0 { out += qd; }
            } else if q_south[x] > 0.0 {
                out += q_south[x];
            }
            if out > 0.0 {
                let max_out = h[i] * inv_dt_area;
                if out > max_out {
                    unsafe { scale_out.write(i, (max_out / out).clamp(0.0, 1.0)); }
                    clamped = true;
                } else {
                    unsafe { scale_out.write(i, 1.0); }
                }
            } else {
                unsafe { scale_out.write(i, 1.0); }
            }
        }
    }
    clamped
}

#[allow(clippy::too_many_arguments)]
fn clamp_tile_fluxes(
    w: usize,
    ht: usize,
    xm: usize,
    ym: usize,
    tc: usize,
    tid: usize,
    scale: &[f32],
    qx: SyncMutPtr<f32>,
    qy: SyncMutPtr<f32>,
) {
    let tx = tid % tc;
    let ty = tid / tc;
    let x0 = tx * TILE;
    let y0 = ty * TILE;
    let x1_x = (x0 + TILE).min(xm);
    let y1 = (y0 + TILE).min(ht);
    for y in y0..y1 {
        let row = y * w;
        let frow = y * xm;
        for x in x0..x1_x {
            let fi = frow + x;
            let q = unsafe { qx.read(fi) };
            if q > 0.0 {
                unsafe { qx.write(fi, q * scale[row + x]); }
            } else if q < 0.0 {
                unsafe { qx.write(fi, q * scale[row + x + 1]); }
            }
        }
    }
    let x1 = (x0 + TILE).min(w);
    let y1_y = (y0 + TILE).min(ym);
    for y in y0..y1_y {
        let row = y * w;
        for x in x0..x1 {
            let a = row + x;
            let q = unsafe { qy.read(a) };
            if q > 0.0 {
                unsafe { qy.write(a, q * scale[a]); }
            } else if q < 0.0 {
                unsafe { qy.write(a, q * scale[a + w]); }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn update_tile_h(
    w: usize,
    ht: usize,
    xm: usize,
    ym: usize,
    tc: usize,
    tid: usize,
    dt_over_area: f32,
    inv_area: f32,
    compute_dh_dt: bool,
    qx: &[f32],
    qy: &[f32],
    h_out: SyncMutPtr<f32>,
) -> (bool, f32, f32) {
    let tx = tid % tc;
    let ty = tid / tc;
    let x0 = tx * TILE;
    let y0 = ty * TILE;
    let x1 = (x0 + TILE).min(w);
    let y1 = (y0 + TILE).min(ht);
    let mut wet = false;
    let mut max_h = 0.0f32;
    let mut max_dh_dt = 0.0f32;
    for y in y0..y1 {
        let row = y * w;
        let frow = y * xm;
        for x in x0..x1 {
            let i = row + x;
            let ql = if x > 0 { qx[frow + x - 1] } else { 0.0 };
            let qr = if x < xm { qx[frow + x] } else { 0.0 };
            let qu = if y > 0 { qy[i - w] } else { 0.0 };
            let qd = if y < ym { qy[i] } else { 0.0 };
            let net_q = ql - qr + qu - qd;
            let cur = unsafe { h_out.read(i) };
            let nh = cur + net_q * dt_over_area;
            let hv = if nh < 0.0 { 0.0 } else { nh };
            unsafe { h_out.write(i, hv); }
            if hv > WET_EPS {
                wet = true;
                if hv > max_h {
                    max_h = hv;
                }
            }
            if compute_dh_dt && x > 0 && x < xm && y > 0 && y < ym {
                let r = (net_q * inv_area).abs();
                if r > max_dh_dt {
                    max_dh_dt = r;
                }
            }
        }
    }
    (wet, max_h, max_dh_dt)
}

#[inline]
fn apply_one_border(
    i: usize,
    q: f32,
    any_clamped: bool,
    dt_over_area: f32,
    dt64: f64,
    scale: &[f32],
    h: &mut [f32],
    max_h: &mut f32,
    cum_in: &mut f64,
    cum_out: &mut f64,
) {
    if q > 0.0 {
        let qs = if any_clamped { q * scale[i] } else { q };
        h[i] = (h[i] - qs * dt_over_area).max(0.0);
        *cum_out += qs as f64 * dt64;
    } else if q < 0.0 {
        let qin = -q;
        let nv = h[i] + qin * dt_over_area;
        h[i] = nv;
        if nv > *max_h {
            *max_h = nv;
        }
        *cum_in += qin as f64 * dt64;
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_border_fluxes(
    w: usize,
    ht: usize,
    any_clamped: bool,
    dt_over_area: f32,
    dt64: f64,
    q_west: &[f32],
    q_east: &[f32],
    q_north: &[f32],
    q_south: &[f32],
    scale: &[f32],
    h: &mut [f32],
    max_h: &mut f32,
    cum_in: &mut f64,
    cum_out: &mut f64,
) {
    for y in 0..ht {
        apply_one_border(y * w, q_west[y], any_clamped, dt_over_area, dt64, scale, h, max_h, cum_in, cum_out);
        apply_one_border(y * w + (w - 1), q_east[y], any_clamped, dt_over_area, dt64, scale, h, max_h, cum_in, cum_out);
    }
    for x in 0..w {
        apply_one_border(x, q_north[x], any_clamped, dt_over_area, dt64, scale, h, max_h, cum_in, cum_out);
        apply_one_border((ht - 1) * w + x, q_south[x], any_clamped, dt_over_area, dt64, scale, h, max_h, cum_in, cum_out);
    }
}

fn trace_waterfall_free(
    ctx: &FluxCtx<'_>,
    u: usize,
    dir: FaceDir,
    crest_z: f32,
    h_crest: f32,
    aperture: f32,
) -> NappeTransfer {
    let w = ctx.w;
    let ht = ctx.ht;
    let xm = ctx.xm;
    let ym = ctx.ym;
    let dx = ctx.dx;
    let ux = u % w;
    let uy = u / w;
    let (sx, sy, q_up): (isize, isize, f32) = match dir {
        FaceDir::East => (1, 0, if ux > 0 { ctx.qx_prev[uy * xm + ux - 1] } else { 0.0 }),
        FaceDir::West => (-1, 0, if ux < xm { -ctx.qx_prev[uy * xm + ux] } else { 0.0 }),
        FaceDir::South => (0, 1, if uy > 0 { ctx.qy_prev[(uy - 1) * w + ux] } else { 0.0 }),
        FaceDir::North => (0, -1, if uy < ym { -ctx.qy_prev[uy * w + ux] } else { 0.0 }),
    };
    let v_app = (q_up / (dx * ctx.h[u].max(0.02))).clamp(0.0, 4.0);
    let h_eff = (h_crest + 0.5 * v_app * v_app / G).min(h_crest * 1.45);
    let q = WEIR_CD * aperture * dx * G_SQRT * h_eff * h_eff.sqrt();
    let h_c = (2.0 / 3.0) * h_crest;
    let v_h = ((G * h_c).sqrt() + 0.45 * v_app).clamp(0.25, 7.5);
    let z_lip = crest_z + 0.5 * h_c;

    let mut land_idx = ((uy as isize + sy) as usize) * w + ((ux as isize + sx) as usize);
    let mut land_surf = ctx.z[land_idx] + ctx.h[land_idx];

    for step in 1..=MAX_THROW_CELLS {
        let cx_i = ux as isize + sx * step as isize;
        let cy_i = uy as isize + sy * step as isize;
        if cx_i < 0 || cy_i < 0 || cx_i >= w as isize || cy_i >= ht as isize {
            break;
        }
        let cx = cx_i as usize;
        let cy = cy_i as usize;
        let ci = cy * w + cx;
        let surf_c = ctx.z[ci] + ctx.h[ci];
        if step > 1 {
            let dist_entry = ((step - 1) as f32) * dx;
            let t_entry = dist_entry / v_h;
            let z_jet_entry = z_lip - 0.5 * G * t_entry * t_entry;
            let prev_x = (cx_i - sx) as usize;
            let prev_y = (cy_i - sy) as usize;
            let f_crest = match dir {
                FaceDir::East => ctx.fx_ctrl[prev_y * xm + prev_x].crest_z,
                FaceDir::West => ctx.fx_ctrl[cy * xm + cx].crest_z,
                FaceDir::South => ctx.fy_ctrl[prev_y * w + prev_x].crest_z,
                FaceDir::North => ctx.fy_ctrl[cy * w + cx].crest_z,
            };
            if f_crest > z_jet_entry || ctx.z[ci] > z_jet_entry || surf_c > z_lip {
                break;
            }
        }
        let dist = ((step as f32) - 0.5).max(0.25) * dx;
        let t = dist / v_h;
        let z_jet = z_lip - 0.5 * G * t * t;
        land_idx = ci;
        land_surf = surf_c;
        if z_jet <= surf_c {
            break;
        }
    }

    let drop_m = (z_lip - land_surf).max(0.05);
    let t_hit = (2.0 * drop_m / G).sqrt();
    let throw_m = v_h * t_hit;
    let impact_speed = (v_h * v_h + 2.0 * G * drop_m).sqrt();
    let impact_power = 1000.0 * G * q * drop_m;
    NappeTransfer {
        u,
        l: land_idx,
        dir,
        crest_z,
        landing_z: land_surf,
        drop_m,
        throw_m,
        q,
        impact_speed,
        impact_power,
    }
}

#[inline]
fn fast_cbrt(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    let y = f32::from_bits(x.to_bits() / 3 + 0x2A51_7D3C);
    (2.0 * y + x / (y * y)) * (1.0 / 3.0)
}

#[inline]
fn face_avg_x(qx: &[f32], xm: usize, x: usize, y: usize, center: f32) -> f32 {
    let fi = y * xm + x;
    if x > 0 && x + 1 < xm {
        0.5 * (qx[fi - 1] + qx[fi + 1])
    } else if x > 0 {
        qx[fi - 1]
    } else if x + 1 < xm {
        qx[fi + 1]
    } else {
        center
    }
}

#[inline]
fn face_avg_y(qy: &[f32], w: usize, ym: usize, x: usize, y: usize, center: f32) -> f32 {
    let fi = y * w + x;
    if y > 0 && y + 1 < ym {
        0.5 * (qy[fi - w] + qy[fi + w])
    } else if y > 0 {
        qy[fi - w]
    } else if y + 1 < ym {
        qy[fi + w]
    } else {
        center
    }
}

#[inline]
fn compute_sub_crest_flux(
    fc: FaceControl,
    dx: f32,
    za: f32,
    zb: f32,
    eta_a: f32,
    eta_b: f32,
    ha: f32,
    hb: f32,
) -> f32 {
    let mut q = 0.0f32;
    let d_eta = eta_a - eta_b;
    if d_eta.abs() <= 1.0e-7 {
        return 0.0;
    }
    let sign = d_eta.signum();
    let eta_u = eta_a.max(eta_b);
    let eta_d = eta_a.min(eta_b);
    let bed = za.max(zb);

    if fc.opening_h > 0.0 && fc.aperture > 0.0 && fc.sill_z < fc.crest_z {
        let sill = fc.sill_z.max(bed);
        let max_sub = (fc.crest_z - sill).max(0.0);
        let h_above_sill = (eta_u - sill).max(0.0);
        if h_above_sill > 1.0e-5 && max_sub > 1.0e-5 {
            let open_h = fc.opening_h.min(h_above_sill).min(max_sub);
            let head_diff = (eta_u - eta_d.max(sill + 0.5 * open_h)).max(0.0);
            let q_sluice = 0.62 * fc.aperture * dx * open_h * (2.0 * G * head_diff).sqrt();
            q += sign * q_sluice;
        }
    }

    if fc.seepage_k > 0.0 && fc.crest_z > bed {
        let h_wet = (eta_u.min(fc.crest_z) - bed).max(0.0);
        if h_wet > 1.0e-5 && (ha > WET_EPS || hb > WET_EPS) {
            let thick = fc.barrier_thickness.max(0.1);
            let q_seep = fc.seepage_k * h_wet * dx * d_eta.abs() / thick;
            q += sign * q_seep;
        }
    }

    q
}

#[inline]
fn border_flux(cond: BorderCondition, z: f32, h: f32, dx: f32, inflow_scale: f32) -> f32 {
    match cond {
        BorderCondition::Closed => 0.0,
        BorderCondition::Inflow(q) => -(q * inflow_scale),
        BorderCondition::Open => {
            if h > WET_EPS {
                WEIR_CD * dx * G_SQRT * h * h.sqrt()
            } else {
                0.0
            }
        }
        BorderCondition::FixedStage(stage) => {
            if h <= WET_EPS && stage <= z {
                return 0.0;
            }
            if stage <= z {
                return WEIR_CD * dx * G_SQRT * h * h.sqrt();
            }
            let eta = z + h;
            let d = eta - stage;
            let h_bar = h.max(stage - z).max(0.01);
            let q_raw = dx * (G * h_bar).sqrt().min(4.0) * d;
            let q_cap = dx * h_bar * (G * h_bar).sqrt().min(6.0);
            q_raw.clamp(-q_cap, q_cap)
        }
    }
}
