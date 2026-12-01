use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::buildings::BuildingId;
use crate::colony::{BeaverId, Event, FamilyId};
use crate::trees::Tree;
use crate::water::Cell;
use crate::SimState;

pub fn pool(key: &str) -> &'static [&'static str] {
    crate::content::content().names.get(key).map_or(&[], |w| w.as_slice())
}

const THEMES: [&str; 8] = ["water", "stone", "sky", "wood", "shore", "creature", "light", "flora"];

const SITE_REACH: i64 = 6;
const POND_REACH: i64 = 2;
const POND_SAMPLE: usize = 48;

struct Draw(u64);

impl Draw {
    fn new(seed: u64, salt: u64) -> Self {
        let mut d = Draw(seed ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        d.next();
        d
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> Option<T> {
        (!xs.is_empty()).then(|| xs[self.below(xs.len())])
    }
    fn shuffle<T>(&mut self, xs: &mut [T]) {
        for i in (1..xs.len()).rev() {
            xs.swap(i, self.below(i + 1));
        }
    }
}

pub fn region(map: &str) -> &'static str {
    match map {
        m if m.starts_with("algonquin") => "ontario",
        m if m.starts_with("voyageurs") => "minnesota",
        m if m.starts_with("agder") => "norway",
        _ => "default",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PondFounder {
    pub family: FamilyId,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pond {
    pub dam: Option<BuildingId>,
    pub name: String,
    pub landform: String,
    pub founder: Option<PondFounder>,
    pub(crate) cells: Vec<Cell>,
}

impl Pond {
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }
    pub fn settled(&self) -> bool {
        self.founder.is_some()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Names {
    pub ponds: Vec<Pond>,
    pub used_families: BTreeSet<String>,
    day: i64,
}

pub fn pond_record(sim: &SimState, dam: BuildingId) -> Option<&Pond> {
    sim.names.ponds.iter().find(|p| p.dam == Some(dam))
}

pub fn pond_name(sim: &SimState, dam: BuildingId) -> Option<&str> {
    pond_record(sim, dam).map(|p| p.name.as_str())
}

pub fn pond_founder(sim: &SimState, dam: BuildingId) -> Option<&PondFounder> {
    pond_record(sim, dam).and_then(|p| p.founder.as_ref())
}

pub fn pond_settled(sim: &SimState, dam: BuildingId) -> bool {
    pond_record(sim, dam).is_some_and(Pond::settled)
}

pub fn candidate_name(seed: u64, map: &str, salt: u64, taken: &BTreeSet<String>) -> String {
    let mut d = Draw::new(seed, salt ^ 0xC4AD);
    let mut themes: Vec<&str> = THEMES.into_iter().collect();
    d.shuffle(&mut themes);
    draw_name(&mut d, &themes, map, taken)
}

pub fn step(sim: &mut SimState) {
    if sim.colony.beavers.iter().any(|b| b.name.is_empty()) {
        name_beavers(sim);
    }
    if sim.colony.families.iter().any(|f| f.name.is_empty()) {
        name_families(sim);
    }
    let day = sim.time_days.floor() as i64;
    if day != sim.names.day || pond_names_dirty(sim) {
        sim.names.day = day;
        name_ponds(sim);
    }
}

fn pond_names_dirty(sim: &SimState) -> bool {
    let ponds = &sim.names.ponds;
    if ponds.iter().enumerate().any(|(i, a)| {
        let Some(d) = a.dam else { return false };
        sim.buildings.building(d).is_none() || ponds[i + 1..].iter().any(|b| b.dam.is_some() && a.name == b.name)
    }) {
        return true;
    }
    if sim.steps % 24 == 0 {
        return ponds.iter().any(|p| p.dam.is_some() && p.founder.is_none() && settling_family(sim, &p.cells).is_some());
    }
    false
}

fn theme_words(theme: &str, map: &str) -> Vec<&'static str> {
    if theme != "flora" {
        return pool(&format!("litter/{theme}")).to_vec();
    }
    let trees = crate::trees::flora(map);
    let plants = crate::plants::flora(map);
    let mut out: Vec<&'static str> = Tree::all().zip(trees.iter())
        .filter(|(_, m)| m.dry > 0.0 || m.wet > 0.0 || m.upland > 0.0 || m.open > 0.0)
        .flat_map(|(t, _)| pool(&format!("flora/{t:?}")).iter().copied())
        .collect();
    out.extend(crate::plants::Plant::all().filter(|p| plants[p.index()] > 0.0).flat_map(|p| pool(&format!("flora/{p:?}")).iter().copied()));
    out
}

fn theme_of(name: &str, map: &str) -> Option<&'static str> {
    THEMES.into_iter().find(|t| theme_words(t, map).contains(&name))
}

fn name_beavers(sim: &mut SimState) {
    let map = sim.resources.flora.clone();
    let mut taken: BTreeSet<String> = sim.colony.beavers.iter().filter(|b| !b.name.is_empty()).map(|b| b.name.clone()).collect();
    let mut litters: BTreeMap<(u64, u64), Vec<BeaverId>> = BTreeMap::new();
    for b in sim.colony.beavers.iter().filter(|b| b.name.is_empty()) {
        let key = match b.mother { Some(m) => (m.0, 0), None => (u64::MAX, b.id.0) };
        litters.entry(key).or_default().push(b.id);
    }
    for ((mother, _), kits) in litters {
        let first = kits.iter().map(|k| k.0).min().unwrap_or(0);
        let mut d = Draw::new(sim.seed, first ^ 0x4B17);
        let last = (mother != u64::MAX).then(|| {
            sim.colony.beavers.iter()
                .filter(|b| b.mother == Some(BeaverId(mother)) && !b.name.is_empty())
                .min_by(|a, b| a.age_days.total_cmp(&b.age_days))
                .and_then(|b| theme_of(&b.name, &map))
        }).flatten();
        let mut themes: Vec<&str> = THEMES.into_iter().filter(|t| Some(*t) != last).collect();
        d.shuffle(&mut themes);
        for id in kits {
            let name = draw_name(&mut d, &themes, &map, &taken);
            taken.insert(name.clone());
            if let Some(b) = sim.colony.beavers.iter_mut().find(|b| b.id == id) {
                b.name = name;
            }
        }
    }
}

fn draw_name(d: &mut Draw, themes: &[&str], map: &str, taken: &BTreeSet<String>) -> String {
    for theme in themes {
        let free: Vec<&str> = theme_words(theme, map).into_iter().filter(|w| !taken.contains(*w)).collect();
        if let Some(w) = d.pick(&free) {
            return w.to_string();
        }
    }
    let all: Vec<&str> = themes.iter().flat_map(|t| theme_words(t, map)).collect();
    for _ in 0..64 {
        let w = format!("Little {}", d.pick(&all).unwrap_or("Kit"));
        if !taken.contains(&w) {
            return w;
        }
    }
    format!("Kit {}", d.next() % 1000)
}

fn clan_name(seed: u64, salt: u64, taken: &BTreeSet<String>) -> String {
    let mut d = Draw::new(seed, salt ^ 0xC1A4);
    let mut prefixes = pool("clan/prefix").to_vec();
    let mut suffixes = pool("clan/suffix").to_vec();
    d.shuffle(&mut prefixes);
    d.shuffle(&mut suffixes);
    for &p in &prefixes {
        for &s in &suffixes {
            if p.eq_ignore_ascii_case(s) {
                continue;
            }
            let cand = format!("{p}{s}");
            if !taken.contains(&cand) {
                return cand;
            }
        }
    }
    (2u32..).map(|k| format!("Clan{k}")).find(|n| !taken.contains(n)).unwrap()
}

fn name_families(sim: &mut SimState) {
    let mut taken: BTreeSet<String> = sim.names.used_families.clone();
    for f in &sim.colony.families {
        if !f.name.is_empty() {
            taken.insert(f.name.clone());
        }
    }
    let unnamed: Vec<FamilyId> = sim.colony.families.iter().filter(|f| f.name.is_empty()).map(|f| f.id).collect();
    for id in unnamed {
        let name = clan_name(sim.seed, id.0, &taken);
        taken.insert(name.clone());
        sim.names.used_families.insert(name.clone());
        if let Some(f) = sim.colony.families.iter_mut().find(|f| f.id == id) {
            f.name = name;
        }
    }
}

#[derive(Default)]
struct Site {
    trees: BTreeMap<Tree, u32>,
    plants: BTreeMap<crate::plants::Plant, u32>,
    boulders: u32,
    pebbles: u32,
    mud: u32,
    deep: u32,
    lake: u32,
}

fn survey(sim: &SimState, at: Cell) -> Site {
    let mut s = Site::default();
    let near = |c: Cell| (c.0 as i64 - at.0 as i64).abs() <= SITE_REACH && (c.1 as i64 - at.1 as i64).abs() <= SITE_REACH;
    for r in sim.resources.items().iter().filter(|r| near(r.cell)) {
        let roles = &crate::content::content().roles;
        match r.kind {
            k if k.is_tree() && !r.snag => *s.trees.entry(r.species.expect("a tree has a species")).or_default() += 1,
            k if k == roles.outcrop || k == roles.gravel => s.pebbles += 1,
            k if k == roles.bank_mud || k == roles.stream_mud => s.mud += 1,
            _ => {}
        }
        if let Some(p) = r.plant {
            *s.plants.entry(p).or_default() += 1;
        }
    }
    s.boulders = sim.resources.boulders.iter().filter(|b| near(b.cell)).count() as u32;
    let (w, h) = (sim.height.width() as i64, sim.height.height() as i64);
    for dy in -SITE_REACH..=SITE_REACH {
        for dx in -SITE_REACH..=SITE_REACH {
            let (x, y) = (at.0 as i64 + dx, at.1 as i64 + dy);
            if x < 0 || y < 0 || x >= w || y >= h {
                continue;
            }
            let (x, y) = (x as usize, y as usize);
            if sim.water.depth.get(x, y).is_some_and(|&d| d > 0.8) {
                s.deep += 1;
            }
            if sim.world.lake.get(x, y).copied().unwrap_or(false) {
                s.lake += 1;
            }
        }
    }
    s
}

fn water_landform(sim: &SimState, s: &Site, d: &mut Draw) -> &'static str {
    let region = region(&sim.resources.flora);
    let kind = if s.lake > 0 || s.deep > 20 { "still" } else { "wet" };
    d.pick(pool(&format!("landform/{region}/{kind}"))).unwrap_or("Pond")
}

fn redundant(prefix: &str, landform: &str) -> bool {
    let (p, l) = (prefix.to_ascii_lowercase(), landform.to_ascii_lowercase());
    p.contains(&l) || l.contains(&p)
}

fn wild_pond_name(sim: &SimState, at: Cell, salt: u64, taken: &BTreeSet<String>) -> (String, String) {
    let mut d = Draw::new(sim.seed, salt ^ 0xFA11);
    let site = survey(sim, at);
    let lf = water_landform(sim, &site, &mut d);
    let most = |m: &BTreeMap<Tree, u32>| m.iter().max_by_key(|(t, n)| (**n, std::cmp::Reverse(**t))).map(|(t, _)| *t);
    let mut prefixes: Vec<&str> = Vec::new();
    if let Some(t) = most(&site.trees) {
        prefixes.push(t.name());
    }
    if site.boulders > 0 {
        if let Some(w) = d.pick(pool("feature/boulder")) { prefixes.push(w); }
    }
    if site.pebbles > 0 {
        if let Some(w) = d.pick(pool("feature/gravel")) { prefixes.push(w); }
    }
    if let Some((p, _)) = site.plants.iter().max_by_key(|(p, n)| (**n, std::cmp::Reverse(**p))) {
        if let Some(&w) = pool(&format!("flora/{p:?}")).first() { prefixes.push(w); }
    }
    let pale = most(&site.trees).is_some_and(|t| t.row().pale);
    let colours = [(site.deep > 12, "deep"), (site.boulders + site.pebbles > 2, "stone"), (site.mud > 0, "mud"), (site.plants.values().sum::<u32>() > 12, "green"), (pale, "pale")];
    for (_, c) in colours.into_iter().filter(|(on, _)| *on) {
        if let Some(w) = d.pick(pool(&format!("colour/{c}"))) { prefixes.push(w); }
    }
    prefixes.retain(|p| !redundant(p, lf));
    if prefixes.is_empty() {
        prefixes.push(d.pick(pool("colour/deep")).unwrap_or("Still"));
    }
    d.shuffle(&mut prefixes);
    let options: Vec<String> = prefixes.into_iter().map(|p| format!("{p} {lf}")).collect();
    (unique_name(&options, taken), lf.to_string())
}

fn unique_name(options: &[String], taken: &BTreeSet<String>) -> String {
    if let Some(n) = options.iter().find(|n| !taken.contains(*n)) {
        return n.clone();
    }
    for n in options {
        for p in pool("position") {
            let named = format!("{p} {n}");
            if !taken.contains(&named) {
                return named;
            }
        }
    }
    (2u32..).map(|k| format!("{} {k}", options[0])).find(|n| !taken.contains(n)).unwrap()
}

fn cells_center(cells: &[Cell]) -> Cell {
    if cells.is_empty() { return (0, 0); }
    let (sx, sy) = cells.iter().fold((0usize, 0usize), |a, c| (a.0 + c.0, a.1 + c.1));
    (sx / cells.len(), sy / cells.len())
}

fn sample_cells(cells: &[Cell]) -> Vec<Cell> {
    cells.iter().step_by((cells.len() / POND_SAMPLE).max(1)).copied().take(POND_SAMPLE).collect()
}

fn settling_family(sim: &SimState, cells: &[Cell]) -> Option<PondFounder> {
    let wet: HashSet<Cell> = cells.iter().copied().collect();
    let on = |pos: (f32, f32)| {
        let (x, y) = (pos.0 as i64, pos.1 as i64);
        (-POND_REACH..=POND_REACH).any(|dy| (-POND_REACH..=POND_REACH).any(|dx| {
            let (cx, cy) = (x + dx, y + dy);
            cx >= 0 && cy >= 0 && wet.contains(&(cx as usize, cy as usize))
        }))
    };
    let fam = sim.buildings.buildings.iter()
        .filter(|b| b.is_home_ready() && on(b.centre()))
        .filter_map(|b| Some((b.id, sim.colony.lodge_family(b.id)?)))
        .min_by_key(|&(id, fam)| (id, fam))
        .map(|(_, fam)| fam)?;
    let name = sim.colony.family(fam).filter(|f| !f.name.is_empty())?.name.clone();
    Some(PondFounder { family: fam, name })
}

pub(crate) fn name_ponds(sim: &mut SimState) {
    let standing: HashSet<BuildingId> = sim.buildings.buildings.iter().map(|b| b.id).collect();
    let held = crate::ponds::standing_water(sim);
    let by_id: BTreeMap<BuildingId, &[Cell]> = held.iter().map(|(id, cs)| (*id, cs.as_slice())).collect();
    let mut claimed: HashSet<Cell> = HashSet::new();
    for p in &mut sim.names.ponds {
        let Some(d) = p.dam else { continue };
        if !standing.contains(&d) {
            p.dam = None;
            continue;
        }
        if let Some(cs) = by_id.get(&d) {
            if cs.iter().any(|c| claimed.contains(c)) {
                p.dam = None;
                continue;
            }
            p.cells = sample_cells(cs);
            claimed.extend(cs.iter().copied());
        }
    }
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut dupes: Vec<(usize, BuildingId, Cell)> = Vec::new();
    for (i, p) in sim.names.ponds.iter().enumerate() {
        if let Some(dam) = p.dam && !taken.insert(p.name.clone()) {
            dupes.push((i, dam, cells_center(&p.cells)));
        }
    }
    for (i, dam, at) in dupes {
        let (name, lf) = wild_pond_name(sim, at, dam.0, &taken);
        taken.insert(name.clone());
        sim.names.ponds[i].name = name;
        if sim.names.ponds[i].landform.is_empty() {
            sim.names.ponds[i].landform = lf;
        }
    }
    for (dam, cells) in &held {
        let dam = *dam;
        if cells.len() < 4 || sim.names.ponds.iter().any(|p| p.dam == Some(dam)) || cells.iter().any(|c| claimed.contains(c)) {
            continue;
        }
        let wet: HashSet<Cell> = cells.iter().copied().collect();
        let sample = sample_cells(cells);
        if let Some(i) = sim.names.ponds.iter().position(|p| p.dam.is_none() && !taken.contains(&p.name) && p.cells.iter().any(|c| wet.contains(c))) {
            sim.names.ponds[i].dam = Some(dam);
            sim.names.ponds[i].cells = sample;
            taken.insert(sim.names.ponds[i].name.clone());
            claimed.extend(cells.iter().copied());
            continue;
        }
        let (name, landform) = wild_pond_name(sim, cells_center(cells), dam.0, &taken);
        taken.insert(name.clone());
        claimed.extend(cells.iter().copied());
        sim.names.ponds.push(Pond { dam: Some(dam), name, landform, founder: None, cells: sample });
    }
    let mut newly_settled: Vec<(usize, BuildingId, PondFounder)> = Vec::new();
    for (i, p) in sim.names.ponds.iter().enumerate() {
        let Some(dam) = p.dam else { continue };
        if p.founder.is_some() { continue; }
        let full = by_id.get(&dam).copied().unwrap_or(&p.cells);
        if let Some(founder) = settling_family(sim, full) {
            newly_settled.push((i, dam, founder));
        }
    }
    for (i, dam, founder) in newly_settled {
        taken.remove(&sim.names.ponds[i].name);
        let lf = if sim.names.ponds[i].landform.is_empty() {
            sim.names.ponds[i].name.split_whitespace().last().unwrap_or("Pond").to_string()
        } else {
            sim.names.ponds[i].landform.clone()
        };
        let settled_name = unique_name(&[format!("{} {lf}", founder.name)], &taken);
        taken.insert(settled_name.clone());
        sim.names.ponds[i].name = settled_name.clone();
        sim.names.ponds[i].landform = lf;
        sim.names.ponds[i].founder = Some(founder);
        sim.colony.note(Event::PondSettled { dam, name: settled_name });
    }
}
