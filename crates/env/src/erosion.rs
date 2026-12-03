use crate::strata::{Material, PROPS, Strata};
use crate::water::Water;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Erosion {
    pub width: usize,
    pub height: usize,
    pub cell_m: f32,
    pub morph_scale: f32,
    pub sed: [Vec<f32>; 4],
    pub cum_sed_out_m3: [f64; 4],
    pub cum_eroded_m3: [f64; 4],
    pub cum_deposited_m3: [f64; 4],
    pub plunge_shear: Vec<f32>,
    #[serde(skip)]
    wet_cells: Vec<usize>,
    #[serde(skip)]
    in_wet: Vec<u8>,
    #[serde(skip)]
    adv_links: Vec<(usize, usize, f32)>,
    #[serde(skip)]
    border_links: Vec<(usize, f32)>,
    #[serde(skip)]
    out_rate: Vec<f32>,
    #[serde(skip)]
    cell_scale: Vec<f32>,
    #[serde(skip)]
    ds: [Vec<f32>; 4],
    #[serde(skip)]
    slump_links: Vec<(usize, usize, f32)>,
    #[serde(skip)]
    slump_out: Vec<f32>,
}

impl Clone for Erosion {
    fn clone(&self) -> Self {
        Self {
            width: self.width,
            height: self.height,
            cell_m: self.cell_m,
            morph_scale: self.morph_scale,
            sed: self.sed.clone(),
            cum_sed_out_m3: self.cum_sed_out_m3,
            cum_eroded_m3: self.cum_eroded_m3,
            cum_deposited_m3: self.cum_deposited_m3,
            plunge_shear: self.plunge_shear.clone(),
            wet_cells: Vec::new(),
            in_wet: Vec::new(),
            adv_links: Vec::new(),
            border_links: Vec::new(),
            out_rate: Vec::new(),
            cell_scale: Vec::new(),
            ds: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            slump_links: Vec::new(),
            slump_out: Vec::new(),
        }
    }

    fn clone_from(&mut self, src: &Self) {
        self.width = src.width;
        self.height = src.height;
        self.cell_m = src.cell_m;
        self.morph_scale = src.morph_scale;
        for k in 0..4 {
            self.sed[k].clone_from(&src.sed[k]);
        }
        self.cum_sed_out_m3 = src.cum_sed_out_m3;
        self.cum_eroded_m3 = src.cum_eroded_m3;
        self.cum_deposited_m3 = src.cum_deposited_m3;
        self.plunge_shear.clone_from(&src.plunge_shear);
    }
}

