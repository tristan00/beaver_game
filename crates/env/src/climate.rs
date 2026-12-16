pub const YEAR_DAYS: f64 = 365.0;
pub const DAY_S: f64 = 86_400.0;
pub const ICE_DENSITY_RATIO: f32 = 0.917;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum WeatherKind {
    Clear,
    Cloudy,
    Rain,
    Storm,
    Snow,
    Blizzard,
}

impl WeatherKind {
    pub fn name(self) -> &'static str {
        match self { Self::Clear => "Clear", Self::Cloudy => "Cloudy", Self::Rain => "Rain",
            Self::Storm => "Storm", Self::Snow => "Snow", Self::Blizzard => "Blizzard" }
    }
}

pub const FROZEN_GROUND_C: f32 = -1.0;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ClimateProfile {
    pub temp_c: [f32; 12],
    pub precip_mm: [f32; 12],
    pub evap_mm: [f32; 12],
    pub runoff_mm: [f32; 12],
}

impl ClimateProfile {
    pub fn boreal_continental() -> Self {
        Self {
            temp_c: [-14.0, -11.5, -4.6, 2.5, 10.1, 16.4, 19.6, 19.0, 14.2, 6.5, -1.5, -9.8],
            precip_mm: [24.0, 21.0, 31.0, 54.0, 83.0, 98.0, 104.0, 94.0, 106.0, 75.0, 46.0, 30.0],
            evap_mm: [9.0, 15.0, 36.0, 67.0, 99.0, 116.0, 125.0, 110.0, 73.0, 41.0, 20.0, 10.0],
            runoff_mm: [12.0, 9.0, 17.0, 49.0, 36.0, 19.0, 13.0, 8.0, 14.0, 19.0, 15.0, 14.0],
        }
    }

    pub fn nordic_wet() -> Self {
        Self {
            temp_c: [-3.8, -3.7, -1.7, 2.5, 7.7, 11.5, 13.7, 12.7, 9.1, 4.3, 0.3, -2.9],
            precip_mm: [143.0, 102.0, 91.0, 78.0, 90.0, 106.0, 108.0, 129.0, 131.0, 142.0, 141.0, 131.0],
            evap_mm: [7.0, 12.0, 27.0, 50.0, 83.0, 97.0, 99.0, 74.0, 40.0, 19.0, 8.0, 5.0],
            runoff_mm: [79.0, 63.0, 71.0, 148.0, 119.0, 61.0, 46.0, 43.0, 66.0, 93.0, 104.0, 98.0],
        }
    }

    pub fn annual_runoff_mm(&self) -> f32 {
        self.runoff_mm.iter().sum()
    }

    pub fn mean_monthly_runoff_mm(&self) -> f32 {
        (self.annual_runoff_mm() / 12.0).max(1.0)
    }

