use sim::buildings::BuildingKind;
use sim::runtime::SimThread;
use sim::worldgen::{from_heights, RealMap};
use sim::{save, step, Command, SimState, STEP_DAYS};
use std::time::{Duration, Instant};

fn small_valley_sim() -> SimState {
    let n = 40usize;
    let mut z = vec![0.0f32; n * n];
    let mid = n / 2;
    for y in 0..n {
        let slope = (n - 1 - y) as f32 * 0.014;
        for x in 0..n {
            let dx = (x as f32 - mid as f32).abs();
            let bank = if dx <= 2.0 { 0.0 } else { ((dx - 2.0) * 0.35).min(3.0) };
            z[y * n + x] = 3.0 + slope + bank;
        }
    }
    let map = RealMap {
        cell_m: 1.0,
        inflows: &[(mid, 0, 2.0)],
        cover: None,
        flora: "default",
        climate: env::ClimateProfile::boreal_continental(),
        sea_level_m: 345.0,
    };
    let world = from_heights(42, n, z, &map).unwrap();
    let mut s = SimState::from_world_with_flora(42, world, "default");
    s.fog.reveal_all();
    s.colony.spawn_founders(&[(mid - 3, mid), (mid - 3, mid + 1), (mid + 3, mid), (mid + 3, mid + 1)]);
    sim::agents::place_beavers(&mut s);
    s
}

#[test]
fn sim_steps_impounds_dam_and_roundtrips_save() {
    let mut s = small_valley_sim();
    assert!(s.buildings.buildings.is_empty());
    let mid = s.world.size / 2;
    let before = *s.water.depth.get(mid, mid - 2).unwrap();
    assert!(before > 0.02, "expected flowing stream before dam, got {before}");

    let dam_cells: Vec<((usize, usize), f32)> = ((mid - 3)..=(mid + 3)).map(|x| ((x, mid), 0.85)).collect();
    s.water.raise_dam(&dam_cells).unwrap();
    for _ in 0..48 {
        step(&mut s, STEP_DAYS).unwrap();
    }
    let after = *s.water.depth.get(mid, mid - 2).unwrap();
    assert!(after > before + 0.05, "expected dam to impound water upstream: before={before}, after={after}");

    s.resources.keep(|r| !(5..8).contains(&r.cell.0) || !(5..8).contains(&r.cell.1));
    let stockpile = s.place_site(BuildingKind::of("Stockpile"), (5, 5)).unwrap();
    s.buildings.stores.put_at(stockpile, sim::buildings::Good::food(), 12.0).unwrap();

    let tmp = std::env::temp_dir().join("beaver_sim_roundtrip_test.sav");
    save::save(&s, "test_valley", &tmp).unwrap();
    let (hdr, loaded) = save::load(&tmp).unwrap();
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(hdr.map, "test_valley");
    assert_eq!(loaded.colony.beavers.len(), s.colony.beavers.len());
    assert!((loaded.world.sea_level_m - 345.0).abs() < 1e-4);
    assert!(loaded.buildings.building(stockpile).unwrap().is_complete());
    assert_eq!(loaded.buildings.stores.stock_of(stockpile, sim::buildings::Good::food()), 12.0);
}

