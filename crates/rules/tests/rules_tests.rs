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
