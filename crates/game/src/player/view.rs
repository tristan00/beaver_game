use super::{BeaverId, BuildingId, Cell, Job, Kind, PondId};
use crate::{build_logic, hud::{self, Opening}};
use super::variety::Action;
use sim::{Command as C, fields::Species, economy::{self, Policy}};
use sim::{
    buildings::Good,
    calendar::Date,
    hud::{Fix, Problem},
};

pub struct Site {
    pub id: BuildingId,
    pub kind: Kind,
    pub at: Cell,
    pub progress: Option<i32>,
    pub working: bool,
    pub pond: PondId,
    pub expedition: bool,
    pub filled: bool,
    pub upkeep: bool,
    pub paused: bool,
    pub balancing: bool,
    pub filling: bool,
    pub reinforced: bool,
    pub faced: bool,
    pub upgrading: bool,
}

pub struct Host {
    pub at: Cell,
    pub lodge: BuildingId,
    pub stocked: bool,
    pub spare: i32,
    pub capacity: (PondId, usize),
}

pub struct Crew {
    pub pond: PondId,
    pub free: usize,
    pub residents: i32,
    pub managed: bool,
    pub automatic: bool,
    pub roles: Vec<(Job, usize, bool)>,
}

pub struct Community {
    pub id: PondId,
    pub home: Cell,
    pub leader: Option<BeaverId>,
    pub adults: Vec<(BeaverId, Option<Job>, i32)>,
    pub successor: Option<BeaverId>,
    pub focus: sim::PondDirective,
    pub routine: (bool, bool),
    pub project: Option<BuildingId>,
    pub docks: Vec<BuildingId>,
    pub population: i32,
    pub crowded: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Link {
    pub a: BuildingId,
    pub b: BuildingId,
    pub open: bool,
    pub sailing: bool,
    pub delivered: bool,
}

pub struct View<'a> {
    state: &'a sim::SimState,
    pub date: Date,
    pub sites: Vec<Site>,
    pub people: Vec<(BeaverId, Cell)>,
    pub crews: Vec<Crew>,
    pub communities: Vec<Community>,
    pub links: Vec<Link>,
    pub alerts: Vec<(sim::hud::ProblemKind, Fix)>,
    pub travelling: bool,
    pub movers: Vec<(BeaverId, String)>,
    pub vacant: usize,
    pub pending: usize,
    pub capacity: Option<(PondId, usize)>,
    pub hosts: Vec<Host>,
    pub habitats: Vec<String>,
}