#[test]
fn sim_thread_delivers_events_once_and_toggles_fog() {
    let mut s = small_valley_sim();
    s.fog.set_disabled(false);
    let mid = s.world.size / 2;
    let thread = SimThread::spawn(s);
    thread.fog(true).unwrap();
    thread
        .command(
            1,
            Command::PlaceSite {
                kind: BuildingKind::home(),
                pos: (mid - 5, mid),
            },
        )
        .unwrap();
    thread.clock(false, 8.0).unwrap();

    let deadline = Instant::now() + Duration::from_secs(2);
    let mut seen_events = 0usize;
    let mut fog_disabled = false;
    let mut snapshots = 0usize;
    while Instant::now() < deadline && snapshots < 4 {
        if let Some(snap) = thread.poll() {
            snapshots += 1;
            fog_disabled = snap.state.fog.disabled;
            seen_events += snap.state.colony.events.len();
            thread.recycle(snap.state);
        } else {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert!(snapshots >= 1);
    assert!(fog_disabled);
    assert!(seen_events < 64, "journal events must not repeat infinitely");
}

#[test]
fn dam_preview_displaces_water_holds_integrity_and_gates_flow() {
    let mut s = small_valley_sim();
    let mid = s.world.size / 2;
    let line: Vec<(usize, usize)> = ((mid - 3)..=(mid + 3)).map(|x| (x, mid)).collect();
    let targets = sim::dams::first_targets(&s, &line);

    let pv = sim::dam_preview::preview_heights(&s, &line, &targets).expect("dam preview");
    assert!(pv.inflow > 0.0, "dam preview must trace watershed to inflow sources");
    assert!(pv.fill_days.is_finite(), "dam preview fill_days must be finite");

    let settled = sim::dam_preview::settle(s.water.clone(), &s.height, &line, &targets).expect("settled preview");
    assert!(settled.rise > 0.05, "settled preview should show pond rise, got {}", settled.rise);
    assert!(settled.flooded.len() > 8, "settled preview should show flooded pond cells");

    let pairs: Vec<_> = line.iter().copied().zip(targets.iter().copied()).collect();
    s.water.raise_dam(&pairs).unwrap();
    let on_dam_now = *s.water.depth.get(mid, mid).unwrap();
    assert!(on_dam_now < 0.02, "raising dam must displace trapped river water, got {on_dam_now}");

    for _ in 0..96 {
        step(&mut s, STEP_DAYS).unwrap();
    }
    let integ = *s.water.dam_integrity.get(mid, mid).unwrap();
    assert!(integ > 0.95, "non-overtopped dam must not self-destruct, got integrity={integ}");

    s.water.set_gate((mid, mid), 0.0).unwrap();
    for _ in 0..48 {
        step(&mut s, STEP_DAYS).unwrap();
    }
    let gate_depth = *s.water.depth.get(mid, mid).unwrap();
    assert!(gate_depth > 0.02, "open gate must pass water through, got {gate_depth}");

    for &c in &line {
        s.water.clear_structure(c).unwrap();
    }
    assert!(*s.water.dam_height.get(mid, mid).unwrap() == 0.0);
}

#[test]
fn beavers_stay_unassigned_until_founding_lodge_is_built() {
    let mut s = small_valley_sim();
    let mid = s.world.size / 2;
    let line: Vec<(usize, usize)> = ((mid - 3)..=(mid + 3)).map(|x| (x, mid)).collect();
    let targets = sim::dams::first_targets(&s, &line);

    s.apply(Command::PlaceLine { kind: BuildingKind::dam(), cells: line.clone() }).unwrap();
    let dam_id = s.buildings.buildings.last().unwrap().id;
    let pairs: Vec<_> = line.iter().copied().zip(targets.iter().copied()).collect();
    s.water.raise_dam(&pairs).unwrap();
    for _ in 0..96 {
        step(&mut s, STEP_DAYS).unwrap();
    }

    let pid = sim::ponds::PondId::of_dam(dam_id);
    let ponds = sim::ponds::list(&s);
    let info = ponds.iter().find(|p| p.id == pid).expect("dam pond should exist");
    assert!(!info.settled, "pond must be unsettled before founding lodge");
    assert_eq!(info.population, 0, "no beavers may be assigned before founding lodge");
    assert!(info.leader.is_none(), "unsettled pond must not have a leader");
    for b in &s.colony.beavers {
        assert_eq!(sim::ponds::pond_of_beaver(&s, b.id), sim::ponds::PondId::NONE);
    }

    let lodge_pos = ((mid - 5)..=(mid + 5))
        .flat_map(|x| ((mid - 6)..=(mid - 2)).map(move |y| (x, y)))
        .find(|&p| s.check_site(BuildingKind::home(), p).is_ok())
        .expect("valid lodge site on pond shore");
    s.apply(Command::PlaceSite { kind: BuildingKind::home(), pos: lodge_pos }).unwrap();
    let lodge_id = s.buildings.buildings.last().unwrap().id;
    step(&mut s, STEP_DAYS).unwrap();
    for b in &s.colony.beavers {
        assert_eq!(
            sim::ponds::pond_of_beaver(&s, b.id),
            sim::ponds::PondId::NONE,
            "incomplete lodge site must not assign beavers to pond"
        );
    }

    let needed: Vec<_> = s.work.place(lodge_id).unwrap().site.as_ref().unwrap().needed.clone();
    for (g, amt) in needed {
        s.work.deliver(lodge_id, g, amt).unwrap();
    }
    let labour = s.work.place(lodge_id).unwrap().site.as_ref().unwrap().labour_needed;
    s.work.add_labour(lodge_id, labour).unwrap();
    for _ in 0..24 {
        step(&mut s, STEP_DAYS).unwrap();
    }

    let ponds = sim::ponds::list(&s);
    let info = ponds.iter().find(|p| p.id == pid).expect("dam pond should exist");
    assert!(info.settled, "pond should settle once founding lodge is built");
    assert_eq!(info.population, s.colony.beavers.len());
    assert!(info.leader.is_some());
    for b in &s.colony.beavers {
        assert_eq!(b.lodge, Some(lodge_id));
        assert_eq!(sim::ponds::pond_of_beaver(&s, b.id), pid);
    }
}

#[test]
fn canal_dig_and_step_preserve_env_sediment_conservation_and_height_sync() {
    let mut s = small_valley_sim();
    let mid = s.world.size / 2;
    let route: Vec<(usize, usize)> = (mid..=(mid + 4)).map(|x| (x, mid)).collect();
    s.water.dig_canal(&mut s.height, &route, 0.4, true).unwrap();
    for _ in 0..(6 * 96) {
        step(&mut s, STEP_DAYS).unwrap();
    }
    let rep = s.water.env.conservation_report();
    assert!(
        rep.max_sediment_rel_error < 1.0e-5,
        "sediment conservation violated after canal dig and stepping: err={:?}, rel={}",
        rep.sediment_error_m3,
        rep.max_sediment_rel_error
    );
    let idx = mid * s.world.size + (mid + 2);
    let diff = (s.height.as_slice()[idx] - s.water.env.strata.z[idx]).abs();
    assert!(diff < 1.0e-3, "height grid must track env.strata.z, diff={diff}");
}

#[test]
fn mud_digger_and_pebbler_harvest_strata_into_stores() {
    let mut s = small_valley_sim();
    let mid = s.world.size / 2;
    let line: Vec<(usize, usize)> = ((mid - 3)..=(mid + 3)).map(|x| (x, mid + 6)).collect();
    let targets = sim::dams::first_targets(&s, &line);
    s.apply(Command::PlaceLine { kind: BuildingKind::dam(), cells: line.clone() }).unwrap();
    let dam_id = s.buildings.buildings.last().unwrap().id;
    let pairs: Vec<_> = line.iter().copied().zip(targets.iter().copied()).collect();
    s.water.raise_dam(&pairs).unwrap();
    for _ in 0..48 {
        step(&mut s, STEP_DAYS).unwrap();
    }

    let finish = |s: &mut SimState, kind: BuildingKind| -> sim::buildings::BuildingId {
        let pos = ((mid - 6)..=(mid + 6))
            .flat_map(|x| ((mid - 8)..=(mid + 3)).map(move |y| (x, y)))
            .find(|&p| s.check_site(kind, p).is_ok())
            .expect("valid site");
        s.apply(Command::PlaceSite { kind, pos }).unwrap();
        let id = s.buildings.buildings.last().unwrap().id;
        let needed: Vec<_> = s.work.place(id).unwrap().site.as_ref().unwrap().needed.clone();
        for (g, amt) in needed {
            s.work.deliver(id, g, amt).unwrap();
        }
        let labour = s.work.place(id).unwrap().site.as_ref().unwrap().labour_needed;
        s.work.add_labour(id, labour).unwrap();
        step(s, STEP_DAYS).unwrap();
        id
    };

    let _lodge = finish(&mut s, BuildingKind::home());
    let stick_pile = finish(&mut s, BuildingKind::of("StickPile"));
    let pebble_heap = finish(&mut s, BuildingKind::of("PebbleHeap"));

    let pond = sim::ponds::PondId::of_dam(dam_id);
    let mud_job = sim::jobs::Job::of("MudDigger");
    let pebble_job = sim::jobs::Job::of("Pebbler");
    assert_eq!(sim::agents::strata_amount(&s, (mid, mid + 6), mud_job), 0.0);
    assert_eq!(sim::agents::strata_amount(&s, (mid, mid + 3), mud_job), 0.0);
    assert_eq!(sim::agents::strata_amount(&s, (mid, mid + 5), pebble_job), 0.0);

    let dry_bank = (0..s.world.size)
        .flat_map(|y| (0..s.world.size).map(move |x| (x, y)))
        .find(|&(x, y)| {
            *s.water.depth.get(x, y).unwrap() <= 0.01
                && sim::agents::strata_amount(&s, (x, y), mud_job) > 0.0
        })
        .expect("expected harvestable dry mud bank");
    let bank_z0 = *s.world.height.get(dry_bank.0, dry_bank.1).unwrap();
    let max_dz = sim::agents::strata_harvest_limit(&s, dry_bank, mud_job);
    assert!(max_dz <= sim::resources::MUD_MAX_BANK_CUT + 1e-5, "bank cut limit too high: {max_dz}");
    let _ = s.water.harvest_strata(&mut s.height, dry_bank, env::Material::Mud, max_dz);
    let bank_z1 = *s.height.get(dry_bank.0, dry_bank.1).unwrap();
    assert!(bank_z0 - bank_z1 <= sim::resources::MUD_MAX_BANK_CUT + 1e-4, "dry bank weakened too much: {} -> {}", bank_z0, bank_z1);
    assert_eq!(sim::agents::strata_harvest_limit(&s, dry_bank, mud_job), 0.0, "exhausted bank must not allow further mud cutting");

    s.apply(Command::AdjustRole { pond, role: mud_job, delta: 1 }).unwrap();
    s.apply(Command::StaffBuilding { building: pebble_heap, delta: 1 }).unwrap();

    for _ in 0..960 {
        step(&mut s, STEP_DAYS).unwrap();
        if s.buildings.stores.stock_of(stick_pile, sim::buildings::Good::of("Mud")) > 0.5
            && s.buildings.stores.stock_of(pebble_heap, sim::buildings::Good::of("Pebbles")) > 0.5 { break; }
    }

    let mud_stock = s.buildings.stores.stock_of(stick_pile, sim::buildings::Good::of("Mud"));
    let pebble_stock = s.buildings.stores.stock_of(pebble_heap, sim::buildings::Good::of("Pebbles"));
    assert!(mud_stock > 0.5, "expected mud digger to store mud, got {mud_stock}");
    assert!(pebble_stock > 0.5, "expected pebbler to store pebbles, got {pebble_stock}");

    let rep = s.water.env.conservation_report();
    assert!(rep.max_sediment_rel_error < 1.0e-5, "sediment conservation violated: rel={}", rep.max_sediment_rel_error);

    let tmp = std::env::temp_dir().join("beaver_strata_roundtrip_test.sav");
    save::save(&s, "test_strata", &tmp).unwrap();
    let (_, loaded) = save::load(&tmp).unwrap();
    let _ = std::fs::remove_file(&tmp);
    assert!((loaded.buildings.stores.stock_of(stick_pile, sim::buildings::Good::of("Mud")) - mud_stock).abs() < 1e-4);
    assert!((loaded.buildings.stores.stock_of(pebble_heap, sim::buildings::Good::of("Pebbles")) - pebble_stock).abs() < 1e-4);
}

#[test]
fn progression_switches_mega_engineering_and_pond_leader_automation() {
    let mut s = small_valley_sim();
    let mid = s.world.size / 2;

    let hm = BuildingKind::of("HaulMound").spec();
    let sb = BuildingKind::of("Seedbed").spec();
    let rl = BuildingKind::of("RaftLanding").spec();
    assert!(hm.work >= 25.0 && sb.work >= 30.0 && rl.work >= 40.0);
    assert!(BuildingKind::of("Pond").spec().requires_pop == 0);
    assert!(s.unlocked(BuildingKind::of("Hill")).is_err());

    let line: Vec<(usize, usize)> = ((mid - 3)..=(mid + 3)).map(|x| (x, mid + 6)).collect();
    let targets = sim::dams::first_targets(&s, &line);
    s.apply(Command::PlaceLine { kind: BuildingKind::dam(), cells: line.clone() }).unwrap();
    let dam_id = s.buildings.buildings.last().unwrap().id;
    let pairs: Vec<_> = line.iter().copied().zip(targets.iter().copied()).collect();
    s.water.raise_dam(&pairs).unwrap();
    for _ in 0..48 {
        step(&mut s, STEP_DAYS).unwrap();
    }

    let pid = sim::ponds::PondId::of_dam(dam_id);
    assert!(s.apply(Command::SetPondDirective { pond: pid, directive: sim::PondDirective::Projects }).is_err());

    let finish = |s: &mut SimState, kind: BuildingKind| -> sim::buildings::BuildingId {
        let pos = ((mid - 10)..=(mid + 10))
            .flat_map(|x| ((mid - 10)..=(mid + 4)).map(move |y| (x, y)))
            .find(|&p| s.check_site(kind, p).is_ok())
            .expect("valid site");
        s.apply(Command::PlaceSite { kind, pos }).unwrap();
        let id = s.buildings.buildings.last().unwrap().id;
        let needed: Vec<_> = s.work.place(id).unwrap().site.as_ref().unwrap().needed.clone();
        for (g, amt) in needed {
            s.work.deliver(id, g, amt).unwrap();
        }
        let labour = s.work.place(id).unwrap().site.as_ref().unwrap().labour_needed;
        s.work.add_labour(id, labour).unwrap();
        step(s, STEP_DAYS).unwrap();
        id
    };

    let _lodge = finish(&mut s, BuildingKind::home());
    let stick_pile = finish(&mut s, BuildingKind::of("StickPile"));
    let _haul_mound = finish(&mut s, BuildingKind::of("HaulMound"));
    let _pebble_heap = finish(&mut s, BuildingKind::of("PebbleHeap"));
    let _earthworks = finish(&mut s, BuildingKind::of("Earthworks"));
    assert!(s.unlocked(BuildingKind::of("Hill")).is_ok());
    assert!(s.unlocked(BuildingKind::of("Reshape")).is_ok());
    assert!(s.unlocked(BuildingKind::of("Pond")).is_ok());

    let sw_cell = (mid, mid + 6);
    s.apply(Command::AddSwitch { building: dam_id, cell: sw_cell, mask: sim::water::SWITCH_S | sim::water::SWITCH_W }).unwrap();
    let spot = sim::supply::Spot::cell(dam_id, sw_cell);
    for &(g, a) in &sim::content::content().works.switch {
        sim::supply::deposit(&mut s, spot, g, a);
    }
    assert!(sim::gates::work(&mut s, dam_id, sw_cell, sim::canals::GATE_WORK * 2.0).unwrap().is_some());
    assert!(s.water.face_blocked(sw_cell, (mid, mid + 7)));
    assert!(!s.water.face_blocked(sw_cell, (mid + 1, mid + 6)));
    s.water.raise_dam(&[((mid - 1, mid + 6), 0.95)]).unwrap();
    assert!(s.water.face_blocked(sw_cell, (mid - 1, mid + 6)));
    step(&mut s, STEP_DAYS).unwrap();
    assert!(!s.nav.can_move_step(sw_cell, (mid, mid + 7)));
    s.apply(Command::SetGate { building: dam_id, cell: sw_cell, setting: sim::GateSetting::Direct(sim::water::SWITCH_E) }).unwrap();
    assert!(sim::gates::work(&mut s, dam_id, sw_cell, sim::canals::GATE_WORK * 2.0).unwrap().is_some());
    assert!(!s.water.face_blocked(sw_cell, (mid, mid + 7)));
    assert!(s.water.face_blocked(sw_cell, (mid + 1, mid + 6)));
    s.apply(Command::RemoveGate { building: dam_id, cell: sw_cell }).unwrap();
    assert!(!s.water.face_blocked(sw_cell, (mid + 1, mid + 6)));

    let hill_area = sim::work::Area { min: (3, 3), max: (5, 5) };
    s.resources.boulders.clear();
    s.apply(Command::PlaceArea { kind: BuildingKind::of("Hill"), area: hill_area }).unwrap();
    let hill_id = s.buildings.buildings.last().unwrap().id;
    let z0 = *s.height.get(4, 4).unwrap();
    let used = sim::canals::fill(&mut s, hill_id, (4, 4), sim::canals::FILL_MUD_PER_STEP * 2.0, pid, None, sim::buildings::Use::Sites);
    assert!((used - sim::canals::FILL_MUD_PER_STEP).abs() < 1e-3, "fill must consume exact step mud, got {used}");
    assert!(*s.height.get(4, 4).unwrap() > z0 + 0.15);
    s.apply(Command::GrowCanal { canal: hill_id, growth: sim::CanalGrowth::Raise, cells: vec![(4, 4)] }).unwrap();
    let rep = s.water.env.conservation_report();
    assert!(rep.max_sediment_rel_error < 1.0e-5, "earthworks fill must conserve sediment: {}", rep.max_sediment_rel_error);

    let reshape_area = sim::work::Area { min: (mid - 1, mid + 2), max: (mid + 1, mid + 4) };
    s.apply(Command::PlaceArea { kind: BuildingKind::of("Reshape"), area: reshape_area }).unwrap();

    s.buildings.stores.put_at(stick_pile, sim::buildings::Good::of("Mud"), 30.0).unwrap();
    assert!(s.apply(Command::SetPondDirective { pond: pid, directive: sim::PondDirective::Projects }).is_err());
}

#[test]
fn silted_pond_fertility_and_groundwater_couple_to_ecology() {
    let mut s = small_valley_sim();
    let mid = s.world.size / 2;
    let bank = (mid - 3, mid);
    let upland = (2, 2);
    for _ in 0..96 {
        step(&mut s, STEP_DAYS).unwrap();
    }
    let m_bank = sim::forestry::moisture_at(&s, bank);
    let m_up = sim::forestry::moisture_at(&s, upland);
    assert!(m_bank >= m_up, "riparian groundwater moisture ({m_bank}) should be >= upland ({m_up})");

    let f0 = sim::forestry::soil_fertility_at(&s, bank);
    s.water.raise_terrain(&mut s.height, bank, env::Material::Mud, 0.35).unwrap();
    let f1 = sim::forestry::soil_fertility_at(&s, bank);
    assert!(f1 >= f0 && sim::forestry::fertility_x(&s, bank) > 1.0, "silted mud must increase soil fertility: {f0} -> {f1}");
}

#[test]
#[ignore]
fn bench_512_real_map_month_and_one_year_stability() {
    let (info, world) = sim::maps::world("ohe_four_forks").expect("load ohe_four_forks");
    let mut s = SimState::from_world_with_flora(info.seed(), world, &info.id);
    s.fog.reveal_all();
    let n = s.world.size;

    let mut river_cells: Vec<(usize, usize)> = (40..n - 40)
        .flat_map(|y| (40..n - 40).map(move |x| (x, y)))
        .filter(|&(x, y)| *s.water.depth.get(x, y).unwrap() > 0.25)
        .collect();
    river_cells.sort_by_key(|&(x, y)| x.abs_diff(n / 2) + y.abs_diff(n / 2));
    let anchor = river_cells[0];

    let dam_line: Vec<(usize, usize)> = ((anchor.0.saturating_sub(4))..=(anchor.0 + 4).min(n - 2))
        .map(|x| (x, anchor.1))
        .collect();
    let dam_targets = sim::dams::first_targets(&s, &dam_line);
    if s.apply(Command::PlaceLine { kind: BuildingKind::dam(), cells: dam_line.clone() }).is_ok() {
        let pairs: Vec<_> = dam_line.iter().copied().zip(dam_targets.iter().copied()).collect();
        let _ = s.water.raise_dam(&pairs);
    }

    let dry_near: Vec<(usize, usize)> = ((anchor.0.saturating_sub(14))..=(anchor.0 + 14).min(n - 2))
        .flat_map(|x| ((anchor.1.saturating_sub(14))..=(anchor.1 + 14).min(n - 2)).map(move |y| (x, y)))
        .filter(|&(x, y)| *s.water.depth.get(x, y).unwrap() < 0.01)
        .take(6)
        .collect();
    if dry_near.len() >= 4 {
        s.colony.spawn_founders(&dry_near[..4]);
        sim::agents::place_beavers(&mut s);
    }

    for _ in 0..96 {
        step(&mut s, STEP_DAYS).unwrap();
    }

    println!("=== 1-YEAR (360d) MULTI-SEASON BENCHMARK ON {} ({}x{}) ===", info.id, n, n);
    println!("month | day | season | s/mo  | wet   | max_d | max_v | wf | water_err | sed_err  | eroded_m3 | depos_m3  | trees | land_p | water_p | fertile | gw_avg | dam_ok | wild");
    let mut month_times = Vec::new();
    let mut prev_trees = 0usize;
    for month in 1..=12 {
        let t0 = Instant::now();
        for _ in 0..(30 * 96) {
            step(&mut s, STEP_DAYS).unwrap();
        }
        let secs = t0.elapsed().as_secs_f64();
        month_times.push(secs);
        let rep = s.water.env.conservation_report();
        let date = sim::calendar::Date::at(s.time_days);
        let wet = s.water.depth.as_slice().iter().filter(|&&d| d > 0.02).count();
        let max_d = s.water.depth.as_slice().iter().copied().fold(0.0f32, f32::max);
        let max_v = s.water.velocity.as_slice().iter().map(|&(u, v)| u.hypot(v)).fold(0.0f32, f32::max);
        let wf = s.water.env.water.waterfalls.len();
        let trees = s.resources.items().iter().filter(|r| r.kind.is_tree() && !r.snag).count();
        let land_p = s.resources.items().iter().filter(|r| r.kind.is_food_plant() && !r.kind.aquatic()).count();
        let water_p = s.resources.items().iter().filter(|r| r.kind.is_food_plant() && r.kind.aquatic()).count();
        let mut fertile = 0usize;
        let (mut gw_sum, mut gw_n) = (0.0f64, 0usize);
        for i in 0..(n * n) {
            let d = s.water.depth.as_slice()[i];
            if d <= 0.02 {
                if s.water.env.strata.surface_fertility(i) >= 0.62 { fertile += 1; }
                gw_sum += s.water.env.groundwater.moisture[i] as f64;
                gw_n += 1;
            }
        }
        let gw_avg = if gw_n > 0 { gw_sum / gw_n as f64 } else { 0.0 };
        let dam_ok = dam_line.iter().map(|&c| *s.water.dam_integrity.get(c.0, c.1).unwrap_or(&1.0)).fold(1.0f32, f32::min);
        let wild = s.wildlife.animals.len();
        let eroded: f64 = s.water.env.erosion.cum_eroded_m3.iter().sum();
        let depos: f64 = s.water.env.erosion.cum_deposited_m3.iter().sum();
        println!(
            "{month:>5} | {:>3.0} | {:>6?} | {:>5.2} | {:>5} | {:>5.2} | {:>5.2} | {:>2} | {:>9.2e} | {:>8.2e} | {:>9.1} | {:>9.1} | {:>5} | {:>6} | {:>7} | {:>7} | {:>6.3} | {:>6.2} | {:>4}",
            s.time_days, date.season, secs, wet, max_d, max_v, wf, rep.water_rel_error, rep.max_sediment_rel_error,
            eroded, depos,
            trees, land_p, water_p, fertile, gw_avg, dam_ok, wild
        );
        if month == 1 { prev_trees = trees; }
        assert!(rep.water_rel_error < 1.0e-3, "water conservation drifted at month {month}: {}", rep.water_rel_error);
        assert!(rep.max_sediment_rel_error < 1.0e-4, "sediment conservation drifted at month {month}: {}", rep.max_sediment_rel_error);
        assert!(wet > 500 && wet < (n * n) / 2, "unrealistic wet area at month {month}: {wet}");
        assert!(max_d < 30.0 && max_v < 25.0, "unstable hydraulics at month {month}: max_d={max_d}, max_v={max_v}");
    }
    let avg_s = month_times.iter().sum::<f64>() / month_times.len() as f64;
    let max_s = month_times.iter().copied().fold(0.0f64, f64::max);
    let end_trees = s.resources.items().iter().filter(|r| r.kind.is_tree() && !r.snag).count();
    let total_eroded: f64 = s.water.env.erosion.cum_eroded_m3.iter().sum();
    let total_depos: f64 = s.water.env.erosion.cum_deposited_m3.iter().sum();
    println!("SUMMARY: avg={avg_s:.2}s/mo, max={max_s:.2}s/mo, eroded={total_eroded:.1}m3, deposited={total_depos:.1}m3, trees {prev_trees} -> {end_trees}");
    assert!(total_eroded > 1.0, "erosion appears inactive over 1 year");
    assert!(end_trees > prev_trees / 2 && end_trees < prev_trees * 2, "tree population unstable: {prev_trees} -> {end_trees}");
    assert!(avg_s < 10.0 && max_s < 10.0, "sim exceeded 10s/month target: avg={avg_s:.2}s, max={max_s:.2}s");
}

#[test]
#[ignore]
fn bench_osterdalen_active_colony_one_year() {
    let (info, world) = sim::maps::world("osterdalen_bend").expect("load osterdalen_bend");
    let mut s = SimState::from_world_with_flora(info.seed(), world, &info.id);
    s.fog.reveal_all();
    let n = s.world.size;
    let mut river: Vec<(usize, usize)> = (40..n - 40)
        .flat_map(|y| (40..n - 40).map(move |x| (x, y)))
        .filter(|&(x, y)| *s.water.depth.get(x, y).unwrap() > 0.25)
        .collect();
    river.sort_by_key(|&(x, y)| x.abs_diff(n / 2) + y.abs_diff(n / 2));
    let anchor = river[0];
    let dam_line: Vec<(usize, usize)> = ((anchor.0.saturating_sub(5))..=(anchor.0 + 5).min(n - 2))
        .map(|x| (x, anchor.1))
        .collect();
    let dam_targets = sim::dams::first_targets(&s, &dam_line);
    let mut pid = sim::ponds::PondId::NONE;
    if s.apply(Command::PlaceLine { kind: BuildingKind::dam(), cells: dam_line.clone() }).is_ok() {
        let dam_id = s.buildings.buildings.last().unwrap().id;
        pid = sim::ponds::PondId::of_dam(dam_id);
        let pairs: Vec<_> = dam_line.iter().copied().zip(dam_targets.iter().copied()).collect();
        let _ = s.water.raise_dam(&pairs);
        let _ = s.water.set_switch(anchor, sim::water::SWITCH_W, *s.height.get(anchor.0, anchor.1).unwrap() + 1.2);
    }
    let dry_near: Vec<(usize, usize)> = ((anchor.0.saturating_sub(18))..=(anchor.0 + 18).min(n - 2))
        .flat_map(|x| ((anchor.1.saturating_sub(18))..=(anchor.1 + 18).min(n - 2)).map(move |y| (x, y)))
        .filter(|&(x, y)| *s.water.depth.get(x, y).unwrap() < 0.01)
        .take(8)
        .collect();
    if dry_near.len() >= 4 {
        s.colony.spawn_founders(&dry_near[..4]);
        sim::agents::place_beavers(&mut s);
    }
    for _ in 0..96 {
        step(&mut s, STEP_DAYS).unwrap();
    }
    if let Some(pos) = ((anchor.0.saturating_sub(14))..=(anchor.0 + 14).min(n - 4))
        .flat_map(|x| ((anchor.1.saturating_sub(14))..=(anchor.1 + 14).min(n - 4)).map(move |y| (x, y)))
        .find(|&p| s.check_site(BuildingKind::home(), p).is_ok())
    {
        if s.apply(Command::PlaceSite { kind: BuildingKind::home(), pos }).is_ok() {
            let lid = s.buildings.buildings.last().unwrap().id;
            let needed: Vec<_> = s.work.place(lid).unwrap().site.as_ref().unwrap().needed.clone();
            for (g, amt) in needed { let _ = s.work.deliver(lid, g, amt); }
            let lab = s.work.place(lid).unwrap().site.as_ref().unwrap().labour_needed;
            let _ = s.work.add_labour(lid, lab);
            for _ in 0..24 { step(&mut s, STEP_DAYS).unwrap(); }
            let _ = s.apply(Command::SetAutoAssign { pond: pid, on: true });
        }
    }

    println!("=== 1-YEAR ACTIVE COLONY BENCHMARK ON {} ({}x{}) ===", info.id, n, n);
    let mut times = Vec::new();
    let mut max_wf = 0usize;
    for month in 1..=12 {
        let t0 = Instant::now();
        for _ in 0..(30 * 96) {
            step(&mut s, STEP_DAYS).unwrap();
        }
        let secs = t0.elapsed().as_secs_f64();
        times.push(secs);
        let rep = s.water.env.conservation_report();
        let wf = s.water.env.water.waterfalls.len();
        max_wf = max_wf.max(wf);
        let wet = s.water.depth.as_slice().iter().filter(|&&d| d > 0.02).count();
        let trees = s.resources.items().iter().filter(|r| r.kind.is_tree() && !r.snag).count();
        let pop = s.colony.beavers.len();
        let blds = s.buildings.buildings.len();
        let food = sim::ponds::pond_stock(&s, pid, sim::buildings::Good::food()).0;
        let eroded: f64 = s.water.env.erosion.cum_eroded_m3.iter().sum();
        println!(
            "m{month:>2} ({:>6?}): {secs:.2}s/mo | wet={wet} | wf={wf} | pop={pop} | blds={blds} | food={food:.0} | trees={trees} | eroded={eroded:.1}m3 | w_err={:.2e} | s_err={:.2e}",
            sim::calendar::Date::at(s.time_days).season, rep.water_rel_error, rep.max_sediment_rel_error
        );
        assert!(rep.water_rel_error < 1.0e-3);
        assert!(rep.max_sediment_rel_error < 1.0e-4);
        assert!(wet > 500 && wet < (n * n) / 2);
    }
    let avg_s = times.iter().sum::<f64>() / times.len() as f64;
    let max_s = times.iter().copied().fold(0.0f64, f64::max);
    println!("OSTERDALEN SUMMARY: avg={avg_s:.2}s/mo, max={max_s:.2}s/mo, max_wf={max_wf}");
    assert!(avg_s < 10.0 && max_s < 10.0, "exceeded 10s/mo: avg={avg_s:.2}s, max={max_s:.2}s");
}

#[test]
fn regional_species_survive_save_roundtrip() {
    use sim::wildlife::{Animal,Doing,Kind};
    let mut s=small_valley_sim();
    s.resources.flora="penobscot_forks".into();
    assert!(sim::predators::summon(&mut s));
    s.wildlife.animals.push(Animal {id:47,kind:Kind::CanadaJay,pos:(12.5,16.5),heading:0.0,pace:0.0,doing:Doing::Rest {until:1.0},leave_by:20.0,path:Vec::new(),next_look:1.0,track:Default::default()});
    let path=std::env::temp_dir().join("beaver_regional_species_test.sav");
    save::save(&s,"penobscot_forks",&path).unwrap();
    let (_,loaded)=save::load(&path).unwrap();
    let _=std::fs::remove_file(&path);
    assert_eq!(loaded.resources.flora,"penobscot_forks");
    assert_eq!(loaded.predators.wolves[0].kind,Kind::EasternCoyote);
    assert_eq!(loaded.wildlife.animals[0].kind,Kind::CanadaJay);
    assert_eq!(loaded.wildlife.animals[0].doing,Doing::Rest {until:1.0});
}

#[test]
fn gathering_crosses_pond_boundaries_for_wood_food_and_strata() {
    use sim::agents::{Assignment, CollectTarget, Gather};
    use sim::buildings::Good;
    use sim::jobs::Job;
    use sim::resources::ResourceKind;
    use sim::work::Area;

    for role in ["Feller", "Forager", "MudDigger", "Pebbler"].map(Job::of) {
        let mut s = small_valley_sim();
        s.resources.keep(|_| false);
        s.time_days = 130.0;
        s.water.depth.as_mut_slice().fill(0.0);
        s.water.ice.as_mut_slice().fill(0.0);
        let home_pond = test_pond(&mut s, 10, (6..=14).map(|y| (20, y)).collect());
        let other_pond = test_pond(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
        let home = test_building(&mut s, BuildingKind::home(), (14, 9));
        test_building(&mut s, BuildingKind::of("Stockpile"), (16, 11));
        for b in &mut s.colony.beavers { b.lodge = Some(home); }
        let who = s.colony.beavers[0].id;
        sim::agents::place_beavers(&mut s);
        sim::ponds::step(&mut s);
        s.colony.beavers[0].pos = (15.5, 28.5);
        let agent = s.agents.by_id.get_mut(&who).unwrap();
        agent.cell = (15, 28);
        agent.inside = false;
        let cell = (15, 29);
        assert_eq!(sim::ponds::pond_of_beaver(&s, who), home_pond);
        assert_eq!(sim::ponds::pond_of_cell(&s, cell), other_pond);
        let area = Area { min: cell, max: cell };
        let (assignment, target, good) = if let Some(st) = role.strata() {
            let i = cell.1 * s.world.size + cell.0;
            s.water.env.strata.active[st.material.idx()][i] = 0.2;
            s.water.env.groundwater.moisture[i] = 0.95;
            (Assignment::Strata(role, area), CollectTarget::Strata(cell, role), st.good)
        } else {
            let wood = role == Job::of("Feller");
            let kind = if wood { ResourceKind::felled() } else { ResourceKind::food_plant(false) };
            let id = s.resources.add(kind, cell, 4.0);
            (Assignment::Area(if wood { ResourceKind::tree() } else { kind }, area),
                CollectTarget::Resource(id), if wood { Good::of("Sticks") } else { Good::food() })
        };
        s.apply(Command::Assign { who: vec![who], to: Some(assignment), queue: false }).unwrap();
        let gather = Gather::resolve(&s, Some(who), assignment).unwrap();
        assert_eq!(gather.pick(&s, s.agents.get(who).unwrap().cell), Some(target));
        assert!(gather.open_target(&s, target, who));
        for _ in 0..32 {
            s.time_days += STEP_DAYS as f64;
            sim::agents::step(&mut s, STEP_DAYS);
            if s.agents.get(who).unwrap().load.is_some() { break; }
        }
        assert!(s.agents.get(who).unwrap().load.is_some_and(|load| load.good == good && load.amount > 0.0), "{} failed to gather across a pond boundary", role.name());
    }
}

fn test_building(s: &mut SimState, kind: BuildingKind, pos: (usize, usize)) -> sim::buildings::BuildingId {
    use sim::buildings::{Building, BuildingId, Status};
    let id = BuildingId(s.buildings.fresh_id());
    let b = Building::new(id, kind, pos, Status::Complete);
    s.work.add_complete(&b).unwrap();
    s.buildings.buildings.push(b);
    id
}

fn test_pond(s: &mut SimState, y: usize, flooded: Vec<(usize, usize)>) -> sim::ponds::PondId {
    let id = sim::dams::place(s, &[(20, y)]).unwrap();
    let d = s.buildings.buildings.iter_mut().find(|b| b.id == id).unwrap().dam.as_mut().unwrap();
    d.pond = Some(sim::dams::Pond {
        level: 4.0, full_level: 4.0, bottom: 3.0, area: flooded.len(), volume: 12.0,
        max_depth: 1.0, inflow: 1.0, outflow: 1.0, days_to_full: 0.0,
        spill: sim::dams::Spill::None, flooded,
    });
    sim::ponds::PondId::of_dam(id)
}

#[test]
fn economy_first_dam_keeps_founders_connected_to_starting_stock() {
    let mut s = small_valley_sim();
    s.resources.keep(|_| false);
    let stock = s.place_site(BuildingKind::of("Stockpile"), (12, 12)).unwrap();
    let food = sim::buildings::Good::food();
    s.buildings.stores.put_at(stock, food, 20.0).unwrap();
    sim::ponds::step(&mut s);
    assert_eq!(sim::ponds::pond_of_building(&s, stock), sim::ponds::PondId::NONE);

    let line: Vec<_> = (17..=23).map(|x| (x, 20)).collect();
    let targets = sim::dams::first_targets(&s, &line);
    let id = sim::dams::place(&mut s, &line).unwrap();
    s.water.raise_dam(&line.into_iter().zip(targets).collect::<Vec<_>>()).unwrap();
    for _ in 0..32 {
        step(&mut s, STEP_DAYS).unwrap();
    }
    let pond = sim::ponds::PondId::of_dam(id);
    assert_eq!(sim::ponds::pond_of_building(&s, stock), pond);
    assert!(s.colony.beavers.iter().all(|b| b.lodge.is_none() && sim::ponds::pond_of_beaver(&s, b.id) == pond));
    for b in &mut s.colony.beavers { b.needs.food = 0.0; }
    step(&mut s, STEP_DAYS).unwrap();
    assert!(s.colony.beavers.iter().all(|b| b.needs.food > 0.5));

    let lodge_pos = (15..=22).flat_map(|x| (12..=18).map(move |y| (x, y)))
        .find(|&p| s.check_site(BuildingKind::home(), p).is_ok()).unwrap();
    let lodge = s.place_site(BuildingKind::home(), lodge_pos).unwrap();
    let site = s.work.place(lodge).unwrap().site.as_ref().unwrap();
    let (materials, labour) = (site.needed.clone(), site.labour_needed);
    for (good, amount) in materials { s.work.deliver(lodge, good, amount).unwrap(); }
    s.work.add_labour(lodge, labour).unwrap();
    for _ in 0..3 { step(&mut s, STEP_DAYS).unwrap(); }
    assert!(s.colony.beavers.iter().all(|b| b.lodge == Some(lodge) && sim::ponds::pond_of_beaver(&s, b.id) == pond));
}

#[test]
fn dams_sharing_water_merge_existing_communities_and_keep_the_original_name() {
    use sim::buildings::Good;
    let mut s = small_valley_sim();
    s.time_days = 130.0;
    s.resources.keep(|_| false);
    let first = test_pond(&mut s, 10, (7..=14).map(|y| (20, y)).collect());
    let second = test_pond(&mut s, 30, (26..=33).map(|y| (20, y)).collect());
    let home = test_building(&mut s, BuildingKind::home(), (14, 9));
    let other_home = test_building(&mut s, BuildingKind::home(), (14, 29));
    let local = test_building(&mut s, BuildingKind::of("Stockpile"), (22, 9));
    let remote = test_building(&mut s, BuildingKind::of("Stockpile"), (22, 30));
    let other_family = s.colony.spawn_founders(&[(14, 29)]);
    for b in &mut s.colony.beavers { b.lodge = Some(if b.family == other_family { other_home } else { home }); }
    sim::agents::place_beavers(&mut s);
    sim::ponds::step(&mut s);
    sim::names::step(&mut s);
    let original_name = sim::ponds::pond_name(&s, first);
    let leader = s.ponds.leaders[&first];
    let food = Good::food();
    s.buildings.stores.put_at(local, food, 5.0).unwrap();
    s.buildings.stores.put_at(remote, food, 10.0).unwrap();
    assert_eq!(sim::ponds::list(&s).len(), 2);
    assert!(sim::ponds::directives_unlocked(&s));
    assert_eq!(sim::ponds::pond_of_building(&s, remote), second);

    let dam = s.buildings.buildings.iter_mut().find(|b| b.id == second.dam().unwrap()).unwrap();
    dam.dam.as_mut().unwrap().pond.as_mut().unwrap().flooded = (7..=15).map(|y| (20, y)).collect();
    sim::ponds::invalidate(&mut s);
    sim::ponds::step(&mut s);
    sim::names::step(&mut s);

    let ponds = sim::ponds::list(&s);
    assert_eq!(ponds.len(), 1);
    assert_eq!(ponds[0].id, first);
    assert_eq!(ponds[0].name, original_name);
    assert_eq!(ponds[0].water_cells, 9);
    assert_eq!(ponds[0].population, s.colony.beavers.len());
    assert_eq!(ponds[0].leader, Some(leader));
    assert!(!sim::ponds::directives_unlocked(&s));
    assert_eq!(sim::ponds::pond_of_building(&s, second.dam().unwrap()), first);
    assert_eq!(sim::ponds::pond_of_building(&s, other_home), first);
    assert_eq!(sim::ponds::pond_of_building(&s, remote), first);
    assert_eq!(sim::ponds::pond_stock(&s, first, food).0, 15.0);
    assert_eq!(sim::names::pond_name(&s, second.dam().unwrap()), Some(original_name.as_str()));
    assert_eq!(sim::names::pond_name(&s, home), None);
    assert_eq!(s.names.ponds.iter().filter(|p| p.dam.is_some()).count(), 1);
    sim::ponds::invalidate(&mut s);
    sim::ponds::step(&mut s);
    assert_eq!(sim::ponds::list(&s).len(), 1);
    assert_eq!(sim::ponds::pond_stock(&s, first, food).0, 15.0);
}

#[test]
fn economy_separate_ponds_keep_separate_stock_and_account_for_unusable_food() {
    let mut s = small_valley_sim();
    s.resources.keep(|_| false);
    let a = test_pond(&mut s, 10, (7..=19).map(|y| (20, y)).collect());
    let b = test_pond(&mut s, 30, (20..=33).map(|y| (20, y)).collect());
    let home = test_building(&mut s, BuildingKind::home(), (14, 9));
    let local = test_building(&mut s, BuildingKind::of("Stockpile"), (22, 9));
    let remote = test_building(&mut s, BuildingKind::of("Stockpile"), (22, 30));
    for beaver in &mut s.colony.beavers { beaver.lodge = Some(home); beaver.needs.food = 0.0; }
    sim::ponds::step(&mut s);
    let food = sim::buildings::Good::food();
    s.buildings.stores.put_at(local, food, 5.0).unwrap();
    s.buildings.stores.put_at(remote, food, 10.0).unwrap();
    let water = |p| sim::ponds::pond_water_cells(&s, p).unwrap();
    assert!(water(a).is_disjoint(water(b)));
    assert_eq!(water(a).len() + water(b).len(), 27);
    assert_eq!(sim::ponds::pond_of_building(&s, local), a);
    assert_eq!(sim::ponds::pond_of_building(&s, remote), b);
    assert!(!sim::stock::open_stores_in_pond(&s, a, food).any(|store| store.id == remote));

    sim::agents::place_beavers(&mut s);
    for x in 21..=25 {
        for y in 8..=12 {
            s.nav.set((x, y), sim::nav::Surface::Solid);
        }
    }
    s.nav.label_regions();
    let stock = sim::stock::totals(&s, Some(a), food);
    assert_eq!(stock.usable, 0.0);
    assert_eq!(stock.inaccessible, 5.0);
    assert!(sim::stock::food_access(&s).stores.get(&a).is_none());

    s.buildings.buildings.iter_mut().find(|x| x.id == local).unwrap().condition = 0.0;
    s.step_before_agents(STEP_DAYS).unwrap();
    assert!(s.colony.beavers.iter().all(|beaver| beaver.needs.food == 0.0));
    assert!(s.buildings.stores.stock_of(remote, food) > 9.0);
}

#[test]
fn economy_raft_route_requires_authorization_and_survives_save_and_interruption() {
    let mut s = small_valley_sim();
    s.resources.keep(|_| false);
    s.time_days = 130.0;
    let source = test_pond(&mut s, 10, (6..=14).map(|y| (20, y)).collect());
    let destination = test_pond(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
    let landing = BuildingKind::of("RaftLanding");
    let a = test_building(&mut s, landing, (21, 8));
    let b = test_building(&mut s, landing, (21, 29));
    let home = test_building(&mut s, BuildingKind::home(), (14, 30));
    for beaver in &mut s.colony.beavers { beaver.lodge = Some(home); }
    s.water.depth.as_mut_slice().fill(0.0);
    s.water.ice.as_mut_slice().fill(0.0);
    for y in 5..36 { *s.water.depth.get_mut(20, y).unwrap() = 0.5; }
    sim::agents::place_beavers(&mut s);
    sim::ponds::step(&mut s);
    sim::raft_landing::step(&mut s);
    assert!(sim::raft_landing::joined(&s, a, b));
    let sticks = sim::buildings::Good::of("Sticks");
    s.buildings.stores.put_at(a, sticks, 42.0).unwrap();
    let project = test_building(&mut s, BuildingKind::of("StickPile"), (19, 30));
    s.work.start_site(project, &[(sticks, 2.0)], 12.0).unwrap();
    s.buildings.buildings.iter_mut().find(|x| x.id == project).unwrap().status = sim::buildings::Status::Site;
    sim::ponds::step(&mut s);
    assert_eq!(sim::ponds::pond_of_building(&s, project), destination);
    let target = sim::jobs::reserve_target(&s, destination, sticks);
    assert!(target >= 2.0 && target < 42.0);
    let worker = s.colony.beavers[0].id;
    let raft = s.fleet.rafts.iter().find(|raft| raft.raft_landing == b).unwrap();
    s.agents.by_id.get_mut(&worker).unwrap().cell = raft.cell;
    sim::jobs::place_by_hand(&mut s, b, 0, worker).unwrap();
    s.apply(Command::SetBalance { building: b, on: true }).unwrap();
    assert_eq!(sim::stock::raft_balance_move(&s, b), None);
    s.apply(Command::SetRaftRoute { a, b, on: true }).unwrap();
    assert_eq!(sim::stock::raft_balance_move(&s, b), Some((a, b, sticks)));
    let source_project = test_building(&mut s, BuildingKind::of("StickPile"), (19, 10));
    sim::ponds::step(&mut s);
    assert_eq!(sim::ponds::pond_of_building(&s, source_project), source);
    let existing_reserve = sim::jobs::reserve_target(&s, source, sticks);
    s.work.start_site(source_project, &[(sticks, 42.0 - existing_reserve - target)], 12.0).unwrap();
    s.buildings.buildings.iter_mut().find(|x| x.id == source_project).unwrap().status = sim::buildings::Status::Site;
    let source_reserve = sim::jobs::reserve_target(&s, source, sticks);
    assert_eq!(sim::stock::raft_cargo_limit(&s, a, b, sticks), target);
    assert_eq!(source_reserve + target, 42.0);

    let advance = |s: &mut SimState| {
        s.time_days += STEP_DAYS as f64;
        sim::agents::step(s, STEP_DAYS);
    };
    for _ in 0..512 {
        advance(&mut s);
        if s.agents.get(worker).unwrap().load.is_some() { break; }
    }
    let rafter = s.agents.get(worker).unwrap();
    let loaded = rafter.load.unwrap_or_else(|| panic!("staffed rafter did not load, cell {:?}, task {:?}, duty at {:?}", rafter.cell, rafter.task, s.work.slot_of(worker)));
    assert_eq!(loaded.amount, target);
    s.buildings.stores.put_at(a, sticks, target).unwrap();
    assert_eq!(sim::stock::reserve_shortfall(&s, destination, sticks), 0.0);
    assert_eq!(sim::stock::raft_cargo_limit(&s, a, b, sticks), 0.0);
    assert_eq!(s.buildings.stores.take_from(a, sticks, target), target);
    assert_eq!(sim::agents::load_pond(&s, worker), source);
    assert_eq!(s.buildings.stores.stock_of(b, sticks), 0.0);
    assert!((s.buildings.stores.stock_of(a, sticks) + loaded.amount - 42.0).abs() < 1e-4);

    s.water.set_switch((20, 20), sim::water::SWITCH_ALL, 10.0).unwrap();
    sim::raft_landing::step(&mut s);
    assert!(!sim::raft_landing::route_operational(&s, a, b));
    assert_eq!(sim::stock::raft_balance_move(&s, b), None);
    let held_at = s.agents.get(worker).unwrap().cell;
    for _ in 0..16 { advance(&mut s); }
    assert_eq!(s.agents.get(worker).unwrap().cell, held_at);
    assert_eq!(s.agents.get(worker).unwrap().load, Some(loaded));
    assert_eq!(sim::stock::totals(&s, Some(source), sticks).in_transit, loaded.amount);
    assert_eq!(sim::stock::totals(&s, Some(destination), sticks).in_transit, 0.0);
    assert_eq!(s.buildings.stores.stock_of(b, sticks), 0.0);
    s.water.clear_switch((20, 20)).unwrap();
    sim::raft_landing::step(&mut s);
    assert!(sim::raft_landing::route_operational(&s, a, b));

    for _ in 0..512 {
        advance(&mut s);
        if s.buildings.stores.stock_of(b, sticks) > 0.0 { break; }
    }
    assert_eq!(s.buildings.stores.stock_of(b, sticks), loaded.amount);
    assert!((s.buildings.stores.stock_of(a, sticks) + s.buildings.stores.stock_of(b, sticks) - 42.0).abs() < 1e-4);
    assert!(s.agents.get(worker).unwrap().load.is_none());
    assert_eq!(s.buildings.stores.stock_of(a, sticks), source_reserve);
    assert_eq!(s.fleet.flows.len(), 1);
    assert_eq!(s.fleet.flows[0].from_pond, source);
    assert_eq!(s.fleet.flows[0].to_pond, destination);

    let tmp = std::env::temp_dir().join(format!("beaver_route_roundtrip_{}.sav", std::process::id()));
    save::save(&s, "route_test", &tmp).unwrap();
    let (_, mut restored) = save::load(&tmp).unwrap();
    std::fs::remove_file(&tmp).unwrap();
    assert!(sim::raft_landing::route_authorized(&restored, b, a));
    restored.apply(Command::SetRaftRoute { a: b, b: a, on: false }).unwrap();
    assert!(!sim::raft_landing::route_authorized(&restored, a, b));
}


fn settle_second_pond(s: &mut SimState, pond: sim::ponds::PondId, lodge_pos: (usize, usize)) {
    let lodge = test_building(s, BuildingKind::home(), lodge_pos);
    let family = s.colony.spawn_founders(&[lodge_pos]);
    for b in s.colony.beavers.iter_mut().filter(|b| b.family == family) { b.lodge = Some(lodge); }
    sim::agents::place_beavers(s);
    sim::ponds::step(s);
    sim::names::step(s);
    assert!(sim::ponds::is_settled(s, pond));
}

#[test]
fn migrating_family_unlocks_directives_without_advancing_time() {
    let mut s = small_valley_sim();
    s.time_days = 130.5;
    s.steps = 7;
    let first = test_pond(&mut s, 10, (6..=14).map(|y| (20, y)).collect());
    let home = test_building(&mut s, BuildingKind::home(), (14, 9));
    let destination = test_building(&mut s, BuildingKind::home(), (14, 29));
    let family = s.colony.spawn_founders(&[(14, 9)]);
    for b in &mut s.colony.beavers { b.lodge = Some(home); }
    sim::agents::place_beavers(&mut s);
    sim::ponds::step(&mut s);
    sim::names::step(&mut s);
    assert!(sim::ponds::is_settled(&s, first));
    assert_eq!(sim::ponds::pond_of_building(&s, destination), first);
    let second = test_pond(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
    sim::ponds::step(&mut s);
    sim::names::name_ponds(&mut s);
    assert_eq!(sim::ponds::pond_of_building(&s, destination), second);
    assert!(!sim::ponds::is_settled(&s, second));
    assert!(!sim::ponds::directives_unlocked(&s));

    s.apply(Command::MigrateFamily { family, lodge: destination }).unwrap();

    assert_eq!(s.time_days, 130.5);
    assert_eq!(s.steps, 7);
    assert!(sim::ponds::is_settled(&s, second));
    assert!(sim::ponds::directives_unlocked(&s));
    for pond in [first, second] {
        assert_eq!(sim::ponds::directive_blocker(&s, pond), None);
        s.apply(Command::SetPondDirective { pond, directive: sim::PondDirective::Balanced }).unwrap();
    }
}

#[test]
fn no_directive_fills_lowest_staffed_role_without_moving_workers() {
    use sim::jobs::Job;
    use sim::PondDirective as D;

    let mut s = small_valley_sim();
    s.time_days = 130.0;
    let pond = test_pond(&mut s, 10, (6..=14).map(|y| (20, y)).collect());
    let _empty_pond = test_pond(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
    let home = test_building(&mut s, BuildingKind::home(), (14, 8));
    for b in &mut s.colony.beavers { b.lodge = Some(home); }
    sim::ponds::step(&mut s);
    sim::names::step(&mut s);
    assert!(sim::ponds::is_settled(&s, pond));
    assert_eq!(sim::ponds::directive(&s, pond), D::None);
    assert!(s.apply(Command::SetPondDirective { pond, directive: D::Balanced }).is_err());
    assert!(s.apply(Command::SetPondDirective { pond, directive: D::None }).is_ok());
    let worker_count = sim::jobs::headcount_pond(&s, Some(pond)).free;
    let role = Job::of("Builder");
    s.apply(Command::AdjustRole { pond, role, delta: worker_count as i32 - 1 }).unwrap();
    let board = sim::jobs::jobs_board_pond(&s, Some(pond));
    let old = board.iter().find(|row| row.role == role).unwrap().beavers.clone();
    let least = board.iter().filter(|row| sim::jobs::role_add_check_pond(&s, Some(pond), row.role).is_ok())
        .min_by_key(|row| row.filled).unwrap().role;
    assert_ne!(least, role);
    s.apply(Command::SetAutoAssign { pond, on: true }).unwrap();
    assert!(old.iter().all(|&id| sim::jobs::role_of(&s, id) == Some(role)));
    assert_eq!(sim::jobs::headcount_pond(&s, Some(pond)).free, 0);
    assert_eq!(sim::jobs::jobs_board_pond(&s, Some(pond)).into_iter().find(|row| row.role == least).unwrap().filled, 1);
}

#[test]
fn directive_weights_respect_workplace_slots_and_ignore_full_food_reserves() {
    use sim::buildings::Good;
    use sim::fields::{Field, FieldCell, FieldId, Species};
    use sim::jobs::Job;

    let mut s = small_valley_sim();
    s.time_days = 130.0;
    let pond = test_pond(&mut s, 20, (13..21).map(|y| (20, y)).collect());
    let home = test_building(&mut s, BuildingKind::home(), (15, 18));
    let cache = test_building(&mut s, BuildingKind::of("FoodCache"), (13, 16));
    let heap = test_building(&mut s, BuildingKind::of("PebbleHeap"), (17, 16));
    let seedbed = test_building(&mut s, BuildingKind::of("Seedbed"), (21, 16));
    for _ in 0..4 { s.colony.spawn_founders(&[(15, 18)]); }
    for b in &mut s.colony.beavers { b.lodge = Some(home); }
    let second = test_pond(&mut s, 32, (28..=36).map(|y| (20, y)).collect());
    settle_second_pond(&mut s, second, (14, 31));
    assert!(sim::ponds::directives_unlocked(&s));
    let target = sim::jobs::reserve_target(&s, pond, Good::food());
    s.buildings.stores.put_at(cache, Good::food(), target + 1.0).unwrap();
    assert!(sim::jobs::food_reserve_days(&s, pond) >= sim::jobs::food_target_days(&s, pond));
    s.fields.items.push(Field::new(FieldId(1), seedbed, Species::parse("Aspen").unwrap(),
        vec![FieldCell { cell: (12, 17), loam: 1.0 }],
    ));
    assert_eq!(sim::ponds::pond_of_building(&s, heap), pond);
    assert_eq!(sim::ponds::pond_of_building(&s, seedbed), pond);
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Supply(Good::of("Pebbles"))).unwrap();
    let plan = sim::jobs::staffing_plan(&s, pond);
    assert_eq!(plan.iter().find(|r| r.role == Job::of("Pebbler")).unwrap().target, 1);
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Supply(Good::of("Sticks"))).unwrap();
    let plan = sim::jobs::staffing_plan(&s, pond);
    let targets = |key| plan.iter().find(|r| r.role == Job::of(key)).unwrap().target;
    assert!(targets("Forager") > 0);
    assert!((targets("Planter") as i32 - 2 * targets("Builder") as i32).abs() <= 1);
    assert!((targets("Feller") as i32 - 2 * targets("Builder") as i32).abs() <= 1);
}

#[test]
fn balanced_spreads_jobs_evenly_despite_material_shortages_and_stock_levels() {
    use sim::buildings::{Good, Status};
    use sim::jobs::Job;
    let mut s = small_valley_sim();
    s.time_days = 130.0;
    let pond = test_pond(&mut s, 10, (6..=14).map(|y| (20, y)).collect());
    let second = test_pond(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
    let home = test_building(&mut s, BuildingKind::home(), (14, 9));
    let cache = test_building(&mut s, BuildingKind::of("FoodCache"), (14, 13));
    test_building(&mut s, BuildingKind::of("StickPile"), (22, 9));
    let project = test_building(&mut s, BuildingKind::of("Lookout"), (16, 7));
    s.buildings.buildings.iter_mut().find(|b| b.id == project).unwrap().status = Status::Site;
    s.work.start_site(project, &[(Good::of("Sticks"), 80.0)], 10.0).unwrap();
    for b in &mut s.colony.beavers { b.lodge = Some(home); }
    settle_second_pond(&mut s, second, (14, 29));
    s.buildings.stores.put_at(cache, Good::food(), 100.0).unwrap();
    let workers = s.colony.beavers.iter().filter(|b| b.can_work() && sim::ponds::pond_of_beaver(&s, b.id) == pond).count();
    assert!(workers > 2);
    s.apply(Command::SetPondDirective { pond, directive: sim::PondDirective::Balanced }).unwrap();
    assert_eq!(sim::jobs::headcount_pond(&s, Some(pond)).free, 0);
    let counts: Vec<_> = ["Builder", "Forager", "Feller", "MudDigger", "Mender"].into_iter().map(|key|
        s.colony.beavers.iter().filter(|b| sim::ponds::pond_of_beaver(&s, b.id) == pond
            && sim::jobs::role_of(&s, b.id) == Some(Job::of(key))).count()).collect();
    assert_eq!(counts.iter().sum::<usize>(), workers);
    assert!(counts.iter().max().unwrap() - counts.iter().min().unwrap() <= 1);
    assert!(counts[1] > 0);
}

#[test]
fn directive_building_needs_use_shared_priorities_limits_and_crowding() {
    use sim::buildings::{Good, Status};
    let mut s = small_valley_sim();
    s.time_days = 130.0;
    s.resources.keep(|_| false);
    s.water.depth.as_mut_slice().fill(0.2);
    s.water.ice.as_mut_slice().fill(0.0);
    let pond = test_pond(&mut s, 20, (4..=20).flat_map(|y| (8..=30).map(move |x| (x, y))).collect());
    let second = test_pond(&mut s, 36, (27..=36).flat_map(|y| (8..=30).map(move |x| (x, y))).collect());
    let home = test_building(&mut s, BuildingKind::home(), (10, 7));
    let food = test_building(&mut s, BuildingKind::of("FoodCache"), (14, 7));
    let sticks = test_building(&mut s, BuildingKind::of("StickPile"), (18, 7));
    test_building(&mut s, BuildingKind::of("PebbleHeap"), (22, 7));
    for b in &mut s.colony.beavers { b.lodge = Some(home); }
    settle_second_pond(&mut s, second, (10, 29));
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
    let choice = |s: &SimState| sim::pond_ai::construction_choice(s, pond).map(|c| c.0);
    assert_eq!(choice(&s), Some(BuildingKind::home()));

    s.buildings.stores.put_at(food, Good::food(), 300.0).unwrap();
    s.buildings.stores.put_at(sticks, Good::of("Sticks"), 300.0).unwrap();
    assert_eq!(choice(&s), Some(BuildingKind::of("FoodCache")));
    s.buildings.stores.take_from(food, Good::food(), 300.0);
    assert_eq!(choice(&s), Some(BuildingKind::of("StickPile")));
    s.buildings.stores.take_from(sticks, Good::of("Sticks"), 300.0);

    let empty = test_building(&mut s, BuildingKind::home(), (10, 12));
    sim::ponds::step(&mut s);
    assert_eq!(choice(&s), Some(BuildingKind::of("Lookout")));
    let lookout = test_building(&mut s, BuildingKind::of("Lookout"), (14, 12));
    s.buildings.buildings.iter_mut().find(|b| b.id == lookout).unwrap().status = Status::Site;
    sim::ponds::step(&mut s);
    assert_eq!(choice(&s), None);

    for _ in 0..20 { s.colony.spawn_founders(&[(10, 7)]); }
    for b in &mut s.colony.beavers { if b.lodge.is_none() { b.lodge = Some(home); } }
    s.colony.beavers[0].lodge = Some(empty);
    sim::ponds::step(&mut s);
    assert!(sim::ponds::list(&s).iter().find(|p| p.id == pond).unwrap().crowding >= sim::ponds::OVERCROWD_WARN);
    for row in &sim::content::content().directives {
        sim::ponds::set_directive(&mut s, pond, sim::PondDirective::from_config(row)).unwrap();
        assert_eq!(choice(&s), None, "{} ignored the building maximum or overcrowding setting", row.name);
    }
}

#[test]
fn removed_grow_directive_loads_as_balanced() {
    assert_eq!(postcard::from_bytes::<sim::PondDirective>(&[1]).unwrap(), sim::PondDirective::Balanced);
}

#[test]
fn managed_haul_stages_exports_at_an_authorized_landing() {
    use sim::buildings::{Good, Status};

    let mut s = small_valley_sim();
    s.resources.keep(|_| false);
    s.time_days = 130.0;
    let source = test_pond(&mut s, 10, (6..=14).map(|y| (20, y)).collect());
    let destination = test_pond(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
    let a = test_building(&mut s, BuildingKind::of("RaftLanding"), (21, 8));
    let b = test_building(&mut s, BuildingKind::of("RaftLanding"), (21, 29));
    let home = test_building(&mut s, BuildingKind::home(), (14, 9));
    let local = test_building(&mut s, BuildingKind::of("StickPile"), (16, 11));
    let mound = test_building(&mut s, BuildingKind::of("HaulMound"), (21, 12));
    let project = test_building(&mut s, BuildingKind::of("StickPile"), (19, 30));
    for beaver in &mut s.colony.beavers { beaver.lodge = Some(home); }
    s.water.depth.as_mut_slice().fill(0.0);
    s.water.ice.as_mut_slice().fill(0.0);
    for y in 5..36 { *s.water.depth.get_mut(20, y).unwrap() = 0.5; }
    let sticks = Good::of("Sticks");
    s.work.start_site(project, &[(sticks, 5.0)], 12.0).unwrap();
    s.buildings.buildings.iter_mut().find(|x| x.id == project).unwrap().status = Status::Site;
    sim::agents::place_beavers(&mut s);
    sim::ponds::step(&mut s);
    sim::raft_landing::step(&mut s);
    assert_eq!(sim::ponds::pond_of_building(&s, local), source);
    assert_eq!(sim::ponds::pond_of_building(&s, project), destination);
    s.buildings.stores.put_at(local, sticks, 42.0).unwrap();
    s.apply(Command::SetRaftRoute { a, b, on: true }).unwrap();
    settle_second_pond(&mut s, destination, (14, 29));
    s.apply(Command::SetPondDirective { pond: source, directive: sim::PondDirective::Balanced }).unwrap();
    assert!(s.work.fills.is_empty());
    s.work.balanced.clear();
    let hauler = s.work.place(mound).unwrap().slots[0].beaver.expect("leader should staff the haul mound");
    assert!(sim::stock::stage_raft_move(&s, source, |_, _| true, |_, _| true).is_some());
    let mut staged = 0.0;
    for _ in 0..256 {
        s.time_days += STEP_DAYS as f64;
        sim::agents::step(&mut s, STEP_DAYS);
        staged = s.buildings.stores.stock_of(a, sticks);
        if staged > 0.0 { break; }
    }
    assert!(staged > 0.0, "hauler {hauler:?} did not stage export at its landing");
    assert!(s.buildings.stores.stock_of(local, sticks) < 42.0);
}

#[test]
fn staffing_save_migration_loads_legacy_pond_data() {
    let original = include_bytes!("fixtures/format-28.sav");
    let mut format_29 = original.to_vec();
    format_29[12] = 29;
    format_29.extend([0; 7]);
    let mut format_30 = format_29.clone();
    format_30[12] = 30;
    format_30.extend([1, 1]);
    for (format, bytes) in [(28, original.as_slice()), (29, format_29.as_slice()), (30, format_30.as_slice())] {
        let (header, s) = save::decode(bytes).unwrap();
        assert_eq!(header.format, format);
        assert_eq!(s.colony.population(), 4);
        assert!(!sim::ponds::directives_unlocked(&s));
        let stock = s.buildings.buildings.iter().find(|b| b.kind == BuildingKind::of("Stockpile")).unwrap();
        assert_eq!(s.buildings.stores.stock_of(stock.id, sim::buildings::Good::food()), 12.0);
    }
}

#[test]
fn active_directives_move_manual_assignments_and_none_stops_reassignment() {
    use sim::agents::{Assignment, Load};
    use sim::buildings::Good;
    use sim::jobs::Job;

    let mut s = small_valley_sim();
    s.time_days = 130.0;
    let pond = test_pond(&mut s, 20, (13..21).map(|y| (20, y)).collect());
    let home = test_building(&mut s, BuildingKind::home(), (15, 18));
    let cache = test_building(&mut s, BuildingKind::of("FoodCache"), (13, 16));
    for _ in 0..9 { s.colony.spawn_founders(&[(15, 18)]); }
    for b in &mut s.colony.beavers { b.lodge = Some(home); }
    sim::agents::place_beavers(&mut s);
    let second = test_pond(&mut s, 32, (28..=36).map(|y| (20, y)).collect());
    settle_second_pond(&mut s, second, (14, 31));
    assert!(sim::ponds::directives_unlocked(&s));

    let workers: Vec<_> = s.colony.beavers.iter().filter(|b| b.can_work() && b.lodge == Some(home)).map(|b| b.id).collect();
    let old = Assignment::Area(sim::resources::ResourceKind::tree(), sim::work::Area { min: (13, 14), max: (19, 17) });
    s.apply(Command::Assign { who: workers.clone(), to: Some(old), queue: false }).unwrap();
    s.agents.by_id.get_mut(&workers[1]).unwrap().queue.push_back(Assignment::Build(None));
    s.agents.by_id.get_mut(&workers[2]).unwrap().load = Some(Load::new(Good::of("Sticks"), 1.0, true));
    let daily = sim::hud::pond_food_need_per_day(&s, pond);
    s.buildings.stores.put_at(cache, Good::food(), daily * 5.0).unwrap();
    assert!((sim::jobs::food_reserve_days(&s, pond) - 5.0).abs() < 1e-3);

    s.apply(Command::SetPondDirective { pond, directive: sim::PondDirective::Supply(Good::food()) }).unwrap();
    let count = workers.iter().filter(|&&id| sim::jobs::role_of(&s, id) == Some(Job::of("Forager"))).count();
    assert!(count > 2);
    assert!(count < workers.len() / 2);
    assert_ne!(sim::jobs::role_of(&s, workers[0]), Some(Job::of("Feller")));
    assert!(workers[1..3].iter().all(|&id| s.agents.get(id).unwrap().assignment == Some(old)));
    assert_eq!(s.agents.get(workers[1]).unwrap().queue.front(), Some(&Assignment::Build(None)));
    assert!(s.agents.get(workers[2]).unwrap().load.is_some());

    s.apply(Command::SetPondDirective { pond, directive: sim::PondDirective::None }).unwrap();
    sim::pond_ai::step(&mut s);
    assert_eq!(workers.iter().filter(|&&id| sim::jobs::role_of(&s, id) == Some(Job::of("Forager"))).count(), count);
    for b in &mut s.colony.beavers {
        if !workers.contains(&b.id) { b.lodge = Some(home); }
    }
    sim::ponds::step(&mut s);
    assert!(!sim::ponds::directives_unlocked(&s));
    assert!(s.apply(Command::SetPondDirective { pond, directive: sim::PondDirective::Projects }).is_err());
}

#[test]
fn cultivation_uses_local_habitat_independent_of_field_boundaries() {
    use sim::ecology::HabitatMap;
    use sim::fields::{self, Field, FieldCell, FieldId, Species};

    let mut s = small_valley_sim();
    s.resources.keep(|_| false);
    s.water.depth.as_mut_slice().fill(0.0);
    s.forestry.vegetation.as_mut_slice().fill(0.0);
    s.water.env.groundwater.moisture.fill(0.0);
    let seedbed = test_building(&mut s, BuildingKind::of("Seedbed"), (13, 13));
    let species = Species::parse("Meadowsweet").unwrap();
    let Species::Plant(plant) = species else { unreachable!() };
    let wet = (14, 17);
    let dry = (15, 17);
    *s.water.depth.get_mut(13, 17).unwrap() = 0.2;
    let make_field = |id, cells: &[_]| {
        let cells = cells.iter().map(|&cell| FieldCell { cell, loam: 0.8 }).collect();
        let mut f = Field::new(FieldId(id), seedbed, species, cells);
        f.tended = 0.6;
        f
    };

    s.fields.items = vec![make_field(1, &[wet, dry])];
    s.fields.rebuild_index();
    let wet_growth = fields::cell_breakdown(&s, wet, species).unwrap();
    let dry_growth = fields::cell_breakdown(&s, dry, species).unwrap();
    let summary = fields::growth_breakdown(&s, &s.fields.items[0]);
    assert_eq!(summary.suitable, 1);
    assert_eq!(summary.total, wet_growth.total * 0.5);
    assert!(wet_growth.total > 0.0);
    assert_eq!(dry_growth.total, 0.0);
    assert!(fields::can_plant(&s, species, wet));
    assert!(!fields::can_plant(&s, species, dry));

    s.fields.items = vec![make_field(1, &[wet]), make_field(2, &[dry])];
    s.fields.rebuild_index();
    assert_eq!(fields::cell_breakdown(&s, wet, species), Some(wet_growth));
    assert_eq!(fields::cell_breakdown(&s, dry, species), Some(dry_growth));
    let wild = sim::fields::Fields::default();
    let habitat = HabitatMap::of(&s);
    assert_eq!(habitat.growth(&wild, species, dry), None);
    assert_eq!(habitat.growth(&s.fields, species, dry), None);
    assert_eq!(
        habitat.growth(&wild, species, wet).unwrap() * s.fields.cultivation(wet, species),
        wet_growth.total
    );

    s.time_days = 130.0;
    let id = sim::wetland::add_sprout(&mut s, dry, plant);
    let forecast = |s: &SimState| sim::resources::plant_forecast(s, s.resources.get(id).unwrap());
    assert!(forecast(&s).0 < 0.0);
    s.water.env.groundwater.moisture[dry.1 * s.world.size + dry.0] = 0.95;
    assert!(forecast(&s).0 > 0.0);
    assert!(fields::can_plant(&s, species, dry));
}

#[test]
fn cultivation_respects_aquatic_depth_flow_and_land_shade() {
    use sim::ecology::HabitatMap;
    use sim::fields::{Field, FieldCell, FieldId, Species};

    let mut s = small_valley_sim();
    let cell = (14, 16);
    let Species::Plant(lily) = Species::parse("WhiteLily").unwrap() else { unreachable!() };
    let species = Species::Plant(lily);
    let mut field = Field::new(FieldId(1), sim::buildings::BuildingId(0), species, vec![FieldCell { cell, loam: 0.0 }]);
    field.tended = 1.0;
    s.fields.items.push(field);
    s.fields.rebuild_index();

    for (depth, speed, suitable) in [(0.01, 0.0, false), (0.6, 0.0, true), (0.6, 5.0, false), (lily.spec().max_depth + 0.1, 0.0, false)] {
        *s.water.depth.get_mut(cell.0, cell.1).unwrap() = depth;
        *s.water.velocity.get_mut(cell.0, cell.1).unwrap() = (speed, 0.0);
        let habitat = HabitatMap::of(&s);
        assert_eq!(habitat.growth(&s.fields, species, cell).is_some(), suitable);
        assert_eq!(sim::wetland::suits(&s, lily, cell), suitable);
    }

    let Species::Plant(meadow) = Species::parse("Meadowsweet").unwrap() else { unreachable!() };
    *s.water.depth.get_mut(cell.0, cell.1).unwrap() = 0.0;
    s.water.env.groundwater.moisture[cell.1 * s.world.size + cell.0] = 1.0;
    *s.forestry.vegetation.get_mut(cell.0, cell.1).unwrap() = 0.9;
    assert!(!sim::wetland::suits(&s, meadow, cell));
    *s.forestry.vegetation.get_mut(cell.0, cell.1).unwrap() = 0.0;
    assert!(sim::wetland::suits(&s, meadow, cell));
}

#[test]
fn cultivation_forecasts_match_growth_with_fertility_and_climate() {
    use sim::ecology::HabitatMap;
    use sim::fields::{Field, FieldCell, FieldId, Species};
    use sim::forestry::{self, YOUNG_AGE};

    let mut s = small_valley_sim();
    s.resources.keep(|_| false);
    s.water.depth.as_mut_slice().fill(0.0);
    s.water.env.groundwater.moisture.fill(0.95);
    s.forestry.vegetation.as_mut_slice().fill(0.0);
    let plant_cell = (14, 17);
    let tree_cell = (16, 17);
    let Species::Plant(plant) = Species::parse("Meadowsweet").unwrap() else { unreachable!() };
    let Species::Tree(tree) = Species::parse("Aspen").unwrap() else { unreachable!() };
    let plant_id = sim::wetland::add_sprout(&mut s, plant_cell, plant);
    let tree_id = s.resources.add_tree(tree_cell, 1.0, tree);
    for (i, (species, cell)) in [(Species::Plant(plant), plant_cell), (Species::Tree(tree), tree_cell)].into_iter().enumerate() {
        let mut f = Field::new(FieldId(i as u64 + 1), sim::buildings::BuildingId(0), species, vec![FieldCell { cell, loam: 0.8 }]);
        f.tended = 0.5;
        s.fields.items.push(f);
    }
    s.fields.rebuild_index();
    s.time_days = 130.0;
    let before_fertility = sim::resources::plant_forecast(&s, s.resources.get(plant_id).unwrap()).0;
    let idx = plant_cell.1 * s.world.size + plant_cell.0;
    s.water.env.strata.deposit(idx, env::strata::Material::Mud, 0.2);
    let after_fertility = sim::resources::plant_forecast(&s, s.resources.get(plant_id).unwrap()).0;
    assert!(after_fertility > before_fertility);

    for day in [130.0, 270.0] {
        s.time_days = day;
        let r = s.resources.get(plant_id).unwrap();
        let old = r.amount;
        let (change, _, climate) = sim::resources::plant_forecast(&s, r);
        let habitat = HabitatMap::new(&s.water, &s.forestry.vegetation);
        if day == 270.0 {
            assert_eq!(climate, 0.0);
            assert!(change < 0.0);
            assert!(old + change > plant.spec().keep * r.max_amount);
        }
        s.resources.step(0.0, day, &s.fields, habitat).unwrap();
        assert_eq!(s.resources.get(plant_id).unwrap().amount, old);
        s.resources.step(1.0, day + 1.0, &s.fields, habitat).unwrap();
        assert!((s.resources.get(plant_id).unwrap().amount - old - change).abs() < 1e-6);
    }

    s.time_days = 130.0;
    forestry::init(&mut s);
    let r = s.resources.get(tree_id).unwrap();
    let age = r.age_days;
    let (_, remaining) = forestry::days_to_next_stage(&s, r).unwrap();
    s.time_days += 1.0;
    forestry::step(&mut s, 1.0);
    assert!((s.resources.get(tree_id).unwrap().age_days - age - (YOUNG_AGE - age) / remaining).abs() < 1e-6);
    *s.water.depth.get_mut(tree_cell.0, tree_cell.1).unwrap() = tree.spec().max_depth + 0.1;
    assert!(forestry::days_to_next_stage(&s, s.resources.get(tree_id).unwrap()).is_none());
    s.time_days += 1.0;
    let age = s.resources.get(tree_id).unwrap().age_days;
    forestry::step(&mut s, 1.0);
    assert_eq!(s.resources.get(tree_id).unwrap().age_days, age);
}

#[test]
fn cultivation_planter_waits_for_local_habitat() {
    use sim::fields::{self, Species};
    use sim::agents::Assignment;

    let mut s = small_valley_sim();
    s.resources.keep(|_| false);
    let home = test_building(&mut s, BuildingKind::home(), (14, 18));
    let seedbed = test_building(&mut s, BuildingKind::of("Seedbed"), (11, 16));
    for b in &mut s.colony.beavers { b.lodge = Some(home); }
    s.time_days = 130.0;
    s.water.depth.as_mut_slice().fill(0.0);
    s.water.ice.as_mut_slice().fill(0.0);
    s.water.env.groundwater.moisture.fill(0.0);
    s.forestry.vegetation.as_mut_slice().fill(0.0);
    let sp = Species::parse("Meadowsweet").unwrap();
    let cells = [(14, 15), (15, 15), (14, 16), (15, 16)];
    let id = fields::place_field(&mut s, seedbed, sp, &cells).unwrap();
    s.fields.add_stock(seedbed, sp, cells.len() as u16);
    let beaver = s.colony.beavers[0].id;
    s.apply(Command::Assign { who: vec![beaver], to: Some(Assignment::Farm), queue: false }).unwrap();
    let tick = |s: &mut SimState| {
        s.time_days += STEP_DAYS as f64;
        sim::agents::step(s, STEP_DAYS);
    };
    for _ in 0..64 { tick(&mut s); }
    assert_eq!(s.fields.stock(seedbed, sp), cells.len() as u16);
    assert_eq!(fields::planted_count(&s, s.fields.get(id).unwrap()), 0);

    let cell = cells[0];
    s.water.env.groundwater.moisture[cell.1 * s.world.size + cell.0] = 0.95;
    for _ in 0..192 {
        tick(&mut s);
        if s.resources.at(cell).next().is_some() { break; }
    }
    assert!(s.resources.at(cell).any(|r| sp.matches_resource(r)));
    assert_eq!(fields::planted_count(&s, s.fields.get(id).unwrap()), 1);
}
