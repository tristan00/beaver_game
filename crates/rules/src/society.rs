use std::collections::BTreeSet;
use crate::buildings::BuildingId;
use crate::colony::{Beaver, Colony};
use crate::tuning::colony::{JOIN_ADULT_SHARE, JOIN_REQUESTS_PER_YEAR};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct RequestId(pub u64);

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct JoinRequest {
    pub id: RequestId,
    pub name: String,
    pub adult: bool,
    pub at: crate::water::Cell,
    pub arrived_day: f64,
    pub candidate: Beaver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Answer {
    Accept,
    TurnAway,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SocietyError {
    NoSuchRequest,
    Colony(String),
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Society {
    pub requests: Vec<JoinRequest>,
    next_id: u64,
    rng: u64,
    #[serde(default)]
    asked: Option<(i64, u32)>,
}

impl Society {
    pub fn pending(&self) -> &[JoinRequest] {
        &self.requests
    }

    pub fn get(&self, id: RequestId) -> Option<&JoinRequest> {
        self.requests.iter().find(|r| r.id == id)
    }

    pub fn answer(&mut self, id: RequestId, a: Answer, colony: &mut Colony, buildings: &[crate::buildings::Building], preferred: Option<&[BuildingId]>) -> Result<(), SocietyError> {
        let i = self.requests.iter().position(|r| r.id == id).ok_or(SocietyError::NoSuchRequest)?;
        if a == Answer::Accept {
            let cand = self.requests[i].candidate.clone();
            colony.admit_candidate(cand, buildings, preferred).map_err(|e| SocietyError::Colony(e.to_string()))?;
        }
        self.requests.remove(i);
        Ok(())
    }

    pub fn raise(&mut self, seed: u64, flora: &str, colony: &mut Colony, buildings: &[crate::buildings::Building], adult: bool, sim_time: f64) -> Result<RequestId, SocietyError> {
        self.newcomers(sim_time, colony, buildings).map_err(|e| SocietyError::Colony(e.into()))?;
        let available = self.available_homes(colony, buildings);
        let home = colony.newcomer_homes(buildings, adult).into_iter().find(|id| available.contains(id))
            .ok_or_else(|| SocietyError::Colony("No free lodge for this newcomer".into()))?;
        let at = buildings.iter().find(|b| b.id == home).unwrap().pos;
        let id = RequestId(self.next_id);
        self.next_id += 1;
        let mut taken: BTreeSet<String> = colony.beavers.iter().map(|b| b.name.clone()).collect();
        taken.extend(self.requests.iter().map(|r| r.name.clone()));
        let name = crate::names::candidate_name(seed, flora, id.0 ^ 0x5EED, &taken);
        let candidate = colony.roll_candidate(adult, name.clone());
        self.requests.push(JoinRequest { id, name, adult, at, arrived_day: sim_time, candidate });
        let year = (sim_time / crate::calendar::YEAR_DAYS).floor() as i64;
        self.asked = Some((year, self.asked.filter(|(y, _)| *y == year).map_or(0, |(_, n)| n) + 1));
        Ok(id)
    }

    fn available_homes(&self, colony: &Colony, buildings: &[crate::buildings::Building]) -> BTreeSet<BuildingId> {
        let mut homes: BTreeSet<_> = colony.newcomer_homes(buildings, true).into_iter().collect();
        for request in &self.requests {
            if let Some(home) = colony.newcomer_homes(buildings, request.adult).into_iter().find(|id| homes.contains(id)) { homes.remove(&home); }
            else { return BTreeSet::new(); }
        }
        homes
    }

    pub fn newcomers(&self, sim_time: f64, colony: &Colony, buildings: &[crate::buildings::Building]) -> Result<u32, &'static str> {
        if colony.beavers.is_empty() || colony.is_collapsed() { return Err("No colony"); }
        let year = (sim_time / crate::calendar::YEAR_DAYS).floor() as i64;
        let remaining = JOIN_REQUESTS_PER_YEAR.saturating_sub(self.asked.filter(|(y, _)| *y == year).map_or(0, |(_, n)| n));
        if remaining == 0 { return Err("Two newcomer offers already arrived this year"); }
        if !colony.housing_waiters(buildings).is_empty() || self.available_homes(colony, buildings).is_empty() { return Err("No free lodge for another newcomer"); }
        Ok(remaining)
    }

    pub fn step(&mut self, seed: u64, flora: &str, dt_days: f32, sim_time: f64, colony: &mut Colony, buildings: &[crate::buildings::Building]) {
        if self.newcomers(sim_time, colony, buildings).is_err() { return; }
        if self.unit() >= JOIN_REQUESTS_PER_YEAR as f32 / crate::calendar::YEAR_DAYS as f32 * dt_days { return; }
        let adult = self.unit() < JOIN_ADULT_SHARE;
        let _ = self.raise(seed, flora, colony, buildings, adult, sim_time);
    }

    fn unit(&mut self) -> f32 {
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
}

pub fn work_speed(mood: f32) -> f32 {
    use crate::tuning::colony::{WORK_MOOD_BASE, WORK_MOOD_SCALE};
    WORK_MOOD_BASE + WORK_MOOD_SCALE * mood.clamp(0.0, 1.0)
}
