include!(concat!(env!("OUT_DIR"), "/growth_constants.rs"));

use crate::colony::Beaver;
use crate::content::Job;
use crate::traits::beaver_mods;

pub fn learn_x(b: &Beaver) -> f32 {
    (1.0 + beaver_mods(b, b.pond_aura).learn).max(0.5)
}

pub fn learn(b: &mut Beaver, units: f32) {
    let lx = learn_x(b);
    b.experience = (b.experience + units * EXPERIENCE_GAIN * lx * (1.0 - b.experience)).min(1.0);
}

pub fn move_x(b: &Beaver) -> f32 {
    ((1.0 + EXPERIENCE_MOVE * b.experience) * (1.0 + beaver_mods(b, b.pond_aura).move_land)).max(0.5)
}

pub fn swim_x(b: &Beaver) -> f32 {
    ((1.0 + EXPERIENCE_MOVE * b.experience) * (1.0 + beaver_mods(b, b.pond_aura).move_swim)).max(0.5)
}

pub fn work_x(b: &Beaver) -> f32 {
    let m = beaver_mods(b, b.pond_aura);
    let crowd = 1.0 - crate::ponds::CROWD_WORK_PENALTY * b.pond_crowd.min(1.0);
    ((1.0 + m.work) * crowd).max(0.5)
}

pub fn load_x(b: &Beaver) -> f32 {
    ((1.0 + EXPERIENCE_LOAD * b.experience) * (1.0 + beaver_mods(b, b.pond_aura).load)).max(0.5)
}

pub fn load_ease(b: &Beaver) -> f32 {
    beaver_mods(b, b.pond_aura).load_ease.clamp(0.0, 0.85)
}

pub fn steady_ease(b: &Beaver) -> f32 {
    beaver_mods(b, b.pond_aura).steady.clamp(0.0, 0.85)
}

pub fn tire_x(b: &Beaver) -> f32 {
    let m = beaver_mods(b, b.pond_aura);
    ((1.0 - EXPERIENCE_TIRE * b.experience) * (1.0 - m.rest)).clamp(0.4, 1.5)
}

pub fn rest_recovery_x(b: &Beaver) -> f32 {
    let m = beaver_mods(b, b.pond_aura);
    let crowd = 1.0 - crate::ponds::CROWD_REST_PENALTY * b.pond_crowd.min(1.0);
    ((1.0 + m.rest) * crowd).max(0.4)
}

pub fn hunger_x(b: &Beaver) -> f32 {
    ((1.0 - EXPERIENCE_HUNGER * b.experience) * (1.0 + beaver_mods(b, b.pond_aura).hunger)).clamp(0.5, 1.5)
}

pub fn cold_x(b: &Beaver) -> f32 {
    ((1.0 - EXPERIENCE_COLD * b.experience) * (1.0 + beaver_mods(b, b.pond_aura).cold)).clamp(0.35, 1.5)
}

pub fn mood_delta(b: &Beaver) -> f32 {
    beaver_mods(b, b.pond_aura).mood - crate::ponds::CROWD_MOOD_PENALTY * b.pond_crowd.min(1.5)
}

pub fn sight_x(b: &Beaver) -> f32 {
    (1.0 + beaver_mods(b, b.pond_aura).sight).max(0.6)
}

pub fn rest_x(b: &Beaver, rest_x: f32) -> f32 {
    1.0 - (1.0 - rest_x) * (1.0 - steady_ease(b))
}

pub fn heal_x(b: &Beaver) -> f32 {
    (1.0 + beaver_mods(b, b.pond_aura).heal).max(0.5)
}

pub fn effect_now(b: &Beaver, job: Job) -> String {
    format!("×{:.2} pace", crate::agents::skill_pace(b.skills[job]))
}

pub fn experience_lines(b: &Beaver) -> [(&'static str, String); 5] {
    let pct = |x: f32| format!("{:+.0}%", x * 100.0);
    let e = b.experience;
    [
        ("Walking and swimming", pct(EXPERIENCE_MOVE * e)),
        ("Load carried", pct(EXPERIENCE_LOAD * e)),
        ("Tiredness", pct(-EXPERIENCE_TIRE * e)),
        ("Hunger", pct(-EXPERIENCE_HUNGER * e)),
        ("Harm from cold", pct(-EXPERIENCE_COLD * e)),
    ]
}

pub struct Bonus {
    pub stat: &'static str,
    pub change: f32,
    pub less_is_better: bool,
    pub from: &'static str,
}

pub fn bonuses(b: &Beaver) -> [Bonus; 12] {
    let bonus = |stat, change, less_is_better, from| Bonus { stat, change, less_is_better, from };
    let m = beaver_mods(b, b.pond_aura);
    [
        bonus("Work effort", work_x(b) - 1.0, false, "Traits & pond"),
        bonus("Walking", move_x(b) - 1.0, false, "Experience & traits"),
        bonus("Swimming", swim_x(b) - 1.0, false, "Experience & traits"),
        bonus("Load carried", load_x(b) - 1.0, false, "Experience & traits"),
        bonus("Slowdown under a load", -load_ease(b), true, "Epithets & pond"),
        bonus("Tiredness", tire_x(b) - 1.0, true, "Experience & traits"),
        bonus("Tiredness's drag on work", -steady_ease(b), true, "Epithets & pond"),
        bonus("Hunger", hunger_x(b) - 1.0, true, "Experience & traits"),
        bonus("Harm from cold", cold_x(b) - 1.0, true, "Experience & traits"),
        bonus("Wolf sight", sight_x(b) - 1.0, false, "Traits & pond"),
        bonus("Healing", heal_x(b) - 1.0, false, "Traits & pond"),
        bonus("Planted growth", m.plant_growth, false, "Epithets & pond"),
    ]
}