impl<'a> View<'a> {
    pub fn new(s: &'a sim::SimState, alerts: &'a [Problem]) -> Self {
        let sites: Vec<_> = s
            .buildings
            .buildings
            .iter()
            .map(|b| {
                let progress = s
                    .work
                    .place(b.id)
                    .and_then(|p| p.site.as_ref())
                    .filter(|_| !b.is_complete())
                    .map(|site| (site.fraction() * 10.).round() as i32);
                let working = !b.is_complete()
                    || (b.kind.is_dam() && sim::dams::has_work_for(s, b.id, false))
                    || (b.kind.is_canal() && sim::canals::has_work_for(s, b.id, false));
                Site {
                    id: b.id,
                    kind: b.kind,
                    at: (b.centre().0 as usize, b.centre().1 as usize),
                    progress,
                    working,
                    pond: sim::ponds::pond_of_building(s, b.id),
                    expedition: s.ponds.expeditions.contains_key(&b.id),
                    filled: s.work.place(b.id).is_some_and(|p| p.filled() > 0),
                    upkeep: b.dam.as_ref().is_some_and(|d| d.upkeep) || b.canal.as_ref().is_some_and(|k| k.upkeep),
                    paused: s.work.place(b.id).is_some_and(|p| p.paused),
                    balancing: s.work.balanced.contains(&b.id),
                    filling: s.work.fills.contains(&b.id),
                    reinforced: b.reinforced,
                    faced: b.pebbled,
                    upgrading: s.maintenance.jobs.contains_key(&b.id),
                }
            })
            .collect();
        let ponds = sim::ponds::list(s);
        let movers: Vec<_> = s
            .colony
            .beavers
            .iter()
            .filter(|b| {
                b.lodge.is_some()
                    && b.mate.is_none()
                    && s.colony.lives_with_parent(b)
                    && b.age_years() >= sim::colony::LEAVE_HOME_AGE_YEARS - 1.
            })
            .map(|b| (b.id, b.name.clone()))
            .collect();
        let empty: Vec<_> = s
            .buildings
            .buildings
            .iter()
            .filter(|b| b.is_home_ready() && !s.colony.beavers.iter().any(|x| x.lodge == Some(b.id)))
            .map(|b| b.id)
            .collect();
        let capacity = movers
            .first()
            .and_then(|(id, _)| ponds.iter().find(|p| p.id == sim::ponds::pond_of_beaver(s, *id)))
            .or_else(|| ponds.iter().max_by_key(|p| p.population))
            .map(|p| (p.id, p.water_cells));
        let habitats = ponds.iter().map(|p| {
            let local = p.lodges.iter().filter(|id| empty.contains(id)).count();
            format!("{}  {}/{:.0} residents, {} wet cells, {} workers, {local} vacant homes",
                p.name, p.population, p.capacity, p.water_cells, p.workers)
        }).collect();
        let mut hosts: Vec<_> = ponds
            .iter()
            .filter(|p| p.workers > 0)
            .filter_map(|p| {
                let b = s.buildings.building(*p.lodges.first()?)?;
                let stocked =
                    Kind::home().row().cost.iter().all(|&(g, n)| sim::ponds::pond_stock(s, p.id, g).0.round() >= n);
                Some(Host {
                    lodge: b.id,
                    at: (b.centre().0 as usize, b.centre().1 as usize),
                    stocked,
                    spare: p.capacity.round() as i32 - p.population as i32,
                    capacity: (p.id, p.water_cells),
                })
            })
            .collect();
        hosts.sort_by_key(|h| (!h.stocked, -h.spare));
        let mut links = Vec::new();
        let communities: Vec<_> = ponds.iter().filter(|p| p.settled && p.population > 0).filter_map(|p| {
            let home = sites.iter().find(|b| p.lodges.contains(&b.id) && !b.working)?.at;
            let plan = s.ponds.orders.get(&p.id);
            let adults = s.colony.beavers.iter().filter(|b| sim::ponds::can_lead(s, p.id, b.id)).map(|b| {
                let skill = hud::top_skill(b);
                (b.id, skill.map(|s| s.0), skill.map_or(0, |s| (s.1 * 100.).round() as i32))
            }).collect();
            Some(Community {
                id: p.id, home, adults, leader: p.leader, population: p.population as i32,
                crowded: p.crowding < sim::ponds::OVERCROWD_WARN,
                successor: plan.and_then(|o| o.successor),
                focus: sim::ponds::directive(s, p.id),
                routine: plan.map_or((false, false), |o| (o.housing, o.storage)),
                project: sim::economy::project(s, p.id),
                docks: sites.iter().filter(|b| b.pond == p.id && b.kind.docks_rafts() && !b.working).map(|b| b.id).collect(),
            })
        }).collect();
        let flows = sim::raft_landing::flow_edges(s);
        for (i, p) in communities.iter().enumerate() {
            for q in &communities[i + 1..] {
                for &a in &p.docks {
                    for &b in &q.docks {
                        let traffic = flows.iter().filter(|f| (f.from, f.to) == (a,b) || (f.from, f.to) == (b,a));
                        let delivered = traffic.clone().any(|f| f.trips > 0);
                        let sailing = !delivered && traffic.clone().any(|f| f.active > 0);
                        links.push(Link { a, b, open: sim::raft_landing::route_operational(s, a, b), sailing, delivered });
                    }
                }
            }
        }
        let crews = std::iter::once(PondId::NONE)
            .chain(ponds.iter().map(|p| p.id))
            .filter_map(|pond| {
                let hc = sim::jobs::headcount_pond(s, Some(pond));
                if hc.total == 0 {
                    return None;
                }
                let roles = sim::jobs::jobs_board_pond(s, Some(pond))
                    .into_iter()
                    .map(|r| (r.role, r.filled, sim::jobs::role_add_check_pond(s, Some(pond), r.role).is_ok()))
                    .collect();
                let residents = s.colony.beavers.iter().filter(|b| sim::ponds::pond_of_beaver(s, b.id) == pond).count() as i32;
                let managed = sim::ponds::directive(s, pond) != sim::PondDirective::None;
                Some(Crew { pond, free: hc.free, roles, residents, managed, automatic: sim::ponds::auto_assign(s, pond) })
            })
            .collect();
        let people = s.colony.beavers.iter().map(|b| (b.id, (b.pos.0 as usize, b.pos.1 as usize))).collect();
        let alerts = alerts.iter().map(|p| (p.kind, p.fix)).collect();
        Self {
            state: s,
            movers,
            vacant: empty.len(),
            pending: s.buildings.buildings.iter().filter(|b| b.kind.is_home() && !b.is_complete()).count(),
            capacity,
            hosts,
            habitats,
            date: Date::at(s.time_days),
            sites,
            people,
            crews,
            communities,
            links,
            alerts,
            travelling: !s.ponds.expeditions.is_empty(),
        }
    }

