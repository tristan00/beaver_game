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
    let bank_cur = *s.height.get(dry_bank.0, dry_bank.1).unwrap();
    let max_dz = sim::agents::strata_harvest_limit(&s, dry_bank, mud_job);
    assert!(
        max_dz <= (bank_cur - bank_z0).max(0.0) + sim::resources::MUD_MAX_BANK_CUT + 1e-5,
        "bank cut limit too high: {max_dz} (z0={bank_z0}, cur={bank_cur})"
    );
    for _ in 0..8 {
        let dz = sim::agents::strata_harvest_limit(&s, dry_bank, mud_job);
        if dz <= 0.0 {
            break;
        }
        let _ = s.water.harvest_strata(&mut s.height, dry_bank, env::Material::Mud, dz);
    }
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
    assert!(s.unlocked(BuildingKind::of("Hill")).is_ok());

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
        let (fw, fh) = kind.spec().footprint;
        let pos = ((mid - 10)..=(mid + 10))
            .flat_map(|x| ((mid - 10)..=(mid + 4)).map(move |y| (x, y)))
            .find(|&p| {
                !(p.0 + fw > mid - 1 && p.0 <= mid + 1 && p.1 + fh > mid + 2 && p.1 <= mid + 4)
                    && s.check_site(kind, p).is_ok()
            })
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
    assert!(s.unlocked(BuildingKind::of("Earthworks")).is_err());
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
fn predator_warning_is_shorter_than_hunting_range_until_spotted() {
    use sim::predators::{SafeFilter, centre, sees, summon, wolf_near_beaver};
    for map in ["ohe_four_forks", "penobscot_forks", "flambeau_bends"] {
        let mut s = small_valley_sim();
        s.resources.flora = map.into();
        assert!(summon(&mut s));
        let a = s.agents.by_id.values_mut().next().unwrap();
        a.inside = false;
        a.sight = sim::fog::BEAVER_SIGHT;
        a.cell = (1, 10);
        let a = s.agents.by_id.values().next().unwrap();
        let w = &mut s.predators.wolves[0];
        let (x, y) = centre(a.cell);
        let warning = w.kind.warning_range();
        let hunt = w.kind.hunt_range();
        assert!(warning + 1.0 < hunt);
        w.pos = (x + warning, y);
        assert!(sees(&s, a, &s.predators.wolves[0]));
        s.predators.wolves[0].pos.0 += 1.0;
        assert!(!wolf_near_beaver(&s, a));
        assert!(SafeFilter::for_beaver(&s, a.id, a.sight, a.cell).is_none());
        s.predators.wolves[0].seen = true;
        assert!(wolf_near_beaver(&s, a));
        assert!(!SafeFilter::for_beaver(&s, a.id, a.sight, a.cell).unwrap().allow(&s, a.cell));
        s.predators.wolves[0].pos.0 = x + hunt + 1.0;
        assert!(!wolf_near_beaver(&s, a));
    }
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
        let home_pond = test_pond(&mut s, 10, (6..=14).map(|y| (20, y)).collect());
        let other_pond = test_district(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
        s.water.depth.as_mut_slice().fill(0.0);
        s.water.ice.as_mut_slice().fill(0.0);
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
        assert_eq!(gather.pick(&s, s.agents.get(who).unwrap().cell, None), Some(target));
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

fn test_district(s: &mut SimState, y: usize, flooded: Vec<(usize, usize)>) -> sim::ponds::PondId {
    test_pond(s, y, flooded);
    sim::ponds::step(s);
    let area = sim::work::Area { min: (0, 25), max: (39, 39) };
    s.apply(Command::DrawDistrict { pond: None, area }).unwrap();
    sim::ponds::pond_of_cell(s, (20, y))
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
fn canals_require_finished_works_and_share_all_excavation_labour() {
    use sim::buildings::{BuildError, Status};
    let mut s = small_valley_sim();
    let canal = BuildingKind::canal();
    let cells: Vec<_> = (20..=24).map(|x| (x, 12)).collect();
    let place = Command::PlaceLine { kind: canal, cells: cells.clone() };
    let dam = sim::dams::place(&mut s, &[(20, 20)]).unwrap();
    assert_eq!(s.unlocked(canal), Err(BuildError::Locked(BuildingKind::dam())));
    assert!(sim::canals::plan(&s, &cells).is_err());
    assert!(s.apply(place.clone()).is_err());
    let target = sim::dams::dam(&s, dam).unwrap().cells[0].target;
    s.water.raise_dam(&[((20, 20), target)]).unwrap();
    assert_eq!(s.unlocked(canal), Err(BuildError::Locked(BuildingKind::home())));
    test_building(&mut s, BuildingKind::home(), (30, 23));
    assert_eq!(s.unlocked(canal), Err(BuildError::NeedsStorage));
    test_building(&mut s, BuildingKind::of("FoodCache"), (30, 27));
    s.buildings.buildings.last_mut().unwrap().status = Status::Site;
    assert!(s.apply(place.clone()).is_err());
    s.buildings.buildings.last_mut().unwrap().status = Status::Complete;
    let plan = sim::canals::plan(&s, &cells).unwrap();
    for k in BuildingKind::all().filter(|k| k.excavation().is_some()) {
        assert_eq!(k.spec().work, sim::canals::DIG_WORK);
        assert_eq!(sim::canals::dig_days(k, plan.visits()), plan.labour_days());
    }
    s.apply(place).unwrap();
}

#[test]
fn district_outlives_dam_and_empty_district_accepts_helpers() {
    let mut s = small_valley_sim();
    let first = test_pond(&mut s, 10, (7..=14).map(|y| (20, y)).collect());
    let other = test_district(&mut s, 30, (26..=33).map(|y| (20, y)).collect());
    settle_second_pond(&mut s, other, (14, 29));
    assert!(!sim::ponds::can_work_site(&s, first, other));
    let founder = sim::ponds::founder(&s, other).unwrap().clone();
    let name = sim::ponds::pond_name(&s, other);
    s.buildings.buildings.retain(|b| b.dam.is_none() && !b.kind.is_home());
    s.colony.beavers.retain(|b| b.family != founder.family);
    s.water.depth.as_mut_slice().fill(0.0);
    sim::ponds::invalidate(&mut s);
    sim::ponds::step(&mut s);
    sim::names::name_ponds(&mut s);
    assert_eq!(sim::ponds::list(&s).len(), 2);
    assert_eq!(sim::ponds::pond_name(&s, other), name);
    assert_eq!(sim::ponds::founder(&s, other), Some(&founder));
    assert_eq!(sim::ponds::pond_water_cells(&s, other).unwrap().len(), 0);
    assert!(sim::ponds::can_work_site(&s, first, other));
    s.time_days = 405.0;
    settle_second_pond(&mut s, other, (14, 29));
    sim::ponds::invalidate(&mut s);
    sim::ponds::step(&mut s);
    assert_eq!(sim::ponds::founder(&s, other), Some(&founder));
    let h = &s.ponds.history[&other];
    assert_eq!(h.restorations.len(), 1);
    assert_eq!(h.restorations[0].0, 405);
    assert!(h.founded.unwrap() < 405);
}

#[test]
fn hydraulic_controls_seal_straight_diagonal_and_widened_canals() {
    use sim::gates::{Gate, GateSetting, LockState};
    for diagonal in [false, true] {
        for kind in ["gate", "lock", "switch"] {
            let mut s = small_valley_sim();
            let n = s.world.size;
            let source = (3, 8);
            for (i, z) in s.height.as_mut_slice().iter_mut().enumerate() { *z = 5.0 + (n - i / n) as f32 * 0.001; }
            *s.height.get_mut(source.0, source.1).unwrap() = 4.0;
            s.water.env.set_all_borders(env::BorderCondition::Closed);
            s.fog.reveal_all();
            s.resources.keep(|_| false);
            s.resources.boulders.clear();
            s.water.env.water.h.fill(0.0);
            s.water.env.water.h[source.1 * n + source.0] = 0.6;
            s.water.refresh(&s.height);
            let drawn: Vec<_> = if diagonal {
                std::iter::once(source).chain((1..=12).flat_map(|i| [(3 + i, 8 + i - 1), (3 + i, 8 + i)])).collect()
            } else { (3..=17).map(|x| (x, 8)).collect() };
            test_building(&mut s, BuildingKind::dam(), (30, 30));
            test_building(&mut s, BuildingKind::home(), (30, 23));
            test_building(&mut s, BuildingKind::of("Stockpile"), (30, 27));
            let canal = sim::canals::place(&mut s, &drawn).unwrap();
            let route: Vec<_> = sim::canals::canal(&s, canal).unwrap().route().map(|c| c.cell).collect();
            let anchor = route[route.len() / 2];
            let floor = sim::canals::canal(&s, canal).unwrap().cells.iter().find(|c| c.cell == anchor).unwrap().target;
            let mut gate = Gate::new(anchor, floor, 5.5);
            gate.built = true;
            gate.lock = if kind == "lock" { LockState::Built } else { LockState::None };
            gate.switch = kind == "switch";
            if gate.switch { gate.setting = GateSetting::Direct(sim::water::SWITCH_ALL); }
            sim::canals::canal_mut(&mut s, canal).unwrap().gates.push(gate);
            sim::gates::restore(&mut s);
            for widened in [false, true] {
                let before = sim::canals::canal(&s, canal).unwrap().cells.len();
                if widened {
                    sim::canals::grow(&mut s, canal, sim::CanalGrowth::Widen, &[]).unwrap();
                    assert!(sim::canals::canal(&s, canal).unwrap().cells.len() > before);
                }
                let cells = sim::canals::canal(&s, canal).unwrap().cells.clone();
                for c in &cells {
                    let cut = s.height.get(c.cell.0, c.cell.1).unwrap() - c.target;
                    if cut > 0.0 { s.water.dig_canal(&mut s.height, &[c.cell], cut, true).unwrap(); }
                }
                for c in &mut sim::canals::canal_mut(&mut s, canal).unwrap().cells { c.done = true; }
                if diagonal {
                    for c in [(anchor.0 - 1, anchor.1 + 1), (anchor.0 + 1, anchor.1 - 1)] {
                        let cut = (s.height.get(c.0, c.1).unwrap() - floor - 0.1).max(0.0);
                        if cut > 0.0 { s.water.dig_canal(&mut s.height, &[c], cut, false).unwrap(); }
                    }
                }
                let head = floor + 0.5;
                let direction = if diagonal { (1.0, 1.0) } else { (1.0, 0.0) };
                let settings = if kind == "switch" {
                    vec![(GateSetting::Direct(sim::water::SWITCH_ALL), false), (GateSetting::Direct(0), true),
                        (GateSetting::Direct(sim::water::SWITCH_E), false), (GateSetting::Direct(sim::water::SWITCH_ALL), false)]
                } else {
                    vec![(GateSetting::Shut, false), (GateSetting::Open, true),
                        (GateSetting::Level(floor + 0.8), false), (GateSetting::Level(floor + 0.1), true), (GateSetting::Shut, false)]
                };
                for (setting, open) in settings {
                    let g = &mut sim::canals::canal_mut(&mut s, canal).unwrap().gates[0];
                    g.pending = Some(setting);
                    sim::canals::turn_gate(&mut s, canal, anchor).unwrap();
                    if widened {
                        let tmp = std::env::temp_dir().join("beaver_widened_control.sav");
                        save::save(&s, "widened_control", &tmp).unwrap();
                        s = save::load(&tmp).unwrap().1;
                        std::fs::remove_file(tmp).unwrap();
                        s.water.env.set_all_borders(env::BorderCondition::Closed);
                    }
                    assert_eq!(sim::canals::canal(&s, canal).unwrap().gates[0].cell, anchor);
                    s.water.env.water.h.fill(0.0);
                    s.water.env.water.qx.fill(0.0);
                    s.water.env.water.qy.fill(0.0);
                    for c in &cells {
                        let along = (c.cell.0 as f32 - anchor.0 as f32) * direction.0 + (c.cell.1 as f32 - anchor.1 as f32) * direction.1;
                        if along < -2.0 {
                            let i = c.cell.1 * n + c.cell.0;
                            s.water.env.water.h[i] = (head - s.water.env.strata.z[i]).max(0.0);
                        }
                    }
                    s.water.env.water.step(&s.water.env.strata, &s.water.env.climate.ice_m, 1.0, 60.0);
                    let downstream: f32 = cells.iter().filter(|c| (c.cell.0 as f32 - anchor.0 as f32) * direction.0
                        + (c.cell.1 as f32 - anchor.1 as f32) * direction.1 > 2.0)
                        .map(|c| s.water.env.water.h[c.cell.1 * n + c.cell.0]).sum();
                    if open { assert!(downstream > 0.01, "{kind} diagonal={diagonal} widened={widened}: open passage blocked ({downstream})"); }
                    else { assert!(downstream < 1e-4, "{kind} diagonal={diagonal} widened={widened} setting={setting:?}: closed passage leaked ({downstream})"); }
                }
            }
            s.apply(Command::RemoveGate { building: canal, cell: anchor }).unwrap();
            assert!(!s.water.face_blocked(anchor, (anchor.0 + 1, anchor.1)));
            assert!(s.water.env.water.fx_ctrl[anchor.1 * (n - 1) + anchor.0].crest_z < floor);
        }
    }
}

#[test]
fn gate_level_drop_matches_downstream_water_independent_of_sea_level() {
    let mut s = small_valley_sim();
    let pond = test_pond(&mut s, 20, (14..=19).map(|y| (20, y)).collect());
    let id = pond.dam().unwrap();
    let dam = sim::dams::dam(&s, id).unwrap();
    let tail = sim::dams::downstream_level(&s, dam).unwrap();
    let level = dam.pond.as_ref().unwrap().level;
    assert_eq!(sim::gates::drop_at(&s, id, level), sim::dams::drop(&s, dam));
    let gate = sim::gates::Gate::new((20, 20), tail - 0.5, tail + 2.0);
    let sill = gate.sill_of(sim::GateSetting::Level(tail + 0.8));
    for altitude in [0.0, 345.0, 1800.0] {
        s.world.sea_level_m = altitude;
        assert!((sim::gates::drop_at(&s, id, sill).unwrap() - 0.8).abs() < 1e-4);
        assert_eq!(sim::gates::drop_at(&s, id, gate.floor), Some(0.0));
    }
    let route: Vec<_> = (20..=24).map(|x| (x, 12)).collect();
    let cells: Vec<_> = s.buildings.building(id).unwrap().dam.as_ref().unwrap().cells.iter().map(|c| (c.cell, c.target)).collect();
    s.water.raise_dam(&cells).unwrap();
    test_building(&mut s, BuildingKind::home(), (30, 23));
    test_building(&mut s, BuildingKind::of("Stockpile"), (30, 27));
    let canal = sim::canals::place(&mut s, &route).unwrap();
    *s.water.depth.get_mut(24, 12).unwrap() = 0.5;
    let tail = sim::gates::surface(&s, (24, 12));
    sim::canals::canal_mut(&mut s, canal).unwrap().status = Some(sim::canals::CanalStatus { source_level: tail + 0.8, ..Default::default() });
    assert_eq!(sim::gates::drop_at(&s, canal, tail + 0.8), sim::canals::end_drop(&s, sim::canals::canal(&s, canal).unwrap()));
    assert!((sim::gates::drop_at(&s, canal, tail + 0.8).unwrap() - 0.8).abs() < 1e-4);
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
fn auto_assign_moves_from_no_pond_to_only_the_first_pond() {
    use sim::ponds::PondId;
    for enabled in [false, true] {
        let mut s = small_valley_sim();
        s.apply(Command::SetAutoAssign { pond: PondId::NONE, on: enabled }).unwrap();
        let tmp = std::env::temp_dir().join("beaver_initial_auto_assign.sav");
        save::save(&s, "auto_assign", &tmp).unwrap();
        let (_, restored) = save::load(&tmp).unwrap();
        std::fs::remove_file(&tmp).unwrap();
        s = restored;
        assert_eq!(sim::ponds::auto_assign(&s, PondId::NONE), enabled);
        let first = test_pond(&mut s, 10, (6..=14).map(|y| (20, y)).collect());
        sim::ponds::step(&mut s);
        assert_eq!(sim::ponds::auto_assign(&s, first), enabled);
        assert!(!sim::ponds::auto_assign(&s, PondId::NONE));
        save::save(&s, "auto_assign", &tmp).unwrap();
        let (_, restored) = save::load(&tmp).unwrap();
        std::fs::remove_file(&tmp).unwrap();
        assert_eq!(sim::ponds::auto_assign(&restored, first), enabled);
        assert!(!sim::ponds::auto_assign(&restored, PondId::NONE));
        let second = test_district(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
        sim::ponds::step(&mut s);
        assert_eq!(sim::ponds::auto_assign(&s, first), enabled);
        assert!(!sim::ponds::auto_assign(&s, second));
        s.apply(Command::SetAutoAssign { pond: first, on: false }).unwrap();
        sim::ponds::invalidate(&mut s);
        sim::ponds::step(&mut s);
        assert!(!sim::ponds::auto_assign(&s, first));
        save::save(&s, "auto_assign", &tmp).unwrap();
        let (_, restored) = save::load(&tmp).unwrap();
        std::fs::remove_file(&tmp).unwrap();
        assert!(restored.ponds.auto_assign.is_empty());
    }
}

#[test]
fn established_ponds_keep_ownership_when_water_overlaps_and_separates() {
    use sim::buildings::Good;
    let mut s = small_valley_sim();
    s.time_days = 130.0;
    s.resources.keep(|_| false);
    let first = test_pond(&mut s, 10, (7..=14).map(|y| (20, y)).collect());
    let second = test_district(&mut s, 30, (26..=33).map(|y| (20, y)).collect());
    let second_dam = s.buildings.buildings.last().unwrap().id;
    let home = test_building(&mut s, BuildingKind::home(), (14, 9));
    let other_home = test_building(&mut s, BuildingKind::home(), (14, 29));
    let local = test_building(&mut s, BuildingKind::of("Stockpile"), (22, 9));
    let remote = test_building(&mut s, BuildingKind::of("Stockpile"), (22, 30));
    let other_family = s.colony.spawn_founders(&[(14, 29)]);
    for b in &mut s.colony.beavers { b.lodge = Some(if b.family == other_family { other_home } else { home }); }
    sim::agents::place_beavers(&mut s);
    sim::ponds::step(&mut s);
    sim::names::step(&mut s);
    let names = [sim::ponds::pond_name(&s, first), sim::ponds::pond_name(&s, second)];
    let leaders = s.ponds.leaders.clone();
    let food = Good::food();
    s.buildings.stores.put_at(local, food, 5.0).unwrap();
    s.buildings.stores.put_at(remote, food, 10.0).unwrap();
    sim::ponds::set_directive(&mut s, first, sim::PondDirective::Balanced).unwrap();
    let timber = sim::PondDirective::Supply(Good::of("Sticks"));
    sim::ponds::set_directive(&mut s, second, timber).unwrap();
    sim::ponds::set_auto_assign(&mut s, second, true);
    let third = test_pond(&mut s, 20, (16..=23).map(|y| (20, y)).collect());
    sim::ponds::step(&mut s);
    s.buildings.buildings.iter_mut().find(|b| b.id == third.dam().unwrap()).unwrap()
        .dam.as_mut().unwrap().pond.as_mut().unwrap().flooded = (7..=33).map(|y| (20, y)).collect();
    for flooded in [(7..=33).map(|y| (20, y)).collect(), Vec::new(), (26..=33).map(|y| (20, y)).collect()] {
        s.buildings.buildings.iter_mut().find(|b| b.id == second_dam).unwrap()
            .dam.as_mut().unwrap().pond.as_mut().unwrap().flooded = flooded;
        sim::ponds::invalidate(&mut s);
        sim::ponds::step(&mut s);
        sim::names::name_ponds(&mut s);
        let path = std::env::temp_dir().join("beaver_district_overlap.sav");
        save::save(&s, "districts", &path).unwrap();
        s = save::load(&path).unwrap().1;
        std::fs::remove_file(path).unwrap();
        assert_eq!(s.ponds.districts[&second].min, (0, 25));
        sim::ponds::step(&mut s);
        sim::names::name_ponds(&mut s);
        assert_eq!(sim::ponds::list(&s).len(), 2);
        assert_eq!(sim::ponds::pond_of_building(&s, third.dam().unwrap()), first);
        for (pond, name) in [first, second].into_iter().zip(&names) {
            assert_eq!(sim::ponds::pond_name(&s, pond), *name);
            assert_eq!(s.ponds.leaders.get(&pond), leaders.get(&pond));
        }
        assert_eq!(sim::ponds::pond_of_building(&s, home), first);
        assert_eq!(sim::ponds::pond_of_building(&s, other_home), second);
        assert_eq!(sim::ponds::pond_of_building(&s, remote), second);
        assert_eq!(sim::ponds::pond_of_building(&s, second_dam), second);
        assert_eq!(sim::ponds::pond_stock(&s, first, food).0, 5.0);
        assert_eq!(sim::ponds::pond_stock(&s, second, food).0, 10.0);
        assert_eq!(sim::ponds::directive(&s, first), sim::PondDirective::Balanced);
        assert_eq!(sim::ponds::directive(&s, second), timber);
        assert!(sim::ponds::auto_assign(&s, second));
        for a in [first, second] {
            for b in [first, second].into_iter().filter(|&b| b != a) {
                assert!(sim::ponds::pond_water_cells(&s, a).unwrap().is_disjoint(sim::ponds::pond_water_cells(&s, b).unwrap()));
            }
        }
    }
}

#[test]
fn additional_dams_keep_one_pond_through_water_changes_and_reload() {
    let mut s = small_valley_sim();
    let first = test_pond(&mut s, 10, (7..=14).map(|y| (20, y)).collect());
    sim::ponds::step(&mut s);
    sim::names::name_ponds(&mut s);
    let name = sim::ponds::pond_name(&s, first);
    let second = test_pond(&mut s, 15, (7..=15).map(|y| (20, y)).collect());
    sim::ponds::step(&mut s);
    assert_eq!(sim::ponds::list(&s).len(), 1);
    assert_eq!(sim::ponds::pond_water_cells(&s, first).unwrap().len(), 9);
    for flooded in [Vec::new(), (26..=33).map(|y| (20, y)).collect(), (7..=15).map(|y| (20, y)).collect()] {
        s.buildings.buildings.iter_mut().find(|b| b.id == second.dam().unwrap()).unwrap()
            .dam.as_mut().unwrap().pond.as_mut().unwrap().flooded = flooded;
        let bytes = postcard::to_stdvec(&s).unwrap();
        s = postcard::from_bytes(&bytes).unwrap();
        sim::ponds::step(&mut s);
        sim::names::name_ponds(&mut s);
        assert_eq!(sim::ponds::list(&s).len(), 1);
        assert_eq!(sim::ponds::pond_of_building(&s, second.dam().unwrap()), first);
        assert_eq!(sim::ponds::pond_name(&s, first), name);
        assert_eq!(s.names.ponds.iter().filter(|p| p.dam.is_some()).count(), 1);
    }
}

#[test]
fn new_dam_with_minor_overlap_needs_an_explicit_district() {
    let mut s = small_valley_sim();
    let first = test_pond(&mut s, 10, (7..=20).map(|y| (20, y)).collect());
    sim::ponds::step(&mut s);
    let second = test_pond(&mut s, 30, (20..=33).map(|y| (20, y)).collect());
    sim::ponds::step(&mut s);
    assert_eq!(sim::ponds::list(&s).len(), 1);
    assert_eq!(sim::ponds::pond_of_building(&s, second.dam().unwrap()), first);
    assert_eq!(sim::ponds::pond_water_cells(&s, first).unwrap().len(), 27);
    let area = sim::work::Area { min: (5, 25), max: (35, 38) };
    s.apply(Command::DrawDistrict { pond: None, area }).unwrap();
    let district = sim::ponds::pond_of_building(&s, second.dam().unwrap());
    assert_ne!(district, first);
    assert_eq!(sim::ponds::list(&s).len(), 2);
    assert!(s.apply(Command::DrawDistrict { pond: None, area }).is_err());
    let new_area = sim::work::Area { min: (8, 26), max: (33, 37) };
    s.apply(Command::DrawDistrict { pond: Some(district), area: new_area }).unwrap();
    assert_eq!(sim::ponds::pond_of_cell(&s, (20, 25)), first);
    assert_eq!(sim::ponds::pond_of_cell(&s, (20, 28)), district);
    assert!(sim::ponds::pond_water_cells(&s, first).unwrap().is_disjoint(sim::ponds::pond_water_cells(&s, district).unwrap()));
}

#[test]
fn economy_separate_ponds_keep_separate_stock_and_account_for_unusable_food() {
    let mut s = small_valley_sim();
    s.resources.keep(|_| false);
    let a = test_pond(&mut s, 10, (7..=19).map(|y| (20, y)).collect());
    let b = test_district(&mut s, 30, (20..=33).map(|y| (20, y)).collect());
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
    assert!(water(a).contains(&(20, 10)) && water(b).contains(&(20, 30)));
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
fn economy_raft_route_establishes_automatically_and_survives_save_and_interruption() {
    let mut s = small_valley_sim();
    s.resources.keep(|_| false);
    s.time_days = 130.0;
    let source = test_pond(&mut s, 10, (6..=14).map(|y| (20, y)).collect());
    let destination = test_district(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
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
    s.buildings.buildings.iter_mut().find(|x| x.id == b).unwrap().status = sim::buildings::Status::Site;
    sim::raft_landing::step(&mut s);
    assert!(!sim::raft_landing::route_established(&s, a, b));
    s.buildings.buildings.iter_mut().find(|x| x.id == b).unwrap().status = sim::buildings::Status::Complete;
    s.water.set_switch((20, 20), sim::water::SWITCH_ALL, 10.0).unwrap();
    sim::raft_landing::step(&mut s);
    assert!(!sim::raft_landing::route_established(&s, a, b));
    s.water.clear_switch((20, 20)).unwrap();
    sim::raft_landing::step(&mut s);
    assert!(sim::raft_landing::joined(&s, a, b));
    assert!(sim::raft_landing::route_established(&s, a, b));
    assert!(sim::raft_landing::route_established(&s, b, a));
    assert!(!sim::raft_landing::route_operational(&s, a, a));
    let sticks = sim::buildings::Good::of("Sticks");
    s.buildings.stores.put_at(a, sticks, 42.0).unwrap();
    let project = test_building(&mut s, BuildingKind::of("StickPile"), (19, 30));
    s.work.start_site(project, &[(sticks, 2.0)], 12.0).unwrap();
    s.buildings.buildings.iter_mut().find(|x| x.id == project).unwrap().status = sim::buildings::Status::Site;
    sim::ponds::step(&mut s);
    assert_eq!(sim::ponds::pond_of_building(&s, project), destination);
    let target = 21.0;
    let worker = s.colony.beavers[0].id;
    let raft = s.fleet.rafts.iter().find(|raft| raft.raft_landing == b).unwrap();
    s.agents.by_id.get_mut(&worker).unwrap().cell = raft.cell;
    sim::jobs::place_by_hand(&mut s, b, 0, worker).unwrap();
    s.apply(Command::SetBalance { building: b, on: true }).unwrap();
    assert_eq!(sim::stock::raft_balance_move(&s, b), Some((a, b, sticks)));
    let food = sim::buildings::Good::food();
    s.buildings.stores.put_at(b, food, 60.0).unwrap();
    assert_eq!(sim::stock::raft_balance_move(&s, b), Some((b, a, food)));
    assert_eq!(sim::stock::raft_cargo_limit(&s, b, a, food), 30.0);
    s.buildings.stores.take_from(b, food, 60.0);
    let source_project = test_building(&mut s, BuildingKind::of("StickPile"), (19, 10));
    sim::ponds::step(&mut s);
    assert_eq!(sim::ponds::pond_of_building(&s, source_project), source);
    s.work.start_site(source_project, &[(sticks, 500.0)], 12.0).unwrap();
    s.buildings.buildings.iter_mut().find(|x| x.id == source_project).unwrap().status = sim::buildings::Status::Site;
    let source_reserve = 21.0;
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
    assert_eq!(sim::agents::load_pond(&s, worker), source);
    assert_eq!(s.buildings.stores.stock_of(b, sticks), 0.0);
    assert!((s.buildings.stores.stock_of(a, sticks) + loaded.amount - 42.0).abs() < 1e-4);

    s.water.set_switch((20, 20), sim::water::SWITCH_ALL, 10.0).unwrap();
    sim::raft_landing::step(&mut s);
    assert!(!sim::raft_landing::route_operational(&s, a, b));
    assert_eq!(sim::stock::raft_balance_move(&s, b), None);
    advance(&mut s);
    assert!(!matches!(s.agents.get(worker).unwrap().task, sim::agents::Task::Raft { .. }));
    assert!(s.fleet.rafts.iter().all(|r| r.hauler != Some(worker)));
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
    assert!(sim::raft_landing::route_established(&restored, b, a));
    sim::raft_landing::step(&mut restored);
    assert!(sim::raft_landing::route_established(&restored, a, b));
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
    let second = test_district(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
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
    let _empty_pond = test_district(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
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

fn directive_rotation_sim(workers: usize) -> (SimState, sim::ponds::PondId) {
    let mut s = small_valley_sim();
    while s.colony.beavers.len() < workers { s.colony.spawn_founders(&[(14, 9)]); }
    s.colony.beavers.truncate(workers);
    s.time_days = 130.0;
    s.resources.keep(|_| false);
    let pond = test_pond(&mut s, 10, (6..=14).map(|y| (20, y)).collect());
    let second = test_district(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
    let home = test_building(&mut s, BuildingKind::home(), (14, 9));
    for b in &mut s.colony.beavers { b.lodge = Some(home); }
    settle_second_pond(&mut s, second, (14, 29));
    (s, pond)
}

#[test]
fn directives_rotate_small_workforces_by_weight_and_keep_large_allocations_stable() {
    use sim::jobs::Job;
    let roles = ["Builder", "Forager", "Feller", "MudDigger", "Mender"].map(Job::of);
    for workers in [1, 2, 5, 8] {
        for config in &sim::content::content().directives {
            let (mut s, pond) = directive_rotation_sim(workers);
            sim::ponds::set_directive(&mut s, pond, sim::PondDirective::from_config(config)).unwrap();
            sim::pond_ai::step_pond(&mut s, pond);
            let rounds: u32 = roles.iter().map(|role| config.jobs[role]).sum();
            let mut total = [0usize; 5];
            let mut stable = None;
            for _ in 0..rounds {
                let plan = sim::jobs::staffing_plan(&s, pond);
                let targets: Vec<_> = roles.iter().map(|role| plan.iter().find(|r| r.role == *role).unwrap().target).collect();
                assert_eq!(targets.iter().sum::<usize>(), workers, "{}", config.name);
                assert!(plan.iter().all(|r| r.current == r.target), "{}", config.name);
                s.time_days += 2.0;
                sim::pond_ai::step_pond(&mut s, pond);
                assert_eq!(targets, roles.iter().map(|role| sim::jobs::staffing_plan(&s, pond).iter().find(|r| r.role == *role).unwrap().target).collect::<Vec<_>>());
                if workers >= roles.len() {
                    assert!(targets.iter().all(|&n| n > 0));
                    if let Some(prior) = &stable { assert_eq!(prior, &targets); }
                    stable = Some(targets.clone());
                }
                for (i, target) in targets.into_iter().enumerate() { total[i] += target; }
                let ready: Vec<_> = s.colony.beavers.iter().filter(|b| sim::ponds::pond_of_beaver(&s, b.id) == pond).map(|b| b.id).collect();
                for who in ready { sim::jobs::rotate_worker(&mut s, who); }
            }
            if workers < roles.len() {
                for (role, total) in roles.into_iter().zip(total) {
                    assert_eq!(total, workers * config.jobs[&role] as usize, "{} {role:?}", config.name);
                }
            }
        }
    }
}

#[test]
fn rotation_keeps_carried_goods_and_stops_with_no_directive() {
    let (mut s, pond) = directive_rotation_sim(2);
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
    sim::pond_ai::step_pond(&mut s, pond);
    let who = s.colony.beavers.iter().find(|b| sim::jobs::role_of(&s, b.id) == Some(sim::jobs::Job::of("Builder"))).unwrap().id;
    let load = sim::agents::Load::new(sim::buildings::Good::of("Sticks"), 2.0, true);
    s.agents.by_id.get_mut(&who).unwrap().load = Some(load);
    s.time_days += 1.0;
    sim::pond_ai::step_pond(&mut s, pond);
    assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Builder")));
    assert_eq!(s.agents.get(who).unwrap().load.unwrap().amount, 2.0);
    s.agents.by_id.get_mut(&who).unwrap().load = None;
    sim::jobs::rotate_worker(&mut s, who);
    assert_ne!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Builder")));
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::None).unwrap();
    let before: Vec<_> = s.colony.beavers.iter().map(|b| sim::jobs::role_of(&s, b.id)).collect();
    s.time_days += 1.0;
    sim::pond_ai::step_pond(&mut s, pond);
    assert_eq!(before, s.colony.beavers.iter().map(|b| sim::jobs::role_of(&s, b.id)).collect::<Vec<_>>());
}

#[test]
fn rotation_continues_the_same_building_after_delivering_materials() {
    use sim::agents::{Assignment, Dest, Load, Task};
    use sim::buildings::Good;
    let (mut s, pond) = directive_rotation_sim(2);
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
    sim::pond_ai::step_pond(&mut s, pond);
    let who = s.colony.beavers[0].id;
    let site = test_building(&mut s, BuildingKind::of("FoodCache"), (14, 13));
    s.buildings.buildings.iter_mut().find(|b| b.id == site).unwrap().status = sim::buildings::Status::Site;
    let good = Good::of("Sticks");
    s.work.start_site(site, &[(good, 2.0)], 10.0).unwrap();
    sim::ponds::step(&mut s);
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.assignment = Some(Assignment::Build(Some(site)));
    ag.load = Some(Load::new(good, 2.0, true));
    ag.task = Task::Move { from: None, to: Dest::Work(sim::supply::Spot::building(site)), good, haul: false };
    ag.cell = (13, 13);
    s.time_days = 140.25;
    sim::pond_ai::step_pond(&mut s, pond);
    sim::agents::step(&mut s, STEP_DAYS);
    assert!(s.agents.get(who).unwrap().load.is_none());
    assert_eq!(s.agents.get(who).unwrap().assignment, Some(Assignment::Build(Some(site))));
    assert_eq!(sim::supply::missing(&s, sim::supply::Spot::building(site), good), 0.0);
    sim::agents::step(&mut s, STEP_DAYS);
    assert!(matches!(s.agents.get(who).unwrap().task, Task::Work { site: target, .. } if target == site));
    assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Builder")));
    assert_eq!(s.time_days, 140.25);
}

#[test]
fn gathering_rotates_on_a_new_resource_target_but_keeps_the_current_one() {
    use sim::agents::{Assignment, CollectTarget, Task};
    use sim::resources::ResourceKind;
    for active in [false, true] {
        let (mut s, pond) = directive_rotation_sim(2);
        s.water.depth.as_mut_slice().fill(0.0);
        s.water.ice.as_mut_slice().fill(0.0);
        sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
        sim::pond_ai::step_pond(&mut s, pond);
        if !active { sim::ponds::set_directive(&mut s, pond, sim::PondDirective::None).unwrap(); }
        let who = s.colony.beavers[1].id;
        s.colony.beavers[0].resting = true;
        let kind = ResourceKind::food_plant(false);
        let first = s.resources.add(kind, (15, 13), 4.0);
        let second = s.resources.add(kind, (16, 13), 4.0);
        let ag = s.agents.by_id.get_mut(&who).unwrap();
        ag.assignment = Some(Assignment::Area(kind, sim::work::Area { min: (14, 12), max: (17, 14) }));
        ag.source = Some(CollectTarget::Resource(first));
        ag.task = Task::Idle;
        ag.cell = (15, 12);
        sim::agents::step(&mut s, STEP_DAYS);
        assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Forager")));
        assert!(matches!(s.agents.get(who).unwrap().task, Task::Collect { target: CollectTarget::Resource(id), .. } if id == first));
        s.resources.get_mut(first).unwrap().amount = 0.0;
        let ag = s.agents.by_id.get_mut(&who).unwrap();
        ag.task = Task::Idle;
        ag.next_work_probe = 0.0;
        sim::agents::step(&mut s, STEP_DAYS);
        if active {
            assert_ne!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Forager")));
        } else {
            assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Forager")));
            assert!(matches!(s.agents.get(who).unwrap().task, Task::Collect { target: CollectTarget::Resource(id), .. } if id == second));
        }
    }
}

#[test]
fn retargeting_partial_loads_uses_rotation_for_every_directive() {
    use sim::agents::{Assignment, CollectTarget, Load, Task};
    use sim::buildings::Good;
    use sim::resources::ResourceKind;
    let directives = std::iter::once(sim::PondDirective::None)
        .chain(sim::content::content().directives.iter().map(sim::PondDirective::from_config));
    for directive in directives {
        let (mut s, pond) = directive_rotation_sim(2);
        s.water.depth.as_mut_slice().fill(0.0);
        s.water.ice.as_mut_slice().fill(0.0);
        sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
        sim::pond_ai::step_pond(&mut s, pond);
        sim::ponds::set_directive(&mut s, pond, directive).unwrap();
        s.ponds.rotation_turns.insert(pond, 0);
        let who = s.colony.beavers[1].id;
        s.colony.beavers[0].resting = true;
        let kind = ResourceKind::food_plant(false);
        let first = s.resources.add(kind, (15, 13), 0.0);
        let second = s.resources.add(kind, (16, 13), 4.0);
        let ag = s.agents.by_id.get_mut(&who).unwrap();
        ag.assignment = Some(Assignment::Area(kind, sim::work::Area { min: (14, 12), max: (17, 14) }));
        ag.source = Some(CollectTarget::Resource(first));
        ag.task = Task::Collect { target: CollectTarget::Resource(first), progress: 0.25 };
        ag.cell = (15, 12);
        ag.load = Some(Load::new(Good::food(), 1.0, false));
        sim::agents::step(&mut s, STEP_DAYS);
        let ag = s.agents.get(who).unwrap();
        if directive == sim::PondDirective::None {
            assert_eq!(ag.load.unwrap().amount, 1.0);
            assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Forager")));
            assert!(matches!(ag.task, Task::Collect { target: CollectTarget::Resource(id), .. } if id == second));
        } else {
            assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Builder")), "{directive:?}");
            assert!(ag.load.is_none());
            assert_eq!(sim::ponds::pond_piles(&s, pond, Good::food()), 1.0);
        }
    }
}

#[test]
fn retargeting_to_ground_piles_uses_rotation() {
    use sim::agents::{Assignment, CollectTarget, Source, Task};
    use sim::buildings::Good;
    for active in [false, true] {
        let (mut s, pond) = directive_rotation_sim(2);
        s.water.depth.as_mut_slice().fill(0.0);
        s.water.ice.as_mut_slice().fill(0.0);
        sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
        sim::pond_ai::step_pond(&mut s, pond);
        if !active { sim::ponds::set_directive(&mut s, pond, sim::PondDirective::None).unwrap(); }
        s.ponds.rotation_turns.insert(pond, 0);
        let who = s.colony.beavers[1].id;
        s.colony.beavers[0].resting = true;
        let role = sim::jobs::Job::of("MudDigger");
        s.work.piles.drop_at((15, 13), Good::of("Mud"), 4.0, s.time_days);
        let ag = s.agents.by_id.get_mut(&who).unwrap();
        ag.assignment = Some(Assignment::Strata(role, sim::work::Area { min: (14, 12), max: (17, 14) }));
        ag.source = Some(CollectTarget::Strata((16, 13), role));
        ag.task = Task::Idle;
        ag.cell = (15, 12);
        sim::agents::step(&mut s, STEP_DAYS);
        if active {
            assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Builder")));
            assert_eq!(s.ponds.rotation_turns[&pond], 1);
        } else {
            assert_eq!(sim::jobs::role_of(&s, who), Some(role));
            assert!(matches!(s.agents.get(who).unwrap().task, Task::Move { from: Some(Source::Pile(_)), .. }));
            assert_eq!(s.ponds.rotation_turns[&pond], 0);
        }
        assert_eq!(s.work.piles.items[0].amount, 4.0);
    }
}

#[test]
fn resting_does_not_forget_the_target_before_retargeting() {
    use sim::agents::{Assignment, CollectTarget, Task};
    use sim::resources::ResourceKind;
    let (mut s, pond) = directive_rotation_sim(2);
    s.water.depth.as_mut_slice().fill(0.0);
    s.water.ice.as_mut_slice().fill(0.0);
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
    sim::pond_ai::step_pond(&mut s, pond);
    s.ponds.rotation_turns.insert(pond, 0);
    let who = s.colony.beavers[1].id;
    s.colony.beavers[0].resting = true;
    let kind = ResourceKind::food_plant(false);
    let first = s.resources.add(kind, (15, 13), 0.0);
    s.resources.add(kind, (16, 13), 4.0);
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.assignment = Some(Assignment::Area(kind, sim::work::Area { min: (14, 12), max: (17, 14) }));
    ag.source = Some(CollectTarget::Resource(first));
    ag.task = Task::Rest;
    ag.cell = (15, 12);
    sim::agents::step(&mut s, STEP_DAYS);
    assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Builder")));
}

#[test]
fn every_job_retargets_after_completing_its_work_unit() {
    use sim::agents::{Assignment, CollectTarget, Dest, FarmJob, Load, Task, WorkKind};
    use sim::buildings::{Good, Status};
    use sim::fields::{Field, FieldCell, FieldId, Species};
    use sim::resources::ResourceKind;
    for role in sim::jobs::Job::by_priority() {
        let (mut s, pond) = directive_rotation_sim(2);
        s.water.depth.as_mut_slice().fill(0.0);
        s.water.ice.as_mut_slice().fill(0.0);
        sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
        sim::pond_ai::step_pond(&mut s, pond);
        let who = s.colony.beavers[1].id;
        s.colony.beavers[0].resting = true;
        s.agents.assign(who, None);
        let kind = if role.is_seated() { role.building_kind().unwrap() }
            else { role.requires().unwrap_or(BuildingKind::of("FoodCache")) };
        let station = test_building(&mut s, kind, (22, 12));
        for c in s.buildings.building(station).unwrap().cells() { *s.water.depth.get_mut(c.0, c.1).unwrap() = 0.2; }
        sim::ponds::step(&mut s);
        if role.is_seated() { s.work.assign(station, 0, who).unwrap(); }
        let cell = (16, 16);
        let mut at = (16, 15);
        let mut load = None;
        let (assignment, task) = match role.duty() {
            sim::jobs::Duty::Gather => {
                let (assignment, target, good) = if let Some(st) = role.strata() {
                    let i = cell.1 * s.world.size + cell.0;
                    s.water.env.strata.active[st.material.idx()][i] = 0.2;
                    s.water.env.groundwater.moisture[i] = 0.95;
                    (Assignment::Strata(role, sim::work::Area { min: cell, max: cell }), CollectTarget::Strata(cell, role), st.good)
                } else {
                    let tree = role == sim::jobs::Job::of("Feller");
                    let kind = if tree { ResourceKind::felled() } else { ResourceKind::food_plant(false) };
                    let target = s.resources.add(kind, cell, 100.0);
                    (Assignment::Area(if tree { ResourceKind::tree() } else { kind }, sim::work::Area { min: cell, max: cell }), CollectTarget::Resource(target), if tree { Good::of("Sticks") } else { Good::food() })
                };
                load = Some(Load::new(good, sim::agents::load_cap(&s, who, good) - 0.001, false));
                (Some(assignment), Task::Collect { target, progress: 0.99 })
            }
            sim::jobs::Duty::Build => {
                s.buildings.buildings.iter_mut().find(|b| b.id == station).unwrap().status = Status::Site;
                s.work.start_site(station, &[], 0.05).unwrap();
                at = (21, 12);
                (Some(Assignment::Build(Some(station))), Task::Work { site: station, cell: None, kind: WorkKind::Build, progress: 0.0 })
            }
            sim::jobs::Duty::Mend => {
                s.buildings.buildings.iter_mut().find(|b| b.id == station).unwrap().condition = 0.99;
                s.maintenance.mending.insert(station);
                let spot = sim::supply::Spot::building(station);
                for (g, amount) in sim::supply::needs(&s, spot) { sim::supply::deposit_owned(&mut s, spot, g, amount, pond); }
                at = (21, 12);
                (Some(Assignment::Mend(Some(station))), Task::Work { site: station, cell: None, kind: WorkKind::Mend, progress: 0.0 })
            }
            sim::jobs::Duty::Farm => {
                let field = FieldId(1);
                s.fields.items.push(Field::new(field, station, Species::parse("Aspen").unwrap(), vec![FieldCell { cell, loam: 1.0 }]));
                s.fields.rebuild_index();
                (Some(Assignment::Farm), Task::Farm { seedbed: station, job: FarmJob::Tend { field, cell, weed: None }, progress: 0.0 })
            }
            sim::jobs::Duty::Haul => {
                let store = s.buildings.buildings.iter().find(|b| b.kind == BuildingKind::of("Stockpile") && sim::ponds::pond_of_building(&s, b.id) == pond).unwrap();
                at = (store.pos.0.saturating_sub(1), store.pos.1);
                load = Some(Load::new(Good::food(), 2.0, true));
                (None, Task::Move { from: None, to: Dest::Store(store.id), good: Good::food(), haul: true })
            }
            sim::jobs::Duty::Raft => {
                at = (21, 12);
                s.fleet.rafts.push(sim::raft_landing::Raft { id: 99, raft_landing: station, cell: at, hauler: Some(who) });
                (None, Task::Raft { raft: 99, from: station, to: station, good: Good::food(), leg: 6 })
            }
            sim::jobs::Duty::Watch => {
                at = (21, 12);
                (None, Task::Watch { lookout: station })
            }
        };
        let ag = s.agents.by_id.get_mut(&who).unwrap();
        ag.assignment = assignment;
        ag.task = task;
        ag.cell = at;
        ag.load = load;
        let turn = if role == sim::jobs::Job::of("Forager") { 0 } else { 1 };
        s.ponds.rotation_turns.insert(pond, turn);
        assert_eq!(sim::jobs::role_of(&s, who), Some(role));
        for _ in 0..200 {
            s.time_days += STEP_DAYS as f64;
            sim::agents::step(&mut s, STEP_DAYS);
            if s.ponds.rotation_turns[&pond] != turn { break; }
        }
        assert_ne!(sim::jobs::role_of(&s, who), Some(role), "{role:?} {:?}", s.agents.get(who).unwrap().task);
        assert_eq!(s.ponds.rotation_turns[&pond], turn + 1, "{role:?}");
        match role.duty() {
            sim::jobs::Duty::Gather => assert!(s.agents.get(who).unwrap().load.is_none() && !s.work.piles.items.is_empty()),
            sim::jobs::Duty::Build => assert!(s.buildings.building(station).unwrap().is_complete()),
            sim::jobs::Duty::Mend => assert_eq!(s.buildings.building(station).unwrap().condition, 1.0),
            sim::jobs::Duty::Farm => assert_eq!(s.fields.get(FieldId(1)).unwrap().tended, 1.0),
            sim::jobs::Duty::Haul => assert!(s.agents.get(who).unwrap().load.is_none()),
            sim::jobs::Duty::Raft => assert!(s.fleet.rafts.iter().all(|r| r.hauler != Some(who))),
            sim::jobs::Duty::Watch => assert!(s.time_days >= 130.0 + sim::agents::WATCH_DAYS as f64),
        }
    }
}

#[test]
fn every_job_retargets_when_its_target_is_cancelled() {
    use sim::agents::{Assignment, CollectTarget, Dest, FarmJob, Source, Task, WorkKind};
    use sim::buildings::{BuildingId, Good};
    use sim::resources::ResourceKind;
    for (role, active) in sim::jobs::Job::by_priority().into_iter().flat_map(|role| [true, false].map(move |active| (role, active))) {
        let (mut s, pond) = directive_rotation_sim(2);
        s.water.depth.as_mut_slice().fill(0.0);
        s.water.ice.as_mut_slice().fill(0.0);
        sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
        sim::pond_ai::step_pond(&mut s, pond);
        if !active { sim::ponds::set_directive(&mut s, pond, sim::PondDirective::None).unwrap(); }
        let who = s.colony.beavers[1].id;
        s.colony.beavers[0].resting = true;
        s.agents.assign(who, None);
        let kind = if role.is_seated() { role.building_kind().unwrap() } else { role.requires().unwrap_or(BuildingKind::of("FoodCache")) };
        let station = test_building(&mut s, kind, (22, 12));
        for c in s.buildings.building(station).unwrap().cells() { *s.water.depth.get_mut(c.0, c.1).unwrap() = 0.2; }
        sim::ponds::step(&mut s);
        if role.is_seated() { s.work.assign(station, 0, who).unwrap(); }
        let missing = BuildingId(99999);
        let area = sim::work::Area { min: (16, 16), max: (16, 16) };
        let (assignment, task) = match role.duty() {
            sim::jobs::Duty::Gather => {
                if role.strata().is_some() {
                    (Some(Assignment::Strata(role, area)), Task::Collect { target: CollectTarget::Strata((1000, 1000), role), progress: 0.0 })
                } else {
                    let kind = if role == sim::jobs::Job::of("Feller") { ResourceKind::tree() } else { ResourceKind::food_plant(false) };
                    (Some(Assignment::Area(kind, area)), Task::Collect { target: CollectTarget::Resource(sim::resources::ResourceId(99999)), progress: 0.0 })
                }
            }
            sim::jobs::Duty::Build => (Some(Assignment::Build(Some(missing))), Task::Work { site: missing, cell: None, kind: WorkKind::Build, progress: 0.0 }),
            sim::jobs::Duty::Mend => (Some(Assignment::Mend(Some(missing))), Task::Work { site: missing, cell: None, kind: WorkKind::Mend, progress: 0.0 }),
            sim::jobs::Duty::Farm => (Some(Assignment::Farm), Task::Farm { seedbed: station, job: FarmJob::Tend { field: sim::fields::FieldId(99999), cell: (16, 16), weed: None }, progress: 0.0 }),
            sim::jobs::Duty::Haul => (None, Task::Move { from: Some(Source::Store(missing)), to: Dest::Store(missing), good: Good::food(), haul: true }),
            sim::jobs::Duty::Raft => (None, Task::Raft { raft: 99999, from: station, to: missing, good: Good::food(), leg: 0 }),
            sim::jobs::Duty::Watch => (None, Task::Watch { lookout: missing }),
        };
        let ag = s.agents.by_id.get_mut(&who).unwrap();
        ag.assignment = assignment;
        ag.task = task;
        ag.cell = (16, 15);
        let turn = if role == sim::jobs::Job::of("Forager") { 0 } else { 1 };
        s.ponds.rotation_turns.insert(pond, turn);
        sim::agents::step(&mut s, STEP_DAYS);
        if active { assert_ne!(sim::jobs::role_of(&s, who), Some(role), "{role:?}"); }
        else { assert_eq!(sim::jobs::role_of(&s, who), Some(role), "{role:?}"); }
        assert_eq!(s.ponds.rotation_turns[&pond], turn + u64::from(active), "{role:?}");
    }
}

#[test]
fn planter_keeps_a_seedling_until_it_is_planted_then_retargets() {
    use sim::agents::{Assignment, FarmJob, Task};
    use sim::fields::{Field, FieldCell, FieldId, Species};
    let (mut s, pond) = directive_rotation_sim(2);
    s.water.depth.as_mut_slice().fill(0.0);
    s.water.ice.as_mut_slice().fill(0.0);
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
    sim::pond_ai::step_pond(&mut s, pond);
    let who = s.colony.beavers[1].id;
    s.colony.beavers[0].resting = true;
    let seedbed = test_building(&mut s, BuildingKind::of("Seedbed"), (22, 12));
    sim::ponds::step(&mut s);
    let species = Species::parse("Aspen").unwrap();
    let cell = (16, 16);
    assert!(sim::fields::can_plant(&s, species, cell));
    s.fields.items.push(Field::new(FieldId(1), seedbed, species, vec![FieldCell { cell, loam: 1.0 }]));
    s.fields.rebuild_index();
    s.fields.add_stock(seedbed, species, 1);
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.assignment = Some(Assignment::Farm);
    ag.task = Task::Farm { seedbed, job: FarmJob::Plant { field: FieldId(1), cell, species, from: Some(seedbed) }, progress: 0.0 };
    ag.cell = (21, 12);
    s.ponds.rotation_turns.insert(pond, 0);
    sim::agents::step(&mut s, STEP_DAYS);
    assert_eq!(s.fields.stock(seedbed, species), 0);
    assert!(matches!(s.agents.get(who).unwrap().task, Task::Farm { job: FarmJob::Plant { from: None, .. }, .. }));
    assert_eq!(s.ponds.rotation_turns[&pond], 0);
    for _ in 0..256 {
        s.time_days += STEP_DAYS as f64;
        sim::agents::step(&mut s, STEP_DAYS);
        if s.ponds.rotation_turns[&pond] > 0 { break; }
    }
    assert!(s.resources.at(cell).any(|r| species.matches_resource(r)));
    assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Builder")));
    assert_eq!(s.ponds.rotation_turns[&pond], 1);
}

#[test]
fn two_workers_can_rotate_through_all_ten_jobs() {
    let (mut s, pond) = directive_rotation_sim(2);
    s.water.depth.as_mut_slice().fill(0.2);
    s.water.ice.as_mut_slice().fill(0.0);
    for (kind, cell) in [("HaulMound", (22, 7)), ("Seedbed", (25, 7)), ("Lookout", (22, 12)), ("PebbleHeap", (25, 12)), ("RaftLanding", (28, 7))] {
        test_building(&mut s, BuildingKind::of(kind), cell);
    }
    sim::ponds::step(&mut s);
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
    sim::pond_ai::step_pond(&mut s, pond);
    let workers: Vec<_> = s.colony.beavers.iter().filter(|b| sim::ponds::pond_of_beaver(&s, b.id) == pond).map(|b| b.id).collect();
    assert_eq!(workers.len(), 2);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..20 {
        for &who in &workers {
            if let Some(role) = sim::jobs::role_of(&s, who) { seen.insert(role); }
            assert!(sim::jobs::rotate_worker(&mut s, who));
        }
    }
    assert_eq!(seen, sim::jobs::Job::by_priority().into_iter().collect());
}

#[test]
fn rafter_returns_surplus_cargo_and_the_raft_before_retargeting() {
    use sim::agents::{Load, Task};
    use sim::buildings::Good;
    let (mut s, pond) = directive_rotation_sim(2);
    s.water.depth.as_mut_slice().fill(0.2);
    s.water.ice.as_mut_slice().fill(0.0);
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
    sim::pond_ai::step_pond(&mut s, pond);
    let who = s.colony.beavers[1].id;
    s.colony.beavers[0].resting = true;
    let dock = test_building(&mut s, BuildingKind::of("RaftLanding"), (22, 12));
    sim::ponds::step(&mut s);
    let cell = sim::raft_landing::docks(&s, s.buildings.building(dock).unwrap())[0];
    s.work.assign(dock, 0, who).unwrap();
    s.agents.assign(who, None);
    s.fleet.rafts.push(sim::raft_landing::Raft { id: 99, raft_landing: dock, cell, hauler: Some(who) });
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.cell = cell;
    ag.task = Task::Raft { raft: 99, from: dock, to: dock, good: Good::food(), leg: 6 };
    ag.load = Some(Load::new(Good::food(), 2.0, true));
    s.ponds.rotation_turns.insert(pond, 0);
    sim::agents::step(&mut s, STEP_DAYS);
    assert!(s.agents.get(who).unwrap().load.is_none());
    assert_eq!(s.buildings.stores.stock_of(dock, Good::food()), 2.0);
    assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Rafter")));
    assert_eq!(s.ponds.rotation_turns[&pond], 0);
    for _ in 0..3 {
        sim::agents::step(&mut s, STEP_DAYS);
        if s.ponds.rotation_turns[&pond] > 0 { break; }
    }
    assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Builder")));
    assert!(s.fleet.get(99).unwrap().hauler.is_none());
    assert_eq!(s.ponds.rotation_turns[&pond], 1);
}

#[test]
fn retarget_keeps_cargo_for_the_same_job_and_drops_it_when_the_job_changes() {
    use sim::agents::{Assignment, Load, Task};
    use sim::buildings::Good;
    let (mut s, pond) = directive_rotation_sim(2);
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
    sim::pond_ai::step_pond(&mut s, pond);
    let who = s.colony.beavers[1].id;
    let role = sim::jobs::Job::of("MudDigger");
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.assignment = Some(Assignment::Strata(role, sim::work::Area { min: (14, 12), max: (17, 14) }));
    ag.task = Task::Idle;
    ag.load = Some(Load::new(Good::of("Mud"), 2.0, true));
    let cell = ag.cell;
    s.ponds.rotation_turns.insert(pond, 3);
    assert!(sim::jobs::rotate_worker(&mut s, who));
    assert_eq!(sim::jobs::role_of(&s, who), Some(role));
    assert_eq!(s.agents.get(who).unwrap().load.unwrap().amount, 2.0);
    assert!(s.work.piles.items.is_empty());
    s.agents.by_id.get_mut(&who).unwrap().task = Task::Idle;
    s.ponds.rotation_turns.insert(pond, 2);
    assert!(sim::jobs::rotate_worker(&mut s, who));
    assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Feller")));
    assert!(s.agents.get(who).unwrap().load.is_none());
    let pile = s.work.piles.items.iter().find(|p| p.good == Good::of("Mud")).unwrap();
    assert_eq!((pile.cell, pile.amount, pile.booked), (cell, 2.0, true));
    assert_eq!(s.ponds.pile_pond(pile), pond);
}

#[test]
fn completed_work_waits_for_rest_then_retargets_after_reload() {
    use sim::agents::{Dest, Load, Task};
    use sim::buildings::Good;
    let (mut s, pond) = directive_rotation_sim(2);
    s.water.depth.as_mut_slice().fill(0.0);
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
    sim::pond_ai::step_pond(&mut s, pond);
    let who = s.colony.beavers[1].id;
    let station = test_building(&mut s, BuildingKind::of("HaulMound"), (22, 12));
    sim::ponds::step(&mut s);
    s.work.assign(station, 0, who).unwrap();
    s.agents.assign(who, None);
    s.colony.beavers[0].resting = true;
    s.colony.beavers[1].resting = true;
    let store = s.buildings.buildings.iter().find(|b| b.kind == BuildingKind::of("Stockpile") && sim::ponds::pond_of_building(&s, b.id) == pond).unwrap();
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.cell = (store.pos.0.saturating_sub(1), store.pos.1);
    ag.task = Task::Move { from: None, to: Dest::Store(store.id), good: Good::food(), haul: true };
    ag.load = Some(Load::new(Good::food(), 1.0, true));
    s.ponds.rotation_turns.insert(pond, 0);
    sim::agents::step(&mut s, STEP_DAYS);
    assert!(s.agents.get(who).unwrap().load.is_none());
    assert!(s.agents.get(who).unwrap().retarget);
    assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Hauler")));
    let path = std::env::temp_dir().join("beaver_pending_retarget.sav");
    save::save(&s, "retarget_test", &path).unwrap();
    let (_, mut restored) = save::load(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(restored.agents.get(who).unwrap().retarget);
    restored.colony.beavers.iter_mut().find(|b| b.id == who).unwrap().resting = false;
    sim::agents::step(&mut restored, STEP_DAYS);
    assert_eq!(sim::jobs::role_of(&restored, who), Some(sim::jobs::Job::of("Builder")));
    assert!(!restored.agents.get(who).unwrap().retarget);
    assert_eq!(restored.ponds.rotation_turns[&pond], 1);
}

#[test]
fn watch_progress_survives_saving_and_counts_only_time_at_the_lookout() {
    use sim::agents::Task;
    let (mut s, pond) = directive_rotation_sim(2);
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
    sim::pond_ai::step_pond(&mut s, pond);
    let who = s.colony.beavers[1].id;
    s.colony.beavers[0].resting = true;
    let station = test_building(&mut s, BuildingKind::of("Lookout"), (22, 12));
    sim::ponds::step(&mut s);
    s.work.assign(station, 0, who).unwrap();
    s.agents.assign(who, None);
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.cell = (14, 9);
    ag.task = Task::Watch { lookout: station };
    ag.watch_days = 0.25;
    sim::agents::step(&mut s, STEP_DAYS);
    assert_eq!(s.agents.get(who).unwrap().watch_days, 0.25);
    let path = std::env::temp_dir().join("beaver_watch_progress.sav");
    save::save(&s, "watch_test", &path).unwrap();
    let (_, mut restored) = save::load(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(restored.agents.get(who).unwrap().watch_days, 0.25);
    let ag = restored.agents.by_id.get_mut(&who).unwrap();
    ag.cell = (21, 12);
    ag.path = None;
    sim::agents::step(&mut restored, STEP_DAYS);
    assert!(restored.agents.get(who).unwrap().watch_days > 0.25);
    assert_eq!(sim::jobs::role_of(&restored, who), Some(sim::jobs::Job::of("Sentry")));
}

#[test]
fn strata_load_completion_retargets_before_delivery_for_every_directive() {
    use sim::agents::{Assignment, CollectTarget, Dest, Load, Task};
    for directive in std::iter::once(sim::PondDirective::None)
        .chain(sim::content::content().directives.iter().map(sim::PondDirective::from_config)) {
        for role in ["MudDigger", "Pebbler"].map(sim::jobs::Job::of) {
            let (mut s, pond) = directive_rotation_sim(2);
            s.water.depth.as_mut_slice().fill(0.0);
            s.water.ice.as_mut_slice().fill(0.0);
            sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
            sim::pond_ai::step_pond(&mut s, pond);
            sim::ponds::set_directive(&mut s, pond, directive).unwrap();
            s.ponds.rotation_turns.insert(pond, 0);
            let who = s.colony.beavers[1].id;
            s.colony.beavers[0].resting = true;
            let cell = (16, 16);
            let st = role.strata().unwrap();
            let i = cell.1 * s.world.size + cell.0;
            s.water.env.strata.active[st.material.idx()][i] = 0.2;
            s.water.env.groundwater.moisture[i] = 0.95;
            let full = sim::agents::load_cap(&s, who, st.good);
            let ag = s.agents.by_id.get_mut(&who).unwrap();
            ag.assignment = Some(Assignment::Strata(role, sim::work::Area { min: cell, max: cell }));
            ag.source = Some(CollectTarget::Strata(cell, role));
            ag.cell = (16, 15);
            ag.task = Task::Collect { target: CollectTarget::Strata(cell, role), progress: 0.5 };
            ag.load = Some(Load::new(st.good, full / 2.0, false));
            sim::agents::step(&mut s, STEP_DAYS);
            assert_eq!(sim::jobs::role_of(&s, who), Some(role));
            assert!(matches!(s.agents.get(who).unwrap().task, Task::Collect { .. }));
            s.agents.by_id.get_mut(&who).unwrap().load.as_mut().unwrap().amount = full - 0.001;
            sim::agents::step(&mut s, STEP_DAYS);
            let ag = s.agents.get(who).unwrap();
            if directive == sim::PondDirective::None {
                assert!(ag.load.is_some_and(|l| l.good == st.good && l.amount >= full - 0.001));
                assert!(matches!(ag.task, Task::Move { from: None, to: Dest::Store(_), .. }), "{directive:?} {role:?} {:?}", ag.task);
            } else {
                assert!(ag.load.is_none());
                assert!(sim::ponds::pond_piles(&s, pond, st.good) >= full - 0.001);
            }
            assert_eq!(sim::jobs::role_of(&s, who), Some(if directive == sim::PondDirective::None { role } else { sim::jobs::Job::of("Builder") }), "{directive:?} {role:?}");
            assert!(sim::agents::strata_harvest_limit(&s, cell, role) > 0.0);
        }
    }
}

#[test]
fn full_storage_releases_carried_goods_and_allows_retargeting() {
    use sim::agents::{Assignment, CollectTarget, Dest, Load, Task};
    use sim::buildings::Good;
    let (mut s, pond) = directive_rotation_sim(2);
    s.water.depth.as_mut_slice().fill(0.0);
    s.water.ice.as_mut_slice().fill(0.0);
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
    sim::pond_ai::step_pond(&mut s, pond);
    let who = s.colony.beavers[1].id;
    s.colony.beavers[0].resting = true;
    s.ponds.rotation_turns.insert(pond, 0);
    let mud = Good::of("Mud");
    let pile = s.buildings.buildings.iter().find(|b| b.kind == BuildingKind::of("Stockpile") && sim::ponds::pond_of_building(&s, b.id) == pond).unwrap().id;
    s.buildings.stores.put_at(pile, mud, 25.0).unwrap();
    let role = sim::jobs::Job::of("MudDigger");
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.assignment = Some(Assignment::Strata(role, sim::work::Area { min: (14, 12), max: (17, 14) }));
    ag.source = Some(CollectTarget::Strata((15, 13), role));
    ag.task = Task::Move { from: None, to: Dest::Store(pile), good: mud, haul: false };
    ag.cell = (15, 12);
    ag.load = Some(Load::new(mud, 2.0, false));
    sim::agents::step(&mut s, STEP_DAYS);
    assert!(s.agents.get(who).unwrap().load.is_none());
    assert_eq!(s.buildings.stores.stock_of(pile, mud), 25.0);
    let dropped = s.work.piles.items.iter().find(|p| p.good == mud).unwrap();
    assert_eq!(dropped.amount, 2.0);
    assert_eq!(s.ponds.pile_pond(dropped), pond);
    sim::agents::step(&mut s, STEP_DAYS);
    assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Builder")));
}

#[test]
fn rotation_preserves_unfinished_work_and_resumes_its_order_after_reload() {
    use sim::agents::{Assignment, Task, WorkKind};
    let (mut s, pond) = directive_rotation_sim(2);
    sim::ponds::set_directive(&mut s, pond, sim::PondDirective::Balanced).unwrap();
    sim::pond_ai::step_pond(&mut s, pond);
    let who = s.colony.beavers[0].id;
    let site = test_building(&mut s, BuildingKind::of("FoodCache"), (14, 13));
    s.buildings.buildings.iter_mut().find(|b| b.id == site).unwrap().status = sim::buildings::Status::Site;
    s.work.start_site(site, &[], 10.0).unwrap();
    sim::ponds::step(&mut s);
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.assignment = Some(Assignment::Build(Some(site)));
    ag.task = Task::Work { site, cell: None, kind: WorkKind::Build, progress: 0.0 };
    ag.cell = (13, 13);
    s.time_days += 3.0;
    sim::pond_ai::step_pond(&mut s, pond);
    sim::jobs::rotate_worker(&mut s, who);
    sim::agents::step(&mut s, STEP_DAYS);
    assert_eq!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Builder")));
    assert!(matches!(s.agents.get(who).unwrap().task, Task::Work { site: target, .. } if target == site));
    assert!(!s.work.place(site).unwrap().site.as_ref().unwrap().is_done());
    let tmp = std::env::temp_dir().join("beaver_target_rotation.sav");
    save::save(&s, "rotation_test", &tmp).unwrap();
    let (_, restored) = save::load(&tmp).unwrap();
    std::fs::remove_file(tmp).unwrap();
    assert_eq!(s.ponds.rotation_turns, restored.ponds.rotation_turns);
    assert_eq!(s.agents.get(who).unwrap().task, restored.agents.get(who).unwrap().task);
    s.work.add_labour(site, 10.0).unwrap();
    let time = s.time_days;
    for _ in 0..3 { sim::agents::step(&mut s, STEP_DAYS); }
    assert_eq!(s.time_days, time);
    assert_ne!(sim::jobs::role_of(&s, who), Some(sim::jobs::Job::of("Builder")));
}

#[test]
fn every_directive_places_one_instant_ground_stockpile_despite_pending_stores() {
    use sim::buildings::{Good, Status};
    for config in &sim::content::content().directives {
        let (mut s, pond) = directive_rotation_sim(2);
        let stockpile = BuildingKind::of("Stockpile");
        assert!(!config.buildings.iter().any(|rule| rule.building == stockpile));
        for (kind, at) in [("FoodCache", (14, 13)), ("StickPile", (22, 9)), ("PebbleHeap", (22, 13))] {
            let kind = BuildingKind::of(kind);
            let id = test_building(&mut s, kind, at);
            s.buildings.buildings.iter_mut().find(|b| b.id == id).unwrap().status = Status::Site;
            s.work.start_site(id, &kind.spec().cost, kind.spec().work).unwrap();
        }
        sim::ponds::step(&mut s);
        assert!(Good::all().all(|good| sim::ponds::pond_store_space(&s, pond, good) == 0.0));
        sim::pond_ai::step_pond(&mut s, pond);
        assert!(!s.buildings.buildings.iter().any(|b| b.kind == stockpile));
        assert!(s.colony.beavers.iter().all(|b| sim::jobs::role_of(&s, b.id).is_none()));
        sim::ponds::set_directive(&mut s, pond, sim::PondDirective::from_config(config)).unwrap();
        sim::pond_ai::step_pond(&mut s, pond);
        let pile = s.buildings.buildings.iter().find(|b| b.kind == stockpile).expect("instant starter storage");
        let id = pile.id;
        assert!(pile.is_complete());
        assert_eq!(sim::ponds::pond_of_building(&s, id), pond);
        assert_eq!(s.time_days, 130.0);
        assert!(s.work.place(id).unwrap().site.is_none());
        for good in Good::all() {
            assert!(sim::ponds::pond_store_space(&s, pond, good) > 0.0);
            s.buildings.stores.put_at(id, good, stockpile.spec().capacity).unwrap();
        }
        for _ in 0..3 { sim::pond_ai::step_pond(&mut s, pond); }
        assert_eq!(s.buildings.buildings.iter().filter(|b| b.kind == stockpile).count(), 1);
    }
}

#[test]
fn directives_place_usable_ground_storage_when_a_settled_pond_has_no_water_cells() {
    use sim::buildings::Good;
    for config in &sim::content::content().directives {
        let (mut s, pond) = directive_rotation_sim(2);
        s.water.depth.as_mut_slice().fill(0.0);
        s.water.ice.as_mut_slice().fill(0.0);
        s.buildings.buildings.iter_mut().find(|b| b.id == pond.dam().unwrap()).unwrap().dam.as_mut().unwrap().pond = None;
        sim::ponds::invalidate(&mut s);
        sim::ponds::step(&mut s);
        assert_eq!(sim::ponds::list(&s).iter().find(|p| p.id == pond).unwrap().water_cells, 0);
        assert!(sim::ponds::is_settled(&s, pond));
        sim::ponds::set_directive(&mut s, pond, sim::PondDirective::from_config(config)).unwrap();
        sim::pond_ai::step_pond(&mut s, pond);
        let piles: Vec<_> = s.buildings.buildings.iter().filter(|b| b.kind == BuildingKind::of("Stockpile")
            && sim::ponds::pond_of_building(&s, b.id) == pond).collect();
        assert_eq!(piles.len(), 1, "{}", config.name);
        let pile = piles[0];
        assert!(pile.is_complete());
        assert!(s.work.place(pile.id).unwrap().site.is_none());
        assert!(Good::all().all(|g| sim::ponds::pond_store_space(&s, pond, g) > 0.0));
        assert!(s.colony.beavers.iter().filter(|b| sim::ponds::pond_of_beaver(&s, b.id) == pond)
            .any(|b| sim::agents::can_reach_beside(&s, Some(b.id), s.agents.get(b.id).unwrap().cell, &pile.cells().collect::<Vec<_>>())));
        sim::pond_ai::step_pond(&mut s, pond);
        assert_eq!(s.buildings.buildings.iter().filter(|b| b.kind == BuildingKind::of("Stockpile")
            && sim::ponds::pond_of_building(&s, b.id) == pond).count(), 1);
    }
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
    let second = test_district(&mut s, 32, (28..=36).map(|y| (20, y)).collect());
    settle_second_pond(&mut s, second, (14, 31));
    assert!(sim::ponds::directives_unlocked(&s));
    s.buildings.stores.put_at(cache, Good::food(), 100.0).unwrap();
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
    let second = test_district(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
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
fn starter_storage_requests_normal_stores_before_it_is_full() {
    use sim::buildings::Good;
    for config in &sim::content::content().directives {
        let (mut s, pond) = directive_rotation_sim(2);
        let cells: Vec<_> = s.buildings.buildings.iter().filter_map(|b| b.dam.as_ref())
            .flat_map(|d| d.cells.iter().map(|c| (c.cell, c.target))).collect();
        s.water.raise_dam(&cells).unwrap();
        let pile = test_building(&mut s, BuildingKind::of("Stockpile"), (16, 13));
        sim::ponds::step(&mut s);
        assert_eq!(sim::ponds::pond_of_building(&s, pile), pond);
        sim::ponds::set_directive(&mut s, pond, sim::PondDirective::from_config(config)).unwrap();
        assert!(Good::all().all(|g| sim::ponds::pond_store_space(&s, pond, g) > 0.0));
        let choice = |s: &SimState| sim::pond_ai::construction_choice(s, pond).map(|c| c.0);
        assert_eq!(choice(&s), Some(BuildingKind::of("FoodCache")), "{}", config.name);
        test_building(&mut s, BuildingKind::of("FoodCache"), (14, 13));
        sim::ponds::step(&mut s);
        assert_eq!(choice(&s), Some(BuildingKind::of("StickPile")), "{}", config.name);
    }
}

#[test]
fn unfinished_construction_blocks_every_directive_building_type() {
    use sim::buildings::Status;
    for config in &sim::content::content().directives {
        for kind in ["Lodge", "Lookout", "FoodCache", "StickPile", "PebbleHeap"].map(BuildingKind::of) {
            let (mut s, pond) = directive_rotation_sim(2);
            sim::ponds::set_directive(&mut s, pond, sim::PondDirective::from_config(config)).unwrap();
            assert!(sim::pond_ai::construction_choice(&s, pond).is_none());
            let cells: Vec<_> = s.buildings.buildings.iter().filter_map(|b| b.dam.as_ref())
                .flat_map(|d| d.cells.iter().map(|c| (c.cell, c.target))).collect();
            s.water.raise_dam(&cells).unwrap();
            assert!(sim::pond_ai::construction_choice(&s, pond).is_some());
            let site = test_building(&mut s, kind, (14, 13));
            s.buildings.buildings.iter_mut().find(|b| b.id == site).unwrap().status = Status::Site;
            s.work.start_site(site, &kind.spec().cost, kind.spec().work).unwrap();
            sim::ponds::step(&mut s);
            assert_eq!(sim::ponds::pond_of_building(&s, site), pond);
            assert!(sim::pond_ai::construction_choice(&s, pond).is_none(), "{} {kind:?}", config.name);
            sim::pond_ai::step_pond(&mut s, pond);
            assert_eq!(s.buildings.buildings.iter().filter(|b| !b.is_complete()).count(), 1);
            assert!(s.buildings.buildings.iter().any(|b| b.kind == BuildingKind::of("Stockpile") && sim::ponds::pond_of_building(&s, b.id) == pond));
            s.buildings.buildings.iter_mut().find(|b| b.id == site).unwrap().status = Status::Complete;
            s.work.place_mut(site).unwrap().site = None;
            assert!(sim::pond_ai::construction_choice(&s, pond).is_some());
        }
    }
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
    let second = test_district(&mut s, 36, (27..=36).flat_map(|y| (8..=30).map(move |x| (x, y))).collect());
    let cells: Vec<_> = s.buildings.buildings.iter().filter_map(|b| b.dam.as_ref())
        .flat_map(|d| d.cells.iter().map(|c| (c.cell, c.target))).collect();
    s.water.raise_dam(&cells).unwrap();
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
fn haulers_fill_landings_only_when_requested() {
    use sim::buildings::{Good, Status};

    let mut s = small_valley_sim();
    s.resources.keep(|_| false);
    s.time_days = 130.0;
    let source = test_pond(&mut s, 10, (6..=14).map(|y| (20, y)).collect());
    let destination = test_district(&mut s, 30, (26..=34).map(|y| (20, y)).collect());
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
    assert!(sim::raft_landing::route_established(&s, a, b));
    settle_second_pond(&mut s, destination, (14, 29));
    s.apply(Command::SetPondDirective { pond: source, directive: sim::PondDirective::Balanced }).unwrap();
    assert!(s.work.fills.is_empty());
    s.work.balanced.clear();
    let hauler = s.work.place(mound).unwrap().slots[0].beaver.expect("leader should staff the haul mound");
    assert!(sim::stock::fill_move(&s, source, |_, _| true).is_none());
    assert_eq!(sim::stock::raft_balance_move(&s, a), None);
    s.work.fills.insert(a);
    assert!(sim::stock::fill_move(&s, source, |_, _| true).is_some());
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
    let second = test_district(&mut s, 32, (28..=36).map(|y| (20, y)).collect());
    settle_second_pond(&mut s, second, (14, 31));
    assert!(sim::ponds::directives_unlocked(&s));

    let workers: Vec<_> = s.colony.beavers.iter().filter(|b| b.can_work() && b.lodge == Some(home)).map(|b| b.id).collect();
    let old = Assignment::Area(sim::resources::ResourceKind::tree(), sim::work::Area { min: (13, 14), max: (19, 17) });
    s.apply(Command::Assign { who: workers.clone(), to: Some(old), queue: false }).unwrap();
    s.agents.by_id.get_mut(&workers[1]).unwrap().queue.push_back(Assignment::Build(None));
    s.agents.by_id.get_mut(&workers[2]).unwrap().load = Some(Load::new(Good::of("Sticks"), 1.0, true));
    let daily = sim::hud::pond_food_need_per_day(&s, pond);
    s.buildings.stores.put_at(cache, Good::food(), daily * 5.0).unwrap();
    assert!((sim::stock::totals(&s, Some(pond), Good::food()).usable / daily - 5.0).abs() < 1e-3);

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

#[test]
fn pending_facing_keeps_dam_repairs_available_and_preserves_upgrade_progress() {
    use sim::agents::{Assignment, Load, WorkKind};
    use sim::buildings::Good;
    let (mut s, pond) = directive_rotation_sim(2);
    let dam = pond.dam().unwrap();
    let cell = (20, 10);
    let target = sim::dams::dam(&s, dam).unwrap().cells[0].target;
    s.water.raise_dam(&[(cell, target)]).unwrap();
    *s.water.dam_integrity.get_mut(cell.0, cell.1).unwrap() = 0.1;
    let stock = test_building(&mut s, BuildingKind::of("Stockpile"), (16, 11));
    sim::ponds::step(&mut s);
    s.buildings.stores.put_at(stock, Good::of("Sticks"), 20.0).unwrap();
    sim::maintenance::order(&mut s, dam, sim::maintenance::Refit::Facing).unwrap();
    let upgrade = s.work.place(dam).unwrap().site.clone().unwrap();
    let mut ag = s.agents.get(s.colony.beavers[0].id).unwrap().clone();
    ag.assignment = Some(Assignment::Mend(Some(dam)));
    let orders = sim::work::orders(&s, dam, &ag, true);
    assert!(matches!(orders.as_slice(), [sim::work::Order::Carry { good, .. }] if *good == Good::of("Sticks")));
    assert_eq!(sim::work::wait_reason(&s, s.work.place(dam).unwrap(), true), None);
    assert_eq!(sim::work::wait_reason(&s, s.work.place(dam).unwrap(), false), Some(sim::jobs::Wait::Good(Good::of("Pebbles"))));
    ag.load = Some(Load::new(Good::of("Sticks"), sim::dams::sticks_per_step(), true));
    assert!(matches!(sim::work::orders(&s, dam, &ag, true).as_slice(), [sim::work::Order::Work { kind: WorkKind::Dam, .. }]));
    assert!(sim::work::apply_labour(&mut s, &mut ag, dam, Some(cell), WorkKind::Dam, 0.0, sim::dams::pack_labour(), sim::works::Spend::Upkeep, true));
    assert!(sim::dams::integrity(&s, cell) > 0.99);
    assert_eq!(s.maintenance.jobs.get(&dam), Some(&sim::maintenance::Refit::Facing));
    assert_eq!(s.work.place(dam).unwrap().site.as_ref(), Some(&upgrade));
    assert!(sim::work::orders(&s, dam, &ag, true).iter().any(|o| matches!(o, sim::work::Order::Supply(_))));
}

#[test]
fn pending_upgrade_keeps_building_repair_materials_separate() {
    use sim::buildings::Good;
    let mut s = small_valley_sim();
    let id = test_building(&mut s, BuildingKind::of("FoodCache"), (14, 13));
    s.buildings.buildings.iter_mut().find(|b| b.id == id).unwrap().condition = 0.5;
    sim::maintenance::order(&mut s, id, sim::maintenance::Refit::Facing).unwrap();
    s.work.deliver(id, Good::of("Pebbles"), 0.5).unwrap();
    let upgrade = s.work.place(id).unwrap().site.clone().unwrap();
    let spot = sim::supply::Spot::building(id);
    let needs = sim::supply::needs(&s, spot);
    assert!(needs.iter().any(|&(g, _)| g == Good::of("Sticks")));
    assert!(!needs.iter().any(|&(g, _)| g == Good::of("Pebbles")));
    for (good, amount) in needs { assert!(sim::supply::deposit_owned(&mut s, spot, good, amount, sim::ponds::PondId::NONE) > 0.0); }
    assert!(sim::maintenance::mend_ready(&s, id));
    assert!(sim::maintenance::mend(&mut s, id, 100.0));
    assert_eq!(s.buildings.building(id).unwrap().condition, 1.0);
    assert_eq!(s.work.place(id).unwrap().site.as_ref(), Some(&upgrade));
    assert_eq!(s.maintenance.jobs.get(&id), Some(&sim::maintenance::Refit::Facing));
    assert!(sim::supply::is_site(&s, spot));
    assert!(sim::supply::needs(&s, spot).iter().any(|&(g, _)| g == Good::of("Pebbles")));
}

#[test]
fn diagnostic_logs_include_names_timestamps_roles_travel_and_building_changes() {
    use sim::agents::{Assignment, Task};
    let mut s = small_valley_sim();
    let who = s.colony.beavers[0].id;
    s.colony.beavers[0].name = "Logtest".into();
    let building = test_building(&mut s, BuildingKind::of("FoodCache"), (14, 13));
    let dir = std::env::temp_dir().join(format!("beaver_trace_test_{}", std::process::id()));
    let mut log = sim::diagnostics::DiagnosticLog::open(&dir, &s).unwrap();
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.assignment = Some(Assignment::Mend(Some(building)));
    ag.task = Task::Move { from: None, to: sim::agents::Dest::Store(building), good: sim::buildings::Good::of("Sticks"), haul: false };
    ag.path = Some(sim::nav::Path { steps: vec![((13, 13), sim::nav::Gait::Walk)], cost: 1.0 });
    s.time_days += STEP_DAYS as f64;
    s.steps += 1;
    log.capture(&s).unwrap();
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.cell = (13, 13);
    ag.trail = vec![((13, 13), sim::nav::Gait::Walk)];
    ag.path = None;
    ag.task = Task::Idle;
    s.work.place_mut(building).unwrap().paused = true;
    sim::maintenance::order(&mut s, building, sim::maintenance::Refit::Facing).unwrap();
    s.time_days += STEP_DAYS as f64;
    s.steps += 1;
    log.capture(&s).unwrap();
    log.capture(&s).unwrap();
    log.finish(&s).unwrap();
    drop(log);
    let path = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    let rows: Vec<serde_json::Value> = std::fs::read_to_string(path).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert!(rows.iter().all(|r| r["timestamp_unix_ms"].as_u64().is_some() && r["game_day"].as_f64().is_some()));
    assert!(rows.windows(2).all(|r| r[0]["sequence"].as_u64().unwrap() < r[1]["sequence"].as_u64().unwrap()));
    assert!(rows.iter().any(|r| r["event"] == "trip_started" && r["data"]["name"] == "Logtest"));
    assert!(rows.iter().any(|r| r["event"] == "trip_ended" && r["data"]["arrived"] == true));
    assert_eq!(rows.iter().filter(|r| r["event"] == "travel").count(), 1);
    assert!(rows.iter().any(|r| r["data"]["state"]["role"] == "Mender" && r["data"]["state"]["name"] == "Logtest"));
    assert!(rows.iter().any(|r| r["data"]["entity"] == "building" && r["data"]["state"]["refit"] == "Facing" && r["data"]["state"]["paused"] == true));
    assert_eq!(rows.last().unwrap()["event"], "session_ended");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn simulation_thread_logs_commands_while_paused_and_flushes_on_shutdown() {
    let s = small_valley_sim();
    let dir = std::env::temp_dir().join(format!("beaver_thread_trace_test_{}", std::process::id()));
    let worker = SimThread::spawn_logged(s, &dir).unwrap();
    worker.command(1, Command::SetAutoAssign { pond: sim::ponds::PondId::NONE, on: true }).unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        if worker.poll().is_some_and(|s| s.acknowledged == 1) { break; }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(worker);
    let path = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    let rows: Vec<serde_json::Value> = std::fs::read_to_string(path).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert!(rows.iter().any(|r| r["event"] == "command" && r["data"]["command"].get("SetAutoAssign").is_some()));
    assert_eq!(rows.last().unwrap()["event"], "session_ended");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pending_facing_keeps_excavation_desilting_available() {
    let mut s = small_valley_sim();
    s.time_days = 130.0;
    s.resources.keep(|_| false);
    s.water.ice.as_mut_slice().fill(0.0);
    test_building(&mut s, BuildingKind::of("Stockpile"), (31, 30));
    let id = sim::canals::place_area(&mut s, BuildingKind::of("Pond"), sim::work::Area { min: (25, 12), max: (29, 16) }).unwrap();
    let cells: Vec<_> = {
        let canal = sim::canals::canal_mut(&mut s, id).unwrap();
        for c in &mut canal.cells { c.done = true; }
        canal.cells.iter().map(|c| (c.cell, c.target)).collect()
    };
    for &(cell, target) in &cells { *s.height.get_mut(cell.0, cell.1).unwrap() = target; }
    let (cell, target) = cells[0];
    *s.height.get_mut(cell.0, cell.1).unwrap() = target + 0.5;
    sim::maintenance::order(&mut s, id, sim::maintenance::Refit::Facing).unwrap();
    let ag = s.agents.get(s.colony.beavers[0].id).unwrap();
    assert!(sim::canals::has_work_for(&s, id, true));
    assert!(sim::work::orders(&s, id, ag, true).iter().any(|o| matches!(o, sim::work::Order::Work { kind: sim::agents::WorkKind::Dig, .. })));
    assert_eq!(sim::work::wait_reason(&s, s.work.place(id).unwrap(), true), None);
    assert_eq!(s.maintenance.jobs.get(&id), Some(&sim::maintenance::Refit::Facing));
}

#[test]
fn breeding_does_not_require_stored_food() {
    let mut s = small_valley_sim();
    let home = test_building(&mut s, BuildingKind::home(), (14, 9));
    s.colony.time_days = sim::colony::MATING_FROM_DAY + 1.0;
    for b in &mut s.colony.beavers { b.lodge = Some(home); b.pregnancy = None; b.health = 1.0; b.needs.food = 1.0; }
    let mother = s.colony.beavers.iter().find(|b| b.sex == sim::colony::Sex::Female && b.stage == sim::colony::Stage::Adult).unwrap().id;
    assert_eq!(s.buildings.stores.amount(sim::buildings::Good::food()), 0.0);
    assert!(s.beaver_conception(mother).unwrap().is_ok());
    for _ in 0..58 {
        for b in &mut s.colony.beavers { b.health = 1.0; b.needs.food = 1.0; b.needs.warmth = 1.0; }
        s.colony.step_with_stores(0.5, &s.water.depth, &mut s.buildings, &s.water.depth, &mut s.work.piles, &s.ponds, &Default::default(), &Default::default()).unwrap();
        if s.colony.beaver(mother).unwrap().pregnancy.is_some() { break; }
    }
    let due = s.colony.beaver(mother).unwrap().pregnancy.as_ref().expect("fed pair with empty stores should conceive").due_day;
    let before = s.colony.stats.births;
    s.colony.time_days = due;
    s.colony.step_with_stores(0.01, &s.water.depth, &mut s.buildings, &s.water.depth, &mut s.work.piles, &s.ponds, &Default::default(), &Default::default()).unwrap();
    assert!(s.colony.stats.births >= before + 2);
}

#[test]
fn newcomer_offers_share_one_limit_and_remain_pending() {
    use sim::society::Answer;
    let mut s = small_valley_sim();
    let home = test_building(&mut s, BuildingKind::home(), (14, 9));
    for b in &mut s.colony.beavers { b.lodge = Some(home); }
    assert!(s.society.newcomers(1.0, &s.colony, &s.buildings.buildings).is_err());
    let first = test_building(&mut s, BuildingKind::home(), (14, 18));
    let second = test_building(&mut s, BuildingKind::home(), (14, 28));
    s.colony.immigration_by_year.insert(0, 99);
    assert_eq!(s.buildings.stores.amount(sim::buildings::Good::food()), 0.0);
    assert_eq!(s.society.newcomers(1.0, &s.colony, &s.buildings.buildings), Ok(2));
    let a = s.society.raise(s.seed, &s.resources.flora, &mut s.colony, &s.buildings.buildings, true, 1.0).unwrap();
    let b = s.society.raise(s.seed, &s.resources.flora, &mut s.colony, &s.buildings.buildings, true, 2.0).unwrap();
    s.society.answer(a, Answer::TurnAway, &mut s.colony, &s.buildings.buildings, None).unwrap();
    assert!(s.society.raise(s.seed, &s.resources.flora, &mut s.colony, &s.buildings.buildings, true, 3.0).is_err());
    s.society.step(s.seed, &s.resources.flora, 100.0, 200.0, &mut s.colony, &s.buildings.buildings);
    assert!(s.society.get(b).is_some());
    let tmp = std::env::temp_dir().join("beaver_pending_newcomer.sav");
    save::save(&s, "pending", &tmp).unwrap();
    s = save::load(&tmp).unwrap().1;
    std::fs::remove_file(tmp).unwrap();
    assert!(s.society.get(b).is_some());
    assert!(s.society.newcomers(201.0, &s.colony, &s.buildings.buildings).is_err());
    let removed: Vec<_> = s.buildings.buildings.iter().filter(|l| l.id == first || l.id == second).cloned().collect();
    s.buildings.buildings.retain(|l| l.id != first && l.id != second);
    assert!(s.society.answer(b, Answer::Accept, &mut s.colony, &s.buildings.buildings, None).is_err());
    assert!(s.society.get(b).is_some());
    s.buildings.buildings.extend(removed);
    s.society.answer(b, Answer::Accept, &mut s.colony, &s.buildings.buildings, None).unwrap();
    assert!(s.society.get(b).is_none());
    assert_eq!(s.society.newcomers(sim::calendar::YEAR_DAYS + 1.0, &s.colony, &s.buildings.buildings), Ok(2));
}

#[test]
fn newcomer_offers_stop_when_the_existing_housing_warning_is_active() {
    let mut s = small_valley_sim();
    let home = test_building(&mut s, BuildingKind::home(), (14, 9));
    for b in &mut s.colony.beavers { b.lodge = Some(home); }
    let child = s.colony.beavers.iter_mut().find(|b| b.mother.is_some()).unwrap();
    child.age_days = (sim::colony::LEAVE_HOME_AGE_YEARS - 0.1) * sim::calendar::YEAR_DAYS as f32;
    assert!(!s.colony.housing_waiters(&s.buildings.buildings).is_empty());
    assert!(s.society.raise(s.seed, &s.resources.flora, &mut s.colony, &s.buildings.buildings, true, 1.0).is_err());
    assert!(s.society.pending().is_empty());
}

#[test]
fn seedbed_range_is_an_eighty_cell_circle() {
    let mut s = small_valley_sim();
    let home = test_building(&mut s, BuildingKind::of("Seedbed"), (5, 5));
    let b = s.buildings.building(home).unwrap();
    let (w, h) = b.kind.spec().footprint;
    let (x, y) = (b.pos.0 + w / 2, b.pos.1 + h / 2);
    assert!(sim::fields::in_seedbed_range(&s, home, (x + 80, y)));
    assert!(sim::fields::in_seedbed_range(&s, home, (x + 48, y + 64)));
    assert!(!sim::fields::in_seedbed_range(&s, home, (x + 81, y)));
    assert!(!sim::fields::in_seedbed_range(&s, home, (x + 60, y + 60)));
}

#[test]
fn manual_and_automatic_felling_both_require_storage_room() {
    use sim::agents::{Assignment, CollectTarget, Gather, Task};
    let mut s = small_valley_sim();
    s.time_days = 130.0;
    s.resources.keep(|_| false);
    s.water.depth.as_mut_slice().fill(0.0);
    let home = test_building(&mut s, BuildingKind::home(), (14, 9));
    let stock = test_building(&mut s, BuildingKind::of("Stockpile"), (16, 11));
    for b in &mut s.colony.beavers { b.lodge = Some(home); }
    sim::agents::place_beavers(&mut s);
    sim::ponds::step(&mut s);
    let who = s.colony.beavers[0].id;
    let kind = sim::resources::ResourceKind::tree();
    let target = s.resources.add(kind, (15, 13), 10.0);
    let good = sim::buildings::Good::of("Sticks");
    let space = s.buildings.store_space(stock, good);
    s.buildings.stores.put_at(stock, good, space).unwrap();
    let orders = [Assignment::Resource(target, kind), Assignment::Area(kind, sim::work::Area { min: (14, 12), max: (17, 14) })];
    for order in orders {
        let gather = Gather::resolve(&s, Some(who), order).unwrap();
        assert_eq!(gather.pick(&s, (15, 12), None), None);
        assert!(!gather.open_target(&s, CollectTarget::Resource(target), who));
        let ag = s.agents.by_id.get_mut(&who).unwrap();
        ag.assignment = Some(order); ag.cell = (15, 12); ag.task = Task::Collect { target: CollectTarget::Resource(target), progress: 0.0 };
        let before = s.resources.get(target).unwrap().amount;
        sim::agents::step(&mut s, STEP_DAYS);
        assert_eq!(s.resources.get(target).unwrap().amount, before);
    }
    s.buildings.stores.take_from(stock, good, 1.0);
    for order in orders {
        assert_eq!(Gather::resolve(&s, Some(who), order).unwrap().pick(&s, (15, 12), None), Some(CollectTarget::Resource(target)));
    }
}

#[test]
fn failed_gathering_retargets_without_globally_blocking_the_resource() {
    use sim::agents::{Assignment, CollectTarget, Gather, Task};
    let mut s = small_valley_sim();
    s.time_days = 130.0;
    s.resources.keep(|_| false);
    s.water.depth.as_mut_slice().fill(0.0);
    s.water.ice.as_mut_slice().fill(0.0);
    let home = test_building(&mut s, BuildingKind::home(), (14, 9));
    test_building(&mut s, BuildingKind::of("Stockpile"), (16, 11));
    for b in &mut s.colony.beavers { b.lodge = Some(home); }
    sim::agents::place_beavers(&mut s);
    sim::ponds::step(&mut s);
    let who = s.colony.beavers[0].id;
    let other = s.colony.beavers[1].id;
    s.colony.beavers[1].resting = true;
    let kind = sim::resources::ResourceKind::food_plant(false);
    let blocked = s.resources.add(kind, (25, 13), 4.0);
    let alternative = s.resources.add(kind, (15, 13), 4.0);
    let assignment = Assignment::Area(kind, sim::work::Area { min: (14, 12), max: (26, 14) });
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.assignment = Some(assignment); ag.cell = (15, 12); ag.task = Task::Collect { target: CollectTarget::Resource(blocked), progress: 0.0 }; ag.source = Some(CollectTarget::Resource(blocked));
    let mut nav = sim::nav::NavGrid::new(s.world.size, s.world.size);
    nav.rebuild(&s);
    s.nav = nav;
    for y in 0..s.world.size { s.nav.set((20, y), sim::nav::Surface::Solid); }
    sim::agents::step(&mut s, STEP_DAYS);
    assert!(matches!(s.agents.get(who).unwrap().task, Task::Collect { target: CollectTarget::Resource(id), .. } if id == alternative));
    assert_eq!(s.agents.get(who).unwrap().excluded_target, None);
    assert_eq!(Gather::resolve(&s, Some(other), assignment).unwrap().pick(&s, (25, 12), None), Some(CollectTarget::Resource(blocked)));
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.excluded_target = Some((25, 13)); ag.retarget = true;
    let tmp = std::env::temp_dir().join("beaver_retarget_exclusion.sav");
    save::save(&s, "blocked", &tmp).unwrap();
    let restored = save::load(&tmp).unwrap().1;
    std::fs::remove_file(tmp).unwrap();
    assert_eq!(restored.agents.get(who).unwrap().excluded_target, Some((25, 13)));
}

#[test]
fn provision_order_follows_physical_food_until_the_border_moves() {
    let mut s = small_valley_sim();
    let pid = test_pond(&mut s, 10, (6..=14).map(|y| (20, y)).collect());
    let source = test_building(&mut s, BuildingKind::of("Stockpile"), (5, 8));
    let dest = test_building(&mut s, BuildingKind::of("Stockpile"), (5, 30));
    test_building(&mut s, BuildingKind::home(), (9, 30));
    sim::ponds::step(&mut s);
    let food = sim::buildings::Good::food();
    s.buildings.stores.put_at(source, food, 15.0).unwrap();
    s.apply(Command::PreparePond { store: dest, on: true }).unwrap();
    assert_eq!(sim::stock::transferable(&s, source, dest, food), 10.0);
    assert_eq!(sim::stock::fill_move(&s, pid, |_, _| true), Some((source, dest, food)));
    let area = sim::work::Area { min: (0, 25), max: (18, 38) };
    assert_eq!(sim::ponds::district_food(&s, area), 0.0);
    s.buildings.stores.put_at(dest, food, 20.0).unwrap();
    assert!(sim::stock::fill_move(&s, pid, |_, _| true).is_none());
    let path = std::env::temp_dir().join("beaver_provision_order.sav");
    save::save(&s, "pending", &path).unwrap();
    let mut s = save::load(&path).unwrap().1;
    std::fs::remove_file(path).unwrap();
    assert!(s.ponds.provisions.contains(&dest));
    assert_eq!(sim::ponds::district_food(&s, area), 20.0);
    s.apply(Command::DrawDistrict { pond: None, area }).unwrap();
    assert!(!s.ponds.provisions.contains(&dest));
    assert_ne!(sim::ponds::pond_of_building(&s, dest), pid);
    assert_eq!(s.buildings.stores.stock_of(dest, food), 20.0);
    assert_eq!(s.buildings.stores.stock_of(source, food), 15.0);
}

#[test]
fn wet_cut_preserves_its_materials_and_waits_for_room() {
    let mut s = small_valley_sim();
    let area = sim::work::Area { min: (19, 14), max: (21, 16) };
    let kind = BuildingKind::of("Reshape");
    let plan = sim::canals::plan_area(&s, kind, area).unwrap();
    let quote = plan.materials(&s);
    let id = sim::canals::place_area(&mut s, kind, area).unwrap();
    let c = area.min;
    let before = s.height.get(c.0, c.1).copied();
    assert!(sim::canals::dig(&mut s, id, c).is_err());
    assert_eq!(before, s.height.get(c.0, c.1).copied());
    for x in [3, 7, 11] { test_building(&mut s, BuildingKind::of("Stockpile"), (x, 10)); }
    s.water.depth.as_mut_slice().chunks_mut(40).skip(13).take(5).for_each(|row| row[18..23].fill(1.0));
    for x in plan.cells {
        for _ in 0..4 { sim::canals::dig(&mut s, id, x.cell).unwrap(); }
    }
    s.work.piles.spoil(5000.0);
    for (key, amount) in [("Mud", quote.mud), ("Pebbles", quote.pebbles)] {
        let actual = s.work.piles.items.iter().filter(|p| p.good.key() == key).map(|p| p.amount).sum::<f32>();
        assert!((amount - actual).abs() < 0.01, "{key} {amount} vs {actual}");
    }
}
