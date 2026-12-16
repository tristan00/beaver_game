use sim::env::{EnvWorld, EnvConfig, ClimateProfile, BorderCondition, FaceControl, FaceDir};
use sim::env::climate::DAY_S;
use serde_json::json;
use std::time::Instant;

fn environment(n: usize, case: &str) -> EnvWorld {
    let z: Vec<_> = (0..n*n).map(|i| if case == "pulse" { 3.0 + (n - 1 - i/n) as f32 * 0.01 } else { 3.0 }).collect();
    let cfg = EnvConfig { enable_weather: false, enable_groundwater: false, enable_erosion: false,
        threads: 1, ..Default::default() };
    let mut e = EnvWorld::from_dem(n, n, &z, cfg);
    e.set_all_borders(if case == "pulse" { BorderCondition::Open } else { BorderCondition::Closed });
    e
}

fn main() {
    let a: Vec<_> = std::env::args().collect();
    let case = a.get(1).map(String::as_str).unwrap_or("pulse");
    if case == "dam_displacement" {
        let mut w = sim::water::Water::new(32);
        w.env.water.h[16*32+16] = 0.2;
        w.depth[16*32+16] = 0.2;
        w.env.reset_conservation_baseline();
        let before = w.env.total_water_m3();
        w.raise_dam(&[((15,16),2.0),((17,16),2.0),((16,15),2.0),((16,17),2.0)]).unwrap();
        w.raise_dam(&[((16,16),1.0)]).unwrap();
        println!("{}",json!({"case":case,"before_m3":before,"after_m3":w.env.total_water_m3(),
            "manual_water_m3":w.env.cum_manual_water_m3,"water_error_m3":w.env.conservation_report().water_error_m3}));
        return;
    }
    if case == "weather" {
        let map = &a[2];
        let s = sim::starts::new_game_on_map(map).unwrap();
        let mut temps = Vec::new();
        let mut aligned_temps = Vec::new();
        let mut aligned_wet_disagreement = 0;
        let (mut opposite, mut wet_disagreement, mut game_rain, mut physical_rain) = (0, 0, 0.0, 0.0);
        let mut snapshots = Vec::new();
        for k in 0..1440 {
            let d = k as f64 / 4.0;
            let game = s.water.sky.at(d);
            let physical = s.water.env.climate.sample_weather(sim::weather::seconds(d));
            let aligned = s.water.env.climate.sample_weather((d * 365.0 / 360.0 + sim::weather::START_DAY - s.water.env.climate.start_day) * DAY_S);
            aligned_temps.push((game.temp_c - aligned.temp_c).abs());
            aligned_wet_disagreement += usize::from((game.rain + game.snow > 0.0) != (aligned.rain_m_s + aligned.snow_swe_m_s > 0.0));
            temps.push((game.temp_c - physical.temp_c).abs());
            opposite += usize::from((game.temp_c < 0.0) != (physical.temp_c < 0.0));
            wet_disagreement += usize::from((game.rain + game.snow > 0.0) != (physical.rain_m_s + physical.snow_swe_m_s > 0.0));
            game_rain += (game.rain + game.snow) as f64 * 0.25 * 1000.0;
            physical_rain += (physical.rain_m_s + physical.snow_swe_m_s) as f64 * DAY_S * 365.0 / 360.0 * 0.25 * 1000.0;
            if k % 120 == 0 {
                let inflow = s.water.sky.inflow(d);
                snapshots.push(json!({"day":d,"game_c":game.temp_c,"physical_c":physical.temp_c,
                    "game_inflow":inflow,"physical_inflow":physical.inflow_scale,"applied_inflow":physical.inflow_scale,
                    "game_kind":game.kind,"physical_kind":physical.kind}));
            }
        }
        println!("{}",json!({"case":case,"map":map,"physical_start_day":s.water.env.climate.start_day,
            "game_start_day":sim::weather::START_DAY,"mean_abs_temp_c":temps.iter().sum::<f32>()/temps.len() as f32,
            "max_abs_temp_c":temps.iter().copied().fold(0.0,f32::max),"opposite_freezing_samples":opposite,
            "aligned_mean_abs_temp_c":aligned_temps.iter().sum::<f32>()/aligned_temps.len() as f32,
            "aligned_wet_disagreement_samples":aligned_wet_disagreement,
            "wet_disagreement_samples":wet_disagreement,"samples":1440,"game_precip_mm":game_rain,
            "physical_precip_mm":physical_rain,"monthly":snapshots}));
        return;
    }
    if case == "copy" {
        let (_, s) = sim::save::load(std::path::Path::new(&a[2])).unwrap();
        let t = Instant::now();
        let mut copy = s.clone();
        let first = t.elapsed().as_secs_f64();
        let t = Instant::now();
        for _ in 0..8 { copy.clone_from(&s); std::hint::black_box(&copy); }
        let reused = t.elapsed().as_secs_f64()/8.0;
        let t = Instant::now();
        let bytes = postcard::to_stdvec(&s).unwrap();
        println!("{}",json!({"case":case,"size":s.world.size,"population":s.colony.population(),
            "clone_ms":first*1000.0,"clone_from_ms":reused*1000.0,"serialize_ms":t.elapsed().as_secs_f64()*1000.0,
            "serialized_bytes":bytes.len()}));
        return;
    }
    let n = a.get(2).and_then(|s|s.parse().ok()).unwrap_or(80);
    let hyd: f64 = a.get(3).and_then(|s|s.parse().ok()).unwrap_or(3.0);
    let parts: usize = a.get(4).and_then(|s|s.parse().ok()).unwrap_or(1);
    let duration: f64 = a.get(5).and_then(|s|s.parse().ok()).unwrap_or(43800.0);
    let mut e = environment(n, case);
    if case == "pulse" { e.water.h.fill(0.1); }
    if case == "ice_head" {
        e.water.h.fill(0.5);
        for y in 0..n { for x in 0..n/2 {
            e.climate.ice_m[y*n+x] = 0.3;
            e.water.h[y*n+x] -= 0.3 * sim::env::climate::ICE_DENSITY_RATIO;
        } }
    }
    if case == "gate" {
        for y in 0..n { for x in 0..n/2 { e.water.h[y*n+x]=0.6; } }
        for y in 0..n {
            let mut gate = FaceControl::open(1.0);
            gate.crest_z = 5.0;
            gate.sill_z = 3.0;
            gate.opening_h = if y==n/2 {0.6} else {0.0};
            gate.aperture = 1.0;
            e.set_face_control(n/2-1,y,FaceDir::East,gate);
        }
    }
    if case == "infiltration" {
        e.enable_groundwater = true;
        e.water.h.fill(0.1);
    }
    if case == "rain" || case == "snow" {
        e.climate.weather_enabled = true;
        e.climate.profile = ClimateProfile { temp_c:[8.0;12], precip_mm:[if case=="rain" {300.0} else {0.0};12],
            evap_mm:[0.0;12],runoff_mm:[12.0;12] };
        if case == "snow" { e.climate.snow_swe.fill(0.1); }
        e.enable_groundwater = case == "rain";
    }
    if case == "erosion" {
        e.water.h.fill(0.3);
        e.water.vy.fill(0.2);
        e.water.qy.fill(0.06);
        e.water.shear.fill(3.0);
    }
    let initial = e.total_water_m3();
    let initial_right: f64 = (0..n).flat_map(|y|(n/2..n).map(move |x|y*n+x)).map(|i|e.water.h[i] as f64).sum();
    e.reset_conservation_baseline();
    let t = Instant::now();
    let mut actual_hyd_seconds = 0.0;
    for _ in 0..parts {
        if case == "erosion" {
            e.erosion.step(&mut e.strata,&e.water,duration/parts as f64);
        } else { actual_hyd_seconds += e.step_macro(duration/parts as f64,hyd/parts as f64).advanced_s; }
    }
    let wall = t.elapsed().as_secs_f64();
    let mut depths = e.water.h.clone();
    depths.sort_by(f32::total_cmp);
    let report = e.conservation_report();
    let right: f64 = (0..n).flat_map(|y|(n/2..n).map(move |x|y*n+x)).map(|i|e.water.h[i] as f64).sum();
    println!("{}",json!({"case":case,"size":n,"parts":parts,"hyd_seconds":hyd,"actual_hyd_seconds":actual_hyd_seconds,"weather_seconds":duration,
        "wall_ms":wall*1000.0,"profile":e.profile,"initial_total_m3":initial,"final_total_m3":e.total_water_m3(),
        "surface_m3":e.water.total_volume_m3(),"outflow_m3":e.water.cum_outflow_m3,
        "groundwater_m3":e.groundwater.total_volume_m3(),"infiltrated_m3":e.groundwater.cum_infil_m3,
        "initial_right_m3":initial_right,"right_basin_m3":right,"depth_p50":depths[depths.len()/2],"depth_p95":depths[depths.len()*95/100],
        "wet_cells":depths.iter().filter(|&&d|d>0.05).count(),"water_error_m3":report.water_error_m3,
        "sediment_error":report.max_sediment_rel_error,"eroded_m3":e.erosion.cum_eroded_m3.iter().sum::<f64>(),
        "deposited_m3":e.erosion.cum_deposited_m3.iter().sum::<f64>(),"metrics":e.water.last_metrics}));
}
