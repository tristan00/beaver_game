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
fn stores_receive_cargo_and_full_stores_leave_recoverable_piles() {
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
    s.buildings.stores.put_at(store, good, kind.spec().capacity - 4.0).unwrap();
    let ag = s.agents.by_id.get_mut(&who).unwrap();
    ag.load = Some(Load::new(good, 4.0, false));
    ag.task = Task::Move { from: None, to: Dest::Store(store), good, haul: false };
    for _ in 0..20 { agents::beavers::step(&mut s, STEP_DAYS); }
    assert!(s.agents.get(who).unwrap().load.is_none());
    assert_eq!(s.buildings.stores.stock_of(store, good), kind.spec().capacity);
    assert_eq!(s.work.piles.items.iter().filter(|p| p.good == good).map(|p| p.amount).sum::<f32>(), 4.0);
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
    s.wildlife.animals.push(Animal { id: 1, kind: Kind::WhiteTailedDeer, pos: (6.5, 6.5), heading: 0.0, pace: 0.0, doing: Doing::Feed { food: Food::Stockpile(store), until: 1.0 }, leave_by: 10.0, path: Vec::new(), next_look: 1.0, track: Default::default() });
    agents::wildlife::step(&mut s, 0.1, false);
    let eaten = 8.0 - s.buildings.stores.stock_of(store, good);
    assert!(eaten > 0.0);
    assert!((s.wildlife.eaten - eaten).abs() < 0.001);
    assert!((s.buildings.stores.consumed_total[good] - eaten).abs() < 0.001);
}

#[test]
fn wildlife_notices_distant_food_but_cannot_eat_it_remotely() {
    use rules::wildlife::{Animal, Doing, Food, Kind};
    let mut s = mini_state();
    s.steps = 10;
    s.resources.keep(|_| false);
    let store = s.place_site(rules::buildings::BuildingKind::of("Stockpile"), (5, 1)).unwrap();
    let food = rules::buildings::Good::food();
    s.buildings.stores.put_at(store, food, 8.0).unwrap();
    s.wildlife.animals.clear();
    s.wildlife.animals.push(Animal { id: 1, kind: Kind::WhiteTailedDeer, pos: (6.5, 31.5), heading: 0.0, pace: 0.0,
        doing: Doing::Wander, leave_by: 100.0, path: Vec::new(), next_look: 100.0, track: Default::default() });
    let mut noticed = false;
    for _ in 0..32 {
        s.wildlife.animals[0].doing = Doing::Wander;
        s.wildlife.animals[0].path.clear();
        s.wildlife.animals[0].pos = (6.5, 31.5);
        s.time_days += 0.25;
        agents::wildlife::step(&mut s, 0.01, false);
        if matches!(s.wildlife.animals[0].doing, Doing::Feed { food: Food::Stockpile(id), .. } if id == store) { noticed = true; break; }
    }
    assert!(noticed);
    s.wildlife.animals[0].path.clear();
    agents::wildlife::step(&mut s, 0.1, false);
    assert_eq!(s.buildings.stores.stock_of(store, food), 8.0);
    assert!(matches!(s.wildlife.animals[0].doing, Doing::Wander));
    assert!(rules::wildlife::AVOID_MAX < rules::wildlife::STORE_SEARCH_RADIUS);
}

