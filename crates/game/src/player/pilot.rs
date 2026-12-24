use super::{BuildingId, Cell, Job, Kind, LedgerTab, MapLens, Move, NoticeAt, view::View};
use sim::{
    calendar::Season,
    hud::{Fix, ProblemKind as Alert},
};
use std::collections::HashMap;

#[derive(Default)]
pub struct Pilot {
    origin: Option<Cell>,
    attempts: HashMap<Kind, usize>,
    stalled: HashMap<BuildingId, (i32, usize)>,
    rest: HashMap<&'static str, usize>,
    visits: usize,
}

fn distance(a: Cell, b: Cell) -> usize {
    a.0.abs_diff(b.0).pow(2) + a.1.abs_diff(b.1).pow(2)
}

impl Pilot {
    pub fn decide(&mut self, v: &View) -> Move {
        let home = *self.origin.get_or_insert(v.people[0].1);
        let count = |key: &str| v.sites.iter().filter(|b| b.kind.key() == key).count();
        let population = v.people.len() as i32;
        let food = v.stock("Food");
        let cold = matches!(v.date.season, Season::Autumn | Season::Winter);
        let hungry = food < population * if cold { 12 } else { 5 };
        let alert = |k| v.alerts.iter().any(|a| a.0 == k);
        let active = v.sites.iter().filter(|b| b.working).count();
        self.rest.retain(|_, n| {
            *n -= 1;
            *n > 0
        });
        for b in &v.sites {
            if let Some(done) = b.progress {
                let entry = self.stalled.entry(b.id).or_insert((done, 0));
                if entry.0 != done {
                    *entry = (done, 0);
                }
                entry.1 += 1;
                if entry.1 > 18 && !cold {
                    self.rest.insert(b.kind.key(), 5);
                    self.stalled.remove(&b.id);
                    return Move::Cancel(b.id);
                }
            }
        }
        if count("Stockpile") == 0
            && let Some(m) = self.build(v, home, "Stockpile")
        {
            return m;
        }
        if count("Lodge") == 0
            && let Some(m) = self.build(v, home, "Lodge")
        {
            return m;
        }
        let maintenance = alert(Alert::Maintenance) || alert(Alert::WeakDam);
        if !self.rest.contains_key("repair")
            && let Some(id) = v.alerts.iter().find_map(|p| match p.1 {
                Fix::RepairBuilding { building } => Some(building),
                _ => None,
            })
        {
            self.rest.insert("repair", 8);
            return Move::Repair(id);
        }
        for crew in &v.crews {
            let filled = |key: &str| crew.roles.iter().find(|r| r.0.key() == key).map_or(0, |r| r.1);
            let workers = crew.free + crew.roles.iter().map(|r| r.1).sum::<usize>();
            let mut wants = vec!["Forager"];
            if v.stock("Sticks") < 100 {
                wants.push("Feller");
            }
            if v.stock("Mud") < 50 && v.date.season != Season::Winter {
                wants.push("MudDigger");
            }
            if active > 0 {
                wants.insert(1, "Builder");
            }
            if maintenance {
                wants.insert(1, "Mender");
            }
            if hungry && (cold || food < population) && (active == 0 || cold || workers > 4) {
                wants.insert(1, "Forager");
            }
            if v.divided && count("RaftLanding") >= 2 {
                wants.push("Rafter");
            }
            if alert(Alert::Wolf) {
                wants.push("Sentry");
            }
            if count("PebbleHeap") > 0 && v.stock("Pebbles") < 30 {
                wants.push("Pebbler");
            }
            if active > 0 && !hungry && workers > 4 {
                wants.push("Builder");
            }
            if count("HaulMound") > 0 {
                wants.push("Hauler");
            }
            wants.extend(["Forager", "Feller", "Sentry", "Forager"]);
            let mut target = HashMap::new();
            for key in wants.into_iter().filter(|key| crew.roles.iter().any(|r| r.0.key() == *key)).take(workers) {
                let n = target.entry(key).or_insert(0);
                *n += 1;
                if crew.free > 0
                    && filled(key) < *n
                    && !self.rest.contains_key(key)
                    && crew.roles.iter().any(|r| r.0.key() == key && r.2)
                {
                    self.rest.insert(key, 2);
                    return Move::Adjust(crew.pond, Job::of(key), 1);
                }
            }
            if crew.free == 0
                && !self.rest.contains_key("swap")
                && let Some(&(role, _, _)) = crew.roles.iter().find(|r| r.1 > target.get(r.0.key()).copied().unwrap_or(0))
            {
                self.rest.insert("swap", 4);
                return Move::Adjust(crew.pond, role, -1);
            }
        }
        if food >= population * 2
            && !self.rest.contains_key("join")
            && let Some(id) = v.candidate()
        {
            self.rest.insert("join", 6);
            return Move::Candidate(id);
        }
        if let Some(&(pond, id, _, _)) = v.leaders.iter().max_by_key(|(_, _, work, load)| work * 2 + load)
            && !self.rest.contains_key("leader")
        {
            self.rest.insert("leader", 10);
            return Move::Leader(pond, id);
        }
        if !self.rest.contains_key("balance")
            && let Some(b) =
                v.sites.iter().find(|b| !b.working && !b.balanced && (b.kind.balances() || b.kind.balances_rafts()))
        {
            self.rest.insert("balance", 6);
            return Move::Balance(b.id);
        }
        if !cold
            && !hungry
            && population >= 8
            && !v.divided
            && !self.rest.contains_key("district")
            && count("RaftLanding") >= 2
            && active == 0
            && let Some(m) = self.expand(v)
        {
            return m;
        }
        if active < 2 {
            let mut goals = vec![];
            if count("Stockpile") < 2 && (v.stock("Sticks") >= 18 || food >= 18) {
                goals.push("Stockpile");
            }
            if count("FoodCache") == 0 {
                goals.push("FoodCache");
            }
            if count("StickPile") == 0 {
                goals.push("StickPile");
            }
            if (alert(Alert::NoFreeLodge) || alert(Alert::Overcrowded) || v.candidate().is_some())
                && count("Lodge") < v.people.len()
            {
                goals.push("Lodge");
            }
            if count("Dam") == 0 && count("Lodge") > 0 && (active == 0 || v.stock("Sticks") >= 15) {
                goals.push("Dam");
            }
            if count("Lookout") == 0 && (alert(Alert::Wolf) || !hungry) {
                goals.push("Lookout");
            }
            if !hungry || active == 0 {
                for key in ["Canal", "PebbleHeap", "HaulMound", "RaftLanding", "Seedbed"] {
                    if count(key) == 0 && count("StickPile") > 0 {
                        goals.push(key);
                    }
                }
            }
            if population >= 8 && !hungry && count("RaftLanding") == 1 {
                goals.push(if count("FoodCache") < 2 { "FoodCache" } else { "RaftLanding" });
            }
            if count("Lodge") < 2 && count("FoodCache") > 0 {
                goals.push("Lodge");
            }
            for key in goals {
                if let Some(m) = self.build(v, home, key) {
                    return m;
                }
            }
        }
        if let Some(at) = v.alerts.iter().find_map(|(_, fix)| match fix {
            Fix::OpenBuilding { building } => Some(*building),
            _ => None,
        }) && !self.rest.contains_key("inspect")
        {
            self.rest.insert("inspect", 6);
            return Move::Visit(NoticeAt::Building(at), MapLens::Water);
        }
        self.visits += 1;
        let i = self.visits;
        let beaver = v.people[(i / 2) % v.people.len()].0;
        match i % 7 {
            0 if count("RaftLanding") > 0 => Move::Routes,
            0 => Move::Ledger(LedgerTab::Charts),
            1 => Move::Visit(NoticeAt::Beaver(beaver), MapLens::World),
            2 => Move::Ledger(if hungry { LedgerTab::Stores } else { LedgerTab::Beavers }),
            3 if let Some(b) = v.sites.iter().find(|b| b.working) => Move::Visit(NoticeAt::Building(b.id), MapLens::Paths),
            4 => Move::Visit(NoticeAt::Beaver(beaver), MapLens::Ecology),
            5 => Move::Ledger(if active > 0 { LedgerTab::Works } else { LedgerTab::Ponds }),
            _ => Move::Visit(
                NoticeAt::Spot((home.0 as f32, home.1 as f32)),
                if cold { MapLens::Elevation } else { MapLens::Water },
            ),
        }
    }

