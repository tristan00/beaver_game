use std::collections::{BTreeMap, BTreeSet};

use crate::buildings::{BuildingId, BuildingKind, Good, PerId};
use crate::colony::{Beaver, BeaverId, Event, Job, Sex, Stage};
use crate::content::Duty;
use crate::plants::Plant;
use crate::resources::ResourceId;
use crate::traits::{Epithet, EpithetKind};
use crate::trees::Tree;
use crate::SimState;

include!(concat!(env!("OUT_DIR"), "/deeds_constants.rs"));

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Work {
    pub kind: Option<BuildingKind>,
    pub labour: f32,
    pub loads: u32,
    pub repairs: f32,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Record {
    pub walked: f32,
    pub swum: f32,
    pub felled: BTreeMap<Tree, u32>,
    pub great_trees: u32,
    pub harvested: BTreeMap<Plant, f32>,
    pub bark: f32,
    pub winter_food: f32,
    pub gathered: PerId<Good, f32>,
    pub carried: BTreeMap<(Good, BuildingKind), f32>,
    pub hauled: f32,
    pub rafted: PerId<Good, f32>,
    pub works: BTreeMap<BuildingId, Work>,
    pub built: BTreeMap<BuildingKind, u32>,
    pub dam_loads: u32,
    pub canal_cells: u32,
    #[serde(default)]
    pub basin_cells: u32,
    pub gates: u32,
    pub mended: f32,
    pub leaks: u32,
    pub planted: u32,
    pub grown: u32,
    pub seedlings: u32,
    pub wolves: u32,
    pub warned: u32,
    #[serde(default)]
    pub days_leading: f32,
    pub days: PerId<Job, f32>,
    #[serde(default)]
    pub epithets: Vec<Epithet>,
}

fn waterworks_materials() -> Vec<Good> {
    let w = &crate::content::content().works;
    let all = BuildingKind::dam().spec().cost.iter().chain(&BuildingKind::canal().spec().cost).chain(&w.gate).chain(&w.lock);
    Good::all().filter(|g| all.clone().any(|c| c.0 == *g)).collect()
}

impl Record {
    pub fn top_epithet(&self) -> Option<&Epithet> {
        self.epithets.iter().max_by_key(|e| e.tier())
    }
    pub fn has_tier(&self, tier: u8) -> bool {
        self.epithets.iter().any(|e| e.tier() == tier)
    }
    pub fn water_food(&self) -> f32 {
        self.harvested.iter().filter(|(p, _)| p.aquatic()).map(|(_, f)| f).sum()
    }
    fn dam_labour(&self) -> f32 {
        self.works.values().filter(|w| w.kind.is_some_and(|k| k.is_waterworks())).map(|w| w.labour).sum()
    }
    fn labour(&self) -> f32 {
        self.works.values().map(|w| w.labour).sum()
    }
    pub fn rafted_total(&self) -> f32 {
        self.rafted.values().sum()
    }
    pub fn carried_to(&self, goods: &[Good], kinds: &[BuildingKind]) -> f32 {
        self.carried.iter().filter(|((g, k), _)| goods.contains(g) && kinds.contains(k)).map(|(_, v)| v).sum()
    }
    pub(crate) fn work(&mut self, at: BuildingId, kind: Option<BuildingKind>) -> &mut Work {
        let w = self.works.entry(at).or_default();
        if w.kind.is_none() {
            w.kind = kind;
        }
        w
    }
}

pub fn kits(sim: &SimState, id: BeaverId) -> (u32, u32) {
    let mut born = 0;
    let mut raised = 0;
    for (kit, (f, m)) in &sim.colony.ancestry {
        if *f != Some(id) && *m != Some(id) {
            continue;
        }
        born += 1;
        let grown_here = sim.colony.beaver(*kit).is_some_and(|b| b.stage == Stage::Adult);
        let grew = sim.lives.of.get(kit).is_some_and(|l| l.entries.iter().any(|e| e.what == crate::lives::What::Grew(Stage::Adult)));
        if grown_here || grew {
            raised += 1;
        }
    }
    (born, raised)
}

fn pool_words(key: &str) -> Vec<String> {
    crate::names::pool(key).iter().map(|s| (*s).to_string()).collect()
}

fn tier1_candidates(b: &Beaver) -> Vec<(f32, EpithetKind, Vec<String>)> {
    let mut out = Vec::new();
    let mut push = |score: f32, kind: EpithetKind| {
        let names = pool_words(kind.spec().pool);
        if !names.is_empty() {
            out.push((score, kind, names));
        }
    };
    for j in Job::all() {
        let s = b.skills[j];
        if s < TIER1_SKILL {
            continue;
        }
        let kind = match j.duty() {
            Duty::Build => EpithetKind::Quickpaw,
            Duty::Haul => EpithetKind::Surefoot,
            Duty::Raft => EpithetKind::Poler,
            Duty::Forest => EpithetKind::Sproutkeeper,
            Duty::Mend => EpithetKind::Patchpaw,
            Duty::Watch => EpithetKind::Watchful,
            Duty::Gather => match j.key() {
                "Feller" => EpithetKind::Sharpchip,
                "Forager" => EpithetKind::Swiftgrazer,
                "MudDigger" => EpithetKind::Mudslinger,
                _ => EpithetKind::Stonepicker,
            },
        };
        push(s / TIER1_SKILL, kind);
    }
    if b.experience >= 0.25 {
        use crate::traits::GeneticTrait::*;
        if b.genetic_traits.contains(&Stout) { push(0.75 + b.experience, EpithetKind::Stoutheart); }
        if b.genetic_traits.contains(&BroadTailed) { push(0.75 + b.experience, EpithetKind::Swifttail); }
        if b.genetic_traits.contains(&ThickCoated) { push(0.75 + b.experience, EpithetKind::Thickcoat); }
        if b.genetic_traits.contains(&Keen) { push(0.75 + b.experience, EpithetKind::Keeneye); }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    out
}

fn tier2_candidates(b: &Beaver, r: &Record) -> Vec<(f32, EpithetKind, Vec<String>)> {
    let mut out = Vec::new();
    for j in Job::all() {
        let s = b.skills[j];
        if s < EPITHET_SKILL {
            continue;
        }
        let kind = match j.duty() {
            Duty::Build => if r.dam_labour() * 2.0 > r.labour() { EpithetKind::Damwright } else { EpithetKind::Lodgebuilder },
            Duty::Haul => EpithetKind::Packhorse,
            Duty::Raft => EpithetKind::RafterMaster,
            Duty::Forest => EpithetKind::GreenThumb,
            Duty::Mend => EpithetKind::MasterMender,
            Duty::Watch => EpithetKind::Warden,
            Duty::Gather => match j.key() {
                "Feller" => EpithetKind::Timberjack,
                "Forager" => if r.water_food() * 2.0 > r.gathered[Good::food()] { EpithetKind::Deepdiver } else { EpithetKind::Foragewise },
                "MudDigger" => EpithetKind::Muddelver,
                _ => EpithetKind::Stonewright,
            },
        };
        let names = pool_words(kind.spec().pool);
        if !names.is_empty() {
            out.push((s / EPITHET_SKILL, kind, names));
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    out
}

fn tier3_candidates(sim: &SimState, b: &Beaver, r: &Record) -> Vec<(f32, EpithetKind, Vec<String>)> {
    if !broad(&b.skills) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut add = |value: f32, mark: f32, kind: EpithetKind, names: Vec<String>| {
        if mark > 0.0 && value >= mark && !names.is_empty() {
            out.push((value / mark, kind, names));
        }
    };
    add(r.dam_loads as f32, DAM_LOADS_MARK, EpithetKind::Pondmaker, pool_words("deed/dam"));
    for (dam, w) in r.works.iter().filter(|(_, w)| w.kind == Some(BuildingKind::dam())) {
        let total = sim.deeds.dam_loads.get(dam).copied().unwrap_or(0).max(1);
        let pond = sim.buildings.building(*dam).and_then(|x| x.dam.as_deref()?.pond.as_ref()).map_or(0, |p| p.area);
        if let Some(name) = crate::names::pond_name(sim, *dam).filter(|_| w.loads * 2 >= total && pond >= KEEPER_POND_CELLS as usize) {
            add(w.loads as f32, KEEPER_LOADS_MARK, EpithetKind::Pondmaker, vec![format!("the Keeper of {name}")]);
        }
    }
    add(r.canal_cells as f32, CANAL_CELLS_MARK, EpithetKind::Riverbender, pool_words("deed/canal"));
    add(r.basin_cells as f32, BASIN_CELLS_MARK, EpithetKind::BasinDelver, pool_words("deed/basin"));
    add(*r.built.get(&BuildingKind::home()).unwrap_or(&0) as f32, LODGES_MARK, EpithetKind::Hallraiser, pool_words("deed/lodges"));
    add(r.leaks as f32, LEAKS_MARK, EpithetKind::Damkeeper, pool_words("deed/leaks"));
    if let Some((t, n)) = r.felled.iter().max_by_key(|(t, n)| (**n, std::cmp::Reverse(**t))) {
        add(*n as f32, SPECIES_FELLED_MARK, EpithetKind::Forestbane, vec![format!("the {}bane", t.name()), format!("the {}gnawer", t.name())]);
    }
    add(r.great_trees as f32, GREAT_TREES_MARK, EpithetKind::Forestbane, pool_words("deed/great_trees"));
    add(r.grown as f32, GROWN_MARK, EpithetKind::Forestmaker, pool_words("deed/grown"));
    add(r.winter_food, WINTER_FOOD_MARK, EpithetKind::Winterkeeper, pool_words("deed/winter_food"));
    add(r.water_food(), WATER_FOOD_MARK, EpithetKind::Provider, pool_words("deed/water_food"));
    if let Some((p, f)) = r.harvested.iter().max_by(|a, b| a.1.total_cmp(b.1)) {
        add(*f, PLANT_FOOD_MARK, EpithetKind::Provider, pool_words(&format!("deed/plant/{p:?}")));
    }
    add(r.carried_to(&waterworks_materials(), &[BuildingKind::dam(), BuildingKind::canal()]), TO_DAMS_MARK, EpithetKind::Provider, pool_words("deed/to_dams"));
    add(r.carried_to(&[Good::food()], &BuildingKind::all().filter(|k| crate::agents::accepts(*k, Good::food())).collect::<Vec<_>>()), TO_CACHE_MARK, EpithetKind::Provider, pool_words("deed/to_cache"));
    add(r.rafted_total(), RAFTED_MARK, EpithetKind::Rivermaster, pool_words("deed/rafted"));
    add(r.swum, SWUM_MARK, EpithetKind::Rivermaster, pool_words("deed/swum"));
    add(r.wolves as f32, WOLVES_MARK, EpithetKind::Wolfbane, pool_words("deed/wolves"));
    add(kits(sim, b.id).1 as f32, KITS_RAISED_MARK, EpithetKind::Kinmaker, pool_words("deed/kits"));
    out.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    out
}

fn tier4_candidates(sim: &SimState, b: &Beaver, r: &Record) -> Vec<(f32, EpithetKind, Vec<String>)> {
    let mut out = Vec::new();
    let mut add = |score: f32, kind: EpithetKind, key: &str| {
        let names = pool_words(key);
        if !names.is_empty() {
            out.push((score, kind, names));
        }
    };
    let lodges = *r.built.get(&BuildingKind::home()).unwrap_or(&0);
    if r.dam_loads >= 1200 && lodges >= 6 && r.leaks >= 40 {
        add(r.dam_loads as f32 / 1200.0, EpithetKind::GreatBuilder, "legend/great_builder");
    }
    if r.canal_cells + r.basin_cells >= 240 && r.dam_loads >= 600 {
        add((r.canal_cells + r.basin_cells) as f32 / 240.0, EpithetKind::ValleyShaper, "legend/valley_shaper");
    }
    if r.grown >= 40 && r.planted >= 80 {
        add(r.grown as f32 / 40.0, EpithetKind::LivingForest, "legend/living_forest");
    }
    if r.winter_food >= 600.0 && r.mended >= 80.0 {
        add(r.winter_food / 600.0, EpithetKind::Wintershield, "legend/wintershield");
    }
    if r.wolves >= 25 && r.warned >= 60 {
        add(r.wolves as f32 / 25.0, EpithetKind::Wolfscourge, "legend/wolfscourge");
    }
    if r.days_leading >= LEADING_DAYS_MARK && b.experience >= 0.85 {
        let key = if b.sex == Sex::Male { "legend/river_king" } else { "legend/river_queen" };
        add(r.days_leading / LEADING_DAYS_MARK, EpithetKind::RiverSovereign, key);
    }
    let raised = kits(sim, b.id).1;
    if raised >= 10 && b.age_years() >= 7.0 {
        let key = if b.sex == Sex::Male { "legend/first_father" } else { "legend/first_mother" };
        add(raised as f32 / 10.0, EpithetKind::FirstRoot, key);
    }
    if r.rafted_total() >= 4000.0 && r.swum >= 10000.0 {
        add(r.rafted_total() / 4000.0, EpithetKind::GrandNavigator, "legend/grand_navigator");
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    out
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Deeds {
    pub of: BTreeMap<BeaverId, Record>,
    crew: BTreeMap<BuildingId, BTreeSet<BeaverId>>,
    pub dam_loads: BTreeMap<BuildingId, u32>,
    spotted: BTreeSet<(BeaverId, u32)>,
    grown: BTreeSet<ResourceId>,
    season: i64,
}

impl Deeds {
    pub fn get(&self, id: BeaverId) -> Option<&Record> {
        self.of.get(&id)
    }
    pub(crate) fn of(&mut self, id: BeaverId) -> &mut Record {
        self.of.entry(id).or_default()
    }
    pub(crate) fn worked(&mut self, id: BeaverId, site: BuildingId, kind: BuildingKind, labour: f32) {
        self.of(id).work(site, Some(kind)).labour += labour;
        self.crew.entry(site).or_default().insert(id);
    }
    pub(crate) fn packed(&mut self, id: BeaverId, dam: BuildingId, labour: f32) {
        self.worked(id, dam, BuildingKind::dam(), labour);
        let r = self.of(id);
        r.dam_loads += 1;
        r.work(dam, Some(BuildingKind::dam())).loads += 1;
        *self.dam_loads.entry(dam).or_default() += 1;
    }
    pub(crate) fn repaired(&mut self, id: BeaverId, at: BuildingId, kind: Option<BuildingKind>, labour: f32) {
        let r = self.of(id);
        r.mended += labour;
        r.work(at, kind).repairs += labour;
    }
    pub(crate) fn spotted(&mut self, id: BeaverId, wolf: u32) -> bool {
        let new = self.spotted.insert((id, wolf));
        if new {
            self.of(id).wolves += 1;
        }
        new
    }
}

pub fn top_epithet(sim: &SimState, id: BeaverId) -> Option<&Epithet> {
    sim.colony.beaver(id)
        .and_then(|b| b.epithets.iter().max_by_key(|e| e.tier()))
        .or_else(|| sim.deeds.get(id).and_then(|r| r.top_epithet()))
}

pub fn beaver_full_name(b: &Beaver) -> String {
    match b.epithets.iter().max_by_key(|e| e.tier()) {
        Some(e) => format!("{} {}", b.name, e.word),
        None => b.name.clone(),
    }
}

pub fn full_name(sim: &SimState, id: BeaverId, name: &str) -> String {
    match top_epithet(sim, id) {
        Some(e) => format!("{name} {}", e.word),
        None => name.to_string(),
    }
}

pub fn step(sim: &mut SimState, dt: f32, new_day: bool) {
    for b in &sim.colony.beavers {
        if let Some(j) = b.current_job {
            sim.deeds.of.entry(b.id).or_default().days[j] += dt;
        }
    }
    for &leader in sim.ponds.leaders.values() {
        if sim.colony.beaver(leader).is_some() {
            sim.deeds.of.entry(leader).or_default().days_leading += dt;
        }
    }
    if new_day {
        close_day(sim);
    }
    let season = (sim.time_days / crate::calendar::SEASON_DAYS).floor() as i64;
    if season != sim.deeds.season {
        sim.deeds.season = season;
        give_epithets(sim);
    }
}

fn close_day(sim: &mut SimState) {
    let crews: Vec<BuildingId> = sim.deeds.crew.keys().copied().collect();
    for site in crews {
        let Some(b) = sim.buildings.building(site) else {
            sim.deeds.crew.remove(&site);
            continue;
        };
        if sim.finished(b) {
            let kind = b.kind;
            for id in sim.deeds.crew.remove(&site).unwrap_or_default() {
                *sim.deeds.of(id).built.entry(kind).or_default() += 1;
            }
        }
    }
    let grown: Vec<(ResourceId, BeaverId)> = sim.forestry.planted.iter()
        .filter(|(tree, _)| !sim.deeds.grown.contains(tree))
        .filter(|(tree, _)| sim.resources.get(**tree).is_some_and(|r| r.kind.is_tree() && r.age_days >= crate::forestry::MATURE_AGE))
        .map(|(tree, (who, _, _))| (*tree, *who))
        .collect();
    for (tree, who) in grown {
        sim.deeds.grown.insert(tree);
        sim.deeds.of(who).grown += 1;
    }
}

fn broad(skills: &PerId<Job, f32>) -> bool {
    let best = skills.values().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |(i, _)| i);
    let rest: f32 = skills.values().enumerate().filter(|(i, _)| *i != best).map(|(_, s)| (s - SKILL_FLOOR).max(0.0) / EPITHET_SKILL).sum();
    rest >= BREADTH
}

pub fn give_epithets(sim: &mut SimState) {
    for b in &sim.colony.beavers {
        if !b.epithets.is_empty() {
            let rec = sim.deeds.of.entry(b.id).or_default();
            for e in &b.epithets {
                if !rec.has_tier(e.tier()) {
                    rec.epithets.push(e.clone());
                }
            }
        }
    }
    let living: BTreeSet<BeaverId> = sim.colony.beavers.iter().map(|b| b.id).collect();
    let mut held_living: BTreeSet<String> = sim.deeds.of.iter()
        .filter(|(id, _)| living.contains(id))
        .flat_map(|(_, r)| r.epithets.iter().map(|e| e.word.clone()))
        .collect();
    let mut held_t4: BTreeSet<EpithetKind> = sim.deeds.of.values()
        .flat_map(|r| r.epithets.iter().filter(|e| e.tier() == 4).map(|e| e.kind))
        .collect();

    let mut earned: Vec<(BeaverId, Epithet)> = Vec::new();
    for b in &sim.colony.beavers {
        if !b.can_work() {
            continue;
        }
        let empty = Record::default();
        let r = sim.deeds.get(b.id).unwrap_or(&empty);
        let choose = |names: &[String], held: &BTreeSet<String>| -> Option<String> {
            let free: Vec<&String> = names.iter().filter(|w| !held.contains(*w)).collect();
            free.get((b.id.0 as usize).wrapping_mul(2654435761) % free.len().max(1)).map(|w| (*w).clone())
        };
        let mut try_tier = |tier: u8, cands: Vec<(f32, EpithetKind, Vec<String>)>, held_living: &mut BTreeSet<String>, held_t4: &mut BTreeSet<EpithetKind>| {
            if r.has_tier(tier) {
                return;
            }
            let picked = cands.into_iter().find_map(|(_, kind, names)| {
                if tier == 4 {
                    if held_t4.contains(&kind) { return None; }
                    names.first().cloned().map(|w| (kind, w))
                } else {
                    choose(&names, held_living).map(|w| (kind, w))
                }
            });
            if let Some((kind, word)) = picked {
                if tier == 4 { held_t4.insert(kind); }
                held_living.insert(word.clone());
                earned.push((b.id, Epithet { kind, word, day: sim.time_days }));
            }
        };
        try_tier(1, tier1_candidates(b), &mut held_living, &mut held_t4);
        try_tier(2, tier2_candidates(b, r), &mut held_living, &mut held_t4);
        try_tier(3, tier3_candidates(sim, b, r), &mut held_living, &mut held_t4);
        try_tier(4, tier4_candidates(sim, b, r), &mut held_living, &mut held_t4);
    }

    let mut noted: BTreeSet<BeaverId> = BTreeSet::new();
    for (id, e) in earned {
        sim.deeds.of(id).epithets.push(e.clone());
        if let Some(b) = sim.colony.beavers.iter_mut().find(|b| b.id == id) {
            if !b.epithets.iter().any(|x| x.tier() == e.tier()) {
                b.epithets.push(e);
                b.epithets.sort_by_key(|x| x.tier());
            }
        }
        if noted.insert(id) {
            sim.colony.note(Event::Epithet { id });
        }
    }
}
