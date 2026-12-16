use env::{
    BorderCondition, ClimateProfile, EnvConfig, EnvWorld, FaceControl, FaceDir, Material, Strata,
};

fn flat_world(w: usize, h: usize, cell_m: f32, z_val: f32) -> EnvWorld {
    let mut cfg = EnvConfig::default();
    cfg.cell_m = cell_m;
    cfg.enable_weather = false;
    cfg.enable_groundwater = false;
    cfg.enable_erosion = false;
    let dem = vec![z_val; w * h];
    let mut world = EnvWorld::from_dem(w, h, &dem, cfg);
    world.set_all_borders(BorderCondition::Closed);
    world
}

#[test]
fn closed_snowmelt_retains_water_across_grid_sizes_and_hydraulic_budgets() {
    for n in [32, 80] {
        for budget in [3.0, 30.0] {
            let cfg = EnvConfig { climate: ClimateProfile { temp_c: [8.0; 12], precip_mm: [0.0; 12],
                evap_mm: [0.0; 12], runoff_mm: [12.0; 12] }, enable_groundwater: false,
                enable_erosion: false, threads: 1, ..Default::default() };
            let mut s = EnvWorld::from_dem(n, n, &vec![3.0; n * n], cfg);
            s.set_all_borders(BorderCondition::Closed);
            s.climate.snow_swe.fill(0.1);
            s.reset_conservation_baseline();
            let initial = s.water.total_volume_m3() + s.climate.snow_volume_m3(s.cell_area());
            for _ in 0..20 { s.step_macro(43_200.0, budget); }
            assert!(s.climate.snow_volume_m3(s.cell_area()) < 1e-4);
            assert!((s.water.total_volume_m3() - initial).abs() < initial * 1e-5);
            assert_eq!(s.groundwater.cum_gw_out_m3, 0.0);
            assert!(s.conservation_report().water_rel_error.abs() < 1e-5);
        }
    }
}

#[test]
fn closed_large_catchments_do_not_export_rain_or_springs() {
    let n = 80;
    let cfg = EnvConfig { climate: ClimateProfile { temp_c: [12.0; 12], precip_mm: [300.0; 12],
        evap_mm: [0.0; 12], runoff_mm: [12.0; 12] }, enable_erosion: false, threads: 1, ..Default::default() };
    let mut s = EnvWorld::from_dem(n, n, &vec![3.0; n * n], cfg);
    s.set_all_borders(BorderCondition::Closed);
    s.water.h.fill(0.01);
    s.reset_conservation_baseline();
    let initial = s.total_water_m3();
    for _ in 0..8 { s.step_macro(43_200.0, 3.0); }
    assert!(s.climate.cum_precip_m3 > 0.0);
    assert_eq!(s.groundwater.cum_gw_out_m3, 0.0);
    assert!((s.total_water_m3() - initial - s.climate.cum_precip_m3).abs() < initial * 1e-5);
}

#[test]
fn lake_at_rest_and_mass_conservation() {
    let w = 24;
    let h = 24;
    let mut dem = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let cx = x as f32 - 11.5;
            let cy = y as f32 - 11.5;
            let r = (cx * cx + cy * cy).sqrt();
            let hump = if (x == 10 || x == 11) && (y == 10 || y == 11) { 0.45 } else { 0.0 };
            dem[y * w + x] = 0.03 * r * r + hump;
        }
    }
    let mut cfg = EnvConfig::default();
    cfg.cell_m = 0.5;
    cfg.enable_weather = false;
    cfg.enable_groundwater = false;
    cfg.enable_erosion = false;
    let mut world = EnvWorld::from_dem(w, h, &dem, cfg);
    world.set_all_borders(BorderCondition::Closed);
    let stage = 2.5f32;
    for y in 0..h {
        for x in 0..w {
            let d = (stage - world.strata.z[y * w + x]).max(0.0);
            world.add_surface_water(x, y, d);
        }
    }
    world.reset_conservation_baseline();
    for _ in 0..6 {
        let m = world.step(5.0);
        assert!(m.max_speed < 1.0e-5, "lake at rest velocity={}", m.max_speed);
    }
    let rep = world.conservation_report();
    assert!(rep.water_rel_error < 1.0e-6, "water rel err={}", rep.water_rel_error);
    for i in 0..(w * h) {
        if world.water.h[i] > 0.01 {
            let eta = world.strata.z[i] + world.water.h[i];
            assert!((eta - stage).abs() < 1.0e-4, "eta drift {}", eta - stage);
        }
    }
}