    pub fn in_territory(&self, c: Cell, pond: PondId) -> bool {
        self.state.ponds.cell_pond(c) == pond
    }

    pub fn pond_name(&self, id: PondId) -> String {
        sim::ponds::pond_label(self.state, id)
    }

    pub fn outcome(&self, id: BeaverId, name: &str, journal: &[crate::hud::Notice], since: f64) -> String {
        let colony = &self.state.colony;
        if let Some(b) = colony.beaver(id) {
            let home = b.lodge.map_or_else(|| "no lodge".into(), |l| format!("Lodge #{}", l.0));
            let mate = b.mate.and_then(|m| colony.beaver(m)).map_or(String::new(), |m| format!(" with {}", m.name));
            let pond = self.pond_name(sim::ponds::pond_of_beaver(self.state, id));
            return format!("{}  {home}{mate}  /  {pond}", b.name);
        }
        journal.iter().rev().find(|n| {
            n.day >= since && matches!(n.group.as_deref(), Some("dispersed" | "left" | "starved" | "froze" | "injury" | "exhaustion" | "old_age" | "predator"))
                && n.text.strip_prefix(name).is_some_and(|s| s.starts_with(' '))
        }).map_or_else(|| format!("{name} absent, cause unconfirmed"), |n| n.text.clone())
    }

    pub fn stock(&self, key: &str) -> i32 {
        sim::stock::totals(self.state, None, Good::of(key)).usable.round() as i32
    }

    pub fn candidate(&self) -> Option<sim::society::RequestId> {
        self.alerts.iter().find_map(|p| match p.1 {
            Fix::InspectCandidate(id) | Fix::Accept(id) => Some(id),
            _ => None,
        })
    }

    pub fn available(&self, k: Kind) -> bool {
        k.row().menu.is_some() && k.category().is_some() && self.state.unlocked(k).is_ok()
    }

    pub fn local(&self, pond: PondId, good: Good) -> i32 {
        sim::ponds::pond_stock(self.state, pond, good).0.round() as i32
    }

    pub fn policy(&self, pond: PondId, good: Good) -> Policy {
        economy::policy(self.state, pond, good)
    }

    pub fn needed(&self, pond: PondId, good: Good) -> i32 {
        economy::project(self.state, pond).map_or(0, |id| economy::materials(self.state, id, good).ceil() as i32)
    }

    pub fn shortfall(&self, pond: PondId, good: Good) -> i32 {
        economy::shortfall(self.state, pond, good).ceil() as i32
    }

    pub fn builder(&self, pond: &Community, site: &Site) -> Option<Action> {
        let s = self.state;
        let worker = pond.adults.iter().filter(|a| !sim::jobs::is_busy(s, a.0) && sim::agents::place_in_lodge_range(s, a.0, site.id))
            .max_by_key(|a| (a.1 == Some(Job::of("Builder")), a.2))?;
        let cell = s.buildings.building(site.id)?.cells().find(|&(x,y)| s.fog.explored((x,y))
            && hud::pick(s, None, (x,y), (x as f32 + 0.5, y as f32 + 0.5)) == crate::flow::Selection::Site(site.id))?;
        Some(Action::Work(worker.0, site.id, cell))
    }

    pub fn project(&self, pond: PondId) -> Option<BuildingId> {
        self.sites.iter().find(|b| b.working && !b.expedition && economy::eligible_project(self.state, pond, b.id)).map(|b| b.id)
    }

