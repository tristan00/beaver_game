include!(concat!(env!("OUT_DIR"), "/maintenance_constants.rs"));
use std::collections::{BTreeMap, BTreeSet};
use crate::{buildings::{Amount, Building, BuildingId, BuildingKind as K}, SimError, SimState};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Refit { Repair, Reinforce, Facing }

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Maintenance {
    pub jobs: BTreeMap<BuildingId, Refit>,
    pub mending: BTreeSet<BuildingId>,
    pub repairs_completed: u32,
    pub reinforcements_completed: u32,
}

pub fn can_reinforce(kind: K) -> bool {
    kind.spec().refits.contains_key(&Refit::Reinforce)
}

pub fn can_pebble(kind: K) -> bool {
    kind.spec().refits.contains_key(&Refit::Facing)
}

pub fn lasts(kind: K, refit: Refit) -> f32 {
    kind.spec().refits.get(&refit).map_or(1.0, |r| r.lasts)
}

fn cells(b: &Building) -> f32 {
    let (w, h) = b.kind.spec().footprint;
    if let Some(d) = b.dam.as_ref() { d.cells.len().max(1) as f32 }
    else if let Some(k) = b.basin.as_ref() { k.cells.len().max(1) as f32 }
    else { (w * h) as f32 }
}

pub fn cost(b: &Building, kind: Refit) -> (Vec<Amount>, f32) {
    let spec = b.kind.spec();
    if kind != Refit::Repair {
        return spec.refits.get(&kind).map_or((Vec::new(), 0.0), |r| r.quote(cells(b)));
    }
    let damage = (1.0 - b.condition).clamp(0.0, 1.0);
    let (rates, per_unit) = mend_rates(b);
    let materials = rates.into_iter().map(|(g, a)| (g, (a * damage).ceil().max(1.0))).collect();
    (materials, (per_unit * damage).max(REPAIR_MIN_LABOUR))
}

pub fn mend_rates(b: &Building) -> (Vec<Amount>, f32) {
    let spec = b.kind.spec();
    let (w, h) = spec.footprint;
    let mut materials: Vec<Amount> = spec.cost.iter().map(|&(g, a)| (g, a * REPAIR_MATERIAL_SHARE)).filter(|v| v.1 > 0.0).collect();
    if materials.is_empty() { materials.extend(crate::content::content().repair_fallback.iter().copied()); }
    if b.reinforced {
        let area = (w * h) as f32;
        for &(g, a) in &spec.reinforced_repair {
            let add = area * a;
            match materials.iter_mut().find(|m| m.0 == g) {
                Some(m) => m.1 += add,
                None if add > 0.0 => materials.push((g, add)),
                None => {}
            }
        }
    }
    (materials, (spec.work * REPAIR_LABOUR_SHARE).max(REPAIR_MIN_LABOUR))
}

pub fn needs_mending(s: &SimState, b: &Building) -> bool {
    b.is_complete() && !b.kind.is_waterworks() && b.condition < 1.0
        && (b.condition < AUTO_REPAIR_BELOW
            || s.maintenance.jobs.get(&b.id) == Some(&Refit::Repair)
            || s.maintenance.mending.contains(&b.id))
}

pub(crate) const MEND_MARGIN: f32 = 0.02;

fn covered(s: &SimState, spot: crate::supply::Spot, materials: &[Amount]) -> f32 {
    materials.iter().map(|&(g, a)| crate::supply::delivered(s, spot, g) / a.max(1e-6)).fold(f32::INFINITY, f32::min)
}

pub fn mend_ready(s: &SimState, id: BuildingId) -> bool {
    let Some(b) = s.buildings.building(id).filter(|b| needs_mending(s, b)) else { return false };
    let spot = crate::supply::Spot { building: id, cell: b.pos };
    let (materials, _) = mend_rates(b);
    covered(s, spot, &materials) >= 1e-3
}

pub fn mend(s: &mut SimState, id: BuildingId, labour: f32) -> bool {
    let Some(b) = s.buildings.building(id) else { return false };
    let spot = crate::supply::Spot { building: id, cell: b.pos };
    let (materials, per_unit) = mend_rates(b);
    let gain = (labour / per_unit).min(1.0 - b.condition).min(covered(s, spot, &materials)).max(0.0);
    if gain <= 1e-6 { return false; }
    let used: Vec<Amount> = materials.iter().map(|&(g, a)| (g, a * gain)).collect();
    if !crate::supply::take(s, spot, &used) { return false; }
    let Some(b) = s.buildings.buildings.iter_mut().find(|b|b.id==id) else { return false };
    b.condition += gain;
    if b.condition >= 1.0 - 1e-3 {
        b.condition = 1.0;
        s.maintenance.repairs_completed += 1;
        s.maintenance.mending.remove(&id);
        if s.maintenance.jobs.get(&id) == Some(&Refit::Repair) { s.maintenance.jobs.remove(&id); }
        for ag in s.agents.by_id.values_mut() { ag.clear_target(id); }
    }
    true
}

