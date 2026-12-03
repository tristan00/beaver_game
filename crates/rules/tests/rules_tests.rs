use rules::buildings::BuildingKind;
use rules::gates::GateSetting;
use rules::worldgen::{from_heights, RealMap};
use rules::{Command, SimState};

fn mini_state() -> SimState {
    let n = 32usize;
    let mut z = vec![0.0f32; n * n];
    for y in 0..n {
        let slope = (n - 1 - y) as f32 * 0.015;
        for x in 0..n {
            let bank = if (14..=17).contains(&x) { 0.0 } else { 1.5 };
            z[y * n + x] = 3.0 + slope + bank;
        }
    }
    let map = RealMap {
        cell_m: 1.0,
        inflows: &[(15, 0, 1.5)],
        cover: None,
        flora: "default",
        climate: env::ClimateProfile::boreal_continental(),
        sea_level_m: 410.0,
    };
    let world = from_heights(7, n, z, &map).unwrap();
    let mut s = SimState::from_world_with_flora(7, world, "default");
    s.fog.reveal_all();
    s.colony.spawn_founders(&[(13, 16), (13, 17)]);
    rules::agents::place_beavers(&mut s);
    s
}

#[test]
fn rules_commands_work_independently_of_agents() {
    let mut s = mini_state();
    assert_eq!(s.buildings.buildings.len(), 0);
    s.apply(Command::PlaceSite {
        kind: BuildingKind::home(),
        pos: (12, 16),
    })
    .unwrap();
    assert_eq!(s.buildings.buildings.len(), 1);
    let lodge_id = s.buildings.buildings[0].id;

    let dam_cells = vec![(13, 10), (14, 10), (15, 10), (16, 10), (17, 10), (18, 10)];
    s.apply(Command::PlaceLine {
        kind: BuildingKind::dam(),
        cells: dam_cells,
    })
    .unwrap();
    assert_eq!(s.buildings.buildings.len(), 2);
    let dam_id = s.buildings.buildings[1].id;
    let _ = GateSetting::Open;

    s.apply(Command::CancelSite { building: lodge_id }).unwrap();
    assert_eq!(s.buildings.buildings.len(), 1);
    assert_eq!(s.buildings.buildings[0].id, dam_id);
}

#[test]
fn stockpile_is_player_placed_free_instant_and_walkable() {
    let mut s = mini_state();
    assert!(s.buildings.buildings.is_empty());
    s.resources.keep(|_| false);
    let kind = BuildingKind::all().find(|k| k.row().exposed).unwrap();
    assert!(!rules::agents::worth_fetching(&s, rules::ponds::PondId::NONE, rules::buildings::Good::food()));
    let id = s.place_site(kind, (5, 5)).unwrap();
    assert!(s.buildings.building(id).unwrap().is_complete());
    assert!(s.work.place(id).unwrap().site.is_none());
    assert!(kind.spec().cost.is_empty());
    assert!(!s.buildings.building(id).unwrap().water_bound);
    assert!(rules::agents::worth_fetching(&s, rules::ponds::PondId::NONE, rules::buildings::Good::food()));
    rules::agents::place_beavers(&mut s);
    assert_eq!(s.nav.surface_at((6, 6)), Some(rules::nav::Surface::Land));
    for g in rules::buildings::Good::all() {
        assert_eq!(s.buildings.store_space(id, g), 25.0);
    }
    assert!(s.place_site(kind, (14, 20)).is_err());
    assert!(s.place_site(kind, (5, 5)).is_err());
}

#[test]
fn storage_decay_is_proportional_and_matches_hover_rates() {
    use rules::buildings::{Building, BuildingId, Good, Status};
    let mut s = mini_state();
    s.resources.keep(|_| false);
    s.resources.boulders.clear();
    s.colony.beavers.clear();
    s.time_days = 120.0;
    s.colony.time_days = 120.0;
    let kind = BuildingKind::all().find(|k| k.row().exposed).unwrap();
    let small = s.place_site(kind, (5, 5)).unwrap();
    let large = s.place_site(kind, (9, 5)).unwrap();
    let mut covered = Vec::new();
    for good in [Good::food(), Good::of("Sticks")] {
        let id = BuildingId(s.buildings.fresh_id());
        s.buildings.buildings.push(Building::new(id, BuildingKind::store_for(good).unwrap(), (14, 20), Status::Complete));
        s.buildings.stores.put_at(small, good, 10.0).unwrap();
        s.buildings.stores.put_at(large, good, 20.0).unwrap();
        s.buildings.stores.put_at(id, good, 10.0).unwrap();
        covered.push((good, id));
        let exposed = rules::stock::decay_rate(good, true, false);
        let protected = rules::stock::decay_rate(good, false, false);
        assert!(exposed > protected);
        assert!((rules::hud::stored_decay(&s, None, good) - (30.0 * exposed + 10.0 * protected) / 40.0).abs() < 0.00001);
        assert_eq!(rules::stock::decay_rate(good, true, true), 0.0);
    }
    s.step_before_agents(0.1).unwrap();
    for (good, id) in covered {
        let fraction = s.buildings.stores.stock_of(small, good) / 10.0;
        assert!((fraction - s.buildings.stores.stock_of(large, good) / 20.0).abs() < 0.00001);
        assert!((fraction - (-rules::stock::decay_rate(good, true, false) * 0.1).exp()).abs() < 0.00001);
        let protected = 10.0 * (-rules::stock::decay_rate(good, false, false) * 0.1).exp();
        assert!((s.buildings.stores.stock_of(id, good) - protected).abs() < 0.00001);
    }
}

#[test]
fn stockpile_contents_decay_and_demolition_preserves_remaining_goods() {
    use rules::buildings::{Building, BuildingId, Good, Status};
    let mut s = mini_state();
    s.resources.keep(|_| false);
    for b in &mut s.colony.beavers { b.needs.food = 1.0; }
    s.time_days = 120.0;
    s.colony.time_days = 120.0;
    let kind = BuildingKind::all().find(|k| k.row().exposed).unwrap();
    let id = s.place_site(kind, (5, 5)).unwrap();
    let protected = BuildingId(s.buildings.fresh_id());
    s.buildings.buildings.push(Building::new(protected, BuildingKind::store_for(Good::food()).unwrap(), (14, 20), Status::Complete));
    for good in Good::all() { s.buildings.stores.put_at(id, good, 20.0).unwrap(); }
    s.buildings.stores.put_at(protected, Good::food(), 20.0).unwrap();
    s.step_before_agents(0.1).unwrap();
    let food = s.buildings.stores.stock_of(id, Good::food());
    assert!(food < s.buildings.stores.stock_of(protected, Good::food()));
    for g in Good::all() {
        let amount = s.buildings.stores.stock_of(id, g);
        if g.row().exposed_decay > 0.0 { assert!(amount < 20.0); } else { assert_eq!(amount, 20.0); }
    }
    s.cancel_site(id).unwrap();
    assert_eq!(s.buildings.stores.stock_of(id, Good::food()), 0.0);
    let remaining: f32 = s.work.piles.items.iter().filter(|p| p.good == Good::food()).map(|p| p.amount).sum();
    assert!((remaining - food).abs() < 0.001);
}
