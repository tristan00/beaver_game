use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;

use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg32;
use crate::buildings::{Building, BuildingId, Buildings, Good, Producer, Use};
pub use crate::content::{Duty, Job};
use crate::grid::Grid;
pub use crate::tuning::colony::*;

pub const DAYS_PER_YEAR: f64 = crate::calendar::YEAR_DAYS;
const SUBSTEP_DAYS: f32 = 0.5;
const EVENT_LOG_CAP: usize = 2000;
const HARM_CAUSES: [DeathCause; 5] = [DeathCause::Starvation, DeathCause::Cold, DeathCause::Injury, DeathCause::Exhaustion, DeathCause::OldAge];

fn old_age_hazard(years: f32) -> f32 {
    if years < OLD_AGE_YEARS { 0.0 } else { OLD_AGE_DEATH_RATE * (OLD_AGE_DEATH_GROWTH * (years - OLD_AGE_YEARS)).exp() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct BeaverId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct FamilyId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Sex { Male, Female }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Stage { Kit, Yearling, Adult }

impl Stage {
    pub fn of_age_days(age: f32) -> Stage { if age < KIT_DAYS { Self::Kit } else if age < ADULT_DAYS { Self::Yearling } else { Self::Adult } }
    pub(crate) fn work_weight(self) -> f32 { match self { Self::Kit => KIT_WORK_WEIGHT, Self::Yearling => YEARLING_WORK_WEIGHT, Self::Adult => 1.0 } }
    pub fn food_weight(self) -> f32 { match self { Self::Kit => KIT_FOOD_WEIGHT, Self::Yearling => YEARLING_FOOD_WEIGHT, Self::Adult => 1.0 } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DeathCause { Starvation, Cold, Injury, Exhaustion, OldAge, Predator }

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ColonyError { InvalidDt(f32), Invalid(String), AlreadyFounded }

impl fmt::Display for ColonyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDt(d) => write!(f, "invalid dt_days: {d} (must be finite and >= 0)"),
            Self::Invalid(m) => write!(f, "invalid argument: {m}"),
            Self::AlreadyFounded => write!(f, "colony already founded"),
        }
    }
}
impl std::error::Error for ColonyError {}

pub trait Landscape {
    fn is_water(&self, x: f32, y: f32) -> bool;
    fn water_distance(&self, x: f32, y: f32) -> f32 {
        if self.is_water(x, y) { return 0.0; }
        let mut r = 1.0;
        while r <= MAX_WATER_SCAN {
            for k in 0..16 {
                let a = k as f32 * std::f32::consts::TAU / 16.0;
                if self.is_water(x + r * a.cos(), y + r * a.sin()) { return r; }
            }
            r += 1.0;
        }
        MAX_WATER_SCAN
    }
}

impl Landscape for Grid<f32> {
    fn is_water(&self, x: f32, y: f32) -> bool {
        x >= 0.0 && y >= 0.0 && self.get(x as usize, y as usize).is_some_and(|d| *d > WATER_DEPTH)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Needs { pub food: f32, pub rest: f32, pub warmth: f32, pub safety: f32, pub social: f32 }
impl Needs {
    fn satisfied() -> Self { Self { food: 1.0, rest: 1.0, warmth: 1.0, safety: 1.0, social: START_SOCIAL } }
    fn mood(&self) -> f32 {
        MOOD_FOOD_WEIGHT * self.food + MOOD_WARMTH_WEIGHT * self.warmth + MOOD_REST_WEIGHT * self.rest + MOOD_SAFETY_WEIGHT * self.safety + MOOD_SOCIAL_WEIGHT * self.social
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Pregnancy { pub father: BeaverId, pub conceived_day: f64, pub due_day: f64, pub litter: u32 }

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Beaver {
    pub id: BeaverId, pub name: String, pub age_days: f32, age_remainder: f64,
    pub sex: Sex, pub family: FamilyId, pub mother: Option<BeaverId>, pub father: Option<BeaverId>, pub mate: Option<BeaverId>,
    pub skills: crate::buildings::PerId<Job, f32>, pub experience: f32, pub needs: Needs, pub mood: f32, pub health: f32,
    pub current_job: Option<Job>, pub lodge: Option<BuildingId>, pub pos: (f32, f32),
    pub stage: Stage, pub resting: bool, #[serde(skip)] pub in_lodge: bool,
    pub last_birth_year: i64, pub pregnancy: Option<Pregnancy>, low_mood_days: f32, harm: [f32; 5],
    #[serde(default)] pub looks: crate::looks::Looks,
    #[serde(default)] pub genetic_traits: Vec<crate::traits::GeneticTrait>,
    #[serde(default)] pub epithets: Vec<crate::traits::Epithet>,
    #[serde(default)] pub outbred: bool,
    #[serde(skip)] pub pond_aura: crate::traits::Modifier,
    #[serde(skip)] pub pond_crowd: f32,
}

impl Beaver {
    pub fn harm(&self) -> [f32; 5] { self.harm }
    pub fn low_mood_days(&self) -> f32 { self.low_mood_days }
    pub fn age_years(&self) -> f32 { self.age_days / DAYS_PER_YEAR as f32 }
    pub fn can_work(&self) -> bool { self.age_days >= WORK_AGE_DAYS }
    pub fn work_weight(&self) -> f32 { if self.can_work() { self.stage.work_weight() } else { 0.0 } }
    pub fn is_young(&self) -> bool { matches!(self.stage, Stage::Kit | Stage::Yearling) }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Family { pub id: FamilyId, pub name: String }

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Event {
    Born { id: BeaverId, family: FamilyId },
    Matured { id: BeaverId, stage: Stage },
    Died { id: BeaverId, cause: DeathCause, at: (f32, f32) },
    Departed { id: BeaverId },
    Immigrated { id: BeaverId },
    NewFamily { family: FamilyId, lodge: BuildingId, a: BeaverId, b: BeaverId },
    Collapsed(CollapseReport),
    LeftHome { id: BeaverId, lodge: BuildingId },
    Epithet { id: BeaverId },
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LoggedEvent { pub day: f64, pub event: Event }
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CollapseCause { Extinct, NoAdults }
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CollapseReport { pub day: f64, pub cause: CollapseCause, pub peak_population: usize, pub deaths: u32, pub departures: u32 }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Stats { pub births: u32, pub deaths: u32, pub departures: u32, pub immigrants: u32, pub peak_population: usize }
#[derive(Clone, Copy, Debug)]
struct Work { job: Job, units: f32, land_len: f32, water_dist: f32 }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rates {
    pub hunger: f32, pub eat_below: f32, pub rest: f32, pub sleep: f32, pub resting: bool,
    pub warmth_to: f32, pub cold: f32, pub insulation: f32, pub safety_to: f32, pub exposure: Option<(f32, f32)>,
    pub social_to: f32, pub mates: usize, pub mood_to: f32, pub mood_health: f32,
    pub harm: [f32; 5], pub heal: f32, pub old_age_death: f32, pub leaves_in: Option<f32>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Colony {
    rng: Pcg32,
    pub time_days: f64,
    next_id: u64,
    pub beavers: Vec<Beaver>,
    pub families: Vec<Family>,
    pub stats: Stats,
    pub immigration_by_year: BTreeMap<i64, u32>,
    pub ancestry: HashMap<BeaverId, (Option<BeaverId>, Option<BeaverId>)>,
    pub events: VecDeque<LoggedEvent>,
    pub events_dropped: u64,
    collapse: Option<CollapseReport>,
    founded: bool,
    pub looks: BTreeMap<BeaverId, crate::looks::Looks>,
    #[serde(default)] pub genetics: BTreeMap<BeaverId, Vec<crate::traits::GeneticTrait>>,
    #[serde(skip)] pub sky: crate::weather::Sky,
    #[serde(skip)] pub holed_up: bool,
}

impl Default for Colony { fn default() -> Self { Self::new(0) } }

fn lodge_insulation(buildings: &[Building], depth: &Grid<f32>, b: &Beaver) -> f32 {
    b.lodge.and_then(|id| buildings.iter().find(|x| x.id == id && x.is_home_ready()))
        .map_or(OPEN_INSULATION, |l| OPEN_INSULATION + LODGE_INSULATION * l.home_condition(depth))
}
fn insulation(buildings: &[Building], depth: &Grid<f32>, b: &Beaver) -> f32 {
    if b.in_lodge { lodge_insulation(buildings, depth, b) } else { OPEN_INSULATION }
}
fn rest_per_day(b: &Beaver, worked: f32, sleep: f32) -> f32 { -TIRE_RATE * crate::growth::tire_x(b) * worked + LODGE_REST_RATE * (1.0 - worked) * sleep }
fn warmth_target(cold: f32, ins: f32) -> f32 { 1.0 - cold * (1.0 - ins) }
fn social_target(mates: usize) -> f32 { (SOCIAL_BASE + SOCIAL_PER_MATE * mates as f32).min(1.0) }
fn work_safety(land_len: f32, water_dist: f32) -> f32 {
    (1.0 - SAFETY_EXPOSURE_SCALE * (WORK_EXPOSURE_BASE + WORK_EXPOSURE_PER_LAND_CELL * land_len + WORK_EXPOSURE_PER_WATER_DIST * water_dist.min(MAX_WATER_SCAN))).clamp(SAFETY_MIN, 1.0)
}
fn mood_target(b: &Beaver) -> f32 {
    (b.needs.mood() * (MOOD_HEALTH_BASE + MOOD_HEALTH_SCALE * b.health) + crate::growth::mood_delta(b)).clamp(0.0, 1.0)
}
fn harm_per_day(b: &Beaver) -> [f32; 5] {
    let (n, frail, years) = (&b.needs, if b.stage == Stage::Kit { KIT_FRAILTY } else { 1.0 }, b.age_years());
    let on = |h: bool, r: f32| if h { r } else { 0.0 };
    [on(n.food < STARVE_BELOW, STARVE_RATE * frail), on(n.warmth < FREEZE_BELOW, FREEZE_RATE * frail * crate::growth::cold_x(b)), 0.0,
     on(n.rest < EXHAUST_BELOW, EXHAUST_RATE), on(years > OLD_AGE_YEARS, OLD_AGE_RATE * (years - OLD_AGE_YEARS))]
}
fn heals(b: &Beaver, harm: &[f32; 5]) -> bool { harm[..4].iter().all(|h| *h == 0.0) && b.needs.food > HEAL_ABOVE && b.needs.warmth > HEAL_ABOVE }
fn day_of_year(t: f64) -> f64 { t.rem_euclid(DAYS_PER_YEAR) }

impl Colony {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Pcg32::seed_from_u64(seed ^ 0xC0_10_4E), time_days: 0.0, next_id: 1,
            beavers: Vec::new(), families: Vec::new(), stats: Stats::default(),
            immigration_by_year: Default::default(), ancestry: HashMap::new(), events: VecDeque::new(),
            events_dropped: 0, collapse: None, founded: false,
            looks: Default::default(), genetics: Default::default(), sky: Default::default(), holed_up: false,
        }
    }

    pub fn population(&self) -> usize { self.beavers.len() }
    pub fn count_stage(&self, stage: Stage) -> usize { self.beavers.iter().filter(|b| b.stage == stage).count() }
    pub fn beaver(&self, id: BeaverId) -> Option<&Beaver> {
        self.beavers.binary_search_by_key(&id, |b| b.id).ok().map(|i| &self.beavers[i])
            .or_else(|| self.beavers.iter().find(|b| b.id == id))
    }
    pub fn family(&self, id: FamilyId) -> Option<&Family> { self.families.iter().find(|f| f.id == id) }
    pub fn lodge_family(&self, id: BuildingId) -> Option<FamilyId> { self.beavers.iter().find(|b| b.lodge == Some(id)).map(|b| b.family) }
    pub fn is_founded(&self) -> bool { self.founded }
    pub fn is_collapsed(&self) -> bool { self.collapse.is_some() }
    pub fn take_events(&mut self) -> Vec<LoggedEvent> { self.events.drain(..).collect() }
    pub(crate) fn lives_with_parent(&self, b: &Beaver) -> bool {
        b.lodge.is_some() && [b.mother, b.father].into_iter().flatten().any(|p| self.beaver(p).is_some_and(|p| p.lodge == b.lodge))
    }

    fn lodge_occupancy(&self) -> HashMap<BuildingId, (usize, FamilyId)> {
        let mut occ = HashMap::new();
        for b in &self.beavers {
            if let Some(l) = b.lodge {
                occ.entry(l).and_modify(|e: &mut (usize, FamilyId)| e.0 += 1).or_insert((1, b.family));
            }
        }
        occ
    }

    pub fn arrive(&mut self, pos: (f32, f32), land: &dyn Landscape) -> Result<FamilyId, ColonyError> {
        if self.founded { return Err(ColonyError::AlreadyFounded); }
        if !(pos.0.is_finite() && pos.1.is_finite()) { return Err(ColonyError::Invalid("founding position must be finite".into())); }
        if land.is_water(pos.0, pos.1) { return Err(ColonyError::Invalid("founding position is in water".into())); }
        let (year, fam) = (DAYS_PER_YEAR as f32, self.new_family());
        let father = self.spawn(Sex::Male, FOUNDER_ADULT_AGE_YEARS * year, fam, None, pos, None, None);
        let mother = self.spawn(Sex::Female, FOUNDER_ADULT_AGE_YEARS * year, fam, None, pos, None, None);
        self.set_mates(father, mother);
        let litter = MIN_LITTER + self.range(LITTER_SPREAD);
        if let Some(m) = self.beavers.iter_mut().find(|b| b.id == mother) {
            m.pregnancy = Some(Pregnancy { father, conceived_day: -FOUNDER_PREGNANCY_DAYS, due_day: GESTATION_DAYS - FOUNDER_PREGNANCY_DAYS, litter });
        }
        for sex in [Sex::Male, Sex::Female] {
            self.spawn(sex, FOUNDER_YEARLING_AGE_YEARS * year, fam, None, pos, Some(father), Some(mother));
        }
        (self.founded, self.stats.peak_population) = (true, self.beavers.len());
        Ok(fam)
    }

    pub fn house_homeless(&mut self, buildings: &[Building]) {
        let mut occ = self.lodge_occupancy();
        for b in self.beavers.iter_mut().filter(|b| b.lodge.is_none()) {
            let pick = buildings.iter()
                .filter(|l| l.is_home_ready())
                .filter(|l| match occ.get(&l.id) {
                    Some(&(n, fam)) => fam == b.family && n < LODGE_CAPACITY,
                    None => true,
                })
                .min_by_key(|l| (occ.get(&l.id).is_none(), l.id));
            if let Some(l) = pick {
                b.lodge = Some(l.id);
                occ.entry(l.id).and_modify(|e| e.0 += 1).or_insert((1, b.family));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step_with_stores(
        &mut self,
        dt_days: f32,
        land: &dyn Landscape,
        buildings: &mut Buildings,
        depth: &Grid<f32>,
        piles: &mut crate::piles::Piles,
        ponds: &crate::ponds::Ponds,
        slot_jobs: &HashMap<BeaverId, (Job, bool)>,
    ) -> Result<(), ColonyError> {
        if !dt_days.is_finite() || dt_days < 0.0 { return Err(ColonyError::InvalidDt(dt_days)); }
        let mut left = dt_days;
        while left > 0.0 { let dt = left.min(SUBSTEP_DAYS); self.tick(dt, land, buildings, depth, piles, ponds, slot_jobs); left -= dt; }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn tick(
        &mut self,
        dt: f32,
        land: &dyn Landscape,
        buildings: &mut Buildings,
        depth: &Grid<f32>,
        piles: &mut crate::piles::Piles,
        ponds: &crate::ponds::Ponds,
        slot_jobs: &HashMap<BeaverId, (Job, bool)>,
    ) {
        self.time_days += dt as f64;
        if !self.founded { return; }
        let sky = self.sky.at(self.time_days);
        let cold = crate::weather::cold(sky.feels_c);
        let has_lodge = buildings.buildings.iter().any(|b| b.kind.is_home() && b.is_complete());
        self.holed_up = has_lodge && (sky.bitter() || (self.holed_up && sky.feels_c <= crate::weather::COME_OUT_FEELS_C));
        if self.holed_up { for b in &mut self.beavers { b.resting = true; } }
        self.adopt_orphans(&buildings.buildings, depth);
        let plan = self.plan_work(dt, land, slot_jobs);
        for (b, work) in self.beavers.iter_mut().zip(&plan) {
            b.current_job = work.map(|w| w.job);
            if let Some(w) = work {
                let lx = crate::growth::learn_x(b);
                let s = &mut b.skills[w.job];
                *s = (*s + w.units * SKILL_GAIN * lx * (1.0 - *s)).min(1.0);
                crate::growth::learn(b, w.units);
                b.needs.safety += (work_safety(w.land_len, w.water_dist) - b.needs.safety) * (SAFETY_RATE * dt).min(1.0);
            }
        }
        self.teach_young(dt);
        self.update_needs(dt, cold, buildings, depth, piles, ponds);
        self.age_and_stage(dt);
        self.remove_dead(dt, buildings.stores.amount(Good::food()));
        self.pair_and_disperse(&buildings.buildings);
        self.leave_home(&buildings.buildings);
        self.births(dt, buildings, depth, ponds);
        self.depart_unhappy(buildings.stores.amount(Good::food()));
        let live: HashSet<FamilyId> = self.beavers.iter().map(|b| b.family).collect();
        self.families.retain(|f| live.contains(&f.id));
        self.check_collapse();
    }

    fn plan_work(&self, dt: f32, land: &dyn Landscape, slot_jobs: &HashMap<BeaverId, (Job, bool)>) -> Vec<Option<Work>> {
        self.beavers.iter().map(|b| {
            let job = slot_jobs.get(&b.id).filter(|(_, w)| *w && b.can_work() && !b.resting)?.0;
            let units = dt * WORK_FRACTION * b.work_weight() * (WORK_REST_BASE + WORK_REST_SCALE * b.needs.rest)
                * (WORK_HEALTH_BASE + WORK_HEALTH_SCALE * b.health) * crate::society::work_speed(b.mood);
            Some(Work { job, units, land_len: if land.is_water(b.pos.0, b.pos.1) { 0.0 } else { 1.0 }, water_dist: land.water_distance(b.pos.0, b.pos.1) })
        }).collect()
    }

    fn teach_young(&mut self, dt: f32) {
        let lessons: Vec<_> = self.beavers.iter().enumerate().filter_map(|(i, b)| {
            let lodge = b.lodge.filter(|_| b.is_young())?;
            let job = self.beavers.iter().filter(|m| m.id != b.id && m.lodge == Some(lodge) && !m.is_young()).find_map(|m| m.current_job)?;
            Some((i, job))
        }).collect();
        for (i, job) in lessons {
            let s = &mut self.beavers[i].skills[job];
            *s = (*s + dt * YOUNG_LEARN_RATE * (1.0 - *s)).min(1.0);
        }
    }

    pub fn rates(&self, id: BeaverId, land: &dyn Landscape, buildings: &[Building], depth: &Grid<f32>) -> Option<Rates> {
        let b = self.beaver(id)?;
        let (ins, cold) = (insulation(buildings, depth, b), crate::weather::cold(self.sky.at(self.time_days).feels_c));
        let (worked, sleep) = (if b.current_job.is_some() { WORK_FRACTION } else { IDLE_FRACTION }, lodge_insulation(buildings, depth, b).max(OPEN_REST));
        let rest = rest_per_day(b, worked, sleep) + if b.resting { RESTING_RECOVERY * sleep * crate::growth::rest_recovery_x(b) } else { 0.0 };
        let exposure = b.current_job.map(|_| (if land.is_water(b.pos.0, b.pos.1) { 0.0 } else { 1.0 }, land.water_distance(b.pos.0, b.pos.1)));
        let mates = b.lodge.map_or(0, |l| self.beavers.iter().filter(|m| m.id != b.id && m.lodge == Some(l)).count()).min(SOCIAL_MAX_MATES);
        let harm = harm_per_day(b);
        Some(Rates {
            hunger: HUNGER_PER_DAY * crate::growth::hunger_x(b), eat_below: EAT_BELOW, rest, sleep, resting: b.resting,
            warmth_to: warmth_target(cold, ins), cold, insulation: ins,
            safety_to: exposure.map_or(IDLE_SAFETY.min(1.0), |(l, d)| work_safety(l, d)), exposure,
            social_to: social_target(mates), mates, mood_to: mood_target(b), mood_health: MOOD_HEALTH_BASE + MOOD_HEALTH_SCALE * b.health,
            harm, heal: if heals(b, &harm) { HEAL_RATE * crate::growth::heal_x(b) } else { 0.0 },
            old_age_death: old_age_hazard(b.age_years()),
            leaves_in: (b.stage != Stage::Kit && b.mood < LOW_MOOD_BELOW).then(|| (DEPARTURE_BAD_MOOD_DAYS - b.low_mood_days).max(0.0)),
        })
    }

    fn update_needs(&mut self, dt: f32, cold: f32, buildings: &mut Buildings, depth: &Grid<f32>, piles: &mut crate::piles::Piles, ponds: &crate::ponds::Ponds) {
        let occ = self.lodge_occupancy();
        let (blds, stores) = (&buildings.buildings, &mut buildings.stores);
        let food = Good::food();
        let mut food_stores: BTreeMap<crate::ponds::PondId, Vec<BuildingId>> = BTreeMap::new();
        if stores.stock_of(crate::agents::SUPPLIES, food) > 0.0 {
            food_stores.entry(ponds.building_pond_of(crate::agents::SUPPLIES)).or_default().push(crate::agents::SUPPLIES);
        }
        for docks in [false, true] {
            for b in blds {
                if b.is_complete() && b.kind.docks_rafts() == docks && crate::agents::accepts(b.kind, food) && stores.stock_of(b.id, food) > 0.0 {
                    food_stores.entry(ponds.building_pond_of(b.id)).or_default().push(b.id);
                }
            }
        }
        for b in &mut self.beavers {
            let (ins, sleep) = (insulation(blds, depth, b), lodge_insulation(blds, depth, b).max(OPEN_REST));
            let worked = if b.current_job.is_some() { WORK_FRACTION } else { IDLE_FRACTION };
            let (rest_chg, hunger) = (rest_per_day(b, worked, sleep), HUNGER_PER_DAY * crate::growth::hunger_x(b));
            b.needs.food = (b.needs.food - hunger * dt).max(0.0);
            if b.needs.food < EAT_BELOW {
                let w = b.stage.food_weight();
                let need = (1.0 - b.needs.food) * w;
                let use_kind = Use::eaten_by(b.stage);
                let pid = ponds.beaver_pond_of(b.id);
                let mut from_store = 0.0;
                if let Some(owners) = food_stores.get(&pid) {
                    for &owner in owners {
                        let want = need - from_store;
                        if want <= 1e-4 { break; }
                        from_store += stores.withdraw_from_for(owner, pid, food, want, use_kind);
                    }
                }
                let mut from_pile = 0.0;
                if need - from_store > 1e-4 {
                    let (booked, unbooked) = piles.take_good_where(food, need - from_store, |c| ponds.cell_pond(c) == pid);
                    if unbooked > 0.0 { stores.book_delivery(pid, food, unbooked, Some(Producer::Other), use_kind); }
                    if booked > 0.0 { stores.book_used(pid, food, booked, use_kind); }
                    from_pile = booked + unbooked;
                }
                b.needs.food = (b.needs.food + (from_store + from_pile) / w).min(1.0);
            }
            b.needs.rest = (b.needs.rest + rest_chg * dt).clamp(0.0, 1.0);
            if b.resting {
                b.needs.rest = (b.needs.rest + RESTING_RECOVERY * sleep * crate::growth::rest_recovery_x(b) * dt).min(1.0);
                b.resting = self.holed_up || b.needs.rest < RESUME_WORK_REST;
            } else if b.needs.rest < EXHAUSTED_REST { b.resting = true; }
            b.needs.warmth += (warmth_target(cold, ins) - b.needs.warmth) * (WARMTH_RATE * dt).min(1.0);
            if b.current_job.is_none() { b.needs.safety += (IDLE_SAFETY.min(1.0) - b.needs.safety) * (SAFETY_RATE * dt).min(1.0); }
            let mates = b.lodge.map_or(0, |l| occ.get(&l).map_or(1, |e| e.0) - 1).min(SOCIAL_MAX_MATES);
            b.needs.social += (social_target(mates) - b.needs.social) * (SOCIAL_RATE * dt).min(1.0);
            let harm = harm_per_day(b);
            for (k, r) in harm.iter().enumerate() { b.harm[k] += r * dt; }
            b.health -= harm.iter().sum::<f32>() * dt;
            if b.health > 0.0 && heals(b, &harm) { b.health += HEAL_RATE * crate::growth::heal_x(b) * dt; }
            b.health = b.health.min(1.0);
            b.mood += (mood_target(b) - b.mood) * (MOOD_RATE * dt).min(1.0);
            b.low_mood_days = if b.mood < LOW_MOOD_BELOW { b.low_mood_days + dt } else { 0.0 };
        }
        if !self.sky.at(self.time_days).ground_frozen() {
            for (owner, amt) in stores.inventory.owners_of(food) {
                let spoiled = (amt * FOOD_SPOILAGE * dt).min(amt);
                if spoiled > 0.0 {
                    stores.withdraw_from_for(owner, ponds.building_pond_of(owner), food, spoiled, Use::Spoiled);
                }
            }
        }
    }

    fn age_and_stage(&mut self, dt: f32) {
        let mut matured = Vec::new();
        for b in &mut self.beavers {
            let exact = b.age_days as f64 + b.age_remainder + dt as f64;
            (b.age_days, b.age_remainder) = (exact as f32, exact - (exact as f32) as f64);
            let s = Stage::of_age_days(b.age_days);
            if s != b.stage { b.stage = s; matured.push((b.id, s)); }
        }
        for (id, stage) in matured { self.log(Event::Matured { id, stage }); }
    }

    fn remove_dead(&mut self, dt: f32, food: f32) {
        let worn: Vec<bool> = self.beavers.iter().map(|b| b.age_years()).collect::<Vec<_>>().into_iter().map(|y| {
            let h = old_age_hazard(y);
            h > 0.0 && self.unit() < 1.0 - (-h * dt / DAYS_PER_YEAR as f32).exp()
        }).collect();
        let dead: Vec<_> = self.beavers.iter().zip(worn).filter_map(|(b, w)| {
            if w { Some((b.id, DeathCause::OldAge, b.pos)) }
            else if b.health <= 0.0 {
                let (k, _) = b.harm.iter().enumerate().max_by(|a, c| a.1.total_cmp(c.1)).expect("non-empty");
                Some((b.id, HARM_CAUSES[k], b.pos))
            } else { None }
        }).collect();
        self.trace_last_state("DYING", &dead.iter().map(|d| (d.0, format!("{:?}", d.1))).collect::<Vec<_>>(), food);
        self.stats.deaths += dead.len() as u32;
        self.remove_beavers(&dead.iter().map(|d| d.0).collect::<Vec<_>>());
        for (id, cause, at) in dead { self.log(Event::Died { id, cause, at }); }
    }

    pub fn kill(&mut self, id: BeaverId, cause: DeathCause) -> bool {
        let Some(at) = self.beaver(id).map(|b| b.pos) else { return false };
        self.trace_last_state("DYING", &[(id, format!("{cause:?}"))], 0.0);
        self.stats.deaths += 1;
        self.remove_beavers(&[id]);
        self.log(Event::Died { id, cause, at });
        true
    }

    fn depart_unhappy(&mut self, food: f32) {
        let leaving: Vec<BeaverId> = self.beavers.iter().filter(|b| b.stage != Stage::Kit && b.low_mood_days >= DEPARTURE_BAD_MOOD_DAYS).map(|b| b.id).collect();
        self.trace_last_state("DEPARTING", &leaving.iter().map(|&id| (id, "low mood".into())).collect::<Vec<_>>(), food);
        self.stats.departures += leaving.len() as u32;
        self.remove_beavers(&leaving);
        for id in leaving { self.log(Event::Departed { id }); }
    }

    fn trace_last_state(&self, what: &str, who: &[(BeaverId, String)], food: f32) {
        if !crate::trace::enabled() { return; }
        let temp = self.sky.at(self.time_days).temp_c;
        for (id, why) in who {
            if let Some(b) = self.beaver(*id) {
                crate::trace::event(format!("{what} day={:.4} why={why} temperature={temp:.2} food_cache={food:.1} | {}", self.time_days, crate::journal::describe(b)));
            }
        }
    }

    fn remove_beavers(&mut self, ids: &[BeaverId]) {
        if ids.is_empty() { return; }
        let set: HashSet<BeaverId> = ids.iter().copied().collect();
        self.beavers.retain(|b| !set.contains(&b.id));
        for b in self.beavers.iter_mut().filter(|b| b.mate.is_some_and(|m| set.contains(&m))) { b.mate = None; }
    }

    fn adopt_orphans(&mut self, buildings: &[Building], depth: &Grid<f32>) {
        self.house_homeless(buildings);
        let live: HashSet<_> = self.beavers.iter().map(|b| b.id).collect();
        let hosts: HashSet<_> = self.beavers.iter().filter(|b| b.stage == Stage::Adult).filter_map(|b| b.lodge).collect();
        let orphans: Vec<_> = self.beavers.iter()
            .filter(|b| b.stage != Stage::Adult && (b.mother.is_some() || b.father.is_some()) && ![b.mother, b.father].into_iter().flatten().any(|p| live.contains(&p)))
            .map(|b| b.id).collect();
        for id in orphans {
            if self.beaver(id).and_then(|b| b.lodge).is_some_and(|l| hosts.contains(&l)) { continue; }
            let home = buildings.iter()
                .filter(|l| l.is_home_ready() && hosts.contains(&l.id) && self.beavers.iter().filter(|b| b.lodge == Some(l.id)).count() < LODGE_CAPACITY)
                .max_by(|a, b| a.home_condition(depth).total_cmp(&b.home_condition(depth)))
                .and_then(|l| Some((l.id, self.lodge_family(l.id)?, l.centre())));
            if let Some((hid, fam, pos)) = home && let Some(b) = self.beavers.iter_mut().find(|b| b.id == id) {
                (b.family, b.lodge, b.pos) = (fam, Some(hid), pos);
            }
        }
    }

    pub fn daily_food_need(&self) -> f32 {
        self.beavers.iter().map(|b| HUNGER_PER_DAY * crate::growth::hunger_x(b) * b.stage.food_weight()).sum()
    }

    pub fn daily_food_need_pond(&self, ponds: &crate::ponds::Ponds, pond: crate::ponds::PondId) -> f32 {
        self.beavers.iter()
            .filter(|b| ponds.beaver_pond_of(b.id) == pond)
            .map(|b| HUNGER_PER_DAY * crate::growth::hunger_x(b) * b.stage.food_weight())
            .sum()
    }

    fn pond_stored_food(buildings: &Buildings, ponds: &crate::ponds::Ponds, pond: crate::ponds::PondId) -> f32 {
        buildings.stores.inventory.owners_of(Good::food()).into_iter()
            .filter(|&(owner, _)| ponds.building_pond_of(owner) == pond)
            .map(|(_, amt)| amt)
            .sum()
    }

    fn can_breed(&self, m: &Beaver, buildings: &Buildings, depth: &Grid<f32>, ponds: &crate::ponds::Ponds) -> Option<Result<(), &'static str>> {
        if m.sex != Sex::Female || m.stage != Stage::Adult || m.age_years() >= MAX_BIRTH_AGE_YEARS || m.pregnancy.is_some() { return None; }
        let birth_year = ((self.time_days + GESTATION_DAYS) / DAYS_PER_YEAR).floor() as i64;
        let lodge = m.lodge.and_then(|id| buildings.building(id)).filter(|l| l.is_home_ready());
        let mate = m.mate.and_then(|id| self.beaver(id)).filter(|f| f.family == m.family && f.lodge == m.lodge && f.stage == Stage::Adult);
        let room = LODGE_CAPACITY.saturating_sub(self.beavers.iter().filter(|b| b.lodge == m.lodge).count());
        let pid = ponds.beaver_pond_of(m.id);
        let daily_food = self.daily_food_need_pond(ponds, pid) + HUNGER_PER_DAY * MIN_LITTER as f32 * KIT_FOOD_WEIGHT;
        let food = Self::pond_stored_food(buildings, ponds, pid);
        Some(if m.last_birth_year == birth_year { Err("Had a litter this year") }
            else if m.health < BREED_MIN_HEALTH { Err("Too weak") }
            else if m.needs.food < BREED_MIN_FOOD { Err("Hungry") }
            else if lodge.is_none() { Err("No family lodge") }
            else if lodge.is_some_and(|l| l.home_condition(depth) < BREED_MIN_HOME_CONDITION) { Err("Lodge needs repair") }
            else if mate.is_none() { Err("No mate at home") }
            else if room < MIN_LITTER as usize { Err("Lodge full") }
            else if food < daily_food * BIRTH_MIN_FOOD_DAYS { Err("Pond food caches too low") }
            else { Ok(()) })
    }

    pub fn conception(&self, id: BeaverId, buildings: &Buildings, depth: &Grid<f32>, ponds: &crate::ponds::Ponds) -> Option<Result<f32, &'static str>> {
        let b = self.beaver(id)?;
        let ready = self.can_breed(b, buildings, depth, ponds)?;
        let crowd = (1.0 - crate::ponds::CROWD_BIRTH_PENALTY * b.pond_crowd.min(1.0)).max(0.2);
        Some(ready.and_then(|()| if (MATING_FROM_DAY..MATING_TO_DAY).contains(&day_of_year(self.time_days)) { Ok(CONCEPTION_CHANCE_PER_DAY * crowd) } else { Err("Out of season") }))
    }

    fn births(&mut self, dt: f32, buildings: &Buildings, depth: &Grid<f32>, ponds: &crate::ponds::Ponds) {
        let due: Vec<_> = self.beavers.iter().filter_map(|m| m.pregnancy.as_ref().filter(|p| self.time_days >= p.due_day).map(|p| (m.id, m.family, m.lodge, m.pos, p.father, p.litter))).collect();
        for (mid, fam, lodge, pos, father, litter) in due {
            let mother = self.beavers.iter_mut().find(|b| b.id == mid).unwrap();
            (mother.pregnancy, mother.last_birth_year) = (None, (self.time_days / DAYS_PER_YEAR).floor() as i64);
            for _ in 0..litter {
                let sex = if self.chance(MALE_SHARE) { Sex::Male } else { Sex::Female };
                let id = self.spawn(sex, 0.0, fam, lodge, pos, Some(father), Some(mid));
                self.stats.births += 1;
                self.log(Event::Born { id, family: fam });
            }
        }
        self.stats.peak_population = self.stats.peak_population.max(self.beavers.len());
        if !(MATING_FROM_DAY..MATING_TO_DAY).contains(&day_of_year(self.time_days)) { return; }
        let cands: Vec<_> = self.beavers.iter().filter(|m| self.can_breed(m, buildings, depth, ponds) == Some(Ok(()))).map(|m| (m.id, m.mate.unwrap(), m.lodge, m.pond_crowd)).collect();
        for (id, father, home, pond_crowd) in cands {
            let room = LODGE_CAPACITY.saturating_sub(self.beavers.iter().filter(|b| b.lodge == home).count());
            let crowd = (1.0 - crate::ponds::CROWD_BIRTH_PENALTY * pond_crowd.min(1.0)).max(0.2);
            if !self.chance(CONCEPTION_CHANCE_PER_DAY * crowd * dt) { continue; }
            let litter = (MIN_LITTER + self.range(LITTER_SPREAD)).min(room as u32);
            let food = Self::pond_stored_food(buildings, ponds, ponds.beaver_pond_of(id));
            crate::trace::event(format!("CONCEIVED day={:.4} mother={} father={father:?} litter={litter} due_day={:.2} lodge_room={room} food={food:.1}", self.time_days, id.0, self.time_days + GESTATION_DAYS));
            self.beavers.iter_mut().find(|b| b.id == id).unwrap().pregnancy = Some(Pregnancy { father, conceived_day: self.time_days, due_day: self.time_days + GESTATION_DAYS, litter });
        }
    }

    fn leave_home(&mut self, buildings: &[Building]) {
        let mut empty: Vec<(BuildingId, (f32, f32))> = buildings.iter()
            .filter(|l| l.is_home_ready() && !self.beavers.iter().any(|b| b.lodge == Some(l.id)))
            .map(|l| (l.id, l.centre())).collect();
        if empty.is_empty() { return; }
        let mut leaving: Vec<_> = self.beavers.iter()
            .filter(|b| b.stage == Stage::Adult && b.mate.is_none() && b.age_years() >= LEAVE_HOME_AGE_YEARS && self.lives_with_parent(b))
            .map(|b| (b.age_days, b.id)).collect();
        leaving.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        empty.reverse();
        for (_, id) in leaving {
            let Some((home, site)) = empty.pop() else { break };
            let fam = self.new_family();
            let b = self.beavers.iter_mut().find(|b| b.id == id).unwrap();
            (b.family, b.lodge, b.pos) = (fam, Some(home), site);
            self.log(Event::LeftHome { id, lodge: home });
        }
    }

    pub fn close_kin(&self, a: BeaverId, b: BeaverId) -> bool {
        let (Some(x), Some(y)) = (self.beaver(a), self.beaver(b)) else { return false };
        let (px, py) = ([x.mother, x.father], [y.mother, y.father]);
        px.contains(&Some(b)) || py.contains(&Some(a)) || px.into_iter().flatten().any(|p| py.contains(&Some(p)))
    }

    fn lodge_pos(&self, id: BeaverId, buildings: &[Building]) -> (f32, f32) {
        let Some(b) = self.beaver(id) else { return (0.0, 0.0) };
        b.lodge.and_then(|l| buildings.iter().find(|x| x.id == l)).map_or(b.pos, |l| l.centre())
    }

    fn commit_pair(&mut self, a: BeaverId, b: BeaverId, home: BuildingId, fam: FamilyId, site: (f32, f32)) {
        for x in self.beavers.iter_mut().filter(|x| x.id == a || x.id == b || (x.stage != Stage::Adult && [x.mother, x.father].into_iter().flatten().any(|p| p == a || p == b))) {
            (x.family, x.lodge, x.pos) = (fam, Some(home), site);
        }
        self.set_mates(a, b);
        self.log(Event::NewFamily { family: fam, lodge: home, a, b });
    }

    pub fn pair_beavers(&mut self, a: BeaverId, b: BeaverId, lodge: BuildingId, buildings: &[Building]) -> Result<(), ColonyError> {
        let (Some(ba), Some(bb)) = (self.beaver(a), self.beaver(b)) else { return Err(ColonyError::Invalid("beaver not found".into())); };
        if a == b || ba.sex == bb.sex { return Err(ColonyError::Invalid("need one male and one female".into())); }
        if ba.stage != Stage::Adult || bb.stage != Stage::Adult { return Err(ColonyError::Invalid("both beavers must be adults".into())); }
        if ba.mate.is_some() || bb.mate.is_some() { return Err(ColonyError::Invalid("already mated".into())); }
        if self.close_kin(a, b) { return Err(ColonyError::Invalid("beavers are close kin".into())); }
        let Some(bld) = buildings.iter().find(|l| l.id == lodge && l.is_home_ready()) else { return Err(ColonyError::Invalid("lodge is not ready".into())); };
        let valid_home = self.beavers.iter().filter(|x| x.lodge == Some(lodge) && x.stage == Stage::Adult).all(|x| x.id == a || x.id == b);
        if !valid_home { return Err(ColonyError::Invalid("lodge is occupied by another family".into())); }
        let fam = self.lodge_family(lodge).unwrap_or_else(|| self.new_family());
        self.commit_pair(a, b, lodge, fam, bld.centre());
        Ok(())
    }

    pub fn migrate_family(&mut self, family: FamilyId, lodge: BuildingId, buildings: &[Building]) -> Result<Vec<BeaverId>, ColonyError> {
        if !buildings.iter().any(|l| l.id == lodge && l.is_home_ready()) { return Err(ColonyError::Invalid("lodge is not ready".into())); }
        if self.beavers.iter().any(|b| b.lodge == Some(lodge)) { return Err(ColonyError::Invalid("target lodge is occupied".into())); }
        let mut moved = Vec::new();
        for b in self.beavers.iter_mut().filter(|b| b.family == family) {
            b.lodge = Some(lodge);
            moved.push(b.id);
        }
        if moved.is_empty() { return Err(ColonyError::Invalid("family has no living members".into())); }
        Ok(moved)
    }

    pub fn exile_beaver(&mut self, id: BeaverId) -> Result<(), ColonyError> {
        let Some(b) = self.beaver(id) else { return Err(ColonyError::Invalid("beaver not found".into())); };
        if b.stage != Stage::Adult { return Err(ColonyError::Invalid("only adults can be exiled".into())); }
        self.stats.departures += 1;
        self.remove_beavers(&[id]);
        self.log(Event::Departed { id });
        self.check_collapse();
        Ok(())
    }

    fn pair_and_disperse(&mut self, buildings: &[Building]) {
        let doy = day_of_year(self.time_days);
        if !(SPRING_START..SPRING_END).contains(&doy) && !(MATING_FROM_DAY..MATING_TO_DAY).contains(&doy) { return; }
        let mut eligible: Vec<_> = self.beavers.iter().filter(|b| b.stage == Stage::Adult && b.mate.is_none() && b.health >= PAIR_MIN_HEALTH).map(|b| (b.id, b.sex)).collect();
        for i in (1..eligible.len()).rev() { let j = self.range(i as u32 + 1) as usize; eligible.swap(i, j); }
        let mut used = HashSet::new();
        let r2 = (LODGE_RADIUS as f32) * (LODGE_RADIUS as f32);
        for &(a, sex) in &eligible {
            if used.contains(&a) { continue; }
            let pa = self.lodge_pos(a, buildings);
            let opts: Vec<_> = eligible.iter().filter(|&&(b, s)| {
                if b == a || s == sex || used.contains(&b) || self.close_kin(a, b) { return false; }
                let pb = self.lodge_pos(b, buildings);
                (pa.0 - pb.0).powi(2) + (pa.1 - pb.1).powi(2) <= r2
            }).map(|p| p.0).collect();
            if opts.is_empty() { continue; }
            let b = opts[self.range(opts.len() as u32) as usize];
            let reuse = [a, b].into_iter().find_map(|id| {
                let own = self.beaver(id)?;
                let home = own.lodge?;
                let bld = buildings.iter().find(|l| l.is_home_ready() && l.id == home)?;
                self.beavers.iter().filter(|x| x.lodge == Some(home) && x.stage == Stage::Adult).all(|x| x.id == a || x.id == b)
                    .then(|| (home, own.family, bld.centre()))
            });
            let Some((home, fam, site)) = reuse.or_else(|| {
                let l = buildings.iter().find(|l| {
                    l.is_home_ready() && !self.beavers.iter().any(|x| x.lodge == Some(l.id))
                        && (pa.0 - l.centre().0).powi(2) + (pa.1 - l.centre().1).powi(2) <= r2
                })?;
                Some((l.id, self.new_family(), l.centre()))
            }) else { continue };
            used.extend([a, b]);
            self.commit_pair(a, b, home, fam, site);
        }
    }

    pub fn migration_remaining(&self) -> u32 {
        if self.is_collapsed() { return 0; }
        let year = (self.time_days / DAYS_PER_YEAR).floor() as i64;
        MAX_IMMIGRANTS_PER_YEAR.saturating_sub(self.immigration_by_year.get(&year).copied().unwrap_or(0))
    }

    fn check_collapse(&mut self) {
        if self.collapse.is_some() { return; }
        let cause = if self.beavers.is_empty() { CollapseCause::Extinct } else if !self.beavers.iter().any(|b| b.stage == Stage::Adult) { CollapseCause::NoAdults } else { return };
        let r = CollapseReport { day: self.time_days, cause, peak_population: self.stats.peak_population, deaths: self.stats.deaths, departures: self.stats.departures };
        self.collapse = Some(r.clone());
        self.log(Event::Collapsed(r));
    }

    fn fresh(&mut self) -> u64 { let id = self.next_id; self.next_id += 1; id }
    fn new_family(&mut self) -> FamilyId { let id = FamilyId(self.fresh()); self.families.push(Family { id, name: String::new() }); id }

    pub fn can_pair(&self, a: BeaverId, b: BeaverId) -> bool {
        let (Some(ba), Some(bb)) = (self.beaver(a), self.beaver(b)) else { return false };
        a != b && ba.stage == Stage::Adult && bb.stage == Stage::Adult
            && ba.mate.is_none() && bb.mate.is_none() && ba.sex != bb.sex
            && !self.close_kin(a, b)
    }

    pub fn is_outbred(&self, a: BeaverId, b: BeaverId) -> bool {
        self.unrelated(Some(a), Some(b))
    }

    fn unrelated(&self, a: Option<BeaverId>, b: Option<BeaverId>) -> bool {
        let (Some(x), Some(y)) = (a, b) else { return true };
        let anc = |id: BeaverId| -> HashSet<BeaverId> {
            let mut set = HashSet::new();
            let mut stack = vec![id];
            for _ in 0..16 {
                let Some(cur) = stack.pop() else { break };
                if let Some(&(f, m)) = self.ancestry.get(&cur) {
                    for p in [f, m].into_iter().flatten() {
                        if set.insert(p) { stack.push(p); }
                    }
                }
            }
            set
        };
        let ax = anc(x);
        anc(y).is_disjoint(&ax)
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn(&mut self, sex: Sex, age_days: f32, family: FamilyId, lodge: Option<BuildingId>, pos: (f32, f32), father: Option<BeaverId>, mother: Option<BeaverId>) -> BeaverId {
        let id = BeaverId(self.fresh());
        let mut skills: crate::buildings::PerId<Job, f32> = Default::default();
        if age_days >= ADULT_DAYS { for s in skills.values_mut() { *s = START_SKILL_MAX * self.unit(); } }
        let experience = crate::growth::START_EXPERIENCE_MAX * skills.values().sum::<f32>() / (skills.values().count().max(1) as f32 * START_SKILL_MAX);
        let looks = crate::looks::Looks::of_kit(crate::looks::key(id, self.time_days, pos), mother.map(|m| self.looks_of(m)), father.map(|f| self.looks_of(f)));
        let m_traits = mother.map(|m| self.genetics_of(m)).unwrap_or_default();
        let f_traits = father.map(|f| self.genetics_of(f)).unwrap_or_default();
        let genetic_traits = crate::traits::GeneticTrait::inherit(&m_traits, &f_traits, || self.unit());
        let outbred = self.unrelated(father, mother);
        self.beavers.push(Beaver {
            id, name: String::new(), age_days, age_remainder: 0.0, sex, family, mother, father, mate: None,
            skills, experience, needs: Needs::satisfied(), mood: START_MOOD, health: 1.0, current_job: None,
            lodge, pos, stage: Stage::of_age_days(age_days), resting: false, in_lodge: false, last_birth_year: -1,
            pregnancy: None, low_mood_days: 0.0, harm: [0.0; 5],
            looks, genetic_traits: genetic_traits.clone(), epithets: Vec::new(), outbred, pond_aura: crate::traits::Modifier::ZERO, pond_crowd: 0.0,
        });
        self.ancestry.insert(id, (father, mother));
        self.looks.insert(id, looks);
        self.genetics.insert(id, genetic_traits);
        id
    }

    pub fn genetics_of(&self, id: BeaverId) -> Vec<crate::traits::GeneticTrait> {
        if let Some(b) = self.beaver(id) { return b.genetic_traits.clone(); }
        self.genetics.get(&id).cloned().unwrap_or_default()
    }

    pub fn looks_of(&self, id: BeaverId) -> crate::looks::Looks {
        if let Some(b) = self.beaver(id) { return b.looks; }
        if let Some(l) = self.looks.get(&id) { return *l; }
        let (father, mother) = self.ancestry.get(&id).copied().unwrap_or((None, None));
        let parent = |p: Option<BeaverId>| p.filter(|p| p.0 < id.0).map(|p| self.looks_of(p));
        crate::looks::Looks::of_kit(crate::looks::key(id, 0.0, (0.0, 0.0)), parent(mother), parent(father))
    }

    fn set_mates(&mut self, a: BeaverId, b: BeaverId) {
        crate::trace::event(format!("PAIRED day={:.4} a={} b={}", self.time_days, a.0, b.0));
        for (x, y) in [(a, b), (b, a)] { if let Some(v) = self.beavers.iter_mut().find(|v| v.id == x) { v.mate = Some(y); } }
    }

    pub(crate) fn note(&mut self, event: Event) { self.log(event); }
    fn log(&mut self, event: Event) {
        if self.events.len() >= EVENT_LOG_CAP { self.events.pop_front(); self.events_dropped += 1; }
        self.events.push_back(LoggedEvent { day: self.time_days, event });
    }
    fn unit(&mut self) -> f32 { (self.rng.next_u32() >> 8) as f32 / (1u32 << 24) as f32 }
    fn chance(&mut self, p: f32) -> bool { self.unit() < p }
    fn range(&mut self, n: u32) -> u32 { self.rng.next_u32() % n }

    pub fn roll_candidate(&mut self, adult: bool, name: String) -> Beaver {
        let sex = if self.chance(MALE_SHARE) { Sex::Male } else { Sex::Female };
        let years = if adult { IMMIGRANT_MIN_AGE_YEARS + IMMIGRANT_AGE_SPREAD_YEARS * self.unit() } else { 1.0 + self.unit() };
        let age_days = years * DAYS_PER_YEAR as f32;
        let mut skills: crate::buildings::PerId<Job, f32> = Default::default();
        if adult {
            for s in skills.values_mut() { *s = START_SKILL_MAX * 2.5 * self.unit(); }
        }
        let experience = if adult { (0.1 + 0.35 * self.unit()).min(1.0) } else { 0.05 * self.unit() };
        let key = crate::looks::key(BeaverId(self.next_id.wrapping_add(self.range(9999) as u64)), self.time_days, (years, experience));
        let looks = crate::looks::Looks::drawn(key);
        let genetic_traits = crate::traits::GeneticTrait::roll(|| self.unit());
        let mut epithets = Vec::new();
        if adult && self.chance(0.75) {
            let kind = crate::traits::EpithetKind::TIER1[self.range(crate::traits::EpithetKind::TIER1.len() as u32) as usize];
            let pool = crate::names::pool(kind.spec().pool);
            if !pool.is_empty() {
                let word = pool[self.range(pool.len() as u32) as usize].to_string();
                epithets.push(crate::traits::Epithet { kind, word, day: self.time_days });
            }
        }
        Beaver {
            id: BeaverId(0), name, age_days, age_remainder: 0.0, sex, family: FamilyId(0),
            mother: None, father: None, mate: None, skills, experience, needs: Needs::satisfied(),
            mood: START_MOOD, health: 1.0, current_job: None, lodge: None, pos: (0.0, 0.0),
            stage: Stage::of_age_days(age_days), resting: false, in_lodge: false, last_birth_year: -1,
            pregnancy: None, low_mood_days: 0.0, harm: [0.0; 5],
            looks, genetic_traits, epithets, outbred: true, pond_aura: crate::traits::Modifier::ZERO, pond_crowd: 0.0,
        }
    }

    pub fn admit_candidate(&mut self, mut cand: Beaver, buildings: &[Building], preferred: Option<&[BuildingId]>) -> Result<BeaverId, ColonyError> {
        if !self.founded { return Err(ColonyError::Invalid("colony is not founded".into())); }
        if self.migration_remaining() == 0 { return Err(ColonyError::Invalid(format!("annual migration limit reached ({MAX_IMMIGRANTS_PER_YEAR} a year)"))); }
        let adult = cand.stage == Stage::Adult;
        let allowed = |id: BuildingId| preferred.is_none_or(|ps| ps.contains(&id));
        let waiting = adult.then(|| self.beavers.iter().find(|b| b.stage == Stage::Adult && b.mate.is_none()
            && b.lodge.is_some_and(allowed)
            && self.beavers.iter().filter(|x| x.lodge == b.lodge && x.stage == Stage::Adult).count() == 1).cloned()).flatten();
        let empty = buildings.iter().find(|l| l.is_home_ready() && allowed(l.id) && !self.beavers.iter().any(|b| b.lodge == Some(l.id))).map(|l| (l.id, l.centre()));
        let (home, fam, pos) = if let Some(b) = waiting {
            (b.lodge.unwrap(), b.family, b.pos)
        } else if let Some((lid, lpos)) = empty {
            (lid, self.new_family(), lpos)
        } else {
            return Err(ColonyError::Invalid("a newcomer needs an empty family lodge or an unpaired adult's home".into()));
        };
        let id = BeaverId(self.fresh());
        cand.id = id;
        cand.family = fam;
        cand.lodge = Some(home);
        cand.pos = pos;
        let (looks, genetic_traits) = (cand.looks, cand.genetic_traits.clone());
        self.beavers.push(cand);
        self.ancestry.insert(id, (None, None));
        self.looks.insert(id, looks);
        self.genetics.insert(id, genetic_traits);
        self.stats.peak_population = self.stats.peak_population.max(self.beavers.len());
        let year = (self.time_days / DAYS_PER_YEAR).floor() as i64;
        *self.immigration_by_year.entry(year).or_default() += 1;
        self.stats.immigrants += 1;
        self.log(Event::Immigrated { id });
        Ok(id)
    }

    pub fn admit_wanderer(&mut self, adult: bool, buildings: &[Building]) -> Result<BeaverId, ColonyError> {
        let cand = self.roll_candidate(adult, String::new());
        self.admit_candidate(cand, buildings, None)
    }
}
