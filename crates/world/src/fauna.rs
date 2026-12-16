use crate::calendar::{Season, year_phase};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Species { NorthAmericanBeaver, EurasianBeaver, WhiteTailedDeer, RoeDeer, RedDeer, Moose, SnowshoeHare, EuropeanBrownHare, MountainHare, AmericanRobin, BeltedKingfisher, CanadaJay, WhiteThroatedDipper, GreyWagtail, CommonSandpiper, GrayWolf, EasternCoyote, EurasianLynx }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Diet { Browse, Insects, Fish, StreamPrey, Omnivore, Meat }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Habitat { Woodland, Open, Wetland, Shore, Stream }

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PredatorSpec {
    pub species: Species,
    pub prey: Vec<Species>,
    pub prefer_beavers: bool,
    pub limit: usize,
    pub hunt_range: f32,
    pub warning_range: f32,
    pub roam_speed: f32,
    pub chase_speed: f32,
    pub chase_days: f64,
    pub rest_days: f64,
    pub roam_radius: f32,
    pub description: String,
}

pub fn validate_predators(rows: &[PredatorSpec]) -> Result<(), String> {
    for species in Species::ALL.into_iter().filter(|s| s.predator()) {
        if rows.iter().filter(|r| r.species == species).count() != 1 {
            return Err(format!("predators: exactly one profile required for {}", species.name()));
        }
    }
    for r in rows {
        if !r.species.predator() || !(1..=crate::tuning::predators::MAX_WOLVES).contains(&r.limit) || r.prey.is_empty()
            || r.prey.iter().enumerate().any(|(i, p)| p.predator() || r.prey[..i].contains(p))
            || ![r.hunt_range as f64, r.warning_range as f64, r.roam_speed as f64, r.chase_speed as f64,
                r.chase_days, r.rest_days, r.roam_radius as f64].into_iter().all(|v| v.is_finite() && v > 0.0)
            || r.description.is_empty() {
            return Err(format!("predators: invalid profile for {}", r.species.name()));
        }
    }
    Ok(())
}

impl Species {
    pub const ALL: [Self; 18] = [Self::NorthAmericanBeaver, Self::EurasianBeaver, Self::WhiteTailedDeer, Self::RoeDeer, Self::RedDeer, Self::Moose, Self::SnowshoeHare, Self::EuropeanBrownHare, Self::MountainHare, Self::AmericanRobin, Self::BeltedKingfisher, Self::CanadaJay, Self::WhiteThroatedDipper, Self::GreyWagtail, Self::CommonSandpiper, Self::GrayWolf, Self::EasternCoyote, Self::EurasianLynx];
    pub fn index(self) -> usize { self as usize }
    pub fn name(self) -> &'static str { ["North American beaver", "Eurasian beaver", "White-tailed deer", "Roe deer", "Red deer", "Moose", "Snowshoe hare", "European brown hare", "Mountain hare", "American robin", "Belted kingfisher", "Canada jay", "White-throated dipper", "Grey wagtail", "Common sandpiper", "Gray wolf", "Eastern coyote", "Eurasian lynx"][self.index()] }
    pub fn asset(self) -> &'static str { ["north_american_beaver", "eurasian_beaver", "white_tailed_deer", "roe_deer", "red_deer", "moose", "snowshoe_hare", "european_brown_hare", "mountain_hare", "american_robin", "belted_kingfisher", "canada_jay", "white_throated_dipper", "grey_wagtail", "common_sandpiper", "gray_wolf", "eastern_coyote", "eurasian_lynx"][self.index()] }
    pub fn bird(self) -> bool { (9..=14).contains(&self.index()) }
    pub fn hare(self) -> bool { (6..=8).contains(&self.index()) }
    pub fn predator(self) -> bool { self.index() >= 15 }
    pub fn beaver(self) -> bool { self.index() < 2 }
    pub fn size(self) -> f32 { [0.55,0.55,0.90,0.78,1.0,1.0,0.36,0.40,0.36,0.30,0.40,0.35,0.25,0.25,0.30,0.55,0.50,0.48][self.index()] }
    pub fn diet(self) -> Diet {
        match self {
            Self::BeltedKingfisher => Diet::Fish,
            Self::WhiteThroatedDipper => Diet::StreamPrey,
            Self::GreyWagtail | Self::CommonSandpiper => Diet::Insects,
            Self::AmericanRobin | Self::CanadaJay => Diet::Omnivore,
            s if s.predator() => Diet::Meat,
            _ => Diet::Browse,
        }
    }
    pub fn habitat(self) -> Habitat {
        match self {
            Self::BeltedKingfisher | Self::GreyWagtail | Self::CommonSandpiper => Habitat::Shore,
            Self::WhiteThroatedDipper => Habitat::Stream,
            Self::Moose => Habitat::Wetland,
            Self::EuropeanBrownHare | Self::AmericanRobin => Habitat::Open,
            _ => Habitat::Woodland,
        }
    }
    pub fn present(self, days: f64) -> bool {
        match self {
            Self::CommonSandpiper => (0.14..0.65).contains(&year_phase(days)),
            Self::GreyWagtail | Self::BeltedKingfisher => Season::at(days) != Season::Winter,
            _ => true,
        }
    }
    pub fn awake(self, days: f64) -> bool {
        let hour = days.rem_euclid(1.0);
        if self.bird() { (0.20..0.82).contains(&hour) }
        else if self.hare() || self.predator() { !(0.35..0.65).contains(&hour) }
        else { true }
    }
    pub fn count(self, map_size: usize) -> usize {
        let base = if self.bird() { 5.0 } else if self.hare() { 8.0 } else if self == Self::Moose { 2.0 } else { 4.0 };
        (base * (map_size as f32 / 512.0).powi(2)).round().max(1.0) as usize
    }
    pub fn paces(self) -> (f32,f32) {
        if self.bird() { (25.0,116.7) } else if self.hare() { (10.0,46.7) } else if self==Self::Moose { (6.0,40.0) } else { (7.5,50.0) }
    }
    pub fn beaver_fear(self) -> f32 { if self.bird() { 6.0 } else if self.hare() { 9.0 } else { 3.0 } }
    pub fn appetite(self) -> f32 { if self.bird() { 0.6 } else if self.hare() { 1.8 } else if self==Self::Moose { 8.0 } else { 4.0 } }
    pub fn prey(self) -> bool { self.hare() || matches!(self, Self::WhiteTailedDeer | Self::RoeDeer | Self::RedDeer) }
    pub fn predation(self) -> &'static PredatorSpec {
        crate::content::content().predators.iter().find(|r| r.species == self).expect("predator profile")
    }
    pub fn hunts(self, prey: Self) -> bool { self.predator() && self.predation().prey.contains(&prey) }
    pub fn hunt_range(self) -> f32 { self.predation().hunt_range }
    pub fn warning_range(self) -> f32 { self.predation().warning_range }
    pub fn hunts_beavers(self) -> bool { self.predator() && self.predation().prey.iter().any(|s| s.beaver()) }
    pub fn predator_speed(self, chase: bool) -> f32 {
        let p = self.predation();
        if chase { p.chase_speed } else { p.roam_speed }
    }
    pub fn prey_label(self) -> &'static str {
        &self.predation().description
    }
}

