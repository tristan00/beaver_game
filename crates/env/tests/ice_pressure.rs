use env::{BorderCondition, EnvConfig, EnvWorld, FaceControl, FaceDir};

#[test]
fn floating_ice_stays_in_hydrostatic_balance_across_open_and_gated_faces() {
    for gate in [false, true] {
        let n = 32;
        let cfg = EnvConfig { enable_weather: false, enable_groundwater: false, enable_erosion: false, threads: 1, ..Default::default() };
        let mut e = EnvWorld::from_dem(n, n, &vec![3.0; n*n], cfg);
        e.set_all_borders(BorderCondition::Closed);
        e.water.h.fill(0.5);
        for y in 0..n {
            for x in 0..n/2 {
                e.climate.ice_m[y*n+x] = 0.3;
                e.water.h[y*n+x] -= env::climate::ICE_DENSITY_RATIO * 0.3;
            }
            if gate {
                e.set_face_control(n/2-1, y, FaceDir::East, FaceControl { crest_z: 4.0, sill_z: 3.0,
                    opening_h: 0.2, aperture: 1.0, seepage_k: 0.001, barrier_thickness: 1.0 });
            }
        }
        let initial = e.water.h.clone();
        e.reset_conservation_baseline();
        for _ in 0..10 { e.step(3.0); }
        assert!(e.water.h.iter().zip(&initial).all(|(a,b)|(a-b).abs()<1e-6));
        assert!(e.water.last_metrics.max_speed < 1e-5);
        assert!(e.conservation_report().water_error_m3.abs()<1e-5);
    }
}

#[test]
fn frozen_fixed_stage_boundary_and_grounded_ice_remain_stationary() {
    let n = 16;
    let cfg = EnvConfig { enable_weather: false, enable_groundwater: false, enable_erosion: false, threads: 1, ..Default::default() };
    let mut e = EnvWorld::from_dem(n, n, &vec![3.0; n*n], cfg);
    e.set_all_borders(BorderCondition::FixedStage(e.strata.z[0] + 0.5));
    e.climate.ice_m.fill(0.3);
    e.water.h.fill(0.5 - env::climate::ICE_DENSITY_RATIO * 0.3);
    e.reset_conservation_baseline();
    e.step(3.0);
    assert!(e.water.cum_inflow_m3 < 1e-4, "{}", e.water.cum_inflow_m3);
    assert!(e.water.cum_outflow_m3 < 1e-4, "{}", e.water.cum_outflow_m3);
    assert!(e.water.last_metrics.max_speed < 1e-5);
    e.set_all_borders(BorderCondition::Closed);
    e.water.h.fill(0.0);
    e.climate.ice_m[n*n/2] = 0.6;
    e.step(3.0);
    assert_eq!(e.water.total_volume_m3(), 0.0);
    assert_eq!(env::water::pressure_head(3.0, 0.0, 0.6), 3.0);
}

#[test]
fn ice_load_drives_flow_through_a_liquid_gate_without_moving_ice() {
    let n = 16;
    let cfg = EnvConfig { enable_weather: false, enable_groundwater: false, enable_erosion: false, threads: 1, ..Default::default() };
    let mut e = EnvWorld::from_dem(n, n, &vec![3.0; n*n], cfg);
    e.set_all_borders(BorderCondition::Closed);
    e.water.h.fill(0.5);
    for y in 0..n {
        for x in 0..n/2 {
            e.water.h[y*n+x] = 0.3;
            e.climate.ice_m[y*n+x] = 0.3;
        }
        e.set_face_control(n/2-1, y, FaceDir::East, FaceControl { crest_z: 4.0, sill_z: 3.0,
            opening_h: if y == n/2 {0.2} else {0.0}, aperture: 1.0, seepage_k: 0.0, barrier_thickness: 1.0 });
    }
    e.reset_conservation_baseline();
    let ice = e.climate.ice_m.clone();
    e.step(3.0);
    let right: f64 = (0..n).flat_map(|y|(n/2..n).map(move |x| y*n+x)).map(|i| e.water.h[i] as f64).sum();
    assert!(right > (n*n/2) as f64 * 0.5);
    assert_eq!(ice, e.climate.ice_m);
    assert!(e.conservation_report().water_error_m3.abs() < 1e-5);
}

#[test]
fn flow_clock_records_only_the_time_actually_integrated() {
    let cfg = EnvConfig { enable_weather: false, enable_groundwater: false, enable_erosion: false, threads: 1, ..Default::default() };
    let mut e = EnvWorld::from_dem(8, 8, &[3.0; 64], cfg);
    e.set_all_borders(BorderCondition::Closed);
    e.water.h.fill(0.5);
    let metrics = e.step_macro(43800.0, 60.0);
    assert_eq!(e.climate.time_s, 43800.0);
    assert!((metrics.advanced_s - 30.0).abs() < 1e-6);
    let still = e.water.step(&e.strata, &e.climate.ice_m, 1.0, 0.0);
    assert_eq!(still.advanced_s, 0.0);
    let no_flow = e.step_macro(43800.0, 0.0);
    assert_eq!(no_flow.advanced_s, 0.0);
    let tiny = e.step_macro(10.0, 1e-10);
    assert_eq!(tiny.advanced_s, 0.0);
}

#[test]
fn isolated_floating_ice_remains_balanced_across_tile_corners() {
    let n = 32;
    let cfg = EnvConfig { enable_weather: false, enable_groundwater: false, enable_erosion: false, threads: 1, ..Default::default() };
    let mut e = EnvWorld::from_dem(n, n, &vec![3.0; n*n], cfg);
    e.set_all_borders(BorderCondition::Closed);
    e.water.h.fill(0.5);
    e.climate.ice_m[8*n+8] = 0.3;
    e.water.h[8*n+8] -= env::climate::ICE_DENSITY_RATIO * 0.3;
    let initial = e.water.h.clone();
    e.step(3.0);
    assert!(e.water.h.iter().zip(initial).all(|(&a,b)| (a-b).abs() < 1e-6));
    assert!(e.water.last_metrics.max_speed < 1e-5);
}
