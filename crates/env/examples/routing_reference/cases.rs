use env::{BorderCondition, EnvConfig, EnvWorld, FaceControl, FaceDir};

pub fn scenario(case: &str, n: usize, cell_m: f32) -> EnvWorld {
    let length = n as f32 * cell_m;
    let height = if case=="basin_line" {2} else {n};
    let channel = |x: usize| (((x as f32+0.5)*cell_m)-length*0.5).abs() < 1.0;
    let dem: Vec<_> = (0..n*height).map(|i| match case {
        "pulse" => 3.0+(n as f32-0.5-(i/n) as f32)*cell_m*0.01,
        "channel" if channel(i%n) => 3.0+(n as f32-0.5-(i/n) as f32)*cell_m*0.002,
        "channel" => 5.0,
        _ => 3.0,
    }).collect();
    let cfg = EnvConfig { cell_m, enable_weather: false, enable_groundwater: false, enable_erosion: false,
        threads: 1, ..Default::default() };
    let mut e = EnvWorld::from_dem(n, height, &dem, cfg);
    e.set_all_borders(if matches!(case,"pulse"|"reservoir") {BorderCondition::Open} else {BorderCondition::Closed});
    if case == "channel" {
        let width = (0..n).filter(|&x|channel(x)).count();
        for y in 0..height { for x in 0..n { if channel(x) {e.water.h[y*n+x]=0.2;} } }
        for x in 0..n { if channel(x) {
            e.water.border_north[x] = BorderCondition::Inflow(0.02/width as f32);
            e.water.border_south[x] = BorderCondition::Open;
        } }
    } else {
        e.water.h.fill(if case == "pulse" {0.1} else {0.5});
    }
    if matches!(case,"gate"|"closed_gate"|"basin"|"basin_line") {
        for y in 0..height { for x in 0..n {e.water.h[y*n+x]=if x<n/2 {0.6} else {0.0};} }
    }
    if matches!(case,"gate"|"closed_gate") {
        let width = (1.0/cell_m).round().max(1.0) as usize;
        let lo = n/2;
        for y in 0..height {
            e.set_face_control(n/2-1,y,FaceDir::East,FaceControl {crest_z:5.0,sill_z:3.0,
                opening_h:if case=="gate" && (lo..lo+width).contains(&y) {0.6} else {0.0},
                aperture:1.0,seepage_k:0.0,barrier_thickness:1.0});
        }
    }
    if case == "ice" {
        for y in 0..height { for x in 0..n/2 {
            let i=y*n+x;
            e.climate.ice_m[i]=0.3;
            e.water.h[i]-=0.3*env::climate::ICE_DENSITY_RATIO;
        } }
    }
    e.reset_conservation_baseline();
    e
}

pub fn advance(e: &mut EnvWorld, duration: f64, max_step: f64) -> (f64,usize) {
    let (mut elapsed,mut steps) = (0.0,0);
    while duration-elapsed > 1e-9 {
        let m=e.water.step(&e.strata,&e.climate.ice_m,1.0,max_step.min(duration-elapsed));
        if m.advanced_s<=0.0 {break;}
        elapsed+=m.advanced_s;
        steps+=m.substeps;
    }
    (elapsed,steps)
}

pub fn right_volume(e: &EnvWorld) -> f64 {
    (0..e.height).flat_map(|y|(e.width/2..e.width).map(move |x|y*e.width+x))
        .map(|i|e.water.h[i] as f64*e.cell_area()).sum()
}
