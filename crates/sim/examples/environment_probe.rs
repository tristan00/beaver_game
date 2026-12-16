use serde_json::json;
use sim::env::{BorderCondition, EnvConfig, EnvWorld};
use sim::env::climate::{ClimateProfile, DAY_S, ICE_DENSITY_RATIO};

fn basin(size: usize, temp: f32, depth: f32, snow: f32) -> EnvWorld {
    let cfg = EnvConfig { climate: ClimateProfile { temp_c: [temp; 12], precip_mm: [0.0; 12],
        evap_mm: [0.0; 12], runoff_mm: [12.0; 12] }, enable_groundwater: false,
        enable_erosion: false, threads: 1, ..Default::default() };
    let mut e = EnvWorld::from_dem(size, size, &vec![3.0; size * size], cfg);
    e.set_all_borders(BorderCondition::Closed);
    e.water.h.fill(depth);
    e.climate.snow_swe.fill(snow);
    e.reset_conservation_baseline();
    e
}

fn record(name: &str, e: &EnvWorld, day: f64) {
    let i = e.width * (e.height / 2) + e.width / 2;
    let h = e.water.h[i];
    let ice = e.climate.ice_m[i];
    println!("{}", json!({"experiment": name, "size": e.width, "day": day,
        "liquid_depth_m": h, "ice_m": ice, "liquid_surface_m": e.strata.z[i] + h,
        "floating_head_m": e.strata.z[i] + h + ICE_DENSITY_RATIO * ice,
        "ice_top_m": e.strata.z[i] + h + ice,
        "liquid_m3": e.water.total_volume_m3(), "ice_water_m3": e.climate.ice_water_volume_m3(e.cell_area()),
        "snow_m3": e.climate.snow_volume_m3(e.cell_area()), "export_m3": e.groundwater.cum_gw_out_m3,
        "water_relative_error": e.conservation_report().water_rel_error}));
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("ice") => {
            let mut e = basin(16, -10.0, 1.0, 0.0);
            record("closed_freezing_basin", &e, 0.0);
            for half_day in 1..=60 {
                e.step_macro(DAY_S * 0.5, 3.0);
                if half_day % 10 == 0 { record("closed_freezing_basin", &e, half_day as f64 * 0.5); }
            }
        }
        Some("snow") => {
            for size in [32, 80] {
                for hyd in [3.0, 30.0] {
                    let mut e = basin(size, 8.0, 0.0, 0.1);
                    let label = format!("closed_snowmelt_{hyd}s_hydraulic_budget");
                    record(&label, &e, 0.0);
                    for _ in 0..20 { e.step_macro(DAY_S * 0.5, hyd); }
                    record(&label, &e, 10.0);
                }
            }
        }
        _ => { eprintln!("usage: environment_probe ice|snow"); std::process::exit(2); }
    }
}