#[test]
fn waterfall_nappe_throw_plunge_scour_and_wall_clearance() {
    let w = 28;
    let h = 10;
    let cell_m = 0.5f32;
    let n = w * h;
    let mut bedrock = vec![0.0f32; n];
    let mut gravel = vec![0.0f32; n];
    let mut sand = vec![0.0f32; n];
    let mut clay = vec![0.0f32; n];
    let mut mud = vec![0.0f32; n];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let is_wall = y == 0 || y + 1 == h;
            if is_wall {
                bedrock[i] = 8.0;
            } else if x <= 10 {
                bedrock[i] = 5.0 - 0.03 * x as f32;
                gravel[i] = 0.05;
            } else {
                bedrock[i] = 0.5;
                sand[i] = 0.9;
                mud[i] = 0.4;
                clay[i] = 0.2;
                gravel[i] = 0.2;
            }
        }
    }
    let strata = Strata::from_surface_and_layers(w, h, bedrock, [gravel, sand, clay, mud]);
    let mut cfg = EnvConfig::default();
    cfg.cell_m = cell_m;
    cfg.enable_weather = false;
    cfg.enable_groundwater = false;
    cfg.enable_erosion = true;
    cfg.morph_scale = 80.0;
    let mut world = EnvWorld::from_strata(strata, cfg);
    world.set_all_borders(BorderCondition::Closed);
    for y in 2..8 {
        world.set_border_inflow(0, y, 0.08);
        world.water.border_east[y] = BorderCondition::Open;
    }
    let z0 = world.strata.z.clone();
    world.reset_conservation_baseline();
    for _ in 0..10 {
        world.step(4.0);
    }

    assert!(!world.water.waterfalls.is_empty(), "expected waterfall over 4m cliff");
    let wf = world.water.waterfalls.iter().max_by(|a, b| a.discharge_m3_s.total_cmp(&b.discharge_m3_s)).unwrap();
    assert!(wf.drop_m > 2.0, "expected drop > 2m, got {}", wf.drop_m);
    assert!(wf.throw_m > 0.5, "expected throw > 0.5m, got {}", wf.throw_m);
    assert!(wf.landing_x > wf.origin_x, "expected landing downstream of lip");
    assert!(wf.impact_power_w > 100.0, "expected impact power > 100W, got {}", wf.impact_power_w);

    let land_i = wf.landing_y * w + wf.landing_x;
    let plunge_scour = z0[land_i] - world.strata.z[land_i];
    assert!(plunge_scour > 0.02, "expected plunge-pool scour at landing cell, got {plunge_scour}");
    assert!(world.erosion.plunge_shear[land_i] > 10.0, "expected plunge shear at landing");
    let rep = world.conservation_report();
    assert!(rep.water_rel_error < 1.0e-4, "waterfall water err={}", rep.water_rel_error);
    assert!(rep.max_sediment_rel_error < 1.0e-4, "waterfall sed err={}", rep.max_sediment_rel_error);

    let w2 = 16usize;
    let h2 = 6usize;
    let mut dem2 = vec![0.0f32; w2 * h2];
    for y in 0..h2 {
        for x in 0..w2 {
            let wall = if y == 0 || y + 1 == h2 { 60.0 } else { 0.0 };
            dem2[y * w2 + x] = wall + if x <= 5 { 10.0 } else if x == 6 { 2.0 } else if x == 7 { 50.0 } else { 0.0 };
        }
    }
    let mut cfg2 = EnvConfig::default();
    cfg2.cell_m = 1.0;
    cfg2.enable_weather = false;
    cfg2.enable_groundwater = false;
    cfg2.enable_erosion = false;
    let mut gorge = EnvWorld::from_dem(w2, h2, &dem2, cfg2);
    gorge.set_all_borders(BorderCondition::Closed);
    for y in 1..h2 - 1 {
        for x in 0..=5 {
            gorge.add_surface_water(x, y, 1.0);
        }
    }
    gorge.reset_conservation_baseline();
    gorge.step(2.0);
    let mut behind = 0.0f32;
    for y in 1..h2 - 1 {
        for x in 7..w2 {
            behind += gorge.water.h[y * w2 + x];
        }
    }
    assert!(behind < 1.0e-5, "waterfall teleported uphill over 50m ridge: {behind}");
    assert!(gorge.water.h[3 * w2 + 6] > 0.2, "expected water to land in gorge");
}

