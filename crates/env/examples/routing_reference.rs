#[path="routing_reference/cases.rs"]
mod cases;

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let case = args.get(1).map(String::as_str).unwrap_or("pulse");
    let n: usize = args.get(2).and_then(|s|s.parse().ok()).unwrap_or(16);
    let duration: f64 = args.get(3).and_then(|s|s.parse().ok()).unwrap_or(30.0);
    let max_step: f64 = args.get(4).and_then(|s|s.parse().ok()).unwrap_or(0.025);
    let cell_m: f32 = args.get(5).and_then(|s|s.parse().ok()).unwrap_or(1.0);
    assert!(matches!(case,"pulse"|"basin"|"basin_line"|"gate"|"closed_gate"|"channel"|"ice"|"reservoir"));
    assert!((2..=512).contains(&n) && duration.is_finite() && duration>0.0 && max_step.is_finite() && max_step>0.0);
    assert!(cell_m.is_finite() && cell_m>0.0 && cell_m<=1.0 && n as f32*cell_m>=2.0);
    let mut e=cases::scenario(case,n,cell_m);
    let before=e.water.total_volume_m3();
    let started=std::time::Instant::now();
    let (elapsed,steps)=cases::advance(&mut e,duration,max_step);
    let ms=started.elapsed().as_secs_f64()*1000.0;
    let error=e.water.total_volume_m3()-before-e.water.cum_inflow_m3+e.water.cum_outflow_m3;
    println!("{{\"case\":\"{}\",\"size\":{},\"cell_m\":{},\"time_s\":{},\"step_s\":{},\"wall_ms\":{},\"volume\":{},\"right\":{},\"inflow\":{},\"outflow\":{},\"mass_error\":{},\"steps\":{},\"depths\":{:?}}}",
        case,n,cell_m,elapsed,max_step,ms,e.water.total_volume_m3(),cases::right_volume(&e),e.water.cum_inflow_m3,e.water.cum_outflow_m3,error,steps,e.water.h);
}
