use crate::colony::Beaver;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub enum GeneticTrait {
    Stout,
    Quick,
    BroadTailed,
    ThickCoated,
    Sleek,
    Keen,
    Calm,
    Hardy,
}

impl GeneticTrait {
    pub const ALL: [GeneticTrait; 8] = [
        Self::Stout, Self::Quick, Self::BroadTailed, Self::ThickCoated,
        Self::Sleek, Self::Keen, Self::Calm, Self::Hardy,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Stout => "Stout",
            Self::Quick => "Quick",
            Self::BroadTailed => "Broad-tailed",
            Self::ThickCoated => "Thick-coated",
            Self::Sleek => "Sleek",
            Self::Keen => "Keen",
            Self::Calm => "Calm",
            Self::Hardy => "Hardy",
        }
    }

    pub fn opposes(self) -> Option<GeneticTrait> {
        match self {
            Self::Stout => Some(Self::Quick),
            Self::Quick => Some(Self::Stout),
            Self::ThickCoated => Some(Self::Sleek),
            Self::Sleek => Some(Self::ThickCoated),
            Self::Keen => Some(Self::Calm),
            Self::Calm => Some(Self::Keen),
            Self::BroadTailed | Self::Hardy => None,
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::Stout => "+15% load, -6% walk",
            Self::Quick => "+15% walk, -10% load",
            Self::BroadTailed => "+18% swim",
            Self::ThickCoated => "-20% cold harm, -6% rest",
            Self::Sleek => "+10% rest, +12% cold harm",
            Self::Keen => "+20% wolf sight",
            Self::Calm => "+5% mood",
            Self::Hardy => "+15% healing",
        }
    }

    pub fn leader_summary(self) -> &'static str {
        match self {
            Self::Calm => "Pond: +15% crowd calm",
            _ => "None",
        }
    }

    pub fn personal(self) -> Modifier {
        match self {
            Self::Stout => Modifier { load: 0.15, move_land: -0.06, ..Z },
            Self::Quick => Modifier { move_land: 0.15, load: -0.10, ..Z },
            Self::BroadTailed => Modifier { move_swim: 0.18, ..Z },
            Self::ThickCoated => Modifier { cold: -0.20, rest: -0.06, ..Z },
            Self::Sleek => Modifier { rest: 0.10, cold: 0.12, ..Z },
            Self::Keen => Modifier { sight: 0.20, ..Z },
            Self::Calm => Modifier { mood: 0.05, ..Z },
            Self::Hardy => Modifier { heal: 0.15, ..Z },
        }
    }

    pub fn leader(self) -> Modifier {
        match self {
            Self::Calm => Modifier { crowd_ease: 0.15, ..Z },
            _ => Z,
        }
    }

    pub fn roll(mut unit: impl FnMut() -> f32) -> Vec<GeneticTrait> {
        let mut out = Vec::new();
        let target = if unit() < 0.65 { 2 } else { 1 };
        for _ in 0..8 {
            if out.len() >= target { break; }
            let idx = (unit() * Self::ALL.len() as f32) as usize % Self::ALL.len();
            let t = Self::ALL[idx];
            if !out.contains(&t) && t.opposes().is_none_or(|o| !out.contains(&o)) {
                out.push(t);
            }
        }
        out.sort();
        out
    }

    pub fn inherit(mother: &[GeneticTrait], father: &[GeneticTrait], mut unit: impl FnMut() -> f32) -> Vec<GeneticTrait> {
        if mother.is_empty() && father.is_empty() {
            return Self::roll(unit);
        }
        let mut out = Vec::new();
        let try_add = |t: GeneticTrait, out: &mut Vec<GeneticTrait>| {
            if out.len() < 2 && !out.contains(&t) && t.opposes().is_none_or(|o| !out.contains(&o)) {
                out.push(t);
            }
        };
        for &t in &Self::ALL {
            let (m, f) = (mother.contains(&t), father.contains(&t));
            let p = match (m, f) {
                (true, true) => 0.75,
                (true, false) | (false, true) => 0.40,
                (false, false) => 0.0,
            };
            if p > 0.0 && unit() < p {
                try_add(t, &mut out);
            }
        }
        if out.len() < 2 && unit() < 0.10 {
            let idx = (unit() * Self::ALL.len() as f32) as usize % Self::ALL.len();
            try_add(Self::ALL[idx], &mut out);
        }
        out.sort();
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub enum EpithetKind {
    Quickpaw,
    Sharpchip,
    Swiftgrazer,
    Surefoot,
    Mudslinger,
    Stonepicker,
    Sproutkeeper,
    Patchpaw,
    Watchful,
    Poler,
    Stoutheart,
    Swifttail,
    Thickcoat,
    Keeneye,
    Damwright,
    Lodgebuilder,
    Timberjack,
    Foragewise,
    Deepdiver,
    Packhorse,
    RafterMaster,
    GreenThumb,
    MasterMender,
    Warden,
    Stonewright,
    Muddelver,
    Pondmaker,
    Riverbender,
    BasinDelver,
    Hallraiser,
    Damkeeper,
    Forestbane,
    Forestmaker,
    Winterkeeper,
    Provider,
    Rivermaster,
    Wolfbane,
    Kinmaker,
    GreatBuilder,
    ValleyShaper,
    LivingForest,
    Wintershield,
    Wolfscourge,
    RiverSovereign,
    FirstRoot,
    GrandNavigator,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Epithet {
    pub kind: EpithetKind,
    pub word: String,
    pub day: f64,
}

impl Epithet {
    pub fn tier(&self) -> u8 { self.kind.tier() }
    pub fn spec(&self) -> &'static EpithetSpec { self.kind.spec() }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Modifier {
    pub work: f32,
    pub move_land: f32,
    pub move_swim: f32,
    pub load: f32,
    pub load_ease: f32,
    pub steady: f32,
    pub hunger: f32,
    pub cold: f32,
    pub sight: f32,
    pub heal: f32,
    pub rest: f32,
    pub mood: f32,
    pub learn: f32,
    pub crowd_ease: f32,
    pub plant_growth: f32,
}

impl Modifier {
    pub const ZERO: Modifier = Modifier {
        work: 0.0, move_land: 0.0, move_swim: 0.0, load: 0.0,
        load_ease: 0.0, steady: 0.0, hunger: 0.0, cold: 0.0,
        sight: 0.0, heal: 0.0, rest: 0.0, mood: 0.0,
        learn: 0.0, crowd_ease: 0.0, plant_growth: 0.0,
    };

    pub fn add(self, o: Modifier) -> Modifier {
        Modifier {
            work: self.work + o.work,
            move_land: self.move_land + o.move_land,
            move_swim: self.move_swim + o.move_swim,
            load: self.load + o.load,
            load_ease: self.load_ease + o.load_ease,
            steady: self.steady + o.steady,
            hunger: self.hunger + o.hunger,
            cold: self.cold + o.cold,
            sight: self.sight + o.sight,
            heal: self.heal + o.heal,
            rest: self.rest + o.rest,
            mood: self.mood + o.mood,
            learn: self.learn + o.learn,
            crowd_ease: self.crowd_ease + o.crowd_ease,
            plant_growth: self.plant_growth + o.plant_growth,
        }
    }
}

pub struct EpithetSpec {
    pub tier: u8,
    pub pool: &'static str,
    pub earned_by: &'static str,
    pub summary: &'static str,
    pub leader_summary: &'static str,
    pub personal: Modifier,
    pub leader: Modifier,
}

const fn s(
    tier: u8,
    pool: &'static str,
    earned_by: &'static str,
    summary: &'static str,
    leader_summary: &'static str,
    personal: Modifier,
    leader: Modifier,
) -> EpithetSpec {
    EpithetSpec { tier, pool, earned_by, summary, leader_summary, personal, leader }
}

const Z: Modifier = Modifier::ZERO;

const SPECS: [EpithetSpec; 46] = [
    s(1, "epithet/t1/quickpaw", "Early building skill", "+8% steady", "Pond: +3% steady", Modifier { steady: 0.08, ..Z }, Modifier { steady: 0.03, ..Z }),
    s(1, "epithet/t1/sharpchip", "Early felling skill", "+5% work", "Pond: +2% work", Modifier { work: 0.05, ..Z }, Modifier { work: 0.02, ..Z }),
    s(1, "epithet/t1/swiftgrazer", "Early foraging skill", "-5% hunger", "Pond: -2% hunger", Modifier { hunger: -0.05, ..Z }, Modifier { hunger: -0.02, ..Z }),
    s(1, "epithet/t1/surefoot", "Early hauling skill", "+8% load ease", "Pond: +3% load ease", Modifier { load_ease: 0.08, ..Z }, Modifier { load_ease: 0.03, ..Z }),
    s(1, "epithet/t1/mudslinger", "Early mud digging skill", "+5% swim", "Pond: +2% swim", Modifier { move_swim: 0.05, ..Z }, Modifier { move_swim: 0.02, ..Z }),
    s(1, "epithet/t1/stonepicker", "Early pebbling skill", "+6% load", "Pond: +3% load", Modifier { load: 0.06, ..Z }, Modifier { load: 0.03, ..Z }),
    s(1, "epithet/t1/sproutkeeper", "Early planting skill", "+8% planted growth", "Pond: +4% planted growth", Modifier { plant_growth: 0.08, ..Z }, Modifier { plant_growth: 0.04, ..Z }),
    s(1, "epithet/t1/patchpaw", "Early mending skill", "+6% rest", "Pond: +3% rest", Modifier { rest: 0.06, ..Z }, Modifier { rest: 0.03, ..Z }),
    s(1, "epithet/t1/watchful", "Early sentry skill", "+10% wolf sight", "Pond: +4% wolf sight", Modifier { sight: 0.10, ..Z }, Modifier { sight: 0.04, ..Z }),
    s(1, "epithet/t1/poler", "Early rafting skill", "+6% swim", "Pond: +3% swim", Modifier { move_swim: 0.06, ..Z }, Modifier { move_swim: 0.03, ..Z }),
    s(1, "epithet/t1/stoutheart", "Stout trait and experience", "+6% load", "Pond: +3% load", Modifier { load: 0.06, ..Z }, Modifier { load: 0.03, ..Z }),
    s(1, "epithet/t1/swifttail", "Broad-tailed trait and experience", "+6% swim", "Pond: +3% swim", Modifier { move_swim: 0.06, ..Z }, Modifier { move_swim: 0.03, ..Z }),
    s(1, "epithet/t1/thickcoat", "Thick-coated trait and experience", "-8% cold harm", "Pond: -3% cold harm", Modifier { cold: -0.08, ..Z }, Modifier { cold: -0.03, ..Z }),
    s(1, "epithet/t1/keeneye", "Keen trait and experience", "+8% learning", "Pond: +4% learning", Modifier { learn: 0.08, ..Z }, Modifier { learn: 0.04, ..Z }),

    s(2, "epithet/t2/damwright", "Mastery of dam building", "+10% work", "Pond: +5% work", Modifier { work: 0.10, ..Z }, Modifier { work: 0.05, ..Z }),
    s(2, "epithet/t2/lodgebuilder", "Mastery of colony building", "+15% steady", "Pond: +6% steady", Modifier { steady: 0.15, ..Z }, Modifier { steady: 0.06, ..Z }),
    s(2, "epithet/t2/timberjack", "Mastery of felling trees", "+10% load", "Pond: +5% load", Modifier { load: 0.10, ..Z }, Modifier { load: 0.05, ..Z }),
    s(2, "epithet/t2/foragewise", "Mastery of foraging", "-8% hunger", "Pond: -4% hunger", Modifier { hunger: -0.08, ..Z }, Modifier { hunger: -0.04, ..Z }),
    s(2, "epithet/t2/deepdiver", "Mastery of water foraging", "+10% swim", "Pond: +5% swim", Modifier { move_swim: 0.10, ..Z }, Modifier { move_swim: 0.05, ..Z }),
    s(2, "epithet/t2/packhorse", "Mastery of hauling", "+18% load ease", "Pond: +8% load ease", Modifier { load_ease: 0.18, ..Z }, Modifier { load_ease: 0.08, ..Z }),
    s(2, "epithet/t2/rafter", "Mastery of rafting", "+12% load", "Pond: +6% load", Modifier { load: 0.12, ..Z }, Modifier { load: 0.06, ..Z }),
    s(2, "epithet/t2/greenthumb", "Mastery of planting", "+15% planted growth", "Pond: +8% planted growth", Modifier { plant_growth: 0.15, ..Z }, Modifier { plant_growth: 0.08, ..Z }),
    s(2, "epithet/t2/mender", "Mastery of mending", "+10% rest", "Pond: +5% rest", Modifier { rest: 0.10, ..Z }, Modifier { rest: 0.05, ..Z }),
    s(2, "epithet/t2/warden", "Mastery of keeping watch", "+16% wolf sight", "Pond: +8% wolf sight", Modifier { sight: 0.16, ..Z }, Modifier { sight: 0.08, ..Z }),
    s(2, "epithet/t2/stonewright", "Mastery of pebbling", "+8% work", "Pond: +4% work", Modifier { work: 0.08, ..Z }, Modifier { work: 0.04, ..Z }),
    s(2, "epithet/t2/muddelver", "Mastery of mud digging", "+10% work", "Pond: +4% work", Modifier { work: 0.10, ..Z }, Modifier { work: 0.04, ..Z }),

    s(3, "deed/dam", "Major dam construction", "+18% work", "Pond: +10% work", Modifier { work: 0.18, ..Z }, Modifier { work: 0.10, ..Z }),
    s(3, "deed/canal", "Major canal excavation", "+18% swim", "Pond: +10% swim", Modifier { move_swim: 0.18, ..Z }, Modifier { move_swim: 0.10, ..Z }),
    s(3, "deed/basin", "Major dug pond excavation", "+18% work", "Pond: +10% work", Modifier { work: 0.18, ..Z }, Modifier { work: 0.10, ..Z }),
    s(3, "deed/lodges", "Built many lodges", "+15% rest", "Pond: +12% rest", Modifier { rest: 0.15, ..Z }, Modifier { rest: 0.12, ..Z }),
    s(3, "deed/leaks", "Sealed many dam leaks", "+25% steady", "Pond: +12% steady", Modifier { steady: 0.25, ..Z }, Modifier { steady: 0.12, ..Z }),
    s(3, "deed/great_trees", "Felled mighty timber", "+20% load", "Pond: +10% load", Modifier { load: 0.20, ..Z }, Modifier { load: 0.10, ..Z }),
    s(3, "deed/grown", "Raised a mature forest", "+35% planted growth", "Pond: +20% planted growth", Modifier { plant_growth: 0.35, ..Z }, Modifier { plant_growth: 0.20, ..Z }),
    s(3, "deed/winter_food", "Fed the colony through winter", "-20% cold harm", "Pond: -15% cold harm", Modifier { cold: -0.20, ..Z }, Modifier { cold: -0.15, ..Z }),
    s(3, "deed/to_cache", "Major colony provisioner", "-15% hunger", "Pond: -10% hunger", Modifier { hunger: -0.15, ..Z }, Modifier { hunger: -0.10, ..Z }),
    s(3, "deed/rafted", "Master of river trade and swimming", "+25% load ease", "Pond: +15% load ease", Modifier { load_ease: 0.25, ..Z }, Modifier { load_ease: 0.15, ..Z }),
    s(3, "deed/wolves", "Defended against many wolves", "+30% wolf sight", "Pond: +20% wolf sight", Modifier { sight: 0.30, ..Z }, Modifier { sight: 0.20, ..Z }),
    s(3, "deed/kits", "Raised a great family", "+8% mood", "Pond: +20% crowd calm", Modifier { mood: 0.08, ..Z }, Modifier { crowd_ease: 0.20, ..Z }),

    s(4, "legend/great_builder", "Historic legend of colony architecture", "+25% work", "Pond: +15% work", Modifier { work: 0.25, ..Z }, Modifier { work: 0.15, ..Z }),
    s(4, "legend/valley_shaper", "Historic legend of canals, ponds, and dams", "+25% swim", "Pond: +15% swim", Modifier { move_swim: 0.25, ..Z }, Modifier { move_swim: 0.15, ..Z }),
    s(4, "legend/living_forest", "Historic legend of reforestation", "+50% planted growth", "Pond: +30% planted growth", Modifier { plant_growth: 0.50, ..Z }, Modifier { plant_growth: 0.30, ..Z }),
    s(4, "legend/wintershield", "Historic legend of winter survival", "-30% cold harm", "Pond: -20% cold harm", Modifier { cold: -0.30, ..Z }, Modifier { cold: -0.20, ..Z }),
    s(4, "legend/wolfscourge", "Historic legend of colony watch", "+40% wolf sight", "Pond: +25% wolf sight", Modifier { sight: 0.40, ..Z }, Modifier { sight: 0.25, ..Z }),
    s(4, "legend/river_king", "Historic legend of pond leadership", "+12% mood", "Pond: +25% crowd calm", Modifier { mood: 0.12, ..Z }, Modifier { crowd_ease: 0.25, ..Z }),
    s(4, "legend/first_father", "Historic legend of lineage and elders", "+25% healing", "Pond: +18% healing", Modifier { heal: 0.25, ..Z }, Modifier { heal: 0.18, ..Z }),
    s(4, "legend/grand_navigator", "Historic legend of river rafting", "+30% load", "Pond: +18% load", Modifier { load: 0.30, ..Z }, Modifier { load: 0.18, ..Z }),
];

impl EpithetKind {
    pub const TIER1: [EpithetKind; 14] = [
        Self::Quickpaw, Self::Sharpchip, Self::Swiftgrazer, Self::Surefoot,
        Self::Mudslinger, Self::Stonepicker, Self::Sproutkeeper, Self::Patchpaw,
        Self::Watchful, Self::Poler, Self::Stoutheart, Self::Swifttail,
        Self::Thickcoat, Self::Keeneye,
    ];

    pub fn spec(self) -> &'static EpithetSpec { &SPECS[self as usize] }
    pub fn tier(self) -> u8 { self.spec().tier }
}

pub fn genetic_mods(traits: &[GeneticTrait], outbred: bool) -> Modifier {
    let base = if outbred { Modifier { heal: 0.08, ..Z } } else { Z };
    traits.iter().fold(base, |acc, t| acc.add(t.personal()))
}

pub fn epithet_mods(epithets: &[Epithet]) -> Modifier {
    epithets.iter().fold(Z, |acc, e| acc.add(e.kind.spec().personal))
}

pub fn leader_aura(leader: &Beaver) -> Modifier {
    let base = leader.genetic_traits.iter().fold(Z, |acc, t| acc.add(t.leader()));
    leader.epithets.iter().fold(base, |acc, e| acc.add(e.kind.spec().leader))
}

pub fn beaver_mods(b: &Beaver, pond_aura: Modifier) -> Modifier {
    genetic_mods(&b.genetic_traits, b.outbred).add(epithet_mods(&b.epithets)).add(pond_aura)
}