pub fn order(s: &mut SimState, id: BuildingId, kind: Refit) -> Result<(), SimError> {
    let bad = |m: &str| SimError::InvalidCommand(m.into());
    let b = s.buildings.building(id).ok_or_else(||bad("no such building"))?;
    if s.maintenance.jobs.contains_key(&id) { return Err(bad("this building already has maintenance queued")); }
    if !b.is_complete() { return Err(bad("finish construction first")); }
    if b.kind.is_waterworks() && kind != Refit::Facing {return Err(bad("dams and canals are kept up by menders cell by cell"));}
    if kind == Refit::Facing {
        if !can_pebble(b.kind) {return Err(bad("this structure cannot be faced with pebbles"));}
        if b.pebbled {return Err(bad("already faced with pebbles"));}
    } else if kind == Refit::Reinforce {
        if !can_reinforce(b.kind) {return Err(bad("this structure cannot be mud-reinforced"));}
        if b.reinforced {return Err(bad("already mud-reinforced"));}
    } else if b.condition >= REPAIR_CONDITION_THRESHOLD {return Err(bad("this building does not need repairs"));}
    if kind == Refit::Repair {
        s.maintenance.jobs.insert(id, kind);
        return Ok(());
    }
    let (materials, labour) = cost(b, kind);
    s.work.start_site(id, &materials, labour).map_err(|e| bad(&format!("{e:?}")))?;
    s.release_beavers(id);
    s.maintenance.jobs.insert(id, kind);
    Ok(())
}

pub fn finish(s: &mut SimState, id: BuildingId) -> bool {
    if s.maintenance.jobs.get(&id).is_none_or(|&k| k == Refit::Repair) {return false;}
    if !s.work.place(id).and_then(|p|p.site.as_ref()).is_some_and(|p|p.is_done()) {return false;}
    let Some(kind) = s.maintenance.jobs.remove(&id) else {return false};
    if let Some(b) = s.buildings.buildings.iter_mut().find(|b|b.id==id) {
        match kind {
            Refit::Reinforce => { b.reinforced=true; s.maintenance.reinforcements_completed+=1; }
            Refit::Repair => {}
            Refit::Facing => { b.pebbled = true; }
        }
    }
    if kind==Refit::Facing { crate::dams::refresh_durability(s,id); }
    s.work.clear_site(id);
    s.release_beavers(id);
    true
}

pub fn cancel(s: &mut SimState, id: BuildingId) -> Result<Vec<Amount>, SimError> {
    let kind = s.maintenance.jobs.remove(&id).ok_or_else(|| SimError::InvalidCommand("no maintenance queued".into()))?;
    s.maintenance.mending.remove(&id);
    if kind == Refit::Repair {
        for ag in s.agents.by_id.values_mut() { ag.clear_target(id); }
        crate::supply::tidy(s);
        return Ok(Vec::new());
    }
    let delivered = s.work.place(id).and_then(|p| p.site.as_ref()).map(|p| p.delivered.clone()).unwrap_or_default();
    let pos = s.buildings.building(id).map_or((0, 0), |b| b.pos);
    let refunds = delivered.into_iter().map(|(g, a)| (g, s.refund_or_drop(pos, g, a))).collect();
    s.work.clear_site(id);
    s.release_beavers(id);
    Ok(refunds)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wear { pub base: f32, pub cold: f32, pub flooded: f32, pub reinforced: f32, pub pebbled: f32 }

impl Wear {
    pub fn per_day(&self) -> f32 {
        self.base * self.cold * self.flooded / (self.reinforced * self.pebbled)
    }
}

pub fn wear(s: &SimState, b: &Building) -> Option<Wear> {
    if !b.is_complete() || b.kind.is_waterworks() {
        return None;
    }
    let cold=crate::weather::cold(s.weather_now().temp_c);
    Some(Wear {
        base: b.kind.spec().wear,
        cold: 1.0+COLD_WEAR_SCALE*cold,
        flooded: if crate::buildings::flooded(b,&s.water.depth) {FLOODED_WEAR_SCALE} else {1.0},
        reinforced: b.durability(),
        pebbled: if b.pebbled { lasts(b.kind, Refit::Facing) } else { 1.0 },
    })
}

pub fn step(s: &mut SimState, dt: f32) {
    let cold = 1.0 + COLD_WEAR_SCALE * crate::weather::cold(s.weather_now().temp_c);
    let depth = &s.water.depth;
    let mut wrecked = Vec::new();
    for b in &mut s.buildings.buildings {
        if !b.is_complete() || b.kind.is_waterworks() { continue; }
        let flooded = if crate::buildings::flooded(b, depth) { FLOODED_WEAR_SCALE } else { 1.0 };
        let pebbled = if b.pebbled { lasts(b.kind, Refit::Facing) } else { 1.0 };
        let rate = b.kind.spec().wear * cold * flooded / (b.durability() * pebbled);
        b.condition = (b.condition - rate * dt).max(0.0);
        if b.condition <= 0.0 { wrecked.push(b.id); }
    }
    for id in wrecked { s.wreck(id); }
}
