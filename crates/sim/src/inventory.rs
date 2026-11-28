use std::collections::BTreeMap;
use crate::buildings::{BuildingId, Good};
use crate::plants::Plant;
use crate::trees::Tree;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Species {
    Tree(Tree),
    Plant(Plant),
}

impl Species {
    pub fn name(self) -> &'static str {
        match self {
            Species::Tree(t) => t.name(),
            Species::Plant(p) => p.name(),
        }
    }
    pub fn sort(self) -> SeedlingSort {
        match self {
            Species::Tree(_) => SeedlingSort::Tree,
            Species::Plant(p) if p.aquatic() => SeedlingSort::Water,
            Species::Plant(_) => SeedlingSort::Land,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum SeedlingSort {
    Tree,
    Land,
    Water,
}

impl SeedlingSort {
    pub const ALL: [SeedlingSort; 3] = [SeedlingSort::Tree, SeedlingSort::Land, SeedlingSort::Water];
    pub fn index(self) -> usize { self as usize }
    pub fn name(self) -> &'static str {
        match self {
            SeedlingSort::Tree => "Trees",
            SeedlingSort::Land => "Land plants",
            SeedlingSort::Water => "Water plants",
        }
    }
}

pub type Kind = Option<Species>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inventory(BTreeMap<(BuildingId, Good, Kind), f32>);

impl serde::Serialize for Inventory {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let stock: Vec<((BuildingId, Good, Kind), f32)> = self.0.iter().map(|(k, v)| (*k, *v)).collect();
        stock.serialize(s)
    }
}
impl<'de> serde::Deserialize<'de> for Inventory {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let stock: Vec<((BuildingId, Good, Kind), f32)> = serde::Deserialize::deserialize(d)?;
        Ok(Self(stock.into_iter().collect()))
    }
}

impl Inventory {
    pub fn at(&self, owner: BuildingId, good: Good) -> f32 {
        let sum: f32 = self.0.range((owner, good, None)..).take_while(|((o, g, _), _)| (*o, *g) == (owner, good)).map(|(_, a)| *a).sum();
        if sum > 0.0 { sum } else { 0.0 }
    }
    pub fn kinds(&self, owner: BuildingId, good: Good) -> Vec<(Kind, f32)> {
        self.0.range((owner, good, None)..).take_while(|((o, g, _), _)| (*o, *g) == (owner, good)).map(|((_, _, k), a)| (*k, *a)).collect()
    }
    pub fn total(&self, good: Good) -> f32 {
        let sum: f32 = self.0.iter().filter(|((_, g, _), _)| *g == good).map(|(_, a)| *a).sum();
        if sum > 0.0 { sum } else { 0.0 }
    }
    pub(crate) fn put(&mut self, owner: BuildingId, good: Good, kind: Kind, amount: f32) {
        assert!(amount.is_finite() && amount >= 0.0);
        if amount > 0.0 { *self.0.entry((owner, good, kind)).or_default() += amount; }
    }
    pub(crate) fn take(&mut self, owner: BuildingId, good: Good, amount: f32) -> f32 {
        let mut taken = 0.0;
        while taken < amount {
            let (got, _) = self.take_kind(owner, good, amount - taken);
            if got <= 0.0 { break; }
            taken += got;
        }
        taken
    }
    pub(crate) fn take_kind(&mut self, owner: BuildingId, good: Good, amount: f32) -> (f32, Kind) {
        let Some(kind) = self.kinds(owner, good).into_iter().max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0))).map(|k| k.0) else { return (0.0, None) };
        (self.take_this(owner, good, kind, amount), kind)
    }
    pub(crate) fn take_this(&mut self, owner: BuildingId, good: Good, kind: Kind, amount: f32) -> f32 {
        assert!(amount.is_finite() && amount >= 0.0);
        let have = self.0.entry((owner, good, kind)).or_default();
        let taken = amount.min(*have);
        *have = (*have - taken).max(0.0);
        if *have <= 1e-6 { self.0.remove(&(owner, good, kind)); }
        taken
    }
    pub(crate) fn consume(&mut self, good: Good, amount: f32) {
        let mut left = amount;
        for (_, have) in self.0.iter_mut().filter(|((_, g, _), _)| *g == good) {
            let take = left.min(*have);
            *have = (*have - take).max(0.0);
            left -= take;
            if left <= 0.0 { break; }
        }
        self.0.retain(|_, a| *a > 1e-6);
    }
}
