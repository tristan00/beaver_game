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

    for _ in 0..192 {
        step(&mut s, STEP_DAYS).unwrap();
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
    assert!(s.apply(Command::SetPondManage { pond: pid, on: true }).is_err());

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
    let haul_mound = finish(&mut s, BuildingKind::of("HaulMound"));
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
    s.apply(Command::SetPondManage { pond: pid, on: true }).unwrap();
    s.apply(Command::SetPondDirective { pond: pid, directive: sim::PondDirective::Projects }).unwrap();
    assert!(s.work.balanced.contains(&haul_mound));
    let board = sim::jobs::jobs_board_pond(&s, Some(pid));
    let total_assigned: usize = board.iter().map(|r| r.filled).sum();
    assert!(total_assigned >= 3, "leader auto-manage should assign workers, got {total_assigned}");
    let has_proj_roles = board.iter().any(|r| r.filled > 0 && matches!(r.role.key(), "Builder" | "MudDigger" | "Feller" | "Hauler"));
    assert!(has_proj_roles, "Projects directive must assign project roles");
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
            let _ = s.apply(Command::SetPondManage { pond: pid, on: true });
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