    pub fn transfer(&self, dock: BuildingId, pond: PondId) -> bool {
        self.state.buildings.building(dock).is_some_and(|b| self.state.ponds.covers(pond, sim::ponds::centre(b)))
    }

    pub fn migration(&self) -> Option<C> {
        let s = self.state;
        for to in self.communities.iter().filter(|p| !p.crowded) {
            let Some(lodge) = self.sites.iter().find(|b| b.pond == to.id && b.kind.is_home() && !b.working
                && !s.colony.beavers.iter().any(|a| a.lodge == Some(b.id))).map(|b| b.id) else { continue };
            for from in self.communities.iter().filter(|p| p.crowded && p.adults.len() >= 4) {
                for &(who, _, _) in &from.adults {
                    let family = s.colony.beaver(who)?.family;
                    let members = s.colony.beavers.iter().filter(|a| a.family == family);
                    if members.clone().count() <= sim::colony::LODGE_CAPACITY
                        && members.clone().all(|a| Some(a.id) != from.leader && Some(a.id) != from.successor && s.ponds.expedition(a.id).is_none()) {
                        return Some(C::MigrateFamily { family, lodge });
                    }
                }
            }
        }
        None
    }

    pub fn farm(&self, pond: PondId) -> bool {
        self.state.fields.items.iter().any(|f| self.owner(f.seedbed) == Some(pond))
    }

    pub fn pair(&self) -> Option<(BeaverId, BeaverId, BuildingId)> {
        let s = self.state;
        let singles: Vec<_> = s.colony.beavers.iter().filter(|v| v.mate.is_none()
            && v.stage == sim::colony::Stage::Adult && s.ponds.expedition(v.id).is_none()).map(|v| v.id).collect();
        singles.iter().find_map(|&a| singles.iter().find_map(|&b| {
            if !s.colony.can_pair(a, b) { return None; }
            let lodge = hud::best_pair_lodge(s, a, b)?;
            s.ponds.available_home(lodge).then_some((a, b, lodge))
        }))
    }

    pub fn expedition(&self, from: &Community, around: Cell, attempt: usize) -> Option<Action> {
        let s = self.state;
        let (a, b, food) = from.adults.iter().find_map(|&(a, _, _)| {
            from.adults.iter().find_map(|&(b, _, _)| {
                if !sim::expedition::pair(s, a, b) || sim::expedition::members(s, a, b).len() > sim::colony::LODGE_CAPACITY { return None; }
                let cap = [a, b].into_iter().map(|id| sim::agents::load_cap(s, id, Good::food())).sum::<f32>();
                let food = [4, 2].into_iter().find(|&n| cap >= n as f32 && sim::expedition::store(s, a, n).is_some())?;
                Some((a, b, food))
            })
        })?;
        let mut sites: Vec<_> = self.nearby(around, 12).into_iter()
            .filter(|&c| sim::agents::dist2(c, from.home) >= 64
                && sim::expedition::site(s, build_logic::anchor(Kind::home(), c), None).is_ok())
            .take(8).collect();
        if sites.is_empty() { return None; }
        let at = sites.swap_remove(attempt % sites.len());
        Some(Action::Found(a, b, food, at))
    }

    pub fn nearby(&self, home: Cell, radius: usize) -> Vec<Cell> {
        let mut cells: Vec<_> = (home.0.saturating_sub(radius)..=home.0 + radius)
            .flat_map(|x| (home.1.saturating_sub(radius)..=home.1 + radius).map(move |y| (x, y)))
            .filter(|&p| self.water(p).is_some()).collect();
        cells.sort_by_key(|&c| sim::agents::dist2(c, home));
        cells
    }

    pub fn field(&self, seedbed: BuildingId, tree: bool) -> Option<Action> {
        let s = self.state;
        if s.fields.items.iter().any(|f| f.species.is_tree() == tree) { return None; }
        let (trees, land, water) = sim::fields::flora_species(s);
        let mut species: Vec<_> = if tree { trees.into_iter().map(Species::Tree).collect() }
            else { land.into_iter().chain(water).map(Species::Plant).collect() };
        species.retain(|&sp| s.fields.species_stock(sp) > 0 || sim::fields::wild_count(s, sp) > 0);
        if species.is_empty() { return None; }
        species.sort_by_key(|&sp| std::cmp::Reverse(s.fields.species_stock(sp)));
        let cells = self.nearby(s.buildings.building(seedbed)?.pos, 15);
        for sp in species {
            for &a in &cells {
                let b = (a.0 + 2, a.1 + 2);
                if let Ok((id, plot)) = sim::fields::check_box(s, sp, a, b)
                    && id == seedbed && plot.iter().any(|&c| sim::fields::cell_fit(s, id, sp, c) == sim::fields::CellFit::Ideal) {
                    return Some(Action::Plant(sp, a, b));
                }
            }
        }
        None
    }