    fn expand(&mut self, v: &View) -> Option<Move> {
        for landing in v.sites.iter().filter(|s| s.kind.docks_rafts()) {
            for lodge in v.sites.iter().filter(|s| s.kind.is_home()) {
                for cache in v.sites.iter().filter(|s| s.kind.key() == "FoodCache") {
                    let cells = [landing.at, lodge.at, cache.at];
                    let a = (cells.iter().map(|p| p.0).min()?, cells.iter().map(|p| p.1).min()?);
                    let b = (cells.iter().map(|p| p.0).max()?, cells.iter().map(|p| p.1).max()?);
                    if distance(a, b) > 196
                        || v.sites.iter().any(|s| {
                            s.kind.docks_rafts()
                                && s.id != landing.id
                                && (a.0..=b.0).contains(&s.at.0)
                                && (a.1..=b.1).contains(&s.at.1)
                        })
                    {
                        continue;
                    }
                    if let Some((1, _, 2..=4, food)) = v.district(a, b) {
                        if food >= 15 && v.stock("Food") - food >= 20 {
                            self.rest.insert("district", 8);
                            return Some(Move::District(a, b));
                        }
                        if !cache.preparing && !self.rest.contains_key("supply") {
                            self.rest.insert("supply", 10);
                            return Some(Move::Supply(cache.id));
                        }
                    }
                }
            }
        }
        None
    }

