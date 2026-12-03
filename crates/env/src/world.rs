use crate::climate::{ClimateProfile, ClimateState, ICE_DENSITY_RATIO, WeatherState};
use crate::erosion::Erosion;
use crate::groundwater::Groundwater;
use crate::primitives::{BorderCondition, FaceControl, FaceDir, SurfaceMod};
use crate::strata::{Material, Strata};
use crate::water::{Water, WaterMetrics};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StepProfile {
    pub climate_s: f64,
    pub groundwater_s: f64,
    pub water_s: f64,
    pub erosion_s: f64,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct EnvConfig {
    pub cell_m: f32,
    pub climate: ClimateProfile,
    pub seed: u64,
    pub start_day: f64,
    pub initial_wt_depth: f32,
    pub morph_scale: f32,
    pub enable_weather: bool,
    pub enable_groundwater: bool,
    pub enable_erosion: bool,
    pub threads: usize,
}

impl Default for EnvConfig {
    fn default() -> Self {
        Self {
            cell_m: 1.0,
            climate: ClimateProfile::boreal_continental(),
            seed: 42,
            start_day: 110.0,
            initial_wt_depth: 0.65,
            morph_scale: 1.0,
            enable_weather: true,
            enable_groundwater: true,
            enable_erosion: true,
            threads: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConservationReport {
    pub initial_water_m3: f64,
    pub current_water_m3: f64,
    pub net_water_flux_m3: f64,
    pub water_error_m3: f64,
    pub water_rel_error: f64,
    pub initial_sediment_m3: [f64; 4],
    pub current_sediment_m3: [f64; 4],
    pub sediment_error_m3: [f64; 4],
    pub max_sediment_rel_error: f64,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct EnvWorld {
    pub width: usize,
    pub height: usize,
    pub cell_m: f32,
    pub strata: Strata,
    pub water: Water,
    pub groundwater: Groundwater,
    pub erosion: Erosion,
    pub climate: ClimateState,
    pub enable_groundwater: bool,
    pub enable_erosion: bool,
    pub initial_water_m3: f64,
    pub initial_sediment_m3: [f64; 4],
    pub cum_manual_water_m3: f64,
    pub cum_manual_sed_m3: [f64; 4],
    pub profile: StepProfile,
    slow_accum_s: f64,
    #[serde(default)]
    slow_rain_m: f32,
    #[serde(default)]
    slow_evap_m: f32,
}

impl Clone for EnvWorld {
    fn clone(&self) -> Self {
        Self {
            width: self.width,
            height: self.height,
            cell_m: self.cell_m,
            strata: self.strata.clone(),
            water: self.water.clone(),
            groundwater: self.groundwater.clone(),
            erosion: self.erosion.clone(),
            climate: self.climate.clone(),
            enable_groundwater: self.enable_groundwater,
            enable_erosion: self.enable_erosion,
            initial_water_m3: self.initial_water_m3,
            initial_sediment_m3: self.initial_sediment_m3,
            cum_manual_water_m3: self.cum_manual_water_m3,
            cum_manual_sed_m3: self.cum_manual_sed_m3,
            profile: self.profile,
            slow_accum_s: self.slow_accum_s,
            slow_rain_m: self.slow_rain_m,
            slow_evap_m: self.slow_evap_m,
        }
    }

    fn clone_from(&mut self, src: &Self) {
        self.width = src.width;
        self.height = src.height;
        self.cell_m = src.cell_m;
        self.strata.clone_from(&src.strata);
        self.water.clone_from(&src.water);
        self.groundwater.clone_from(&src.groundwater);
        self.erosion.clone_from(&src.erosion);
        self.climate.clone_from(&src.climate);
        self.enable_groundwater = src.enable_groundwater;
        self.enable_erosion = src.enable_erosion;
        self.initial_water_m3 = src.initial_water_m3;
        self.initial_sediment_m3 = src.initial_sediment_m3;
        self.cum_manual_water_m3 = src.cum_manual_water_m3;
        self.cum_manual_sed_m3 = src.cum_manual_sed_m3;
        self.profile = src.profile;
        self.slow_accum_s = src.slow_accum_s;
        self.slow_rain_m = src.slow_rain_m;
        self.slow_evap_m = src.slow_evap_m;
    }
}

impl EnvWorld {
    pub fn from_dem(width: usize, height: usize, surface: &[f32], cfg: EnvConfig) -> Self {
        let strata = Strata::from_dem_default(width, height, surface, cfg.cell_m);
        Self::from_strata(strata, cfg)
    }

    pub fn from_strata(strata: Strata, cfg: EnvConfig) -> Self {
        let width = strata.width;
        let height = strata.height;
        let cell_m = cfg.cell_m;
        let mut water = Water::new(width, height, cell_m);
        water.threads = cfg.threads.max(1);
        let groundwater = Groundwater::new(&strata, cell_m, cfg.initial_wt_depth);
        let mut erosion = Erosion::new(width, height, cell_m);
        erosion.morph_scale = cfg.morph_scale;
        let mut climate = ClimateState::new(width, height, cfg.climate, cfg.seed, cfg.start_day);
        climate.weather_enabled = cfg.enable_weather;

        let mut world = Self {
            width,
            height,
            cell_m,
            strata,
            water,
            groundwater,
            erosion,
            climate,
            enable_groundwater: cfg.enable_groundwater,
            enable_erosion: cfg.enable_erosion,
            initial_water_m3: 0.0,
            initial_sediment_m3: [0.0; 4],
            cum_manual_water_m3: 0.0,
            cum_manual_sed_m3: [0.0; 4],
            profile: StepProfile::default(),
            slow_accum_s: 0.0,
            slow_rain_m: 0.0,
            slow_evap_m: 0.0,
        };
        world.reset_conservation_baseline();
        world
    }

    pub fn reset_conservation_baseline(&mut self) {
        self.water.cum_inflow_m3 = 0.0;
        self.water.cum_outflow_m3 = 0.0;
        self.groundwater.cum_gw_out_m3 = 0.0;
        self.climate.cum_precip_m3 = 0.0;
        self.climate.cum_evap_m3 = 0.0;
        self.erosion.cum_sed_out_m3 = [0.0; 4];
        self.cum_manual_water_m3 = 0.0;
        self.cum_manual_sed_m3 = [0.0; 4];
        self.slow_rain_m = 0.0;
        self.slow_evap_m = 0.0;
        self.initial_water_m3 = self.total_water_m3();
        self.initial_sediment_m3 = self.total_sediment_m3();
    }

    pub fn cell_area(&self) -> f64 {
        (self.cell_m as f64) * (self.cell_m as f64)
    }

    pub fn total_water_m3(&self) -> f64 {
        let a = self.cell_area();
        self.water.total_volume_m3()
            + self.groundwater.total_volume_m3()
            + self.climate.snow_volume_m3(a)
            + self.climate.ice_water_volume_m3(a)
    }

    pub fn total_sediment_m3(&self) -> [f64; 4] {
        let a = self.cell_area();
        let bed = self.strata.total_material_volumes(a);
        let susp = self.erosion.suspended_volumes_m3();
        [
            bed[0] + susp[0],
            bed[1] + susp[1],
            bed[2] + susp[2],
            bed[3] + susp[3],
        ]
    }

    pub fn add_surface_water(&mut self, x: usize, y: usize, depth_m: f32) {
        if x < self.width && y < self.height && depth_m != 0.0 {
            let i = y * self.width + x;
            let old = self.water.h[i];
            let next = (old + depth_m).max(0.0);
            self.water.h[i] = next;
            self.cum_manual_water_m3 += (next - old) as f64 * self.cell_area();
        }
    }

    pub fn set_face_control(&mut self, x: usize, y: usize, dir: FaceDir, ctrl: FaceControl) {
        self.water.set_face_control(x, y, dir, ctrl);
    }

    pub fn set_surface_mod(&mut self, x: usize, y: usize, m: SurfaceMod) {
        if x < self.width && y < self.height {
            self.water.surface_mod[y * self.width + x] = m;
        }
    }

    pub fn set_all_borders(&mut self, cond: BorderCondition) {
        self.water.set_all_borders(cond);
    }

    pub fn set_border_closed(&mut self, x: usize, y: usize) {
        self.water.set_border_closed(x, y);
    }

    pub fn set_border_inflow(&mut self, x: usize, y: usize, q_m3_s: f32) {
        self.water.set_border_inflow(x, y, q_m3_s);
    }

    pub fn excavate(&mut self, x: usize, y: usize, dz: f32) -> [f32; 4] {
        if x >= self.width || y >= self.height || dz <= 0.0 {
            return [0.0; 4];
        }
        let i = y * self.width + x;
        let taken = self.strata.excavate(i, dz);
        let a = self.cell_area();
        for mi in 0..4 {
            self.cum_manual_sed_m3[mi] -= taken[mi] as f64 * a;
        }
        taken
    }

    pub fn harvest_material(&mut self, x: usize, y: usize, material: Material, dz: f32) -> f32 {
        if x >= self.width || y >= self.height || dz <= 0.0 {
            return 0.0;
        }
        let i = y * self.width + x;
        let taken = self.strata.harvest_material(i, material, dz);
        if taken > 0.0 {
            self.cum_manual_sed_m3[material.idx()] -= taken as f64 * self.cell_area();
        }
        taken
    }

    pub fn deposit(&mut self, x: usize, y: usize, material: Material, dz: f32) {
        if x >= self.width || y >= self.height || dz <= 0.0 {
            return;
        }
        let i = y * self.width + x;
        self.strata.deposit(i, material, dz);
        self.cum_manual_sed_m3[material.idx()] += dz as f64 * self.cell_area();
    }

    pub fn shift_bedrock(&mut self, x: usize, y: usize, dz: f32) {
        if x >= self.width || y >= self.height || !dz.is_finite() || dz == 0.0 {
            return;
        }
        let i = y * self.width + x;
        self.strata.bedrock[i] = (self.strata.bedrock[i] + dz).max(-50.0);
        self.strata.recompute_z(i);
    }

    pub fn lower_bedrock_to(&mut self, x: usize, y: usize, target_z: f32) {
        if x >= self.width || y >= self.height || !target_z.is_finite() {
            return;
        }
        let i = y * self.width + x;
        if self.strata.z[i] > target_z {
            self.strata.bedrock[i] = (self.strata.bedrock[i] - (self.strata.z[i] - target_z)).max(-50.0);
            self.strata.recompute_z(i);
        }
    }

    pub fn fertility_at(&self, x: usize, y: usize) -> f32 {
        let i = y * self.width + x;
        let soil_f = self.strata.surface_fertility(i);
        let moist = self.groundwater.moisture[i];
        (soil_f * (0.25 + 0.75 * moist)).clamp(0.0, 1.0)
    }

    pub fn critical_shear(&self, i: usize) -> f32 {
        let root = self.water.surface_mod[i].root_binding.max(1.0);
        let act = self.strata.active_thickness(i);
        if act <= 1.0e-5 {
            return 4.5 * root;
        }
        let mut sum = 0.0f32;
        for m in 0..4 {
            sum += (self.strata.active[m][i] / act) * crate::strata::PROPS[m].tau_crit;
        }
        sum * root
    }

    pub fn weather_now(&self) -> WeatherState {
        self.climate.sample_weather(self.climate.time_s)
    }

    pub fn step(&mut self, dt_s: f64) -> WaterMetrics {
        self.step_coupled(dt_s, dt_s)
    }

    pub fn step_macro(&mut self, dt_s: f64, max_hyd_s: f64) -> WaterMetrics {
        self.step_coupled(dt_s, max_hyd_s.min(dt_s))
    }

    pub fn equilibrate_river(&mut self, max_s: f64) -> WaterMetrics {
        let mut done = 0.0f64;
        let mut metrics = WaterMetrics::default();
        while done < max_s {
            let chunk = 15.0f64.min(max_s - done);
            metrics = self.water.step(&self.strata, &self.climate.ice_m, 1.0, chunk);
            done += chunk;
            if done >= 45.0 && metrics.max_dh_dt < 0.012 {
                break;
            }
        }
        self.groundwater.equilibrate_with_surface(&self.strata, &self.water.h);
        self.reset_conservation_baseline();
        metrics
    }

    fn step_coupled(&mut self, dt_s: f64, max_hyd_s: f64) -> WaterMetrics {
        if dt_s <= 0.0 {
            return WaterMetrics::default();
        }
        let t0 = Instant::now();
        let w_state = self.climate.sample_weather_for_dt(self.climate.time_s, dt_s);
        self.climate.update_ground_temp(w_state.temp_c, dt_s);
        let dt_f = dt_s as f32;
        let n = self.width * self.height;
        let area = self.cell_area();

        let total_rain_m_s = w_state.rain_m_s;
        if w_state.snow_swe_m_s > 0.0 {
            let add = w_state.snow_swe_m_s * dt_f;
            for i in 0..n {
                self.climate.snow_swe[i] += add;
            }
            self.climate.cum_precip_m3 += (add as f64) * area * (n as f64);
        }

        let large = n > 4096;
        let surf_scale = if large && max_hyd_s < dt_s {
            (max_hyd_s / dt_s).clamp(1.0e-5, 1.0) as f32
        } else {
            1.0
        };

        if self.climate.weather_enabled {
            let temp = w_state.temp_c;
            if temp > 0.0 {
                let melt_pot = 4.5e-8 * temp * dt_f;
                for i in 0..n {
                    let sw = self.climate.snow_swe[i];
                    if sw > 0.0 {
                        let m = sw.min(melt_pot);
                        self.climate.snow_swe[i] -= m;
                        let to_surf = if surf_scale < 0.1 && self.water.h[i] <= 1.0e-4 && m * surf_scale < 1.0e-3 {
                            0.0
                        } else {
                            m * surf_scale
                        };
                        self.water.h[i] += to_surf;
                        self.groundwater.cum_gw_out_m3 += (m - to_surf) as f64 * area;
                    }
                }
            }
            if temp < -0.2 || temp > 0.2 {
                for i in 0..n {
                    if temp < -0.2 && self.water.h[i] > 0.025 {
                        let speed = self.water.vx[i].hypot(self.water.vy[i]);
                        let ww = self.water.whitewater[i];
                        let flow_damp = 1.0 / (1.0 + (speed / 0.22).powi(3) + 18.0 * ww);
                        let ice_cur = self.climate.ice_m[i];
                        let total_col = self.water.h[i] + ice_cur * ICE_DENSITY_RATIO;
                        let ice_cap = (0.70 * total_col / ICE_DENSITY_RATIO).min(0.65);
                        if ice_cur < ice_cap {
                            let base = ice_cur + 0.03;
                            let next = (base * base + 2.0 * 2.8e-9 * (-temp) * flow_damp * dt_f).sqrt() - 0.03;
                            let grow_ice = (next - ice_cur).max(0.0);
                            let add_ice = grow_ice.min((ice_cap - ice_cur).max(0.0));
                            let liquid_need = (add_ice * ICE_DENSITY_RATIO).min((self.water.h[i] - 0.015).max(0.0));
                            if liquid_need > 0.0 {
                                self.water.h[i] -= liquid_need;
                                self.climate.ice_m[i] += liquid_need / ICE_DENSITY_RATIO;
                            }
                        }
                    } else if temp > 0.2 && self.climate.ice_m[i] > 0.0 {
                        let speed = self.water.vx[i].hypot(self.water.vy[i]);
                        let ww = self.water.whitewater[i];
                        let melt_mult = 1.0 + 3.0 * speed + 6.0 * ww;
                        let melt_ice = (4.5e-8 * temp * melt_mult * dt_f).min(self.climate.ice_m[i]);
                        self.climate.ice_m[i] -= melt_ice;
                        self.water.h[i] += melt_ice * ICE_DENSITY_RATIO;
                    }
                }
            }
        }
        self.profile.climate_s += t0.elapsed().as_secs_f64();

        let t1 = Instant::now();
        let (do_slow, slow_dt) = if !large {
            (true, dt_s)
        } else {
            self.slow_accum_s += dt_s;
            if self.slow_accum_s >= crate::climate::DAY_S * 0.99 {
                let d = self.slow_accum_s;
                self.slow_accum_s = 0.0;
                (true, d)
            } else {
                (false, 0.0)
            }
        };
        if self.enable_groundwater {
            if large {
                self.slow_rain_m += total_rain_m_s * dt_f;
                self.slow_evap_m += w_state.evap_m_s * dt_f;
            }
            if !large || do_slow {
                let (gw_dt, gw_rain_rate, gw_evap_rate) = if large {
                    let rm = self.slow_rain_m;
                    let em = self.slow_evap_m;
                    self.slow_rain_m = 0.0;
                    self.slow_evap_m = 0.0;
                    if rm > 0.0 {
                        self.climate.cum_precip_m3 += (rm as f64) * area * (n as f64);
                    }
                    (slow_dt, rm / slow_dt as f32, em / slow_dt as f32)
                } else {
                    if total_rain_m_s > 0.0 {
                        self.climate.cum_precip_m3 += (total_rain_m_s as f64) * dt_s * area * (n as f64);
                    }
                    (dt_s, total_rain_m_s, w_state.evap_m_s)
                };
                let ground_frozen = self.climate.ground_temp_c < -1.0;
                let borders = [
                    self.water.border_west.as_slice(),
                    self.water.border_east.as_slice(),
                    self.water.border_north.as_slice(),
                    self.water.border_south.as_slice(),
                ];
                let evap = self.groundwater.step_opts(
                    &self.strata,
                    &mut self.water.h,
                    &self.climate.ice_m,
                    gw_rain_rate,
                    gw_evap_rate,
                    ground_frozen,
                    borders,
                    gw_dt,
                    do_slow,
                    slow_dt,
                    surf_scale,
                );
                self.climate.cum_evap_m3 += evap;
            }
        } else {
            if total_rain_m_s > 0.0 {
                self.climate.cum_precip_m3 += (total_rain_m_s as f64) * dt_s * area * (n as f64);
                let add = total_rain_m_s * dt_f;
                for i in 0..n {
                    self.water.h[i] += add;
                }
            }
            if w_state.evap_m_s > 0.0 {
                let mut evap_sum = 0.0f64;
                for i in 0..n {
                    if self.water.h[i] > 0.0 {
                        let ice_damp = 1.0 - 0.88 * (self.climate.ice_m[i] / 0.08).clamp(0.0, 1.0);
                        let e = (w_state.evap_m_s * dt_f * ice_damp).min(self.water.h[i]);
                        self.water.h[i] -= e;
                        evap_sum += e as f64 * area;
                    }
                }
                self.climate.cum_evap_m3 += evap_sum;
            }
        }
        self.profile.groundwater_s += t1.elapsed().as_secs_f64();

        let t2 = Instant::now();
        let inflow_mult = if self.climate.weather_enabled {
            w_state.inflow_scale
        } else {
            1.0
        };
        let mut metrics = WaterMetrics::default();
        if max_hyd_s >= dt_s {
            metrics = self.water.step(&self.strata, &self.climate.ice_m, inflow_mult, dt_s);
        } else if large {
            metrics = self.water.step(&self.strata, &self.climate.ice_m, inflow_mult, max_hyd_s);
        } else {
            let mut done = 0.0f64;
            let chunk = 30.0f64.min(max_hyd_s).max(5.0);
            while done < max_hyd_s {
                let step_h = chunk.min(max_hyd_s - done);
                let v0 = self.water.total_volume_m3();
                let in0 = self.water.cum_inflow_m3;
                metrics = self.water.step(&self.strata, &self.climate.ice_m, inflow_mult, step_h);
                done += step_h;
                let v1 = self.water.total_volume_m3();
                let din = (self.water.cum_inflow_m3 - in0).abs().max(1.0e-3);
                if done >= 30.0 && (v1 - v0).abs() / din < 0.01 && metrics.max_dh_dt < 1.0e-3 {
                    break;
                }
            }
        }
        self.profile.water_s += t2.elapsed().as_secs_f64();

        let t3 = Instant::now();
        if self.enable_erosion && do_slow {
            let er_chunks = if large {
                1
            } else {
                (slow_dt / 3600.0).ceil().clamp(1.0, 4.0) as usize
            };
            let er_dt = slow_dt / er_chunks as f64;
            for _ in 0..er_chunks {
                self.erosion.step(&mut self.strata, &self.water, er_dt);
            }
        }
        self.profile.erosion_s += t3.elapsed().as_secs_f64();

        self.climate.time_s += dt_s;
        metrics
    }

    pub fn conservation_report(&self) -> ConservationReport {
        let cur_w = self.total_water_m3();
        let net_w = self.water.cum_inflow_m3
            + self.climate.cum_precip_m3
            + self.cum_manual_water_m3
            - self.water.cum_outflow_m3
            - self.groundwater.cum_gw_out_m3
            - self.climate.cum_evap_m3;
        let expected_w = self.initial_water_m3 + net_w;
        let err_w = cur_w - expected_w;
        let scale_w = self
            .initial_water_m3
            .abs()
            .max(cur_w.abs())
            .max(self.water.cum_inflow_m3 + self.climate.cum_precip_m3)
            .max(1.0);

        let cur_s = self.total_sediment_m3();
        let mut err_s = [0.0f64; 4];
        let mut max_rel_s = 0.0f64;
        for mi in 0..4 {
            let exp_s = self.initial_sediment_m3[mi] + self.cum_manual_sed_m3[mi] - self.erosion.cum_sed_out_m3[mi];
            err_s[mi] = cur_s[mi] - exp_s;
            let sc = self.initial_sediment_m3[mi].abs().max(cur_s[mi].abs()).max(1.0);
            let rel = err_s[mi].abs() / sc;
            if rel > max_rel_s {
                max_rel_s = rel;
            }
        }

        ConservationReport {
            initial_water_m3: self.initial_water_m3,
            current_water_m3: cur_w,
            net_water_flux_m3: net_w,
            water_error_m3: err_w,
            water_rel_error: err_w.abs() / scale_w,
            initial_sediment_m3: self.initial_sediment_m3,
            current_sediment_m3: cur_s,
            sediment_error_m3: err_s,
            max_sediment_rel_error: max_rel_s,
        }
    }
}
