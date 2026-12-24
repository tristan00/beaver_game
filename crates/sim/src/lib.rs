pub mod runtime;
pub mod diagnostics;
pub mod inspection;
pub mod save;

pub use rules::{
    buildings, calendar, canals, colony, content, dam_preview, dams, deeds, ecology, economy, env, expedition, fauna, fields, fog, forestry,
    gates, grid, growth, hud, inventory, jobs, ledger, lives, locks, looks, maintenance, maps,
    names, nav, next_instance, piles, plants, pond_ai, ponds, raft_landing, resources, run, society, starts,
    stock, supply, traits, trees, tuning, water, weather, wetland, work, works, worldgen,
    CanalGrowth, Command, DamGrowth, GateSetting, Grid, PondDirective, SimError, SimState, WorldLand, STEP_DAYS,
};

pub mod agents {
    pub use rules::agents::*;
    pub use ::agents::beavers::step;
}

pub mod predators {
    pub use rules::predators::*;
    pub use ::agents::predators::{flee, step, summon};
}

pub mod wildlife {
    pub use rules::wildlife::*;
    pub use ::agents::wildlife::step;
}

pub fn step(sim: &mut SimState, dt_days: f32) -> Result<(), SimError> {
    let new_day = sim.step_before_agents(dt_days)?;
    ::agents::step(sim, dt_days, new_day);
    sim.step_after_agents(dt_days, new_day);
    Ok(())
}