    pub fn sample_monthly(values: &[f32; 12], day_of_year: f64) -> f32 {
        let m = (day_of_year.rem_euclid(YEAR_DAYS) / (YEAR_DAYS / 12.0)) - 0.5;
        let a = m.floor();
        let t = (m - a) as f32;
        let s = t * t * (3.0 - 2.0 * t);
        let i0 = (a as i64).rem_euclid(12) as usize;
        let i1 = (i0 + 1) % 12;
        values[i0] + (values[i1] - values[i0]) * s
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WeatherState {
    pub day_of_year: f64,
    pub temp_c: f32,
    pub ground_temp_c: f32,
    pub rain_m_s: f32,
    pub snow_swe_m_s: f32,
    pub evap_m_s: f32,
    pub inflow_scale: f32,
    pub kind: WeatherKind,
    pub cloud: f32,
    pub wind: f32,
    pub feels_c: f32,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct ClimateState {
    pub profile: ClimateProfile,
    pub seed: u64,
    pub time_s: f64,
    pub start_day: f64,
    pub ground_temp_c: f32,
    pub weather_enabled: bool,
    pub precip_scale: f32,
    pub evap_scale: f32,
    pub temp_offset_c: f32,
    pub snow_swe: Vec<f32>,
    pub ice_m: Vec<f32>,
    pub cum_precip_m3: f64,
    pub cum_evap_m3: f64,
}

impl Clone for ClimateState {
    fn clone(&self) -> Self {
        Self {
            profile: self.profile,
            seed: self.seed,
            time_s: self.time_s,
            start_day: self.start_day,
            ground_temp_c: self.ground_temp_c,
            weather_enabled: self.weather_enabled,
            precip_scale: self.precip_scale,
            evap_scale: self.evap_scale,
            temp_offset_c: self.temp_offset_c,
            snow_swe: self.snow_swe.clone(),
            ice_m: self.ice_m.clone(),
            cum_precip_m3: self.cum_precip_m3,
            cum_evap_m3: self.cum_evap_m3,
        }
    }

    fn clone_from(&mut self, src: &Self) {
        self.profile = src.profile;
        self.seed = src.seed;
        self.time_s = src.time_s;
        self.start_day = src.start_day;
        self.ground_temp_c = src.ground_temp_c;
        self.weather_enabled = src.weather_enabled;
        self.precip_scale = src.precip_scale;
        self.evap_scale = src.evap_scale;
        self.temp_offset_c = src.temp_offset_c;
        self.snow_swe.clone_from(&src.snow_swe);
        self.ice_m.clone_from(&src.ice_m);
        self.cum_precip_m3 = src.cum_precip_m3;
        self.cum_evap_m3 = src.cum_evap_m3;
    }
}

impl ClimateState {
    pub fn new(width: usize, height: usize, profile: ClimateProfile, seed: u64, start_day: f64) -> Self {
        let n = width * height;
        let t0 = ClimateProfile::sample_monthly(&profile.temp_c, start_day);
        Self {
            profile,
            seed,
            time_s: 0.0,
            start_day,
            ground_temp_c: t0,
            weather_enabled: true,
            precip_scale: 1.0,
            evap_scale: 1.0,
            temp_offset_c: 0.0,
            snow_swe: vec![0.0; n],
            ice_m: vec![0.0; n],
            cum_precip_m3: 0.0,
            cum_evap_m3: 0.0,
        }
    }

    pub fn current_day(&self) -> f64 {
        self.start_day + self.time_s / DAY_S
    }

    pub fn sample_weather(&self, time_s: f64) -> WeatherState {
        self.sample_weather_for_dt(time_s, 0.0)
    }

    pub fn atmosphere(&self) -> Atmosphere {
        Atmosphere { profile: self.profile, seed: self.seed, start_day: self.start_day, weather_enabled: self.weather_enabled,
            precip_scale: self.precip_scale, evap_scale: self.evap_scale, temp_offset_c: self.temp_offset_c }
    }

    pub fn sample_weather_for_dt(&self, time_s: f64, dt_s: f64) -> WeatherState {
        self.atmosphere().sample(time_s, dt_s)
    }

    pub fn snow_volume_m3(&self, cell_area: f64) -> f64 {
        let s: f64 = self.snow_swe.iter().map(|&v| v as f64).sum();
        s * cell_area
    }

    pub fn ice_water_volume_m3(&self, cell_area: f64) -> f64 {
        let s: f64 = self.ice_m.iter().map(|&v| v as f64).sum();
        s * (ICE_DENSITY_RATIO as f64) * cell_area
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Atmosphere {
    pub profile: ClimateProfile,
    pub seed: u64,
    pub start_day: f64,
    pub weather_enabled: bool,
    pub precip_scale: f32,
    pub evap_scale: f32,
    pub temp_offset_c: f32,
}

impl Atmosphere {
    fn temperature(&self, day: f64, dt_s: f64) -> f32 {
        let doy = day.rem_euclid(YEAR_DAYS);
        let base_t = ClimateProfile::sample_monthly(&self.profile.temp_c, doy);
        let diurnal_scale = if dt_s >= DAY_S {
            0.0
        } else if dt_s <= 1.0 {
            1.0
        } else {
            let x = std::f64::consts::PI * dt_s / DAY_S;
            (x.sin() / x) as f32
        };
        let diurnal = -3.0 * diurnal_scale * (2.0 * std::f64::consts::PI * (day - 0.15)).cos() as f32;
        let syn = smooth_noise(self.seed ^ 0x101, day, 4.5) * 4.5;
        base_t + diurnal + syn + self.temp_offset_c

    }

    fn ground(&self, day: f64) -> f32 {
        let mut weighted = 0.0;
        let mut weight = 0.0;
        let mut w = 1.0;
        for k in 0..12 {
            weighted += self.temperature(day - k as f64 - 0.5, DAY_S) * w;
            weight += w;
            w *= 0.67032003;
        }
        weighted / weight
    }

    pub fn sample(&self, time_s: f64, dt_s: f64) -> WeatherState {
        let day = self.start_day + (time_s + 0.5 * dt_s) / DAY_S;
        let doy = day.rem_euclid(YEAR_DAYS);
        let temp_c = self.temperature(day, dt_s);

        let month_precip = ClimateProfile::sample_monthly(&self.profile.precip_mm, doy).max(0.0);
        let month_evap = ClimateProfile::sample_monthly(&self.profile.evap_mm, doy).max(0.0);
        let month_runoff = ClimateProfile::sample_monthly(&self.profile.runoff_mm, doy).max(0.1);

        let wet_wave = smooth_noise(self.seed ^ 0x202, day, 2.2) * 0.5 + 0.5;
        let storm_wave = smooth_noise(self.seed ^ 0x303, day, 0.7) * 0.5 + 0.5;
        let drought_wave = smooth_noise(self.seed ^ 0x404, day, 14.0) * 0.5 + 0.5;

        let precip_factor = if !self.weather_enabled {
            0.0
        } else if wet_wave > 0.48 {
            let w = (wet_wave - 0.48) / 0.52;
            let burst = w * (0.4 + 0.6 * w) * (1.0 + 2.0 * storm_wave * storm_wave);
            burst * (0.5 + drought_wave) * 3.1 * self.precip_scale
        } else {
            0.0
        };

        let mean_precip_m_s = (month_precip / 1000.0) / (30.4375 * DAY_S as f32);
        let total_precip_m_s = mean_precip_m_s * precip_factor;
        let (rain_m_s, snow_swe_m_s) = if temp_c <= 0.5 {
            (0.0, total_precip_m_s)
        } else {
            (total_precip_m_s, 0.0)
        };

        let cloud = if total_precip_m_s > 0.0 { 0.9 } else { (wet_wave * 0.9).clamp(0.0, 0.8) };
        let evap_base = (month_evap / 1000.0) / (30.4375 * DAY_S as f32);
        let evap_m_s = if self.weather_enabled {
            evap_base * (1.0 - 0.55 * cloud) * self.evap_scale * if temp_c > 0.0 { 1.0 } else { 0.15 }
        } else {
            0.0
        };

        let inflow_scale = (month_runoff / self.profile.mean_monthly_runoff_mm()).clamp(0.25, 4.5);

        let kind = if snow_swe_m_s > 0.0 {
            if storm_wave > 0.75 { WeatherKind::Blizzard } else { WeatherKind::Snow }
        } else if rain_m_s > 0.0 {
            if storm_wave > 0.72 { WeatherKind::Storm } else { WeatherKind::Rain }
        } else if cloud > 0.35 {
            WeatherKind::Cloudy
        } else {
            WeatherKind::Clear
        };

        let gust = smooth_noise(self.seed ^ 0x5717, day, 2.0) * 0.5 + 0.5;
        let wind = (0.12 + 0.3 * gust + 0.15 * cloud + if matches!(kind, WeatherKind::Storm | WeatherKind::Blizzard) {0.5} else {0.0}).min(1.0);
        WeatherState {
            day_of_year: doy,
            temp_c,
            ground_temp_c: self.ground(day),
            rain_m_s,
            snow_swe_m_s,
            evap_m_s,
            inflow_scale,
            kind, cloud, wind, feels_c: temp_c - wind * (4.0 + (-temp_c).max(0.0) * 0.35),
        }
    }

}

fn hash_u64(seed: u64, x: i64) -> u64 {
    let mut z = seed ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn smooth_noise(seed: u64, t: f64, period: f64) -> f32 {
    let x = t / period;
    let a = x.floor();
    let f = (x - a) as f32;
    let s = f * f * (3.0 - 2.0 * f);
    let u = |k: i64| ((hash_u64(seed, k) >> 40) as f32 / ((1u64 << 24) as f32)) * 2.0 - 1.0;
    let v0 = u(a as i64);
    let v1 = u(a as i64 + 1);
    v0 + (v1 - v0) * s
}
