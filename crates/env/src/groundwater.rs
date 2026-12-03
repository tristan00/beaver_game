use crate::primitives::BorderCondition;
use crate::strata::Strata;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Groundwater {
    pub width: usize,
    pub height: usize,
    pub cell_m: f32,
    pub water_m: Vec<f32>,
    pub vadose_m: Vec<f32>,
    pub head: Vec<f32>,
    pub moisture: Vec<f32>,
    pub spring_rate: Vec<f32>,
    pub cum_gw_out_m3: f64,
    pub cum_infil_m3: f64,
    pub cum_spring_m3: f64,
    #[serde(skip)]
    tx: Vec<f32>,
    #[serde(skip)]
    ty: Vec<f32>,
    #[serde(skip)]
    head_old: Vec<f32>,
    #[serde(skip)]
    k_col: Vec<f32>,
    #[serde(skip)]
    sy_col: Vec<f32>,
    #[serde(skip)]
    out_sum: Vec<f32>,
    #[serde(skip)]
    scale: Vec<f32>,
}

impl Clone for Groundwater {
    fn clone(&self) -> Self {
        Self {
            width: self.width,
            height: self.height,
            cell_m: self.cell_m,
            water_m: self.water_m.clone(),
            vadose_m: self.vadose_m.clone(),
            head: self.head.clone(),
            moisture: self.moisture.clone(),
            spring_rate: self.spring_rate.clone(),
            cum_gw_out_m3: self.cum_gw_out_m3,
            cum_infil_m3: self.cum_infil_m3,
            cum_spring_m3: self.cum_spring_m3,
            tx: Vec::new(),
            ty: Vec::new(),
            head_old: Vec::new(),
            k_col: Vec::new(),
            sy_col: Vec::new(),
            out_sum: Vec::new(),
            scale: Vec::new(),
        }
    }

    fn clone_from(&mut self, src: &Self) {
        self.width = src.width;
        self.height = src.height;
        self.cell_m = src.cell_m;
        self.water_m.clone_from(&src.water_m);
        self.vadose_m.clone_from(&src.vadose_m);
        self.head.clone_from(&src.head);
        self.moisture.clone_from(&src.moisture);
        self.spring_rate.clone_from(&src.spring_rate);
        self.cum_gw_out_m3 = src.cum_gw_out_m3;
        self.cum_infil_m3 = src.cum_infil_m3;
        self.cum_spring_m3 = src.cum_spring_m3;
    }
}

impl Groundwater {
    pub fn new(strata: &Strata, cell_m: f32, initial_depth_below_surface: f32) -> Self {
        let w = strata.width;
        let h = strata.height;
        let n = w * h;
        let mut water_m = vec![0.0f32; n];
        let mut vadose_m = vec![0.0f32; n];
        let mut head = vec![0.0f32; n];
        let mut moisture = vec![0.0f32; n];
        let mut k_col = vec![0.0f32; n];
        let mut sy_col = vec![0.0f32; n];

        for i in 0..n {
            sy_col[i] = strata.column_specific_yield(i);
            k_col[i] = strata.column_k_sat(i);
            let soil_h = strata.total_soil(i);
            let sat_h = (soil_h - initial_depth_below_surface).max(0.0);
            head[i] = strata.bedrock[i] + sat_h;
        }

        if w >= 3 && h >= 3 && initial_depth_below_surface > 0.05 {
            let mut tmp = head.clone();
            let cap_margin = initial_depth_below_surface * 0.4;
            for _ in 0..24 {
                for y in 0..h {
                    let row = y * w;
                    for x in 0..w {
                        let i = row + x;
                        let mut sum = head[i] * 2.0;
                        let mut wt = 2.0f32;
                        if x > 0 { sum += head[i - 1]; wt += 1.0; }
                        if x + 1 < w { sum += head[i + 1]; wt += 1.0; }
                        if y > 0 { sum += head[i - w]; wt += 1.0; }
                        if y + 1 < h { sum += head[i + w]; wt += 1.0; }
                        let lo = strata.bedrock[i];
                        let hi = (strata.z[i] - cap_margin).max(lo);
                        tmp[i] = (sum / wt).clamp(lo, hi);
                    }
                }
                std::mem::swap(&mut head, &mut tmp);
            }
        }

        for i in 0..n {
            let sy = sy_col[i];
            let soil_h = strata.total_soil(i);
            let sat_h = (head[i] - strata.bedrock[i]).clamp(0.0, soil_h);
            water_m[i] = sat_h * sy;
            head[i] = strata.bedrock[i] + sat_h;
            let unsat_h = (soil_h - sat_h).max(0.0);
            vadose_m[i] = unsat_h * (strata.column_porosity(i) - sy).max(0.05) * 0.45;
            moisture[i] = compute_moisture(strata.z[i], head[i], vadose_m[i], unsat_h, 0.0);
        }

        Self {
            width: w,
            height: h,
            cell_m,
            water_m,
            vadose_m,
            head,
            moisture,
            spring_rate: vec![0.0; n],
            cum_gw_out_m3: 0.0,
            cum_infil_m3: 0.0,
            cum_spring_m3: 0.0,
            tx: vec![0.0; w.saturating_sub(1) * h],
            ty: vec![0.0; w * h.saturating_sub(1)],
            head_old: vec![0.0; n],
            k_col,
            sy_col,
            out_sum: vec![0.0; n],
            scale: vec![1.0; n],
        }
    }

