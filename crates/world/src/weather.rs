pub use env::climate::WeatherKind as Kind;
pub use env::climate::FROZEN_GROUND_C;

pub const START_DAY: f64 = 90.0;
pub const SECONDS_PER_DAY: f64 = env::climate::DAY_S * env::climate::YEAR_DAYS / crate::calendar::YEAR_DAYS;
pub const HOLE_UP_FEELS_C: f32 = -18.0;
pub const COME_OUT_FEELS_C: f32 = -14.0;

pub fn seconds(days: f64) -> f64 { days * SECONDS_PER_DAY }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Now {
    pub temp_c: f32, pub feels_c: f32, pub rain: f32, pub snow: f32,
    pub wind: f32, pub cloud: f32, pub kind: Kind, pub ground_c: f32,
}

impl Now {
    pub fn ground_frozen(&self) -> bool { self.ground_c < FROZEN_GROUND_C }
    pub fn bitter(&self) -> bool { self.feels_c < HOLE_UP_FEELS_C || self.kind == Kind::Blizzard }
}

pub fn cold(celsius: f32) -> f32 {
    use crate::tuning::colony::{COLD_FROM_C, COLD_SPAN_C};
    ((COLD_FROM_C - celsius) / COLD_SPAN_C).clamp(0.0, 1.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sky(env::climate::Atmosphere);

impl Default for Sky {
    fn default() -> Self {
        Self(env::climate::Atmosphere { profile: env::ClimateProfile::boreal_continental(), seed: 0,
            start_day: START_DAY, weather_enabled: true, precip_scale: 1.0, evap_scale: 1.0, temp_offset_c: 0.0 })
    }
}

impl Sky {
    pub fn from_climate(climate: &env::climate::ClimateState) -> Self { Self(climate.atmosphere()) }

    pub fn sample(&self, days: f64) -> env::climate::WeatherState { self.0.sample(seconds(days), 0.0) }

    pub fn at(&self, days: f64) -> Now {
        let w = self.sample(days);
        Now { temp_c: w.temp_c, feels_c: w.feels_c, rain: w.rain_m_s * SECONDS_PER_DAY as f32,
            snow: w.snow_swe_m_s * SECONDS_PER_DAY as f32, wind: w.wind, cloud: w.cloud,
            kind: w.kind, ground_c: w.ground_temp_c }
    }

    pub fn inflow(&self, days: f64) -> f32 { self.0.sample(seconds(days), 0.0).inflow_scale }
    pub fn evaporation(&self, days: f64) -> f32 { self.0.sample(seconds(days), 0.0).evap_m_s * SECONDS_PER_DAY as f32 }

    pub fn vegetation_growth(&self, days: f64) -> f32 {
        let temp = env::climate::ClimateProfile::sample_monthly(&self.0.profile.temp_c, self.0.start_day + seconds(days) / env::climate::DAY_S);
        let t = ((temp - 2.0) / 11.0).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gameplay_and_physics_share_weather_across_years_and_overrides() {
        let mut cloudy = false;
        for seed in [0, 42, 1927] {
            let mut climate = env::climate::ClimateState::new(1, 1, env::ClimateProfile::boreal_continental(), seed, START_DAY);
            climate.temp_offset_c = seed as f32 * 0.001;
            climate.precip_scale = 0.8;
            climate.evap_scale = 1.3;
            let sky = Sky::from_climate(&climate);
            for k in 0..4320 {
                let days = k as f64 / 4.0;
                let a = sky.at(days);
                let b = climate.sample_weather(seconds(days));
                assert_eq!(a.temp_c, b.temp_c);
                assert_eq!(a.ground_c, b.ground_temp_c);
                assert_eq!(a.ground_frozen(), b.ground_temp_c < FROZEN_GROUND_C);
                assert_eq!(a.kind, b.kind);
                if a.kind == Kind::Cloudy {
                    cloudy = true;
                    assert_eq!(a.rain + a.snow, 0.0);
                }
                assert_eq!(a.rain, b.rain_m_s * SECONDS_PER_DAY as f32);
                assert_eq!(a.snow, b.snow_swe_m_s * SECONDS_PER_DAY as f32);
                assert_eq!(sky.inflow(days), b.inflow_scale);
            }
        }
        assert!(cloudy);
        assert_eq!(seconds(crate::calendar::YEAR_DAYS), env::climate::DAY_S * env::climate::YEAR_DAYS);
    }
}
