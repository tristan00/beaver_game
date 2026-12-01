#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TreeStyle {
    Slim,
    Twin,
    Weeping,
    Clump,
    Dome,
    Spread,
    Tufted,
    Spire,
}

impl TreeStyle {
    pub fn named(model: &str) -> Option<TreeStyle> {
        use TreeStyle::*;
        [("slim", Slim), ("twin", Twin), ("weeping", Weeping), ("clump", Clump), ("dome", Dome), ("spread", Spread), ("tufted", Tufted), ("spire", Spire)]
            .into_iter().find(|(n, _)| *n == model).map(|s| s.1)
    }
    pub fn of(t: sim::trees::Tree) -> TreeStyle {
        Self::named(&t.row().look.model).unwrap_or_else(|| panic!("tree {}: no tree model {}", t.key(), t.row().look.model))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pose {
    Idle,
    Walk,
    Swim,
    Push,
    Gnaw,
    Buck,
    Carry,
    Climb,
    Work,
    Dig,
    Forage,
    Rest,
    Run,
    Handle,
    Mend,
    Watch,
    Court,
    Groom,
    Caught,
    Dead,
}
