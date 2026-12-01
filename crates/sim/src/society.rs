include!(concat!(env!("OUT_DIR"), "/society_constants.rs"));
use std::collections::BTreeSet;
use crate::buildings::BuildingId;
use crate::colony::{Beaver, Colony};
use crate::tuning::colony::{JOIN_ADULT_SHARE, JOIN_MAX_PENDING, JOIN_REQUESTS_PER_YEAR};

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
        let at = buildings.iter().find(|b| b.is_home_ready()).map(|b| b.pos);
        let at = at.ok_or_else(|| SocietyError::Colony("colony has no lodge".into()))?;
        let id = RequestId(self.next_id);
        self.next_id += 1;
        let mut taken: BTreeSet<String> = colony.beavers.iter().map(|b| b.name.clone()).collect();
        taken.extend(self.requests.iter().map(|r| r.name.clone()));
        let name = crate::names::candidate_name(seed, flora, id.0 ^ 0x5EED, &taken);
        let candidate = colony.roll_candidate(adult, name.clone());
        self.requests.push(JoinRequest { id, name, adult, at, arrived_day: sim_time, candidate });
        Ok(id)
    }

    pub fn newcomers(&self, sim_time: f64, colony: &Colony, food_per_head: f32) -> Result<f32, &'static str> {
        if colony.migration_remaining() == 0 {
            return Err("This year's newcomers have joined");
        }
        if colony.beavers.is_empty() || colony.is_collapsed() {
            return Err("No colony");
        }
        if self.requests.len() >= JOIN_MAX_PENDING {
            return Err("A request is waiting");
        }
        if food_per_head < JOIN_MIN_FOOD_PER_HEAD {
            return Err("Too little food a head");
        }
        let year = (sim_time / crate::calendar::YEAR_DAYS).floor() as i64;
        if self.asked.is_some_and(|(y, n)| y == year && n >= crate::colony::MAX_IMMIGRANTS_PER_YEAR) {
            return Err("This year's newcomers have asked");
        }
        Ok(JOIN_REQUESTS_PER_YEAR)
    }

    pub fn days_to_answer(r: &JoinRequest, sim_time: f64) -> f64 {
        (JOIN_EXPIRES_DAYS - (sim_time - r.arrived_day)).max(0.0)
    }

    pub fn step_expired(&mut self, sim_time: f64, colony: &mut Colony, buildings: &crate::buildings::Buildings) {
        if !self.requests.is_empty() {
            let (due, waiting): (Vec<JoinRequest>, Vec<JoinRequest>) = std::mem::take(&mut self.requests).into_iter().partition(|r| sim_time - r.arrived_day >= JOIN_EXPIRES_DAYS);
            self.requests = waiting;
            for r in due {
                let _ = colony.admit_candidate(r.candidate, &buildings.buildings, None);
            }
        }
        if colony.migration_remaining() == 0 {
            self.requests.clear();
        }
    }

    pub fn should_ask(&mut self, dt_days: f32, sim_time: f64, colony: &Colony) -> bool {
        if colony.migration_remaining() == 0 || colony.beavers.is_empty() || colony.is_collapsed() || self.requests.len() >= JOIN_MAX_PENDING {
            return false;
        }
        let year = (sim_time / crate::calendar::YEAR_DAYS).floor() as i64;
        if self.asked.is_some_and(|(y, n)| y == year && n >= crate::colony::MAX_IMMIGRANTS_PER_YEAR) {
            return false;
        }
        self.unit() < JOIN_REQUESTS_PER_YEAR / crate::calendar::YEAR_DAYS as f32 * dt_days
    }

    #[allow(clippy::too_many_arguments)]
    pub fn try_raise(&mut self, seed: u64, flora: &str, sim_time: f64, colony: &mut Colony, buildings: &crate::buildings::Buildings, food_per_head: f32) {
        if food_per_head < JOIN_MIN_FOOD_PER_HEAD {
            return;
        }
        let year = (sim_time / crate::calendar::YEAR_DAYS).floor() as i64;
        let adult = self.unit() < JOIN_ADULT_SHARE;
        if self.raise(seed, flora, colony, &buildings.buildings, adult, sim_time).is_ok() {
            let before = self.asked.filter(|a| a.0 == year).map_or(0, |a| a.1);
            self.asked = Some((year, before + 1));
        }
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