#[test]
fn barrier_impounding_overtop_sluice_seepage_and_breach_wave() {
    let w = 26;
    let h = 8;
    let dx = 0.5f32;
    let mut dem = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let wall = if y == 0 || y + 1 == h { 2.5 } else { 0.0 };
            dem[y * w + x] = 2.0 - 0.02 * x as f32 + wall;
        }
    }
    let mut cfg = EnvConfig::default();
    cfg.cell_m = dx;
    cfg.enable_weather = false;
    cfg.enable_groundwater = false;
    cfg.enable_erosion = false;
    let mut world = EnvWorld::from_dem(w, h, &dem, cfg);
    world.set_all_borders(BorderCondition::Closed);
    for y in 1..h - 1 {
        world.set_border_inflow(0, y, 0.08);
        world.water.border_east[y] = BorderCondition::Open;
        let mut fc = FaceControl::open(dx);
        fc.crest_z = world.strata.z[y * w + 12] + 0.55;
        world.set_face_control(12, y, FaceDir::East, fc);
    }
    world.reset_conservation_baseline();
    for _ in 0..14 {
        world.step(5.0);
    }
    let up_h = world.water.h[4 * w + 11];
    assert!(up_h > 0.56, "expected impounded overtopping pool > 0.56m, got {up_h}");
    assert!(!world.water.waterfalls.is_empty(), "expected overtopping waterfall over dam crest");

    for y in 1..h - 1 {
        let mut fc = FaceControl::open(dx);
        fc.crest_z = world.strata.z[y * w + 12] + 1.2;
        fc.sill_z = world.strata.z[y * w + 12];
        fc.opening_h = 0.25;
        world.set_face_control(12, y, FaceDir::East, fc);
    }
    let out_before_sluice = world.water.cum_outflow_m3;
    for _ in 0..6 {
        world.step(3.0);
    }
    let out_after_sluice = world.water.cum_outflow_m3;
    assert!(out_after_sluice > out_before_sluice + 0.5, "expected sluice underflow discharge");
    let v_sluice = world.water.vx[4 * w + 12].abs();
    assert!(v_sluice < 6.5, "sluice face velocity exploded to {v_sluice}");

    for y in 1..h - 1 {
        let mut fc = FaceControl::open(dx);
        fc.crest_z = world.strata.z[y * w + 12] + 1.5;
        fc.seepage_k = 0.05;
        world.set_face_control(12, y, FaceDir::East, fc);
    }
    world.step(5.0);
    let q_seep = world.water.qx[4 * (w - 1) + 12];
    assert!(q_seep > 1.0e-4, "expected Darcy seepage through barrier, got {q_seep}");
    let down_before = world.water.h[4 * w + 14];

    for y in 1..h - 1 {
        world.set_face_control(12, y, FaceDir::East, FaceControl::open(dx));
    }
    let mut peak_down = down_before;
    for _ in 0..8 {
        world.step(1.0);
        peak_down = peak_down.max(world.water.h[4 * w + 14]);
    }
    assert!(peak_down > down_before + 0.05, "expected breach wave downstream: before={down_before}, peak={peak_down}");
    assert!(world.conservation_report().water_rel_error < 1.0e-4);
}

#[test]
fn y_junction_split_and_canal_backfilling() {
    let w = 24;
    let h = 21;
    let dx = 0.5f32;
    let mut dem = vec![4.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let in_trunk = x <= 10 && y >= 9 && y <= 11;
            let in_north = x >= 10 && (y as isize - (10 - (x as isize - 10) / 2)).abs() <= 1;
            let in_south = x >= 10 && (y as isize - (10 + (x as isize - 10) / 2)).abs() <= 1;
            if in_trunk || in_north || in_south {
                dem[y * w + x] = 1.5 - 0.015 * x as f32;
            }
        }
    }
    let mut cfg = EnvConfig::default();
    cfg.cell_m = dx;
    cfg.enable_weather = false;
    cfg.enable_groundwater = false;
    cfg.enable_erosion = false;
    let mut world = EnvWorld::from_dem(w, h, &dem, cfg);
    world.set_all_borders(BorderCondition::Closed);
    for y in 9..=11 {
        world.set_border_inflow(0, y, 0.04);
    }
    for y in 2..19 {
        world.water.border_east[y] = BorderCondition::Open;
    }
    world.reset_conservation_baseline();
    for _ in 0..10 {
        world.step(4.0);
    }
    let north_h: f32 = (2..9).map(|y| world.water.h[y * w + 20]).sum();
    let south_h: f32 = (12..19).map(|y| world.water.h[y * w + 20]).sum();
    assert!(north_h > 0.05 && south_h > 0.05, "expected both arms wet: n={north_h}, s={south_h}");
    let asym = (north_h - south_h).abs() / (north_h + south_h);
    assert!(asym < 0.03, "expected symmetric split, asym={asym}");

    let mut canal = flat_world(20, 10, 0.5, 2.0);
    for x in 2..18 {
        for y in 4..=5 {
            canal.excavate(x, y, 0.5);
        }
    }
    for y in 4..=5 {
        for x in 2..6 {
            canal.add_surface_water(x, y, 0.4);
        }
    }
    canal.reset_conservation_baseline();
    for _ in 0..16 {
        canal.step(5.0);
    }
    let h_near = canal.water.h[4 * 20 + 4];
    let h_far = canal.water.h[4 * 20 + 16];
    assert!(h_far > 0.05, "canal failed to backfill: far={h_far}");
    assert!((h_near - h_far).abs() < 0.03, "canal did not level: near={h_near}, far={h_far}");
    assert!(canal.conservation_report().water_rel_error < 1.0e-5);
}

