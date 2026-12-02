use rules::worldgen::{from_heights, RealMap};
use rules::{SimState, STEP_DAYS};

#[test]
fn agents_ai_steps_beavers_wildlife_and_predators() {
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
