pub mod beavers;
pub mod predators;
pub mod wildlife;

pub fn step(sim: &mut rules::SimState, dt_days: f32, new_day: bool) {
    beavers::step(sim, dt_days);
    predators::step(sim, dt_days, new_day);
    wildlife::step(sim, dt_days, new_day);
}
