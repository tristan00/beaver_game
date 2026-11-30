include!(concat!(env!("OUT_DIR"), "/ledger_constants.rs"));
use crate::buildings::{Good, PerId, Producer, Stores, Use};
use crate::ponds::PondId;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

fn deserialize_pond_flows<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<(PondId, Good), f32>, D::Error> {
    use serde::Deserialize;
    if crate::save::reading_format() < 20 { Ok(Default::default()) } else { BTreeMap::deserialize(d) }
}

fn deserialize_pond_days<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<PondId, PondDay>, D::Error> {
    use serde::Deserialize;
    if crate::save::reading_format() < 20 { Ok(Default::default()) } else { BTreeMap::deserialize(d) }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PondDay {
    pub produced: PerId<Good, f32>,
    pub consumed: PerId<Good, f32>,
    pub stock: PerId<Good, f32>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DayBreakdown {
    pub produced_by: Vec<(Producer, Good, f32)>,
    pub consumed_by: [PerId<Good, f32>; Use::COUNT],
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Open {
    day: u64,
    produced: PerId<Good, f32>,
    consumed: PerId<Good, f32>,
    produced_by: BTreeMap<(Producer, Good), f32>,
    consumed_by: [PerId<Good, f32>; Use::COUNT],
    #[serde(deserialize_with = "deserialize_pond_flows")]
    pond_in: BTreeMap<(PondId, Good), f32>,
    #[serde(deserialize_with = "deserialize_pond_flows")]
    pond_out: BTreeMap<(PondId, Good), f32>,
}

impl Open {
    fn at(day: u64, s: &Stores) -> Self {
        Open {
            day,
            produced: s.produced_total.clone(),
            consumed: s.consumed_total.clone(),
            produced_by: s.produced_by.clone(),
            consumed_by: s.consumed_by.clone(),
            pond_in: s.pond_in.clone(),
            pond_out: s.pond_out.clone(),
        }
    }
}

pub const COLONY_DAYS: usize = 4 * crate::calendar::YEAR_DAYS as usize;

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Census {
    pub beavers: u16,
    pub young: u16,
    pub water: f32,
    pub trees: u32,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ColonyDay {
    pub day: u64,
    pub census: Census,
    pub produced: PerId<Good, f32>,
    pub consumed: PerId<Good, f32>,
    pub stock: PerId<Good, f32>,
    #[serde(default)]
    pub breakdown: Option<DayBreakdown>,
    #[serde(deserialize_with = "deserialize_pond_days")]
    pub ponds: BTreeMap<PondId, PondDay>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Ledger {
    open: Option<Open>,
    pub colony: VecDeque<ColonyDay>,
}

impl Ledger {
    pub fn closes_day(&self, time_days: f64) -> bool {
        let today = time_days.max(0.0).floor() as u64;
        self.open.as_ref().is_some_and(|o| today > o.day)
    }

    pub fn record(&mut self, time_days: f64, stores: &Stores, census: impl FnOnce() -> Census, pond_stocks: impl FnOnce() -> BTreeMap<PondId, PerId<Good, f32>>) {
        let today = time_days.max(0.0).floor() as u64;
        let Some(open) = &self.open else {
            self.open = Some(Open::at(today, stores));
            return;
        };
        if today <= open.day { return; }
        let census = census();
        let stocks = pond_stocks();
        let day = open.day;
        let span = (today - day) as f32;
        let stock: PerId<Good, f32> = PerId::from_fn(|g| stores.amount(g));
        let produced: PerId<Good, f32> = PerId::from_fn(|g| (stores.produced_total[g] - open.produced[g]).max(0.0) / span);
        let consumed: PerId<Good, f32> = PerId::from_fn(|g| (stores.consumed_total[g] - open.consumed[g]).max(0.0) / span);
        let produced_by: Vec<(Producer, Good, f32)> = stores.produced_by.iter()
            .map(|(&(p, g), &total)| (p, g, (total - open.produced_by.get(&(p, g)).copied().unwrap_or(0.0)).max(0.0) / span))
            .filter(|e| e.2 > 0.0).collect();
        let consumed_by: [PerId<Good, f32>; Use::COUNT] =
            std::array::from_fn(|u| PerId::from_fn(|g| (stores.consumed_by[u][g] - open.consumed_by[u][g]).max(0.0) / span));
        let mut pids: BTreeSet<PondId> = stocks.keys().copied().collect();
        pids.extend(stores.pond_in.keys().map(|&(p, _)| p));
        pids.extend(stores.pond_out.keys().map(|&(p, _)| p));
        let mut ponds = BTreeMap::new();
        for pid in pids {
            let p_in = PerId::from_fn(|g| (stores.pond_in.get(&(pid, g)).copied().unwrap_or(0.0) - open.pond_in.get(&(pid, g)).copied().unwrap_or(0.0)).max(0.0) / span);
            let p_out = PerId::from_fn(|g| (stores.pond_out.get(&(pid, g)).copied().unwrap_or(0.0) - open.pond_out.get(&(pid, g)).copied().unwrap_or(0.0)).max(0.0) / span);
            let p_stock = stocks.get(&pid).cloned().unwrap_or_default();
            ponds.insert(pid, PondDay { produced: p_in, consumed: p_out, stock: p_stock });
        }
        let bd = DayBreakdown { produced_by, consumed_by };
        let keep_old = RATE_DAYS.saturating_sub((today - day) as usize);
        let drop_before = self.colony.len().saturating_sub(keep_old);
        for old in self.colony.iter_mut().take(drop_before).rev() {
            if old.breakdown.is_none() { break; }
            old.breakdown = None;
        }
        for d in day..today {
            let keep_bd = today - d <= RATE_DAYS as u64;
            self.colony.push_back(ColonyDay {
                day: d, census, produced: produced.clone(), consumed: consumed.clone(), stock: stock.clone(),
                breakdown: keep_bd.then(|| bd.clone()),
                ponds: ponds.clone(),
            });
            if self.colony.len() > COLONY_DAYS { self.colony.pop_front(); }
        }
        self.open = Some(Open::at(today, stores));
    }

    pub fn in_by(&self, g: Good) -> Vec<(Producer, f32)> {
        let n = self.colony.len().min(RATE_DAYS);
        let mut by: BTreeMap<Producer, f32> = BTreeMap::new();
        for d in self.colony.iter().rev().take(n) {
            if let Some(bd) = &d.breakdown {
                for &(p, pg, a) in &bd.produced_by {
                    if pg == g { *by.entry(p).or_insert(0.0) += a / n as f32; }
                }
            }
        }
        let mut v: Vec<(Producer, f32)> = by.into_iter().collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }

    pub fn building_rates(&self, b: crate::buildings::BuildingId) -> Vec<(Good, f32)> {
        let n = self.colony.len().min(RATE_DAYS);
        if n == 0 { return Vec::new(); }
        let mut by: BTreeMap<Good, f32> = BTreeMap::new();
        for d in self.colony.iter().rev().take(n) {
            if let Some(bd) = &d.breakdown {
                for &(p, g, a) in &bd.produced_by {
                    if p == Producer::Building(b) { *by.entry(g).or_insert(0.0) += a / n as f32; }
                }
            }
        }
        let mut v: Vec<(Good, f32)> = by.into_iter().filter(|(_, r)| *r > 0.01).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }

    pub fn out_for(&self, g: Good, use_: Use) -> f32 {
        self.mean(|d| d.breakdown.as_ref().map_or(0.0, |bd| bd.consumed_by[use_.index()][g]))
    }

    fn mean(&self, f: impl Fn(&ColonyDay) -> f32) -> f32 {
        let n = self.colony.len().min(RATE_DAYS);
        if n == 0 { return 0.0; }
        self.colony.iter().rev().take(n).map(f).sum::<f32>() / n as f32
    }

    pub fn in_per_day(&self, g: Good) -> f32 { self.mean(|d| d.produced[g]) }
    pub fn out_per_day(&self, g: Good) -> f32 { self.mean(|d| d.consumed[g]) }
    pub fn net_per_day(&self, g: Good) -> f32 { self.in_per_day(g) - self.out_per_day(g) }

    pub fn pond_in_per_day(&self, pond: PondId, g: Good) -> f32 {
        self.mean(|d| d.ponds.get(&pond).map_or(0.0, |p| p.produced[g]))
    }
    pub fn pond_out_per_day(&self, pond: PondId, g: Good) -> f32 {
        self.mean(|d| d.ponds.get(&pond).map_or(0.0, |p| p.consumed[g]))
    }
    pub fn pond_net_per_day(&self, pond: PondId, g: Good) -> f32 {
        self.pond_in_per_day(pond, g) - self.pond_out_per_day(pond, g)
    }
    pub fn pond_days_left(&self, pond: PondId, g: Good, stock: f32) -> Option<f32> {
        let net = self.pond_net_per_day(pond, g);
        (net < -1e-3).then(|| (stock.max(0.0) / -net).max(0.0))
    }

    pub fn days_left(&self, g: Good, stock: f32) -> Option<f32> {
        let net = self.net_per_day(g);
        (net < -1e-3).then(|| (stock.max(0.0) / -net).max(0.0))
    }

    pub fn has_data(&self) -> bool { !self.colony.is_empty() }
}