pub fn roster(map: &str) -> &'static [Species] {
    use Species::*;
    match map {
        "flambeau_bends" => &[NorthAmericanBeaver,WhiteTailedDeer,SnowshoeHare,AmericanRobin,BeltedKingfisher,GrayWolf],
        "penobscot_forks" => &[NorthAmericanBeaver,WhiteTailedDeer,Moose,SnowshoeHare,BeltedKingfisher,CanadaJay,EasternCoyote],
        "osterdalen_bend" => &[EurasianBeaver,Moose,RoeDeer,MountainHare,WhiteThroatedDipper,CommonSandpiper,EurasianLynx],
        _ => &[EurasianBeaver,RoeDeer,RedDeer,EuropeanBrownHare,WhiteThroatedDipper,GreyWagtail,EurasianLynx],
    }
}

pub fn beaver(map: &str) -> Species { roster(map)[0] }
pub fn predator(map: &str) -> Species { *roster(map).iter().find(|s|s.predator()).unwrap() }
pub fn description(map: &str) -> String { roster(map).iter().map(|s|s.name()).collect::<Vec<_>>().join(" · ") }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shipped_maps_have_distinct_complete_species_rosters() {
        let mut seen=std::collections::HashSet::new();
        for map in crate::maps::all() {
            let animals=roster(&map.id);
            assert!(animals[0].beaver());
            assert_eq!(animals.iter().filter(|s|s.predator()).count(),1);
            assert_eq!(animals.iter().collect::<std::collections::HashSet<_>>().len(),animals.len());
            for &s in animals {seen.insert(s);assert!(description(&map.id).contains(s.name()));}
        }
        assert_eq!(seen.len(),18);
        assert_eq!(beaver("penobscot_forks"),Species::NorthAmericanBeaver);
        assert_eq!(beaver("osterdalen_bend"),Species::EurasianBeaver);
        assert_eq!(predator("penobscot_forks"),Species::EasternCoyote);
        assert!(!roster("ohe_four_forks").contains(&Species::AmericanRobin));
    }
    #[test]
    fn species_have_seasonal_and_dietary_distinctions() {
        use Species::*;
        assert!(!CommonSandpiper.present(crate::calendar::YEAR_DAYS*0.85));
        assert!(CommonSandpiper.present(crate::calendar::YEAR_DAYS*0.35));
        assert!(CanadaJay.present(crate::calendar::YEAR_DAYS*0.85));
        assert!(GrayWolf.hunts(WhiteTailedDeer));
        assert!(!EasternCoyote.hunts(WhiteTailedDeer));
        assert!(EurasianLynx.hunts(RoeDeer));
        for species in [GrayWolf, EasternCoyote, EurasianLynx] {
            assert!(species.hunts_beavers());
            assert!(species.hunts(NorthAmericanBeaver));
            assert!(species.hunts(EurasianBeaver));
        }
        assert!(GrayWolf.predation().prefer_beavers);
        assert!(!EurasianLynx.predation().prefer_beavers);
        assert!(EurasianLynx.predation().chase_days < GrayWolf.predation().chase_days);
        assert!(AmericanRobin.awake(0.5));
        assert!(!AmericanRobin.awake(0.95));
        assert!(!MountainHare.awake(0.5));
        assert_eq!(BeltedKingfisher.diet(),Diet::Fish);
        assert_eq!(WhiteThroatedDipper.diet(),Diet::StreamPrey);
    }

    #[test]
    fn predator_profiles_reject_missing_species_and_invalid_stats() {
        let mut rows = crate::content::content().predators.clone();
        assert!(validate_predators(&rows).is_ok());
        rows[0].chase_speed = -1.0;
        assert!(validate_predators(&rows).is_err());
        rows = crate::content::content().predators.clone();
        rows.pop();
        assert!(validate_predators(&rows).is_err());
    }
}