#[test]
fn clay_vs_gravel_groundwater_seepage_dug_spring_and_dry_hill_equilibrium() {
    let run_seep = |mat: Material| {
        let w = 20;
        let h = 6;
        let n = w * h;
        let bedrock = vec![0.0f32; n];
        let mut layers = [vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]];
        layers[mat.idx()].fill(2.5);
        let strata = Strata::from_surface_and_layers(w, h, bedrock, layers);
        let mut cfg = EnvConfig::default();
        cfg.cell_m = 1.0;
        cfg.enable_weather = false;
        cfg.enable_groundwater = true;
        cfg.enable_erosion = false;
        cfg.initial_wt_depth = 2.5;
        let mut world = EnvWorld::from_strata(strata, cfg);
        world.set_all_borders(BorderCondition::Closed);
        let mut target = vec![0.2f32; n];
        for y in 0..h {
            for x in 0..6 {
                target[y * w + x] = 2.0;
            }
        }
        world.groundwater.set_water_table(&world.strata, &target);
        world.reset_conservation_baseline();
        for _ in 0..5 {
            world.step(600.0);
        }
        let rep = world.conservation_report();
        assert!(rep.water_rel_error < 1.0e-5, "gw conservation err={}", rep.water_rel_error);
        world.groundwater.head[3 * w + 10]
    };

    let head_gravel = run_seep(Material::Gravel);
    let head_clay = run_seep(Material::Clay);
    assert!(head_gravel > head_clay + 0.1, "gravel ({head_gravel}) should seep faster than clay ({head_clay})");

    let w = 14;
    let h = 14;
    let n = w * h;
    let strata = Strata::from_surface_and_layers(w, h, vec![0.0; n], [vec![0.0; n], vec![2.0; n], vec![0.0; n], vec![0.0; n]]);
    let mut cfg = EnvConfig::default();
    cfg.cell_m = 0.5;
    cfg.enable_weather = false;
    cfg.enable_groundwater = true;
    cfg.enable_erosion = false;
    cfg.initial_wt_depth = 0.35;
    let mut world = EnvWorld::from_strata(strata, cfg);
    world.set_all_borders(BorderCondition::Closed);
    world.excavate(7, 7, 0.8);
    world.reset_conservation_baseline();
    world.step(30.0);
    assert!(world.water.h[7 * w + 7] > 0.05, "dug pit should fill with spring water");
    assert!(world.groundwater.spring_rate[7 * w + 7] > 0.0);

    let w3 = 16;
    let h3 = 6;
    let n3 = w3 * h3;
    let mut bedrock3 = vec![0.0f32; n3];
    let mut gravel3 = vec![0.0f32; n3];
    for y in 0..h3 {
        for x in 0..w3 {
            let i = y * w3 + x;
            if x < 8 {
                bedrock3[i] = 0.0;
                gravel3[i] = 2.0;
            } else {
                bedrock3[i] = 5.0;
                gravel3[i] = 2.0;
            }
        }
    }
    let strata3 = Strata::from_surface_and_layers(w3, h3, bedrock3, [gravel3, vec![0.0; n3], vec![0.0; n3], vec![0.0; n3]]);
    let mut cfg3 = EnvConfig::default();
    cfg3.cell_m = 1.0;
    cfg3.enable_weather = false;
    cfg3.enable_groundwater = true;
    cfg3.enable_erosion = false;
    cfg3.initial_wt_depth = 2.0;
    let mut hill = EnvWorld::from_strata(strata3, cfg3);
    hill.set_all_borders(BorderCondition::Closed);
    let mut wt3 = vec![5.0f32; n3];
    for y in 0..h3 {
        for x in 0..8 {
            wt3[y * w3 + x] = 1.5;
        }
    }
    hill.groundwater.set_water_table(&hill.strata, &wt3);
    hill.groundwater.vadose_m.fill(0.0);
    hill.reset_conservation_baseline();
    for _ in 0..6 {
        hill.step(1800.0);
    }
    for y in 0..h3 {
        for x in 0..8 {
            let i = y * w3 + x;
            assert!((hill.groundwater.head[i] - 1.5).abs() < 1.0e-4, "dry hill broke flat equilibrium: head={}", hill.groundwater.head[i]);
            assert!(hill.water.h[i] < 1.0e-6, "fake artesian spring erupted: h={}", hill.water.h[i]);
        }
    }
}

