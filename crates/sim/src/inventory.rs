use std::collections::BTreeMap;
use crate::buildings::{BuildingId, Good};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inventory(BTreeMap<(BuildingId, Good), f32>);

impl serde::Serialize for Inventory {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let stock: Vec<((BuildingId, Good), f32)> = self.0.iter().map(|(k, v)| (*k, *v)).collect();
        stock.serialize(s)
    }
}
impl<'de> serde::Deserialize<'de> for Inventory {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let stock: Vec<((BuildingId, Good), f32)> = serde::Deserialize::deserialize(d)?;
        Ok(Self(stock.into_iter().collect()))
    }
}

impl Inventory {
    pub fn at(&self, owner: BuildingId, good: Good) -> f32 {
        let v = self.0.get(&(owner, good)).copied().unwrap_or(0.0);
        if v > 0.0 { v } else { 0.0 }
    }
    pub fn total(&self, good: Good) -> f32 {
        let sum: f32 = self.0.iter().filter(|((_, g), _)| *g == good).map(|(_, a)| *a).sum();
        if sum > 0.0 { sum } else { 0.0 }
    }
    pub(crate) fn put(&mut self, owner: BuildingId, good: Good, amount: f32) {
        assert!(amount.is_finite() && amount >= 0.0);
        if amount > 0.0 { *self.0.entry((owner, good)).or_default() += amount; }
    }
    pub(crate) fn take(&mut self, owner: BuildingId, good: Good, amount: f32) -> f32 {
        assert!(amount.is_finite() && amount >= 0.0);
        let have = self.0.entry((owner, good)).or_default();
        let taken = amount.min(*have);
        *have = (*have - taken).max(0.0);
        if *have <= 1e-6 { self.0.remove(&(owner, good)); }
        taken
    }
    pub fn owners_of(&self, good: Good) -> Vec<(BuildingId, f32)> {
        self.0.iter().filter(|((_, g), a)| *g == good && **a > 0.0).map(|((id, _), &a)| (*id, a)).collect()
    }
}
