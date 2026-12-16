use sim::{SimState, STEP_DAYS, fauna::Species};
use serde_json::json;

fn world(seed: u64, near: bool) -> SimState {
    let n = 32;
    let mut z = vec![0.0; n * n];
    for y in 0..n {
        for x in 0..n { z[y * n + x] = 3.0 + (n - 1 - y) as f32 * 0.015 + if (13..=16).contains(&x) { 0.0 } else { 1.2 }; }
    }
    let map = sim::worldgen::RealMap { cell_m: 1.0, inflows: &[(15, 0, 1.5)], cover: None,
        flora: "default", climate: sim::env::ClimateProfile::boreal_continental(), sea_level_m: 380.0 };
    let w = sim::worldgen::from_heights(seed, n, z, &map).unwrap();
    let mut s = SimState::from_world_with_flora(seed, w, "default");
    for y in 0..n {
        for x in 13..=16 {
            s.water.depth[y * n + x] = 0.7;
            s.water.env.water.h[y * n + x] = 0.7;
        }
    }
    let mut nav = s.nav.clone();
    nav.rebuild(&s);
    s.nav = nav;
    s.fog.reveal_all();
    s.colony.spawn_founders(if near { &[(12, 16), (12, 17), (18, 16), (18, 17)] } else { &[(2, 16), (2, 17), (3, 16), (3, 17)] });
    sim::agents::place_beavers(&mut s);
    s
}

fn predators() {
    let seed = std::env::args().nth(2).and_then(|s| s.parse::<u64>().ok()).unwrap_or(1);
    for kind in [Species::GrayWolf, Species::EasternCoyote, Species::EurasianLynx] {
        for near in [true, false] {
            let mut s = world(seed, near);
            agents::predators::summon(&mut s);
            let wolf = &mut s.predators.wolves[0];
            wolf.kind = kind;
            wolf.pos = if near { (6.5, 16.5) } else { (9.5, 16.5) };
            let mut seen = None;
            let mut chase = None;
            let mut attack = None;
            let mut flee_steps = 0;
            let mut first_alert = None;
            for _ in 0..288 {
                sim::step(&mut s, STEP_DAYS).unwrap();
                if s.predators.spotted { seen.get_or_insert(s.time_days); }
                if !s.agents.fleeing.is_empty() { flee_steps += 1; }
                if s.predators.wolves.iter().any(|w| matches!(w.state, sim::predators::WolfState::Pursue { prey: sim::predators::Prey::Beaver(_), .. })) { chase.get_or_insert(s.time_days); }
                if s.predators.wolves.iter().any(|w| matches!(w.state, sim::predators::WolfState::Attack { prey: sim::predators::Prey::Beaver(_), .. })) { attack.get_or_insert(s.time_days); }
                if sim::hud::problems(&s).iter().any(|p| p.kind == sim::hud::ProblemKind::Wolf) { first_alert.get_or_insert(s.time_days); }
            }
            println!("{}", json!({"experiment":"forced_encounter", "seed":seed,"kind":kind,"near_refuge":near,
                "seen_day":seen,"chase_day":chase,"attack_day":attack,"alert_day":first_alert,
                "flee_steps":flee_steps,"kills":s.predators.kills,"events":s.colony.events}));
        }
    }
}

fn theft() {
    for exposed in [true, false] {
        let mut s = world(17, false);
        s.wildlife.animals.clear();
        let lodge = s.place_site(sim::buildings::BuildingKind::of("Lodge"), (16, 20)).unwrap();
        s.buildings.buildings.iter_mut().find(|b| b.id == lodge).unwrap().status = sim::buildings::Status::Complete;
        let kind = sim::buildings::BuildingKind::all().find(|k| if exposed { k.row().exposed } else { k.key() == "FoodCache" }).unwrap();
        let id = s.place_site(kind, if exposed { (10, 12) } else { (11, 12) }).unwrap();
        let b = s.buildings.buildings.iter_mut().find(|b| b.id == id).unwrap();
        b.status = sim::buildings::Status::Complete;
        let food = sim::buildings::Good::food();
        s.buildings.stores.put_at(id, food, 20.0).unwrap();
        s.wildlife.animals.push(sim::wildlife::Animal { id:1,kind:Species::RoeDeer,pos:(11.5,13.5),heading:0.0,pace:0.0,
            doing:sim::wildlife::Doing::Wander,leave_by:20.0,path:Vec::new(),next_look:0.0,track:Default::default() });
        let before=s.buildings.stores.stock_of(id,food);
        for i in 0..960 {
            s.time_days=i as f64/96.0;
            s.steps=10+i;
            agents::wildlife::step(&mut s,STEP_DAYS,false);
        }
        println!("{}",json!({"experiment":"adjacent_deer_store", "exposed":exposed, "before":before,
            "after":s.buildings.stores.stock_of(id,food),"consumed":s.wildlife.eaten,"animal":s.wildlife.animals}));
    }
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("predators") => predators(),
        Some("theft") => theft(),
        _ => { eprintln!("usage: wildlife_probe predators [SEED]|theft"); std::process::exit(2); }
    }
}