#[test]
fn bank_slumping_pond_silting_fertility_and_gravel_armor() {
    let run_slump = |wet: bool| {
        let w = 12;
        let h = 4;
        let n = w * h;
        let mut sand = vec![0.2f32; n];
        for y in 0..h {
            for x in 0..6 {
                sand[y * w + x] = 2.2;
            }
        }
        let strata = Strata::from_surface_and_layers(w, h, vec![0.0; n], [vec![0.0; n], sand, vec![0.0; n], vec![0.0; n]]);
        let mut cfg = EnvConfig::default();
        cfg.cell_m = 0.5;
        cfg.enable_weather = false;
        cfg.enable_groundwater = false;
        cfg.enable_erosion = true;
        cfg.morph_scale = 20.0;
        let mut world = EnvWorld::from_strata(strata, cfg);
        world.set_all_borders(BorderCondition::Closed);
        if wet {
            for y in 0..h {
                for x in 5..8 {
                    world.add_surface_water(x, y, 0.08);
                }
            }
        }
        world.reset_conservation_baseline();
        for _ in 0..10 {
            world.erosion.step_slumping(&mut world.strata, &world.water, 20.0);
        }
        assert!(world.conservation_report().max_sediment_rel_error < 1.0e-5);
        world.strata.z[2 * w + 5] - world.strata.z[2 * w + 6]
    };
    let dry_step = run_slump(false);
    let wet_step = run_slump(true);
    assert!(wet_step < dry_step - 0.02, "wet bank ({wet_step}) should slump lower than dry ({dry_step})");

    let mut armor = Strata::from_surface_and_layers(
        2,
        2,
        vec![0.0; 4],
        [vec![0.14; 4], vec![0.0; 4], vec![0.0; 4], vec![0.0; 4]],
    );
    armor.sub[Material::Mud.idx()][0] = 1.0;
    armor.recompute_z(0);
    let taken_mud = armor.erode_material(0, Material::Mud, 0.08);
    assert!(taken_mud <= 0.001, "gravel armor bypassed: took {taken_mud}m mud");

    let w = 28usize;
    let h = 10usize;
    let dx = 0.5f32;
    let n = w * h;
    let mut bedrock = vec![0.0f32; n];
    let gravel = vec![0.0f32; n];
    let mut sand = vec![0.0f32; n];
    let clay = vec![0.0f32; n];
    let mut mud = vec![0.0f32; n];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let wall = if y == 0 || y == h - 1 { 3.0 } else { 0.0 };
            if x < 10 {
                bedrock[i] = 5.0 - 0.04 * x as f32 + wall;
                mud[i] = 0.08;
            } else {
                bedrock[i] = 1.6 - 0.01 * (x - 10) as f32 + wall;
                sand[i] = 0.35;
                mud[i] = 0.0;
            }
        }
    }
    let strata = Strata::from_surface_and_layers(w, h, bedrock.clone(), [gravel, sand, clay, mud]);
    let mut cfg = EnvConfig::default();
    cfg.cell_m = dx;
    cfg.enable_weather = false;
    cfg.enable_groundwater = false;
    cfg.morph_scale = 300.0;
    let mut world = EnvWorld::from_strata(strata, cfg);
    world.set_all_borders(BorderCondition::Closed);
    for y in 1..h - 1 {
        world.set_border_inflow(0, y, 0.08);
        world.water.border_east[y] = BorderCondition::Open;
        let mut b = FaceControl::open(dx);
        b.crest_z = world.strata.z[y * w + 24] + 0.65;
        world.set_face_control(24, y, FaceDir::East, b);
    }
    let fert_before: f32 = (16..24)
        .flat_map(|x| (2..8).map(move |y| y * w + x))
        .map(|i| world.strata.surface_fertility(i))
        .sum();
    let mud_before: f32 = (16..24)
        .flat_map(|x| (2..8).map(move |y| y * w + x))
        .map(|i| world.strata.material_thickness(i, Material::Mud))
        .sum();
    world.reset_conservation_baseline();
    for _ in 0..16 {
        world.step(15.0);
    }
    for i in 0..n {
        assert!(world.strata.z[i] >= bedrock[i] - 1.0e-5, "scoured below bedrock at {i}");
    }
    let up_scour: f32 = (2..9).map(|x| 0.08 - world.strata.material_thickness(5 * w + x, Material::Mud)).sum();
    assert!(up_scour > 0.05, "expected real upstream headcut/erosion, got {up_scour}");
    let fert_after: f32 = (16..24)
        .flat_map(|x| (2..8).map(move |y| y * w + x))
        .map(|i| world.strata.surface_fertility(i))
        .sum();
    let mud_after: f32 = (16..24)
        .flat_map(|x| (2..8).map(move |y| y * w + x))
        .map(|i| world.strata.material_thickness(i, Material::Mud))
        .sum();
    assert!(mud_after > mud_before + 0.005, "expected mud deposition in pond: {mud_after} vs {mud_before}");
    assert!(fert_after > fert_before + 0.02, "expected pond fertility increase: {fert_after} vs {fert_before}");
    assert!(world.conservation_report().max_sediment_rel_error < 1.0e-4);
}

