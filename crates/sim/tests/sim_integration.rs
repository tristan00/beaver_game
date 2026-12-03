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

    let tmp = std::env::temp_dir().join("beaver_sim_roundtrip_test.sav");
    save::save(&s, "test_valley", &tmp).unwrap();
    let (hdr, loaded) = save::load(&tmp).unwrap();
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(hdr.map, "test_valley");
    assert_eq!(loaded.colony.beavers.len(), s.colony.beavers.len());
    assert!((loaded.world.sea_level_m - 345.0).abs() < 1e-4);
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