    pub fn set_water_table(&mut self, strata: &Strata, target_head: &[f32]) {
        let n = self.water_m.len();
        self.ensure_scratch();
        for i in 0..n {
            let sy = strata.column_specific_yield(i);
            self.sy_col[i] = sy;
            self.k_col[i] = strata.column_k_sat(i);
            let sat_h = (target_head[i] - strata.bedrock[i]).clamp(0.0, strata.total_soil(i));
            self.water_m[i] = sat_h * sy;
            self.head[i] = strata.bedrock[i] + sat_h;
        }
    }

    pub fn equilibrate_with_surface(&mut self, strata: &Strata, surface_h: &[f32]) {
        let w = self.width;
        let h = self.height;
        let n = w * h;
        self.ensure_scratch();
        let mut head = vec![0.0f32; n];
        let mut wet = vec![false; n];
        for i in 0..n {
            if surface_h[i] > 0.02 {
                wet[i] = true;
                head[i] = strata.z[i];
            } else {
                head[i] = strata.bedrock[i];
            }
        }
        if w >= 3 && h >= 3 {
            let mut tmp = head.clone();
            for _ in 0..24 {
                for y in 0..h {
                    let row = y * w;
                    for x in 0..w {
                        let i = row + x;
                        if wet[i] {
                            tmp[i] = strata.z[i];
                            continue;
                        }
                        let mut sum = head[i];
                        let mut wt = 1.0f32;
                        if x > 0 { sum += head[i - 1]; wt += 1.0; }
                        if x + 1 < w { sum += head[i + 1]; wt += 1.0; }
                        if y > 0 { sum += head[i - w]; wt += 1.0; }
                        if y + 1 < h { sum += head[i + w]; wt += 1.0; }
                        let lo = strata.bedrock[i];
                        let hi = (strata.z[i] - 0.25).max(lo);
                        tmp[i] = (sum / wt).clamp(lo, hi);
                    }
                }
                std::mem::swap(&mut head, &mut tmp);
            }
        }
        for i in 0..n {
            let sy = strata.column_specific_yield(i);
            self.sy_col[i] = sy;
            self.k_col[i] = strata.column_k_sat(i);
            let soil_h = strata.total_soil(i);
            let sat_h = (head[i] - strata.bedrock[i]).clamp(0.0, soil_h);
            self.water_m[i] = sat_h * sy;
            self.head[i] = strata.bedrock[i] + sat_h;
            let unsat_h = (soil_h - sat_h).max(0.0);
            self.vadose_m[i] = unsat_h * (strata.column_porosity(i) - sy).max(0.05) * 0.28;
            self.moisture[i] = compute_moisture(strata.z[i], self.head[i], self.vadose_m[i], unsat_h, surface_h[i]);
            self.spring_rate[i] = 0.0;
        }
    }

    fn ensure_scratch(&mut self) {
        let w = self.width;
        let h = self.height;
        let n = w * h;
        if self.head_old.len() != n {
            self.tx.resize(w.saturating_sub(1) * h, 0.0);
            self.ty.resize(w * h.saturating_sub(1), 0.0);
            self.head_old.resize(n, 0.0);
            self.k_col.resize(n, 0.0);
            self.sy_col.resize(n, 0.05);
            self.out_sum.resize(n, 0.0);
            self.scale.resize(n, 1.0);
        }
    }