#[test]
fn every_predator_hunts_beavers_with_its_configured_prey_preference() {
    use rules::{fauna::Species, predators::{Prey, WolfState}, wildlife::{Animal, Doing}};
    for kind in [Species::GrayWolf, Species::EasternCoyote, Species::EurasianLynx] {
        let mut s = mini_state();
        agents::predators::summon(&mut s);
        s.predators.wolves[0].kind = kind;
        s.predators.wolves[0].pos = (10.5, 16.5);
        s.wildlife.animals.clear();
        s.wildlife.animals.push(Animal { id: 1, kind: Species::EuropeanBrownHare, pos: (9.5, 16.5), heading: 0.0, pace: 0.0,
            doing: Doing::Wander, leave_by: 100.0, path: Vec::new(), next_look: 100.0, track: Default::default() });
        agents::predators::step(&mut s, STEP_DAYS, false);
        let WolfState::Pursue { prey, .. } = s.predators.wolves[0].state else { panic!("no prey for {kind:?}"); };
        assert_eq!(matches!(prey, Prey::Beaver(_)), kind.predation().prefer_beavers);
        s.wildlife.animals.clear();
        s.predators.wolves[0].state = WolfState::Roam;
        agents::predators::step(&mut s, STEP_DAYS, false);
        assert!(matches!(s.predators.wolves[0].state, WolfState::Pursue { prey: Prey::Beaver(_), .. }));
        s.time_days = kind.predation().chase_days + 0.1;
        agents::predators::step(&mut s, STEP_DAYS, false);
        assert_eq!(s.predators.wolves[0].state, WolfState::Roam);
    }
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

#[test]
fn regional_wildlife_spawns_only_in_suitable_habitat() {
    for map in ["flambeau_bends","penobscot_forks","ohe_four_forks","osterdalen_bend"] {
        let mut s=mini_state();s.resources.flora=map.into();s.agents.by_id.clear();
        let tree=rules::trees::Tree::all().next().unwrap();
        for y in 0..32 {for x in 0..32 {*s.world.forest.get_mut(x,y).unwrap()=if x<=12 {Some(tree)} else {None};}}
        s.time_days=rules::calendar::YEAR_DAYS*0.35+0.3;
        agents::wildlife::step(&mut s,0.0,true);
        assert!(!s.wildlife.animals.is_empty(),"{map}");
        for a in &s.wildlife.animals {
            assert!(rules::fauna::roster(map).contains(&a.kind));
            assert!(rules::wildlife::habitat(&s,a.kind,rules::wildlife::cell_of(a.pos)),"{map}: {:?}",a.kind);
        }
        assert!(agents::predators::summon(&mut s));
        assert_eq!(s.predators.wolves[0].kind,rules::fauna::predator(map));
    }
}

#[test]
fn fishing_birds_ignore_colony_food_and_avoid_frozen_water() {
    use rules::wildlife::{Animal,Doing,Food,Kind};
    let mut s=mini_state();s.agents.by_id.clear();s.resources.keep(|_|false);s.time_days=rules::calendar::YEAR_DAYS*0.35+0.3;
    let good=rules::buildings::Good::food();
    let kind=rules::buildings::BuildingKind::all().find(|k|k.row().exposed).unwrap();
    let store=s.place_site(kind,(8,14)).unwrap();s.buildings.stores.put_at(store,good,8.0).unwrap();
    for y in 1..31 {for x in 14..=16 {*s.water.depth.get_mut(x,y).unwrap()=0.3;*s.water.ice.get_mut(x,y).unwrap()=0.0;}}
    s.wildlife.animals.push(Animal {id:1,kind:Kind::BeltedKingfisher,pos:(12.5,16.5),heading:0.0,pace:0.0,doing:Doing::Wander,leave_by:1000.0,path:Vec::new(),next_look:1000.0,track:Default::default()});
    for _ in 0..50 {agents::wildlife::step(&mut s,0.1,false);}
    assert_eq!(s.buildings.stores.stock_of(store,good),8.0);
    assert_eq!(s.wildlife.eaten,0.0);
    assert!(matches!(s.wildlife.animals[0].doing,Doing::Feed {food:Food::Wild(_),..}|Doing::Digest {food:Food::Wild(_),..}));
    s.time_days=s.time_days.floor()+0.95;
    for _ in 0..20 {agents::wildlife::step(&mut s,0.1,false);}
    assert!(matches!(s.wildlife.animals[0].doing,Doing::Rest {..}));
    assert_eq!(s.wildlife.animals[0].pace,0.0);
    let bank=rules::wildlife::cell_of(s.wildlife.animals[0].pos);
    assert!(*s.water.depth.get(bank.0,bank.1).unwrap()<=0.03);
    *s.water.depth.get_mut(15,16).unwrap()=0.3;*s.water.ice.get_mut(15,16).unwrap()=0.0;*s.world.river.get_mut(15,16).unwrap()=true;
    assert!(rules::wildlife::wild_food(&s,Kind::BeltedKingfisher,(15,16)));
    assert!(rules::wildlife::wild_food(&s,Kind::WhiteThroatedDipper,(15,16)));
    *s.water.ice.get_mut(15,16).unwrap()=0.1;
    assert!(!rules::wildlife::wild_food(&s,Kind::BeltedKingfisher,(15,16)));
    assert!(!rules::wildlife::wild_food(&s,Kind::WhiteThroatedDipper,(15,16)));
}

#[test]
fn seasonal_birds_leave_and_predators_rest_after_a_kill() {
    use rules::wildlife::{Animal,Doing,Kind};
    let mut s=mini_state();s.agents.by_id.clear();s.time_days=rules::calendar::YEAR_DAYS*0.85;
    s.wildlife.animals.push(Animal {id:1,kind:Kind::CommonSandpiper,pos:(12.5,16.5),heading:0.0,pace:0.0,doing:Doing::Wander,leave_by:1000.0,path:Vec::new(),next_look:0.0,track:Default::default()});
    agents::wildlife::step(&mut s,0.01,false);
    assert!(s.wildlife.animals.is_empty() || s.wildlife.animals[0].doing==Doing::Leave);
    assert!(agents::predators::summon(&mut s));
    s.predators.wolves[0].state=rules::predators::WolfState::Attack {prey:rules::predators::Prey::Animal(1),until:s.time_days};
    agents::predators::step(&mut s,0.01,false);
    assert!(s.predators.wolves[0].rest_until>s.time_days);
    assert_eq!(s.predators.wolves[0].state,rules::predators::WolfState::Roam);
}