    pub fn area(&self, kind: Kind, near: Cell) -> Option<Action> {
        let s = self.state;
        let tool = kind.excavation()?;
        let side = tool.min_side.max((tool.min_cells as f32).sqrt().ceil() as usize);
        for a in self.nearby(near, 17) {
            let b = (a.0 + side - 1, a.1 + side - 1);
            let area = sim::work::Area { min: a, max: b };
            if (a.0..=b.0).any(|x| (a.1..=b.1).any(|y| self.water((x,y)) != Some(false) || s.fields.at((x,y)).is_some())) { continue; }
            if self.sites.iter().any(|site| sim::agents::dist2(site.at, (a.0 + side / 2, a.1 + side / 2)) <= 36) { continue; }
            if let Ok(plan) = sim::canals::plan_area(s, kind, area) && sim::canals::check(&plan).is_ok() {
                return Some(Action::Dig(kind, a, b));
            }
        }
        None
    }

    pub fn opening(&self, id: BuildingId, what: Opening) -> Option<Cell> {
        let s = self.state;
        s.buildings.building(id)?.cells().find(|&c| s.fog.explored(c) && hud::opening_fits(s, id, c, what).is_ok())
    }

    pub fn gate(&self, id: BuildingId) -> Option<Cell> {
        self.state.buildings.building(id)?.gates().iter()
            .find(|g| g.built && !g.switch && g.pending.is_none() && !matches!(g.setting, sim::GateSetting::Level(_)))
            .map(|g| g.cell)
    }

    pub fn expandable(&self, id: BuildingId) -> bool {
        self.state.buildings.building(id).is_some_and(|b| b.gates().is_empty())
    }

    pub fn grow_dam(&self, id: BuildingId, growth: sim::DamGrowth) -> bool {
        let s = self.state;
        match growth {
            sim::DamGrowth::Raise => sim::dams::plan_raise(s, id, &[]),
            sim::DamGrowth::Widen => sim::dams::plan_widen(s, id),
            sim::DamGrowth::Extend => sim::dams::plan_extend(s, id),
        }.is_ok()
    }

    pub fn grow_canal(&self, id: BuildingId, growth: sim::CanalGrowth) -> bool {
        sim::canals::growth_labour(self.state, id, growth, &[]).is_ok()
    }

    pub fn traffic(&self, pid: PondId) -> bool {
        self.links.iter().any(|l| l.open && [l.a, l.b].iter().any(|&id| self.owner(id) == Some(pid)))
    }

    pub fn owner(&self, id: BuildingId) -> Option<PondId> {
        self.sites.iter().find(|b| b.id == id).map(|b| b.pond)
    }

