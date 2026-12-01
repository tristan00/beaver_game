use crate::camera::OrbitCamera;
use crate::cli::Cli;
use crate::flow::{cell_world, family_centre, Flow, Selection};
use crate::sim_driver::SimClock;
use crate::state::Sim;
use bevy::prelude::*;
use sim::SimState;

const ARRIVAL_DISTANCE: f32 = 18.0;
const ARRIVAL_PITCH: f32 = 1.2;
const PREVIEW_DISTANCE: f32 = 60.0;
const PREVIEW_PITCH: f32 = 1.0;

fn frame(sim: &SimState, flow: &mut Flow, clock: &mut SimClock, orbit: &mut OrbitCamera, sel: &mut Selection, distance: f32, pitch: f32) {
    let focus = family_centre(sim).unwrap_or((sim.world.size as f32 / 2.0, sim.world.size as f32 / 2.0));
    flow.focus = None;
    orbit.target = cell_world(&sim.height, focus);
    orbit.distance = distance;
    orbit.pitch = pitch;
    *clock = SimClock::default();
    clock.paused = true;
    *sel = Selection::None;
}

pub fn begin_play(sim: &SimState, flow: &mut Flow, clock: &mut SimClock, orbit: &mut OrbitCamera, sel: &mut Selection) {
    frame(sim, flow, clock, orbit, sel, ARRIVAL_DISTANCE, ARRIVAL_PITCH);
    flow.welcome = sim.time_days == 0.0;
}

pub fn install_valley(s: SimState, preview: bool, sim: &mut Sim, flow: &mut Flow, clock: &mut SimClock, orbit: &mut OrbitCamera, sel: &mut Selection) {
    let mut next_flow = Flow::default();
    if preview {
        frame(&s, &mut next_flow, clock, orbit, sel, PREVIEW_DISTANCE, PREVIEW_PITCH);
    } else {
        begin_play(&s, &mut next_flow, clock, orbit, sel);
    }
    sim.0 = s;
    *flow = next_flow;
}

pub struct StartPlugin;

impl Plugin for StartPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, begin_new_game);
    }
}

fn begin_new_game(
    cli: Res<Cli>,
    sim: Res<Sim>,
    mut flow: ResMut<Flow>,
    mut clock: ResMut<SimClock>,
    mut orbit: ResMut<OrbitCamera>,
    mut sel: ResMut<Selection>,
) {
    if cli.load.is_none() {
        frame(&sim.0, &mut flow, &mut clock, &mut orbit, &mut sel, PREVIEW_DISTANCE, PREVIEW_PITCH);
        return;
    }
    frame(&sim.0, &mut flow, &mut clock, &mut orbit, &mut sel, ARRIVAL_DISTANCE, ARRIVAL_PITCH);
    clock.paused = false;
}
