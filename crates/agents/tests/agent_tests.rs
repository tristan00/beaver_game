use rules::worldgen::{from_heights, RealMap};
use rules::{SimState, STEP_DAYS};

fn mini_state() -> SimState {
    let n = 32usize;
    let mut z = vec![0.0f32; n * n];
    for y in 0..n {
        let slope = (n - 1 - y) as f32 * 0.015;
        for x in 0..n {
            let bank = if (13..=16).contains(&x) { 0.0 } else { 1.2 };
            z[y * n + x] = 3.0 + slope + bank;
        }
    }
    let map = RealMap {
        cell_m: 1.0,
        inflows: &[(15, 0, 1.5)],
        cover: None,
        flora: "default",
        climate: env::ClimateProfile::boreal_continental(),
        sea_level_m: 380.0,
    };
    let world = from_heights(11, n, z, &map).unwrap();
    let mut s = SimState::from_world_with_flora(11, world, "default");
    s.fog.reveal_all();
    s.colony.spawn_founders(&[(12, 16), (12, 17), (18, 16), (18, 17)]);
    rules::agents::place_beavers(&mut s);
    s
}

#[test]
fn agents_ai_steps_beavers_wildlife_and_predators() {
    let mut s = mini_state();
    assert!(agents::predators::summon(&mut s));
    assert_eq!(s.predators.wolves.len(), 1);

    for _ in 0..16 {
        let new_day = s.step_before_agents(STEP_DAYS).unwrap();
        agents::step(&mut s, STEP_DAYS, new_day);
        s.step_after_agents(STEP_DAYS, new_day);
    }

    assert!(!s.colony.beavers.is_empty());
    assert_eq!(s.steps, 16);
}

#[test]
fn stockpile_receives_carried_resources_instead_of_loose_drops() {
    use rules::agents::{Dest, Load, Task, NO_STORE};
    let mut s = mini_state();
    s.resources.keep(|_| false);
    let kind = rules::buildings::BuildingKind::all().find(|k| k.row().exposed).unwrap();
    let store = s.place_site(kind, (8, 14)).unwrap();
    rules::agents::place_beavers(&mut s);
    let good = rules::buildings::Good::food();
    let who = s.colony.beavers[0].id;
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.load = Some(Load::new(good, 4.0, false));
    ag.task = Task::Move { from: None, to: Dest::Store(NO_STORE), good, haul: false };
    for _ in 0..80 { agents::beavers::step(&mut s, STEP_DAYS); }
    assert_eq!(s.buildings.stores.stock_of(store, good), 4.0);
    assert!(s.work.piles.items.is_empty());
    s.buildings.stores.put_at(store, good, 76.0).unwrap();
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.load = Some(Load::new(good, 4.0, false));
    ag.task = Task::Move { from: None, to: Dest::Store(store), good, haul: false };
    for _ in 0..20 { agents::beavers::step(&mut s, STEP_DAYS); }
    assert_eq!(s.agents.get(who).unwrap().load.unwrap().amount, 4.0);
    assert!(s.work.piles.items.is_empty());
    let overflow = s.place_site(kind, (5, 14)).unwrap();
    for _ in 0..80 { agents::beavers::step(&mut s, STEP_DAYS); }
    assert_eq!(s.buildings.stores.stock_of(overflow, good), 4.0);
}

#[test]
fn wildlife_eats_exposed_stock_and_books_the_loss() {
    use rules::wildlife::{Animal, Doing, Food, Kind};
    let mut s = mini_state();
    s.resources.keep(|_| false);
    let kind = rules::buildings::BuildingKind::all().find(|k| k.row().exposed).unwrap();
    let store = s.place_site(kind, (5, 5)).unwrap();
    let good = rules::buildings::Good::food();
    s.buildings.stores.put_at(store, good, 8.0).unwrap();
    rules::agents::place_beavers(&mut s);
    s.wildlife.animals.clear();
    s.wildlife.animals.push(Animal { id: 1, kind: Kind::Deer, pos: (6.5, 6.5), heading: 0.0, pace: 0.0, doing: Doing::Feed { food: Food::Stockpile(store), until: 1.0 }, leave_by: 10.0, path: Vec::new(), next_look: 1.0, track: Default::default() });
    agents::wildlife::step(&mut s, 0.1, false);
    let eaten = 8.0 - s.buildings.stores.stock_of(store, good);
    assert!(eaten > 0.0);
    assert!((s.wildlife.eaten - eaten).abs() < 0.001);
    assert!((s.buildings.stores.consumed_total[good] - eaten).abs() < 0.001);
}

#[test]
fn protected_storage_takes_priority_over_a_closer_stockpile() {
    use rules::agents::{Dest, Load, Task, NO_STORE};
    use rules::buildings::{Building, BuildingId, BuildingKind, Good, Status};
    let mut s = mini_state();
    s.resources.keep(|_| false);
    let stockpile = s.place_site(BuildingKind::of("Stockpile"), (8, 14)).unwrap();
    let protected = BuildingId(s.buildings.fresh_id());
    let good = Good::food();
    s.buildings.buildings.push(Building::new(protected, BuildingKind::store_for(good).unwrap(), (18, 14), Status::Complete));
    rules::agents::place_beavers(&mut s);
    let ag = s.agents.by_id.get_mut(&s.colony.beavers[0].id).unwrap();
    ag.load = Some(Load::new(good, 4.0, false));
    ag.task = Task::Move { from: None, to: Dest::Store(NO_STORE), good, haul: false };
    for _ in 0..100 { agents::beavers::step(&mut s, STEP_DAYS); }
    assert_eq!(s.buildings.stores.stock_of(protected, good), 4.0);
    assert_eq!(s.buildings.stores.stock_of(stockpile, good), 0.0);
}

#[test]
fn builders_fetch_supplies_from_a_stockpile() {
    use rules::agents::Assignment;
    use rules::buildings::{BuildingKind, Good};
    let mut s = mini_state();
    s.resources.keep(|_| false);
    let stockpile = s.place_site(BuildingKind::of("Stockpile"), (8, 14)).unwrap();
    for good in Good::all() { s.buildings.stores.put_at(stockpile, good, 40.0).unwrap(); }
    let lodge = s.place_site(BuildingKind::home(), (12, 20)).unwrap();
    let who = s.colony.beavers.iter().filter(|b| b.can_work()).map(|b| b.id).collect();
    s.apply(rules::Command::Assign { who, to: Some(Assignment::Build(Some(lodge))), queue: false }).unwrap();
    for _ in 0..480 {
        s.time_days += STEP_DAYS as f64;
        agents::beavers::step(&mut s, STEP_DAYS);
        if s.buildings.building(lodge).unwrap().is_complete() { break; }
    }
    assert!(s.buildings.building(lodge).unwrap().is_complete(), "site: {:?}; agents: {:?}", s.work.place(lodge), s.agents.by_id.values().map(|a| (&a.task, a.cell)).collect::<Vec<_>>());
    for &(g, cost) in &BuildingKind::home().spec().cost {
        assert!((s.buildings.stores.stock_of(stockpile, g) - (40.0 - cost)).abs() < 0.001);
    }
}