    pub fn confirmed(&self, action: &Action) -> bool {
        let s = self.state;
        let site = |id| self.sites.iter().find(|b| b.id == id);
        let town = |pid| self.communities.iter().find(|p| p.id == pid);
        match *action {
            Action::Work(who, id, _) => s.agents.get(who).is_some_and(|a|
                a.assignment == Some(sim::agents::Assignment::Build(Some(id)))),
            Action::Found(a, _, _, _) => s.ponds.expedition(a).is_some(),
            Action::Dig(kind, a, b) => self.sites.iter().any(|v| v.kind == kind && (a.0..=b.0).contains(&v.at.0) && (a.1..=b.1).contains(&v.at.1)),
            Action::Plant(sp, a, _) => s.fields.items.iter().any(|f| f.species == sp && f.cells.iter().any(|c| c.cell == a)),
            Action::Opening(id, cell, kind) => sim::gates::gate_of(s, id, cell).is_some_and(|g| match kind {
                Opening::Gate => !g.switch,
                Opening::Lock => sim::locks::pending(s, cell) || sim::locks::is_lock(s, cell),
                Opening::Switch => g.switch,
            }),
            Action::Level(id, cell) => sim::gates::gate_of(s, id, cell).is_some_and(|g| matches!(g.wanted(), sim::GateSetting::Level(_))),
            Action::Dam(id, _) | Action::Canal(id, _) => site(id).is_some_and(|b| b.working),
            Action::Order(ref cmd) => match *cmd {
                C::SetAutoAssign { pond, on } => sim::ponds::auto_assign(s, pond) == on,
                C::SetSupply { pond, good, policy } => self.policy(pond, good) == policy,
                C::SetPondProject { pond, building } => town(pond).is_some_and(|p| p.project == building),
                C::SetPondDirective { pond, directive } => town(pond).is_some_and(|p| p.focus == directive),
                C::SetRoutine { pond, housing, storage } => town(pond).is_some_and(|p| p.routine == (housing, storage)),
                C::SetSuccessor { pond, beaver } => town(pond).is_some_and(|p| p.successor == beaver),
                C::SetPondLeader { pond, beaver } => town(pond).is_some_and(|p| p.leader == beaver),
                C::TransferBuilding { building, pond } => self.owner(building) == Some(pond),
                C::SetUpkeep { building, on } => site(building).is_some_and(|b| b.upkeep == on),
                C::SetBalance { building, on } => site(building).is_some_and(|b| b.balancing == on),
                C::SetPaused { building, paused } => site(building).is_some_and(|b| b.paused == paused),
                C::FillStore { store, on } => site(store).is_some_and(|b| b.filling == on),
                C::Refit { building, .. } => site(building).is_some_and(|b| b.upgrading),
                C::MigrateFamily { family, lodge } => s.colony.beavers.iter().any(|b| b.family == family && b.lodge == Some(lodge)),
                C::PairBeavers { a, b, .. } => s.colony.beaver(a).is_some_and(|v| v.mate == Some(b)),
                C::StaffBuilding { building, .. } => site(building).is_some_and(|b| b.filled),
                _ => false,
            },
        }
    }

    pub fn raftable(&self, c: Cell) -> bool {
        self.state.fog.explored(c) && sim::raft_landing::raft_water(self.state, c)
    }

    pub fn dock(&self, id: BuildingId) -> Vec<Cell> {
        self.state
            .buildings
            .building(id)
            .into_iter()
            .flat_map(|b| sim::raft_landing::approaches(self.state, b))
            .filter(|&p| self.raftable(p))
            .collect()
    }

    pub fn approach(&self, c: Cell) -> Vec<Cell> {
        let k = Kind::of("RaftLanding");
        let cells = build_logic::footprint(k, build_logic::anchor(k, c));
        cells
            .iter()
            .flat_map(|&(x, y)| [(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y.wrapping_sub(1))])
            .filter(|p| !cells.contains(p) && self.raftable(*p))
            .collect()
    }

    pub fn obstructions(&self) -> Vec<sim::raft_landing::PotentialRoute> {
        sim::raft_landing::potential_routes(self.state)
    }

    pub fn water(&self, c: Cell) -> Option<bool> {
        self.state
            .fog
            .explored(c)
            .then(|| self.state.water.depth.get(c.0, c.1).is_some_and(|&d| d > sim::buildings::WET_DEPTH))
    }

    pub fn site(&self, k: Kind, c: Cell) -> bool {
        let pos = build_logic::anchor(k, c);
        build_logic::footprint(k, pos).iter().all(|&p| self.state.fog.explored(p))
            && build_logic::site_preview(self.state, k, c).is_valid()
    }

    pub fn line(&self, k: Kind, a: Cell, b: Cell) -> Option<i32> {
        let line = if k.is_dam() { sim::dams::line(&[a, b]) } else { sim::canals::canal_line(&[a, b]) };
        if !line.iter().all(|&c| self.state.fog.explored(c)) {
            return None;
        }
        if k.is_dam() {
            build_logic::check_dam(self.state, &line).ok()?;
            Some(build_logic::line_cost(self.state, &line).round() as i32)
        } else {
            let plan = sim::canals::plan(self.state, &line).ok()?;
            sim::canals::check(&plan).ok()?;
            plan.cells.iter().all(|c| self.state.fog.explored(c.cell)).then(|| plan.labour_days().ceil() as i32)
        }
    }
}