    pub fn step(
        &mut self,
        strata: &Strata,
        surface_h: &mut [f32],
        ice_m: &[f32],
        rain_m_s: f32,
        evap_m_s: f32,
        ground_frozen: bool,
        borders: [&[BorderCondition]; 4],
        dt_s: f64,
    ) -> f64 {
        self.step_opts(strata, surface_h, ice_m, rain_m_s, evap_m_s, ground_frozen, borders, dt_s, true, dt_s, 1.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step_opts(
        &mut self,
        strata: &Strata,
        surface_h: &mut [f32],
        ice_m: &[f32],
        rain_m_s: f32,
        evap_m_s: f32,
        ground_frozen: bool,
        borders: [&[BorderCondition]; 4],
        dt_s: f64,
        do_lateral: bool,
        dt_lateral_s: f64,
        surf_scale: f32,
    ) -> f64 {
        let w = self.width;
        let h = self.height;
        let n = w * h;
        if w < 2 || h < 2 || dt_s <= 0.0 {
            return 0.0;
        }
        self.ensure_scratch();
        let xm = w - 1;
        let ym = h - 1;
        let dx = self.cell_m;
        let area_f = dx * dx;
        let area = (dx as f64) * (dx as f64);
        let dt = dt_s as f32;
        let mut evap_lost_m3 = 0.0f64;

        let frost_mult = if ground_frozen { 0.08 } else { 1.0 };
        let keep_dry = |h_cur: f32, add: f32| -> f32 {
            if surf_scale < 0.1 && h_cur <= 1.0e-4 && add < 1.0e-3 { 0.0 } else { add }
        };
        for i in 0..n {
            let (sy, k, por, k_surf_raw) = strata.column_props(i);
            self.sy_col[i] = sy;
            self.k_col[i] = k;

            let soil_h = strata.total_soil(i);
            let k_surf = k_surf_raw * frost_mult;
            let cap_gw = soil_h * sy;
            let sat_h = (self.water_m[i] / sy).min(soil_h);
            let unsat_h = (soil_h - sat_h).max(0.0);
            let vadose_cap = unsat_h * (por - sy).max(0.05);

            if rain_m_s > 0.0 && surface_h[i] < 0.005 {
                let rain_m = rain_m_s * dt;
                let infil_cap = (k_surf * 2.0 * dt).min(rain_m);
                let to_vadose = infil_cap.min((vadose_cap - self.vadose_m[i]).max(0.0));
                self.vadose_m[i] += to_vadose;
                let rem_infil = infil_cap - to_vadose;
                let to_gw = rem_infil.min((cap_gw - self.water_m[i]).max(0.0));
                self.water_m[i] += to_gw;
                let runoff = (rain_m - to_vadose - to_gw).max(0.0);
                let to_surf = keep_dry(surface_h[i], runoff * surf_scale);
                surface_h[i] += to_surf;
                self.cum_gw_out_m3 += (runoff - to_surf) as f64 * area;
                self.cum_infil_m3 += (to_vadose + to_gw) as f64 * area;
            } else if rain_m_s > 0.0 {
                let rain_m = rain_m_s * dt;
                let to_surf = keep_dry(surface_h[i], rain_m * surf_scale);
                surface_h[i] += to_surf;
                self.cum_gw_out_m3 += (rain_m - to_surf) as f64 * area;
            }

            if self.vadose_m[i] > vadose_cap * 0.55 && self.water_m[i] < cap_gw {
                let excess = self.vadose_m[i] - vadose_cap * 0.55;
                let perc = (k_surf * dt).min(excess).min(cap_gw - self.water_m[i]);
                self.vadose_m[i] -= perc;
                self.water_m[i] += perc;
            }

            if self.vadose_m[i] > vadose_cap {
                let overflow = self.vadose_m[i] - vadose_cap;
                let to_gw = overflow.min((cap_gw - self.water_m[i]).max(0.0));
                self.vadose_m[i] -= to_gw;
                self.water_m[i] += to_gw;
                let rem = self.vadose_m[i] - vadose_cap;
                if rem > 0.0 {
                    self.vadose_m[i] -= rem;
                    let to_surf = keep_dry(surface_h[i], rem * surf_scale);
                    surface_h[i] += to_surf;
                    self.cum_gw_out_m3 += (rem - to_surf) as f64 * area;
                    self.cum_spring_m3 += to_surf as f64 * area;
                }
            }

            let cur_head = strata.bedrock[i] + self.water_m[i] / sy;
            if cur_head > strata.z[i] {
                let excess_m = (cur_head - strata.z[i]) * sy;
                let exfil = excess_m.min(self.water_m[i]);
                self.water_m[i] -= exfil;
                let to_surf = keep_dry(surface_h[i], exfil * surf_scale);
                surface_h[i] += to_surf;
                self.cum_gw_out_m3 += (exfil - to_surf) as f64 * area;
                self.spring_rate[i] = exfil / dt.max(1.0e-3);
                self.cum_spring_m3 += to_surf as f64 * area;
            } else {
                self.spring_rate[i] = 0.0;
                let sh = surface_h[i];
                if sh > 1.0e-5 && self.water_m[i] < cap_gw {
                    let eta = strata.z[i] + sh;
                    let dh = (eta - cur_head).max(0.0);
                    let grad = (1.0 + dh / (strata.z[i] - cur_head + 0.25)).min(4.0);
                    let k_infil = if n > 4096 && sh > 0.02 {
                        k_surf.min(1.5e-6)
                    } else {
                        k_surf
                    };
                    let rate = k_infil * grad;
                    let max_take = (cap_gw - self.water_m[i]).max(0.0);
                    let inf = (rate * dt * surf_scale).min(sh * 0.25).min(max_take);
                    surface_h[i] -= inf;
                    self.water_m[i] += inf;
                    self.cum_infil_m3 += inf as f64 * area;
                }
            }

            if evap_m_s > 0.0 {
                let ice_damp = 1.0 - 0.88 * (ice_m[i] / 0.08).clamp(0.0, 1.0);
                let pot = evap_m_s * dt * ice_damp;
                if surface_h[i] > 1.0e-5 {
                    let e = (pot * surf_scale).min(surface_h[i]);
                    surface_h[i] -= e;
                    evap_lost_m3 += e as f64 * area;
                } else {
                    let et_pot = pot * 0.65;
                    let from_v = et_pot.min(self.vadose_m[i] * 0.5);
                    self.vadose_m[i] -= from_v;
                    evap_lost_m3 += from_v as f64 * area;
                    let rem_et = et_pot - from_v;
                    let d_wt = (strata.z[i] - (strata.bedrock[i] + self.water_m[i] / sy)).max(0.0);
                    if rem_et > 0.0 && d_wt < 1.2 {
                        let root_f = 1.0 - d_wt / 1.2;
                        let from_gw = (rem_et * root_f * 0.5).min(self.water_m[i]);
                        self.water_m[i] -= from_gw;
                        evap_lost_m3 += from_gw as f64 * area;
                    }
                }
            }

            let h0 = strata.bedrock[i] + self.water_m[i] / sy;
            self.head_old[i] = h0;
            self.head[i] = h0;
        }

        if do_lateral && dt_lateral_s > 0.0 {
        let dt_lat = dt_lateral_s as f32;
        let mut max_rate = 0.0f32;
        for i in 0..n {
            let sat_h = (self.water_m[i] / self.sy_col[i]).max(0.0);
            let r = self.k_col[i] * sat_h / self.sy_col[i].max(0.02);
            if r > max_rate {
                max_rate = r;
            }
        }
        let stiff = max_rate * dt_lat / area_f;
        let large = n > 4096;
        let n_sub = if large {
            1
        } else {
            ((stiff / 8.0).ceil() as usize).clamp(1, 16)
        };
        let gs_iters = if large { 4 } else { 24 };
        let gs_tol = if large { 5.0e-4 } else { 1.0e-5 };
        let dt_sub = dt_lat / (n_sub as f32);
        let inv_dt_area_f = area_f / dt_sub;
        let inv_dt_area = 0.98 * inv_dt_area_f;
        let dt_over_a = dt_sub / area_f;

        for _ in 0..n_sub {
            for i in 0..n {
                let h0 = strata.bedrock[i] + self.water_m[i] / self.sy_col[i];
                self.head_old[i] = h0;
                self.head[i] = h0;
            }

            for y in 0..h {
                let row = y * w;
                let frow = y * xm;
                for x in 0..xm {
                    let a = row + x;
                    let b = a + 1;
                    let (ka, kb) = (self.k_col[a], self.k_col[b]);
                    let kh = 2.0 * ka * kb / (ka + kb + 1.0e-12);
                    let ha = self.head_old[a];
                    let hb = self.head_old[b];
                    let b_up = if ha >= hb {
                        (ha - strata.bedrock[a]).max(0.0)
                    } else {
                        (hb - strata.bedrock[b]).max(0.0)
                    };
                    self.tx[frow + x] = if b_up > 1.0e-6 { kh * b_up } else { 0.0 };
                }
            }
            for y in 0..ym {
                let row = y * w;
                for x in 0..w {
                    let a = row + x;
                    let b = a + w;
                    let (ka, kb) = (self.k_col[a], self.k_col[b]);
                    let kh = 2.0 * ka * kb / (ka + kb + 1.0e-12);
                    let ha = self.head_old[a];
                    let hb = self.head_old[b];
                    let b_up = if ha >= hb {
                        (ha - strata.bedrock[a]).max(0.0)
                    } else {
                        (hb - strata.bedrock[b]).max(0.0)
                    };
                    self.ty[a] = if b_up > 1.0e-6 { kh * b_up } else { 0.0 };
                }
            }

            for _ in 0..gs_iters {
                let mut max_dh = 0.0f32;
                for y in 0..h {
                    let row = y * w;
                    let frow = y * xm;
                    for x in 0..w {
                        let i = row + x;
                        let cap = self.sy_col[i] * inv_dt_area_f;
                        let mut diag = cap;
                        let mut rhs = cap * self.head_old[i];
                        if x > 0 {
                            let t = self.tx[frow + x - 1];
                            if t > 0.0 {
                                diag += t;
                                rhs += t * self.head[i - 1];
                            }
                        }
                        if x < xm {
                            let t = self.tx[frow + x];
                            if t > 0.0 {
                                diag += t;
                                rhs += t * self.head[i + 1];
                            }
                        }
                        if y > 0 {
                            let t = self.ty[i - w];
                            if t > 0.0 {
                                diag += t;
                                rhs += t * self.head[i - w];
                            }
                        }
                        if y < ym {
                            let t = self.ty[i];
                            if t > 0.0 {
                                diag += t;
                                rhs += t * self.head[i + w];
                            }
                        }
                        let h_new = (rhs / diag.max(1.0e-12)).max(strata.bedrock[i]);
                        let d = (h_new - self.head[i]).abs();
                        if d > max_dh {
                            max_dh = d;
                        }
                        self.head[i] = h_new;
                    }
                }
                if max_dh < gs_tol {
                    break;
                }
            }

            let face_q = |t: f32, a: usize, b: usize| -> f32 {
                let q_raw = t * (self.head[a] - self.head[b]);
                if !large {
                    return q_raw;
                }
                let dh0 = self.head_old[a] - self.head_old[b];
                if q_raw * dh0 <= 0.0 {
                    return 0.0;
                }
                let sy_h = (self.sy_col[a] * self.sy_col[b]) / (self.sy_col[a] + self.sy_col[b]).max(1.0e-6);
                let q_eq = 0.22 * dh0.abs() * sy_h * inv_dt_area_f;
                q_raw.clamp(-q_eq, q_eq)
            };

            self.out_sum.fill(0.0);
            for y in 0..h {
                let row = y * w;
                let frow = y * xm;
                for x in 0..xm {
                    let t = self.tx[frow + x];
                    if t > 0.0 {
                        let a = row + x;
                        let b = a + 1;
                        let q = face_q(t, a, b);
                        if q > 0.0 {
                            self.out_sum[a] += q;
                        } else if q < 0.0 {
                            self.out_sum[b] -= q;
                        }
                    }
                }
            }
            for y in 0..ym {
                let row = y * w;
                for x in 0..w {
                    let t = self.ty[row + x];
                    if t > 0.0 {
                        let a = row + x;
                        let b = a + w;
                        let q = face_q(t, a, b);
                        if q > 0.0 {
                            self.out_sum[a] += q;
                        } else if q < 0.0 {
                            self.out_sum[b] -= q;
                        }
                    }
                }
            }

            let mut any_clamped = false;
            for i in 0..n {
                let out = self.out_sum[i];
                if out > 0.0 {
                    let max_out = self.water_m[i] * inv_dt_area;
                    if out > max_out {
                        self.scale[i] = (max_out / out).clamp(0.0, 1.0);
                        any_clamped = true;
                    } else {
                        self.scale[i] = 1.0;
                    }
                } else {
                    self.scale[i] = 1.0;
                }
            }

            for y in 0..h {
                let row = y * w;
                let frow = y * xm;
                for x in 0..xm {
                    let t = self.tx[frow + x];
                    if t > 0.0 {
                        let a = row + x;
                        let b = a + 1;
                        let q = face_q(t, a, b);
                        if q != 0.0 {
                            let qs = if !any_clamped {
                                q
                            } else if q > 0.0 {
                                q * self.scale[a]
                            } else {
                                q * self.scale[b]
                            };
                            let dw = qs * dt_over_a;
                            self.water_m[a] -= dw;
                            self.water_m[b] += dw;
                        }
                    }
                }
            }
            for y in 0..ym {
                let row = y * w;
                for x in 0..w {
                    let t = self.ty[row + x];
                    if t > 0.0 {
                        let a = row + x;
                        let b = a + w;
                        let q = face_q(t, a, b);
                        if q != 0.0 {
                            let qs = if !any_clamped {
                                q
                            } else if q > 0.0 {
                                q * self.scale[a]
                            } else {
                                q * self.scale[b]
                            };
                            let dw = qs * dt_over_a;
                            self.water_m[a] -= dw;
                            self.water_m[b] += dw;
                        }
                    }
                }
            }

            let drain_edge = |water_m: &mut [f32], k_col: &[f32], sy_col: &[f32], i: usize| -> f64 {
                let b_sat = (water_m[i] / sy_col[i]).max(0.0);
                let k_drain = k_col[i] * b_sat * 0.02 * dx * dt_over_a;
                let out = k_drain.min(water_m[i] * 0.25);
                water_m[i] -= out;
                out as f64 * area
            };

            for y in 0..h {
                if matches!(borders[0][y], BorderCondition::Open) {
                    self.cum_gw_out_m3 += drain_edge(&mut self.water_m, &self.k_col, &self.sy_col, y * w);
                }
                if matches!(borders[1][y], BorderCondition::Open) {
                    self.cum_gw_out_m3 += drain_edge(&mut self.water_m, &self.k_col, &self.sy_col, y * w + xm);
                }
            }
            for x in 0..w {
                let skip_w = x == 0 && matches!(borders[0][0], BorderCondition::Open);
                let skip_e = x == xm && matches!(borders[1][0], BorderCondition::Open);
                if matches!(borders[2][x], BorderCondition::Open) && !skip_w && !skip_e {
                    self.cum_gw_out_m3 += drain_edge(&mut self.water_m, &self.k_col, &self.sy_col, x);
                }
                let skip_sw = x == 0 && matches!(borders[0][ym], BorderCondition::Open);
                let skip_se = x == xm && matches!(borders[1][ym], BorderCondition::Open);
                if matches!(borders[3][x], BorderCondition::Open) && !skip_sw && !skip_se {
                    self.cum_gw_out_m3 += drain_edge(&mut self.water_m, &self.k_col, &self.sy_col, ym * w + x);
                }
            }
        }
        }

        if do_lateral {
            for i in 0..n {
                if self.water_m[i] < 0.0 {
                    self.water_m[i] = 0.0;
                }
                let sy = self.sy_col[i];
                let cur_head = strata.bedrock[i] + self.water_m[i] / sy;
                if cur_head > strata.z[i] {
                    let excess = ((cur_head - strata.z[i]) * sy).min(self.water_m[i]);
                    self.water_m[i] -= excess;
                    let to_surf = keep_dry(surface_h[i], excess * surf_scale);
                    surface_h[i] += to_surf;
                    self.cum_gw_out_m3 += (excess - to_surf) as f64 * area;
                    self.spring_rate[i] += excess / dt.max(1.0e-3);
                    self.cum_spring_m3 += to_surf as f64 * area;
                }
                let sat_h = self.water_m[i] / sy;
                self.head[i] = strata.bedrock[i] + sat_h;
                let unsat_h = (strata.total_soil(i) - sat_h).max(0.0);
                self.moisture[i] = compute_moisture(strata.z[i], self.head[i], self.vadose_m[i], unsat_h, surface_h[i]);
            }
        }

        evap_lost_m3
    }

    pub fn total_volume_m3(&self) -> f64 {
        let area = (self.cell_m as f64) * (self.cell_m as f64);
        let s: f64 = self.water_m.iter().zip(&self.vadose_m).map(|(&a, &b)| (a as f64) + (b as f64)).sum();
        s * area
    }
}

#[inline]
fn compute_moisture(z: f32, head: f32, vadose_m: f32, unsat_h: f32, surface_h: f32) -> f32 {
    if surface_h >= 0.005 {
        return 1.0;
    }
    let d_wt = (z - head).max(0.0);
    let cap = (-d_wt / 0.85).exp();
    let v_sat = if unsat_h > 0.02 {
        (vadose_m / (unsat_h * 0.25)).clamp(0.0, 1.0)
    } else {
        1.0
    };
    (cap.max(v_sat * 0.85)).clamp(0.0, 1.0)
}