#[test]
fn winter_ice_differential_and_spring_snowmelt() {
    let w = 20usize;
    let h = 10usize;
    let dx = 0.5f32;
    let mut dem = vec![3.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            if y >= 2 && y <= 4 {
                dem[y * w + x] = 2.0 - 0.04 * x as f32;
            } else if x >= 6 && x <= 14 && y >= 5 && y <= 8 {
                dem[y * w + x] = 1.1;
            }
        }
    }
    let mut cfg = EnvConfig::default();
    cfg.cell_m = dx;
    cfg.climate = ClimateProfile::boreal_continental();
    cfg.start_day = 335.0;
    cfg.enable_weather = true;
    cfg.enable_groundwater = false;
    cfg.enable_erosion = false;
    let mut winter = EnvWorld::from_dem(w, h, &dem, cfg);
    winter.set_all_borders(BorderCondition::Closed);
    for y in 2..=4 {
        winter.set_border_inflow(0, y, 0.14);
        winter.water.border_east[y] = BorderCondition::Open;
    }
    for y in 5..=8 {
        for x in 6..=14 {
            winter.add_surface_water(x, y, 0.55);
        }
    }
    winter.step(10.0);
    winter.reset_conservation_baseline();
    for _ in 0..35 {
        winter.step_macro(86_400.0, 15.0);
    }
    let ice_calm = winter.climate.ice_m[7 * w + 10];
    let ice_riffle = winter.climate.ice_m[3 * w + 10];
    assert!(ice_calm > 0.08, "expected thick ice on calm pond, got {ice_calm}");
    assert!(ice_calm > ice_riffle + 0.04, "calm pond ice ({ice_calm}) should exceed fast riffle ({ice_riffle})");
    let snow_winter: f32 = winter.climate.snow_swe.iter().sum::<f32>() / (w * h) as f32;
    assert!(snow_winter > 0.002, "expected winter snowpack accumulation, got {snow_winter}");
    assert!(winter.conservation_report().water_rel_error < 1.0e-4);

    winter.climate.temp_offset_c = 25.0;
    for _ in 0..8 {
        winter.step_macro(86_400.0, 15.0);
    }
    let snow_spring: f32 = winter.climate.snow_swe.iter().sum::<f32>() / (w * h) as f32;
    let ice_spring = winter.climate.ice_m[7 * w + 10];
    assert!(snow_spring < snow_winter * 0.25, "expected snowmelt: {snow_spring} vs {snow_winter}");
    assert!(ice_spring < ice_calm * 0.5, "expected spring ice melt: {ice_spring} vs {ice_calm}");
    assert!(winter.conservation_report().water_rel_error < 1.0e-4);
}

#[test]
fn climate_annual_precipitation_and_diurnal_mean() {
    let profile = ClimateProfile::boreal_continental();
    let expected_mm: f32 = profile.precip_mm.iter().sum();
    let mut cfg = EnvConfig::default();
    cfg.climate = profile;
    cfg.start_day = 0.0;
    let world = EnvWorld::from_dem(2, 2, &[0.0; 4], cfg);
    let years = 5;
    let mut total_mm = 0.0f64;
    for d in 0..(365 * years) {
        let ws = world.climate.sample_weather_for_dt(d as f64 * 86_400.0, 86_400.0);
        total_mm += ((ws.rain_m_s + ws.snow_swe_m_s) as f64) * 86_400.0 * 1000.0;
    }
    let mean_annual_mm = (total_mm / years as f64) as f32;
    let ratio = mean_annual_mm / expected_mm;
    assert!(ratio > 0.85 && ratio < 1.15, "annual precip mismatch: got {mean_annual_mm}mm vs {expected_mm}mm (ratio={ratio})");

    let w_day = world.climate.sample_weather_for_dt(180.0 * 86_400.0, 86_400.0);
    let w_mid = world.climate.sample_weather_for_dt(180.5 * 86_400.0, 86_400.0);
    assert!((w_day.temp_c - w_mid.temp_c).abs() < 1.5, "1-day weather should not lock to diurnal extreme");
}

#[test]
fn parallel_matches_serial_with_waterfall_and_barrier() {
    let w = 64usize;
    let h = 48usize;
    let dx = 0.5f32;
    let mut z = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let cy = 24.0 + 4.0 * ((x as f32) * 0.1).sin();
            let bank = ((y as f32 - cy).abs() / 6.0).clamp(0.0, 1.0);
            let cliff = if x < 24 { 4.5 - 0.02 * x as f32 } else { 1.5 - 0.01 * (x - 24) as f32 };
            z[y * w + x] = cliff + 2.0 * bank * bank;
        }
    }
    let build = |threads: usize| {
        let mut cfg = EnvConfig::default();
        cfg.cell_m = dx;
        cfg.threads = threads;
        cfg.enable_weather = false;
        cfg.enable_groundwater = false;
        cfg.enable_erosion = false;
        let mut world = EnvWorld::from_dem(w, h, &z, cfg);
        world.set_all_borders(BorderCondition::Closed);
        for y in 20..28 {
            world.set_border_inflow(0, y, 0.05);
            world.water.border_east[y] = BorderCondition::Open;
        }
        for y in 16..34 {
            let mut fc = FaceControl::open(dx);
            fc.crest_z = world.strata.z[y * w + 46] + 0.55;
            fc.seepage_k = 0.001;
            world.set_face_control(46, y, FaceDir::East, fc);
        }
        world.reset_conservation_baseline();
        for _ in 0..4 {
            world.step(15.0);
        }
        world
    };
    let s1 = build(1);
    let s4 = build(4);
    let mut max_diff = 0.0f32;
    for i in 0..w * h {
        max_diff = max_diff.max((s1.water.h[i] - s4.water.h[i]).abs());
    }
    assert!(max_diff < 1.0e-5, "parallel vs serial depth diff={max_diff}");
    assert_eq!(s1.water.waterfalls.len(), s4.water.waterfalls.len());
    assert!(s4.water.waterfalls.len() >= 1);
    assert!((s1.water.last_metrics.max_dh_dt - s4.water.last_metrics.max_dh_dt).abs() < 1.0e-4);
    assert!(s4.conservation_report().water_rel_error < 1.0e-5);
}

