#[path="../examples/routing_reference/cases.rs"]
mod cases;

#[test]
fn routing_reference_converges_when_the_time_step_is_halved() {
    for case in ["pulse","gate","basin","channel","ice"] {
        let mut solutions=Vec::new();
        for step in [0.1,0.05,0.025] {
            let mut e=cases::scenario(case,16,1.0);
            let (elapsed,_)=cases::advance(&mut e,30.0,step);
            assert!((elapsed-30.0).abs()<1e-8);
            assert!(e.conservation_report().water_rel_error<1e-6);
            solutions.push(e);
        }
        let error=|a:usize,b:usize| solutions[a].water.h.iter().zip(&solutions[b].water.h)
            .map(|(a,b)|(a-b).abs()).fold(0.0,f32::max);
        assert!(error(1,2)<=error(0,1)*1.1+1e-6,"{case}: refinement did not converge");
        assert!(error(1,2)<0.01,"{case}: level error {}",error(1,2));
        let volume=cases::right_volume(&solutions[2]);
        assert!((cases::right_volume(&solutions[1])-volume).abs()<0.02*volume.max(1.0),"{case}: transferred volume");
    }
}

#[test]
fn uniform_reservoir_drain_matches_the_weir_solution() {
    let mut e=cases::scenario("reservoir",2,1.0);
    cases::advance(&mut e,30.0,0.005);
    let coefficient=0.544f64*(9.81f64).sqrt();
    let expected=(1.0/0.5f64.sqrt()+coefficient*30.0).powi(-2);
    for &h in &e.water.h {assert!((h as f64-expected).abs()/expected<0.002);}
    assert!(e.conservation_report().water_rel_error<1e-6);
}

#[test]
fn a_closed_gate_preserves_separate_pond_inventories() {
    let mut e=cases::scenario("closed_gate",16,1.0);
    let initial=e.water.h.clone();
    cases::advance(&mut e,3600.0,3600.0);
    assert_eq!(e.water.h,initial);
    assert_eq!(cases::right_volume(&e),0.0);
    assert!(e.conservation_report().water_rel_error<1e-6);
}

#[test]
fn planar_basin_reference_converges_under_mesh_refinement() {
    let mut volumes=Vec::new();
    for n in [128,256,512] {
        let dx=16.0/n as f32;
        let mut e=cases::scenario("basin_line",n,dx);
        cases::advance(&mut e,3.0,0.1);
        volumes.push(cases::right_volume(&e)/(2.0*dx as f64));
        assert!(e.conservation_report().water_rel_error<1e-5,"mesh {n}: {:?}",e.conservation_report());
    }
    let error=(volumes[2]-volumes[1]).abs();
    assert!(error<(volumes[1]-volumes[0]).abs(), "volumes={volumes:?}");
    assert!(error/volumes[2]<0.02, "volumes={volumes:?}");
}