impl Erosion {
    pub fn new(width: usize, height: usize, cell_m: f32) -> Self {
        let n = width * height;
        Self {
            width,
            height,
            cell_m,
            morph_scale: 1.0,
            sed: [vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]],
            cum_sed_out_m3: [0.0; 4],
            cum_eroded_m3: [0.0; 4],
            cum_deposited_m3: [0.0; 4],
            plunge_shear: vec![0.0; n],
            wet_cells: Vec::with_capacity(n / 8),
            in_wet: vec![0; n],
            adv_links: Vec::with_capacity(n / 4),
            border_links: Vec::with_capacity(width + height),
            out_rate: vec![0.0; n],
            cell_scale: vec![1.0; n],
            ds: [vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]],
            slump_links: Vec::with_capacity(n / 8),
            slump_out: vec![0.0; n],
        }
    }

    fn ensure_scratch(&mut self) {
        let n = self.width * self.height;
        if self.in_wet.len() != n {
            self.in_wet.resize(n, 0);
            self.out_rate.resize(n, 0.0);
            self.cell_scale.resize(n, 1.0);
            for k in 0..4 {
                self.ds[k].resize(n, 0.0);
            }
            self.slump_out.resize(n, 0.0);
        }
    }

    pub fn step(&mut self, strata: &mut Strata, water: &Water, dt_s: f64) {
        let w = self.width;
        let ht = self.height;
        if w < 2 || ht < 2 || dt_s <= 0.0 || self.morph_scale <= 0.0 {
            return;
        }
        self.ensure_scratch();
        let n = w * ht;
        let xm = w - 1;
        let ym = ht - 1;
        let dx = self.cell_m;
        let area = dx * dx;
        let area64 = area as f64;
        let dt = dt_s as f32;
        let dt_morph = dt * self.morph_scale;

        self.plunge_shear.fill(0.0);
        for wf in &water.waterfalls {
            let li = wf.landing_y * w + wf.landing_x;
            let ui = wf.origin_y * w + wf.origin_x;
            let h_pool = water.h[li];
            let cushion = 1.0 / (1.0 + (h_pool / (0.35 * wf.drop_m).max(0.15)).powi(2));
            let jet_frac = (wf.discharge_m3_s / (area * wf.impact_speed_m_s.max(0.2))).clamp(0.06, 1.0);
            let tau_p = 1.2 * 1000.0 * wf.impact_speed_m_s * wf.impact_speed_m_s * jet_frac * cushion;
            self.plunge_shear[li] += tau_p;
            if wf.crest_z <= strata.z[ui] + 0.05 {
                self.plunge_shear[ui] += 0.06 * tau_p;
            }
        }

        self.wet_cells.clear();
        let mut max_v = 0.0f32;
        for i in 0..n {
            let hv = water.h[i];
            if hv <= 1.0e-4 {
                for m in Material::ALL {
                    let mi = m.idx();
                    let s = self.sed[mi][i];
                    if s > 0.0 {
                        self.sed[mi][i] = 0.0;
                        strata.deposit(i, m, s);
                        self.cum_deposited_m3[mi] += s as f64 * area64;
                    }
                }
            } else {
                self.wet_cells.push(i);
                self.in_wet[i] = 1;
                let sp = water.vx[i].hypot(water.vy[i]);
                if sp > max_v {
                    max_v = sp;
                }
            }
        }

        self.adv_links.clear();
        self.border_links.clear();
        for &i in &self.wet_cells {
            self.out_rate[i] = 0.0;
        }

        for y in 0..ht {
            let row = y * w;
            let frow = y * xm;
            for x in 0..xm {
                let q = water.qx[frow + x];
                if q.abs() > 1.0e-8 {
                    let (u, v) = if q > 0.0 { (row + x, row + x + 1) } else { (row + x + 1, row + x) };
                    let hu = water.h[u];
                    if hu > 1.0e-4 {
                        let r = q.abs() / (hu.max(0.01) * area);
                        self.adv_links.push((u, v, r));
                        self.out_rate[u] += r;
                        if self.in_wet[v] == 0 {
                            self.in_wet[v] = 1;
                            self.wet_cells.push(v);
                            self.out_rate[v] = 0.0;
                        }
                    }
                }
            }
        }
        for y in 0..ym {
            let row = y * w;
            for x in 0..w {
                let a = row + x;
                let q = water.qy[a];
                if q.abs() > 1.0e-8 {
                    let (u, v) = if q > 0.0 { (a, a + w) } else { (a + w, a) };
                    let hu = water.h[u];
                    if hu > 1.0e-4 {
                        let r = q.abs() / (hu.max(0.01) * area);
                        self.adv_links.push((u, v, r));
                        self.out_rate[u] += r;
                        if self.in_wet[v] == 0 {
                            self.in_wet[v] = 1;
                            self.wet_cells.push(v);
                            self.out_rate[v] = 0.0;
                        }
                    }
                }
            }
        }
        for wf in &water.waterfalls {
            let u = wf.origin_y * w + wf.origin_x;
            let l = wf.landing_y * w + wf.landing_x;
            let hu = water.h[u];
            if hu > 1.0e-4 && wf.discharge_m3_s > 1.0e-8 {
                let r = wf.discharge_m3_s / (hu.max(0.01) * area);
                self.adv_links.push((u, l, r));
                self.out_rate[u] += r;
                if self.in_wet[l] == 0 {
                    self.in_wet[l] = 1;
                    self.wet_cells.push(l);
                    self.out_rate[l] = 0.0;
                }
            }
        }

        for y in 0..ht {
            let iw = y * w;
            let qw = water.q_west[y];
            if qw > 1.0e-8 && water.h[iw] > 1.0e-4 {
                let r = qw / (water.h[iw].max(0.01) * area);
                self.border_links.push((iw, r));
                self.out_rate[iw] += r;
            }
            let ie = y * w + xm;
            let qe = water.q_east[y];
            if qe > 1.0e-8 && water.h[ie] > 1.0e-4 {
                let r = qe / (water.h[ie].max(0.01) * area);
                self.border_links.push((ie, r));
                self.out_rate[ie] += r;
            }
        }
        for x in 0..w {
            let qn = water.q_north[x];
            if qn > 1.0e-8 && water.h[x] > 1.0e-4 {
                let r = qn / (water.h[x].max(0.01) * area);
                self.border_links.push((x, r));
                self.out_rate[x] += r;
            }
            let is = ym * w + x;
            let qs = water.q_south[x];
            if qs > 1.0e-8 && water.h[is] > 1.0e-4 {
                let r = qs / (water.h[is].max(0.01) * area);
                self.border_links.push((is, r));
                self.out_rate[is] += r;
            }
        }

        let dt_cfl = if max_v > 0.05 { (0.45 * dx / max_v).clamp(0.05, dt) } else { dt };
        let max_sub = if n > 4096 { 4 } else { 64 };
        let n_sub = if self.wet_cells.is_empty() {
            1
        } else {
            ((dt / dt_cfl).ceil() as usize).clamp(1, max_sub)
        };
        let dt_adv = dt / (n_sub as f32);
        let dt_bed = dt_morph / (n_sub as f32);

        let max_rate = 0.95 / dt_adv.max(1.0e-6);
        for &i in &self.wet_cells {
            let or = self.out_rate[i];
            self.cell_scale[i] = if or > max_rate { (max_rate / or).clamp(0.0, 1.0) } else { 1.0 };
        }

        for _ in 0..n_sub {
            for &i in &self.wet_cells {
                let hv = water.h[i];
                if hv <= 1.0e-4 {
                    continue;
                }
                let tau_total = water.shear[i] + self.plunge_shear[i];
                let act = strata.active_thickness(i);
                if act <= 1.0e-6 {
                    continue;
                }
                let fracs = [
                    strata.active[0][i] / act,
                    strata.active[1][i] / act,
                    strata.active[2][i] / act,
                    strata.active[3][i] / act,
                ];
                let root = water.surface_mod[i].root_binding.max(1.0);
                let h_eff = hv.max(0.02);
                let max_conc = 0.08f32;
                let max_cut = if n > 4096 { 0.004 } else { 0.08 };
                let mut eroded_any = false;
                for m in Material::ALL {
                    let mi = m.idx();
                    let props = PROPS[mi];
                    let tc = props.tau_crit * root;
                    if tau_total > tc && fracs[mi] > 0.0 {
                        let conc = self.sed[mi][i] / h_eff;
                        let cap_room = ((max_conc - conc).max(0.0) * h_eff).max(0.0);
                        let raw = props.erodibility * (tau_total - tc) * fracs[mi] * dt_bed;
                        let want = raw.min(cap_room).min(max_cut);
                        if want > 1.0e-8 {
                            let taken = strata.erode_material(i, m, want);
                            if taken > 0.0 {
                                self.sed[mi][i] += taken;
                                self.cum_eroded_m3[mi] += taken as f64 * area64;
                                eroded_any = true;
                            }
                        }
                    }
                }
                if eroded_any {
                    strata.replenish_active(i);
                    strata.recompute_z(i);
                }
            }

            for mi in 0..4 {
                for &i in &self.wet_cells {
                    self.ds[mi][i] = 0.0;
                }
            }
            for &(u, v, r) in &self.adv_links {
                let frac = r * self.cell_scale[u] * dt_adv;
                for mi in 0..4 {
                    let su = self.sed[mi][u];
                    if su > 1.0e-10 {
                        let d = su * frac;
                        self.ds[mi][u] -= d;
                        self.ds[mi][v] += d;
                    }
                }
            }
            for &(ci, r) in &self.border_links {
                let frac = r * self.cell_scale[ci] * dt_adv;
                for mi in 0..4 {
                    let sc = self.sed[mi][ci];
                    if sc > 1.0e-10 {
                        let d = sc * frac;
                        self.ds[mi][ci] -= d;
                        self.cum_sed_out_m3[mi] += d as f64 * area64;
                    }
                }
            }
            for mi in 0..4 {
                for &i in &self.wet_cells {
                    let nv = self.sed[mi][i] + self.ds[mi][i];
                    self.sed[mi][i] = if nv < 0.0 { 0.0 } else { nv };
                }
            }

            for &i in &self.wet_cells {
                let hv = water.h[i];
                if hv <= 1.0e-4 {
                    continue;
                }
                let tau_total = water.shear[i] + self.plunge_shear[i];
                let root = water.surface_mod[i].root_binding.max(1.0);
                let h_eff = hv.max(0.12);
                for m in Material::ALL {
                    let mi = m.idx();
                    let s_now = self.sed[mi][i];
                    if s_now > 1.0e-9 {
                        let props = PROPS[mi];
                        let tc = props.tau_crit * root;
                        let settle_factor = (1.0 - (tau_total / (2.0 * tc)).min(1.0)).max(0.0);
                        if settle_factor > 0.0 {
                            let rate = props.settling_v * settle_factor * dt_adv / h_eff;
                            let dep = s_now * (1.0 - (-rate).exp());
                            if dep > 1.0e-9 {
                                self.sed[mi][i] -= dep;
                                strata.deposit(i, m, dep);
                                self.cum_deposited_m3[mi] += dep as f64 * area64;
                            }
                        }
                    }
                }
            }
        }

        for &i in &self.wet_cells {
            if water.h[i] <= 1.0e-4 {
                for m in Material::ALL {
                    let mi = m.idx();
                    let s = self.sed[mi][i];
                    if s > 0.0 {
                        self.sed[mi][i] = 0.0;
                        strata.deposit(i, m, s);
                        self.cum_deposited_m3[mi] += s as f64 * area64;
                    }
                }
            }
            self.in_wet[i] = 0;
        }

        self.step_slumping(strata, water, dt_morph);
    }

    pub fn step_slumping(&mut self, strata: &mut Strata, water: &Water, dt_morph: f32) {
        let w = self.width;
        let ht = self.height;
        if w < 2 || ht < 2 {
            return;
        }
        self.ensure_scratch();
        let dx = self.cell_m;
        let dx_diag = dx * std::f32::consts::SQRT_2;
        let k_slump = if w * ht > 4096 { 2.0e-6 } else { 0.015 };
        let rate = (1.0 - (-k_slump * dt_morph).exp()).clamp(0.0, 0.25);
        if rate <= 0.0 {
            return;
        }

        self.slump_links.clear();
        let xm = w - 1;
        let mut check_pair = |a: usize, b: usize, dist: f32, barrier_crest: f32| {
            let za = strata.z[a];
            let zb = strata.z[b];
            if (za - zb).abs() <= dist * 0.28 {
                return;
            }
            let (hi, lo, z_hi, z_lo) = if za >= zb { (a, b, za, zb) } else { (b, a, zb, za) };
            let z_lo_eff = z_lo.max(barrier_crest);
            let diff = z_hi - z_lo_eff;
            if diff <= dist * 0.28 {
                return;
            }
            let soil_hi = strata.total_soil(hi);
            if soil_hi <= 1.0e-5 {
                return;
            }
            let wet = water.h[hi] > 0.01 || water.h[lo] > 0.02;
            let root = water.surface_mod[hi].root_binding.max(1.0);
            let max_dz = dist * strata.surface_repose(hi, wet) * root.sqrt();
            if diff <= max_dz {
                return;
            }
            let wt = if dist > dx * 1.1 { 0.5 } else { 1.0 };
            let mv = ((diff - max_dz) * 0.125 * wt * rate).min(soil_hi * 0.20);
            if mv > 1.0e-6 {
                self.slump_links.push((hi, lo, mv));
                self.slump_out[hi] += mv;
            }
        };

        for y in 0..ht {
            let row = y * w;
            let frow = y * xm;
            for x in 0..xm {
                check_pair(row + x, row + x + 1, dx, water.fx_ctrl[frow + x].crest_z);
            }
        }
        for y in 0..(ht - 1) {
            let row = y * w;
            for x in 0..w {
                check_pair(row + x, row + x + w, dx, water.fy_ctrl[row + x].crest_z);
            }
        }
        for y in 0..(ht - 1) {
            let row = y * w;
            let frow = y * xm;
            let frow_n = (y + 1) * xm;
            for x in 0..xm {
                let c_top = water.fx_ctrl[frow + x].crest_z;
                let c_bot = water.fx_ctrl[frow_n + x].crest_z;
                let c_lft = water.fy_ctrl[row + x].crest_z;
                let c_rgt = water.fy_ctrl[row + x + 1].crest_z;
                let b1 = c_top.max(c_rgt).min(c_lft.max(c_bot));
                let b2 = c_top.max(c_lft).min(c_rgt.max(c_bot));
                check_pair(row + x, row + x + w + 1, dx_diag, b1);
                check_pair(row + x + 1, row + x + w, dx_diag, b2);
            }
        }

        if self.slump_links.is_empty() {
            return;
        }

        for &(hi, _, _) in &self.slump_links {
            let tot = self.slump_out[hi];
            let soil = strata.total_soil(hi);
            self.cell_scale[hi] = if tot > soil * 0.35 && tot > 0.0 { (soil * 0.35) / tot } else { 1.0 };
        }
        for idx in 0..self.slump_links.len() {
            let (hi, lo, mv) = self.slump_links[idx];
            let dz = mv * self.cell_scale[hi];
            if dz > 1.0e-7 {
                let taken = strata.excavate(hi, dz);
                for m in Material::ALL {
                    let t = taken[m.idx()];
                    if t > 0.0 {
                        strata.deposit(lo, m, t);
                    }
                }
            }
        }
        for &(hi, _, _) in &self.slump_links {
            self.slump_out[hi] = 0.0;
            self.cell_scale[hi] = 1.0;
        }
    }

    pub fn suspended_volumes_m3(&self) -> [f64; 4] {
        let area = (self.cell_m as f64) * (self.cell_m as f64);
        let mut out = [0.0f64; 4];
        for mi in 0..4 {
            let s: f64 = self.sed[mi].iter().map(|&v| v as f64).sum();
            out[mi] = s * area;
        }
        out
    }
}