#[test]
fn seam_conservation_fixed_stage_sediment_advection_and_aperture() {
    for threads in [1usize, 4usize] {
        let mut cfg = EnvConfig::default();
        cfg.cell_m = 1.0;
        cfg.threads = threads;
        cfg.enable_weather = false;
        cfg.enable_groundwater = false;
        cfg.enable_erosion = false;
        let mut world = EnvWorld::from_dem(32, 32, &vec![0.0; 32 * 32], cfg);
        world.set_all_borders(BorderCondition::Closed);
        for y in 0..8 {
            for x in 0..8 {
                world.add_surface_water(x, y, 0.6);
            }
        }
        world.step(2.0);
        for y in 0..8 {
            for x in 0..16 {
                let cur = world.water.h[y * 32 + x];
                world.add_surface_water(x, y, -cur);
            }
        }
        world.add_surface_water(20, 4, 0.5);
        world.reset_conservation_baseline();
        world.step(1.0);
        let rep = world.conservation_report();
        assert!(rep.water_error_m3.abs() < 1.0e-4, "stale seam leak [t={threads}]: err={}", rep.water_error_m3);
    }

    let run_fs = |dx: f32| {
        let mut world = flat_world(8, 4, dx, 1.0);
        for y in 0..4 {
            world.water.border_west[y] = BorderCondition::FixedStage(2.0);
            world.water.border_east[y] = BorderCondition::FixedStage(0.0);
        }
        world.reset_conservation_baseline();
        world.step(0.01);
        (world.water.cum_inflow_m3, world.water.cum_outflow_m3)
    };
    let (in1, out1) = run_fs(1.0);
    let (in4, out4) = run_fs(4.0);
    assert!(out1 < 1.0e-7 && out4 < 1.0e-7, "dry FixedStage drained: {out1}, {out4}");
    assert!((in4 / in1 - 4.0).abs() < 0.25, "FixedStage should scale with dx: {in4} vs {in1}");

    let w = 40usize;
    let h = 4usize;
    let mut cfg = EnvConfig::default();
    cfg.cell_m = 1.0;
    cfg.enable_weather = false;
    cfg.enable_groundwater = false;
    cfg.enable_erosion = true;
    let mut ch = EnvWorld::from_dem(w, h, &vec![0.0; w * h], cfg);
    ch.set_all_borders(BorderCondition::Closed);
    for y in 1..3 {
        for x in 0..w {
            ch.water.h[y * w + x] = 0.5;
            ch.water.vx[y * w + x] = 1.0;
            if x + 1 < w {
                ch.water.qx[y * (w - 1) + x] = 0.5;
            }
        }
        ch.erosion.sed[Material::Mud.idx()][y * w + 2] = 0.02;
    }
    ch.erosion.step(&mut ch.strata, &ch.water, 40.0);
    let far_mud: f32 = (18..w).map(|x| ch.erosion.sed[Material::Mud.idx()][w + x]).sum();
    assert!(far_mud > 1.0e-4, "sediment advection stalled (CFL bug): far_mud={far_mud}");

    let run_gate = |aperture: f32| {
        let mut z = vec![0.0f32; 16 * 6];
        for y in 0..6 {
            for x in 0..16 {
                z[y * 16 + x] = 2.0 - 0.04 * x as f32 + if y == 0 || y == 5 { 2.0 } else { 0.0 };
            }
        }
        let mut cfg = EnvConfig::default();
        cfg.cell_m = 0.5;
        cfg.enable_weather = false;
        cfg.enable_groundwater = false;
        cfg.enable_erosion = false;
        let mut world = EnvWorld::from_dem(16, 6, &z, cfg);
        world.set_all_borders(BorderCondition::Closed);
        for y in 1..5 {
            world.set_border_inflow(0, y, 0.04);
            world.water.border_east[y] = BorderCondition::Open;
            let mut fc = FaceControl::open(0.5);
            fc.aperture = aperture;
            world.set_face_control(8, y, FaceDir::East, fc);
        }
        world.step(0.0);
        for _ in 0..8 {
            world.step(10.0);
        }
        (world.water.h[3 * 16 + 7], world.water.cum_outflow_m3)
    };
    let (h_open, out_open) = run_gate(1.0);
    let (h_narrow, out_narrow) = run_gate(0.2);
    let (h_shut, out_shut) = run_gate(0.0);
    assert!(h_narrow > h_open + 0.01 && out_narrow < out_open);
    assert!(h_shut > h_narrow && out_shut < 1.0e-5);
}