    fn build(&mut self, v: &View, home: Cell, key: &'static str) -> Option<Move> {
        let k = Kind::of(key);
        if self.rest.contains_key(key) || !v.available(k) {
            return None;
        }
        self.rest.insert(key, 5);
        let attempt = self.attempts.entry(k).or_default();
        let mut cells: Vec<_> = (home.0.saturating_sub(28)..=home.0 + 28)
            .flat_map(|x| (home.1.saturating_sub(28)..=home.1 + 28).map(move |y| (x, y)))
            .filter(|&p| v.water(p).is_some())
            .collect();
        cells.sort_by_key(|&c| distance(c, home));
        let result = if k.is_waterworks() {
            let mut lines = Vec::new();
            for a in cells {
                if v.water(a) != Some(k.is_canal()) {
                    continue;
                }
                for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
                    for n in 1..=15 {
                        let b = (a.0.saturating_add_signed(dx * n), a.1.saturating_add_signed(dy * n));
                        let Some(wet) = v.water(b) else { break };
                        let bank_cut = k.is_canal() && !wet && n == 5;
                        if wet == k.is_dam() && !bank_cut {
                            continue;
                        }
                        if n >= 3
                            && let Some(cost) = v.line(k, a, b)
                        {
                            let mid = ((a.0 + b.0) / 2, (a.1 + b.1) / 2);
                            let score = distance(mid, home).abs_diff(81)
                                + cost as usize * 3
                                + v.sites.iter().filter(|s| distance(s.at, mid) < 25).count() * 80;
                            lines.push((score + if bank_cut { 60 } else { 0 }, a, b));
                        }
                        if !bank_cut {
                            break;
                        }
                    }
                }
            }
            lines.sort();
            lines.get(*attempt % lines.len().max(1)).map(|&(_, a, b)| Move::Build(k, a, b))
        } else {
            let options: Vec<_> = cells.into_iter().filter(|&c| v.site(k, c)).take(10).collect();
            options.get(*attempt % options.len().max(1)).map(|&a| Move::Build(k, a, a))
        };
        *attempt += 1;
        result
    }
}
