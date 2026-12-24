use super::{BeaverId, BuildingId, Cell, Job, Kind, LedgerTab, MapLens, Move, NoticeAt, view::View};
use sim::{
    calendar::Season,
    hud::{Fix, ProblemKind as Alert},
};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Pilot {
    origin: Option<Cell>,
    attempts: HashMap<Kind, usize>,
    stalled: HashMap<BuildingId, (i32, usize)>,
    rest: HashMap<&'static str, usize>,
    visits: usize,
    cohort: Vec<(BeaverId, String)>,
    vacant: usize,
    route: Option<(bool, bool, bool)>,
    trials: HashSet<Cell>,
    digging: bool,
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
        let demand = (v.movers.len() + usize::from(v.candidate().is_some())).max(usize::from(alert(Alert::NoFreeLodge)));
        if self.cohort != v.movers || !v.movers.is_empty() && self.vacant != v.vacant {
            let mut moved = std::mem::replace(&mut self.cohort, v.movers.clone());
            moved.retain(|(id, _)| !v.movers.iter().any(|m| m.0 == *id));
            self.vacant = v.vacant;
            return Move::Housing(v.capacity, moved);
        }
        if demand > v.vacant + v.pending
            && active < 2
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
        let operating = matches!(v.link, Some((_, _, true)));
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
            if operating {
                wants.insert(if hungry || v.pending > 0 { wants.len() } else { 1 }, "Rafter");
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
        if v.vacant > v.movers.len()
            && food >= population * 2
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
        if let Some(m) = self.transport(v, active == 0 && !cold && !hungry && demand <= v.vacant) {
            return m;
        }
        if !self.rest.contains_key("balance")
            && let Some(b) = v
                .sites
                .iter()
                .find(|b| !b.working && !b.balanced && (b.kind.balances() || operating && b.kind.balances_rafts()))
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
        if active < 2 && (demand <= v.vacant || v.pending == 0) {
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

    fn transport(&mut self, v: &View, can_dig: bool) -> Option<Move> {
        let (a, b, open) = v.link?;
        let state = (open, v.sailing && v.trips == 0, v.trips > 0);
        let changed = self.route.replace(state) != Some(state);
        let finished = self.digging && !v.sites.iter().any(|b| b.kind.is_canal() && b.working);
        if finished {
            self.digging = false;
            self.rest.insert("channel", 24);
        }
        let cut = if !open && can_dig && v.available(Kind::of("Canal")) && !self.rest.contains_key("channel") {
            self.rest.insert("channel", 24);
            v.obstruction().and_then(|r| self.channel(v, &r))
        } else {
            None
        };
        if let Some((p, q)) = cut {
            self.trials.extend(sim::canals::canal_line(&[p, q]));
            self.digging = true;
        }
        if changed || finished || cut.is_some() {
            let shallow = [a, b].into_iter().find(|&id| v.dock(id).is_empty());
            return Some(Move::Routes(a, b, shallow, cut));
        }
        None
    }

    fn channel(&self, v: &View, r: &sim::raft_landing::PotentialRoute) -> Option<(Cell, Cell)> {
        let canal = Kind::of("Canal");
        let clear = |c| !v.sites.iter().any(|s| s.kind.docks_rafts() && distance(c, s.at) <= 2);
        let mut options = Vec::new();
        for &block in r.blocked.iter().filter(|&&c| clear(c) && !self.trials.contains(&c)) {
            for x in block.0.saturating_sub(6)..=block.0 + 6 {
                for y in block.1.saturating_sub(6)..=block.1 + 6 {
                    let p = (x, y);
                    if !v.raftable(p) {
                        continue;
                    }
                    for &q in &r.cells {
                        if p == q || distance(p, q) > 225 || !clear(q) {
                            continue;
                        }
                        if sim::canals::canal_line(&[p, q]).contains(&block)
                            && let Some(cost) = v.line(canal, p, q)
                        {
                            options.push((!v.raftable(q), cost, p, q));
                        }
                    }
                }
            }
            if !options.is_empty() {
                break;
            }
        }
        options.into_iter().min().map(|(_, _, p, q)| (p, q))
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
        let nearby = |home: Cell| {
            let mut cells: Vec<_> = (home.0.saturating_sub(28)..=home.0 + 28)
                .flat_map(|x| (home.1.saturating_sub(28)..=home.1 + 28).map(move |y| (x, y)))
                .filter(|&p| v.water(p).is_some())
                .collect();
            cells.sort_by_key(|&c| distance(c, home));
            cells
        };
        if k.is_home() {
            let target = v.movers.get(v.vacant + v.pending).map_or_else(|| {
                if !v.sites.iter().any(|b| b.kind.is_home()) { "founding family" }
                else if v.candidate().is_some() { "joining household" }
                else { "next household" }
            }, |m| m.1.as_str());
            for index in 0..v.hosts.len().max(1) {
                let host = v.hosts.get(index);
                let anchor = host.map_or(home, |h| h.at);
                let Some(at) = nearby(anchor).into_iter().find(|&c| {
                    host.is_none_or(|h| v.in_district(c, h.capacity.0)) && v.site(k, c)
                }) else { continue };
                let pond = host.map_or_else(|| "Founding area".into(), |h| v.district_name(h.capacity.0));
                let reason = host.map_or_else(|| "Near the starting camp on explored buildable ground".into(), |h| {
                    let supplies = if h.stocked { "materials ready" } else { "materials short" };
                    format!("Near Lodge #{} for local labor, {supplies}, capacity minus residents {:+}", h.lodge.0, h.spare)
                });
                let note = format!("Pilot plan for {target}  /  {pond} ({}, {})\n{reason}\nPrefer stocked districts, then spare habitat. Homes add no habitat.", at.0, at.1);
                return Some(Move::Lodge(at, host.map(|h| h.capacity), note));
            }
            return None;
        }
        let cells = nearby(home);
        let attempt = self.attempts.entry(k).or_default();
        let result = if k.docks_rafts() {
            let first = v.sites.iter().find(|s| s.kind.docks_rafts());
            let mut water = HashSet::new();
            let mut stack = first.map_or_else(Vec::new, |s| v.dock(s.id));
            while let Some((x, y)) = stack.pop() {
                if !water.insert((x, y)) {
                    continue;
                }
                for p in [(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y.wrapping_sub(1))] {
                    if v.raftable(p) && distance(p, home) <= 32 * 32 && !water.contains(&p) {
                        stack.push(p);
                    }
                }
            }
            cells
                .into_iter()
                .filter(|&c| first.is_none_or(|s| distance(s.at, c) >= 36) && v.site(k, c))
                .min_by_key(|&c| {
                    let edge = v.approach(c);
                    (
                        !edge.iter().any(|p| water.contains(p)),
                        edge.is_empty(),
                        distance(c, home) as i32 - 4 * edge.len() as i32,
                    )
                })
                .map(|a| Move::Build(k, a, a))
        } else if k.is_waterworks() {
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

#[cfg(test)]
mod tests {
    use super::*;
    use sim::buildings::{Building, Status};

    #[test]
    fn forecast_distinguishes_sites_vacancies_and_move_outs() {
        let mut s = crate::terrain_render::test_flat_sim(32);
        s.colony = sim::colony::Colony::new(1);
        s.colony.spawn_founders(&[(6, 6)]);
        let home = Kind::home();
        s.buildings.buildings = vec![
            Building::new(BuildingId(1), home, (5, 5), Status::Complete),
            Building::new(BuildingId(2), home, (8, 5), Status::Site),
            Building::new(BuildingId(3), Kind::of("Stockpile"), (5, 9), Status::Complete),
        ];
        s.colony.house_homeless(&s.buildings.buildings);
        for b in &mut s.colony.beavers[2..] {
            b.age_days = 1.5 * sim::calendar::YEAR_DAYS as f32;
        }
        s.colony.beavers[2].name = "Quartz".into();
        s.colony.beavers[3].name = "Shingle".into();
        s.fog.reveal((12., 12.), 15.);
        let mut pilot = Pilot::default();
        let v = View::new(&s, &[]);
        assert_eq!((v.movers.len(), v.vacant, v.pending), (2, 0, 1));
        assert!(matches!(pilot.decide(&v), Move::Housing(_, changed) if changed.is_empty()));
        assert!(matches!(pilot.decide(&v), Move::Lodge(at, _, note) if v.site(home, at) && note.contains("Shingle")));
        s.buildings.buildings[1].status = Status::Complete;
        let v = View::new(&s, &[]);
        assert_eq!(v.vacant, 1);
        assert!(matches!(pilot.decide(&v), Move::Housing(_, changed) if changed.is_empty()));
        s.colony.beavers[2].lodge = Some(BuildingId(2));
        s.colony.beavers.pop();
        let v = View::new(&s, &[]);
        assert_eq!((v.movers.len(), v.vacant), (0, 0));
        let Move::Housing(_, changed) = pilot.decide(&v) else { panic!() };
        assert_eq!(changed.len(), 2);
        let mut log = crate::hud::Notices::default();
        log.push_grouped(vec![], "Shingle left · no free lodge", 0., None, "dispersed");
        assert!(v.outcome(changed[0].0, &changed[0].1, &log.0, 0.).contains("Quartz  Lodge #2"));
        let missing = |since| v.outcome(changed[1].0, &changed[1].1, &log.0, since);
        assert_eq!(missing(0.), "Shingle left · no free lodge");
        assert!(missing(1.).contains("unconfirmed"));
        log.1 = 2.;
        log.push_grouped(vec![], "Shingle starved", 0., None, "starved");
        assert_eq!(v.outcome(changed[1].0, &changed[1].1, &log.0, 1.), "Shingle starved");
    }

    #[test]
    fn housing_respects_drawn_district_edges() {
        let mut s = crate::terrain_render::test_flat_sim(32);
        let pond = sim::ponds::PondId(1);
        s.ponds.districts.insert(pond, sim::work::Area { min: (4, 4), max: (10, 10) });
        let v = View::new(&s, &[]);
        assert!(v.in_district((10, 8), pond));
        assert!(!v.in_district((11, 8), pond));
        assert!(!v.in_district((10, 8), sim::ponds::PondId(2)));
    }

    #[test]
    fn canal_needs_explored_water_and_a_new_obstacle() {
        let mut s = crate::terrain_render::test_flat_sim(32);
        let source = (14, 16);
        let block = (15, 16);
        let i = 16 * 32 + 14;
        s.nav.surface[i] = sim::nav::Surface::Water;
        s.water.depth[i] = 1.;
        s.water.depth[i + 1] = 0.;
        let r = sim::raft_landing::PotentialRoute {
            from: BuildingId(1),
            to: BuildingId(2),
            cells: vec![source, block],
            blocked: vec![block],
            land: 1,
            shallow: 0,
            locks: 0,
        };
        let mut pilot = Pilot::default();
        for (i, key) in ["Dam", "Stockpile", "Lodge"].into_iter().enumerate() {
            s.buildings.buildings.push(Building::new(
                BuildingId(i as u64 + 1),
                Kind::of(key),
                (2, 2 + i * 4),
                Status::Complete,
            ));
        }
        s.fog = sim::fog::Fog::unseen(32);
        assert!(pilot.channel(&View::new(&s, &[]), &r).is_none());
        s.fog.reveal((14., 16.), 8.);
        let v = View::new(&s, &[]);
        assert!(v.available(Kind::of("Canal")) && v.raftable(source));
        let (p, q) = pilot.channel(&v, &r).unwrap();
        assert!(v.raftable(p) && sim::canals::canal_line(&[p, q]).contains(&block));
        pilot.trials.insert(block);
        assert!(pilot.channel(&v, &r).is_none());
    }

    #[test]
    fn route_review_tracks_first_sailing_and_delivery() {
        let mut s = crate::terrain_render::test_flat_sim(32);
        let k = Kind::of("RaftLanding");
        s.buildings.buildings = vec![
            Building::new(BuildingId(1), k, (10, 5), Status::Complete),
            Building::new(BuildingId(2), k, (10, 15), Status::Complete),
        ];
        let mut v = View::new(&s, &[]);
        let mut pilot = Pilot::default();
        assert!(pilot.transport(&v, false).is_none());
        v.link = Some((BuildingId(1), BuildingId(2), true));
        assert!(pilot.transport(&v, false).is_some());
        assert!(pilot.transport(&v, false).is_none());
        v.sailing = true;
        assert!(pilot.transport(&v, false).is_some());
        v.trips = 1;
        assert!(pilot.transport(&v, false).is_some());
        v.sailing = false;
        assert!(pilot.transport(&v, false).is_none());
    }
}