#[test]
fn macro_groundwater_no_checkerboard_and_dam_retains_soil() {
    let w = 24usize;
    let h = 12usize;
    let n = w * h;
    let mut bedrock = vec![0.0f32; n];
    let mut sand = vec![0.0f32; n];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let bank = ((y as f32 - 5.5).abs() / 5.5).powi(2);
            bedrock[i] = 2.0 - 0.04 * x as f32 + 1.5 * bank;
            sand[i] = 1.4;
        }
    }
    let strata = Strata::from_surface_and_layers(w, h, bedrock, [vec![0.0; n], sand, vec![0.0; n], vec![0.0; n]]);
    let mut cfg = EnvConfig::default();
    cfg.cell_m = 0.5;
    cfg.enable_weather = false;
    cfg.enable_groundwater = true;
    cfg.enable_erosion = false;
    cfg.initial_wt_depth = 0.4;
    let mut gw_world = EnvWorld::from_strata(strata, cfg);
    gw_world.set_all_borders(BorderCondition::Closed);
    for y in 0..h {
        gw_world.water.border_east[y] = BorderCondition::Open;
    }
    gw_world.reset_conservation_baseline();
    for _ in 0..5 {
        gw_world.step_macro(86_400.0, 10.0);
    }
    let mut alt_sign_spikes = 0usize;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            let hc = gw_world.groundwater.head[i];
            let hl = gw_world.groundwater.head[i - 1];
            let hr = gw_world.groundwater.head[i + 1];
            let hu = gw_world.groundwater.head[i - w];
            let hd = gw_world.groundwater.head[i + w];
            let avg = 0.25 * (hl + hr + hu + hd);
            let strict_ext = (hc - hl) * (hc - hr) > 0.0 && (hc - hu) * (hc - hd) > 0.0;
            if strict_ext && (hc - avg).abs() > 0.02 {
                alt_sign_spikes += 1;
            }
        }
    }
    assert_eq!(alt_sign_spikes, 0, "macro-step groundwater checkerboard spikes={alt_sign_spikes}");
    assert!(gw_world.conservation_report().water_rel_error < 1.0e-5);

    let wd = 16usize;
    let hd = 6usize;
    let nd = wd * hd;
    let mut bd = vec![0.0f32; nd];
    let mut sd = vec![0.0f32; nd];
    for y in 0..hd {
        for x in 0..wd {
            let i = y * wd + x;
            if x <= 7 {
                bd[i] = 1.0;
                sd[i] = 1.5;
            } else {
                bd[i] = 0.5;
                sd[i] = 0.2;
            }
        }
    }
    let strata_d = Strata::from_surface_and_layers(wd, hd, bd, [vec![0.0; nd], sd, vec![0.0; nd], vec![0.0; nd]]);
    let mut cfg_d = EnvConfig::default();
    cfg_d.cell_m = 0.5;
    cfg_d.enable_weather = false;
    cfg_d.enable_groundwater = false;
    cfg_d.enable_erosion = true;
    let mut dam = EnvWorld::from_strata(strata_d, cfg_d);
    dam.set_all_borders(BorderCondition::Closed);
    for y in 0..hd {
        let mut fc = FaceControl::open(0.5);
        fc.crest_z = 3.2;
        dam.set_face_control(7, y, FaceDir::East, fc);
    }
    let z_up_before = dam.strata.z[3 * wd + 7];
    for _ in 0..15 {
        dam.erosion.step_slumping(&mut dam.strata, &dam.water, 20.0);
    }
    let z_up_after = dam.strata.z[3 * wd + 7];
    assert!((z_up_after - z_up_before).abs() < 1.0e-5, "soil slumped through solid dam wall: {z_up_before} -> {z_up_after}");
}

#[test]
fn harvest_material_replenishes_and_conserves_mass() {
    let n = 16usize;
    let strata = Strata::from_surface_and_layers(
        4,
        4,
        vec![1.0; n],
        [vec![0.10; n], vec![0.10; n], vec![0.10; n], vec![0.30; n]],
    );
    let mut cfg = EnvConfig::default();
    cfg.enable_weather = false;
    cfg.enable_groundwater = false;
    cfg.enable_erosion = false;
    let mut world = EnvWorld::from_strata(strata, cfg);
    let i = 5usize;
    let z0 = world.strata.z[i];
    let taken = world.harvest_material(1, 1, Material::Mud, 0.10);
    assert!((taken - 0.10).abs() < 1.0e-5);
    assert!((world.strata.z[i] - (z0 - 0.10)).abs() < 1.0e-5);
    assert!(world.strata.active_thickness(i) > 0.10);
    let rep = world.conservation_report();
    assert!(rep.max_sediment_rel_error < 1.0e-5, "rel={}", rep.max_sediment_rel_error);
}
