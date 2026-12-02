use world::content::{BuildingKind, Good, ResourceKind};
use world::fog::Fog;
use world::maps;
use world::trees::Tree;
use world::water::Water;
use world::worldgen::{from_heights, RealMap};

fn valley_heights(n: usize) -> Vec<f32> {
    let mut z = vec![0.0f32; n * n];
    let mid = n as f32 * 0.5;
    for y in 0..n {
        let slope = (n - 1 - y) as f32 * 0.015;
        for x in 0..n {
            let dx = (x as f32 - mid).abs();
            let bank = if dx <= 2.0 { 0.0 } else { (dx - 2.0) * 0.35 };
            z[y * n + x] = 3.0 + slope + bank;
        }
    }
    z
}

#[test]
fn env_backed_water_steps_and_retains_flow() {
    let n = 32usize;
    let map = RealMap {
        cell_m: 1.0,
        inflows: &[(16, 0, 1.5)],
        cover: None,
        flora: "default",
        climate: env::ClimateProfile::boreal_continental(),
        sea_level_m: 320.0,
    };
    let world = from_heights(7, n, valley_heights(n), &map).unwrap();
    assert!((world.sea_level_m - 320.0).abs() < 1e-4);
    let mut water = Water::from_world(&world);
    for _ in 0..8 {
        water.step(&world.height, 1.0 / 96.0);
    }
    let mid_depth = *water.depth.get(16, 16).unwrap();
    assert!(mid_depth > 0.01, "expected water in channel, got {mid_depth}");
}

#[test]
fn map_catalog_content_and_sea_level_valid() {
    let all = maps::all();
    assert_eq!(all.len(), 4);
    for info in &all {
        let st = maps::stats(&info.id).expect("stats present");
        assert!(st.streams >= 2);
        assert!(info.sea_level_m > 0.0, "expected positive sea_level_m for {}", info.id);
    }
    for t in Tree::all() {
        let l = &t.row().look;
        assert!(l.centre > l.fork);
        assert!(l.radius[0] > 0.0);
        assert!(l.flat > 0.0);
    }
    let _ = (BuildingKind::home(), BuildingKind::dam(), Good::food(), ResourceKind::tree());
}

#[test]
fn fog_disable_toggle_is_reversible() {
    let mut fog = Fog::unseen(16);
    fog.reveal((4.5, 4.5), 2.0);
    assert!(fog.explored((4, 4)));
    assert!(!fog.explored((12, 12)));
    assert!(!fog.explored((16, 0)));
    let rev0 = fog.revision;

    fog.set_disabled(true);
    assert!(fog.revision > rev0);
    assert!(fog.explored((12, 12)));
    assert!(!fog.explored((16, 0)));

    let rev1 = fog.revision;
    fog.set_disabled(true);
    assert_eq!(fog.revision, rev1);

    fog.set_disabled(false);
    assert!(fog.revision > rev1);
    assert!(fog.explored((4, 4)));
    assert!(!fog.explored((12, 12)));
}
