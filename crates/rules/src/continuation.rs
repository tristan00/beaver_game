use std::collections::{BTreeMap, BTreeSet};
use crate::{SimState, colony::BeaverId};

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Continuation {
    resources: crate::resources::Continuation,
    forestry: (Option<u64>, Option<(f32, f32)>),
    agents: (BTreeMap<BeaverId, f32>, BTreeMap<BeaverId, crate::agents::Courtship>, f64, BTreeSet<BeaverId>),
    sight: BTreeMap<BeaverId, f32>,
    holed_up: bool,
    beavers: Vec<(BeaverId, bool, crate::traits::Modifier, f32)>,
    predators: (Vec<crate::buildings::BuildingId>, Vec<(crate::predators::Prey, f64)>, bool, crate::predators::SafetyCache),
    sightings: Vec<(u32, bool, Option<((f32, f32), f64)>)>,
    wildlife_food: crate::wildlife::FoodIndex,
    ponds: crate::ponds::Continuation,
    nav: crate::nav::Continuation,
    fleet: crate::raft_landing::Continuation,
    water: crate::water::Continuation,
}

impl SimState {
    pub fn continuation(&self) -> Continuation {
        Continuation {
            resources: self.resources.continuation(),
            forestry: (self.forestry.ecology_nav, self.forestry.surface_span),
            agents: (self.agents.ages.clone(), self.agents.courting.clone(), self.agents.paired_upto, self.agents.fleeing.clone()),
            sight: self.agents.by_id.values().map(|a| (a.id, a.sight)).collect(),
            holed_up: self.colony.holed_up,
            beavers: self.colony.beavers.iter().map(|b| (b.id, b.in_lodge, b.pond_aura, b.pond_crowd)).collect(),
            predators: (self.predators.alarms.clone(), self.predators.given_up.clone(), self.predators.in_sight, self.predators.safety.clone()),
            sightings: self.predators.wolves.iter().map(|w| (w.id, w.seen, w.last_seen)).collect(),
            wildlife_food: self.wildlife.food.clone(), ponds: self.ponds.continuation(), nav: self.nav.continuation(),
            fleet: self.fleet.continuation(), water: self.water.continuation(),
        }
    }

    pub fn restore_continuation(&mut self, c: Continuation) {
        self.resources.restore_continuation(c.resources);
        (self.forestry.ecology_nav, self.forestry.surface_span) = c.forestry;
        (self.agents.ages, self.agents.courting, self.agents.paired_upto, self.agents.fleeing) = c.agents;
        for (id, sight) in c.sight { if let Some(a) = self.agents.by_id.get_mut(&id) { a.sight = sight; } }
        self.colony.holed_up = c.holed_up;
        for (id, inside, aura, crowd) in c.beavers {
            if let Some(b) = self.colony.beavers.iter_mut().find(|b| b.id == id) { (b.in_lodge, b.pond_aura, b.pond_crowd) = (inside, aura, crowd); }
        }
        (self.predators.alarms, self.predators.given_up, self.predators.in_sight, self.predators.safety) = c.predators;
        for (id, seen, last) in c.sightings {
            if let Some(w) = self.predators.wolves.iter_mut().find(|w| w.id == id) { (w.seen, w.last_seen) = (seen, last); }
        }
        self.wildlife.food = c.wildlife_food;
        self.ponds.restore_continuation(c.ponds);
        self.nav.restore_continuation(c.nav);
        self.fleet.restore_continuation(c.fleet);
        self.water.restore_continuation(c.water);
    }
}
