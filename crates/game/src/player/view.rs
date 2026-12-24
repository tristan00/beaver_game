use super::{BeaverId, BuildingId, Cell, Job, Kind, PondId};
use crate::build_logic;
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
    pub balanced: bool,
    pub preparing: bool,
}

pub struct Host {
    pub at: Cell,
    pub stocked: bool,
    pub spare: i32,
    pub capacity: (PondId, usize),
}

pub struct Crew {
    pub pond: PondId,
    pub free: usize,
    pub roles: Vec<(Job, usize, bool)>,
}

pub struct View<'a> {
    state: &'a sim::SimState,
    pub date: Date,
    pub sites: Vec<Site>,
    pub people: Vec<(BeaverId, Cell)>,
    pub crews: Vec<Crew>,
    pub leaders: Vec<(PondId, BeaverId, i32, i32)>,
    pub alerts: Vec<(sim::hud::ProblemKind, Fix)>,
    pub divided: bool,
    pub movers: Vec<BeaverId>,
    pub vacant: usize,
    pub capacity: Option<(PondId, usize)>,
    pub hosts: Vec<Host>,
    pub sailing: bool,
    pub trips: u32,
    pub link: Option<(BuildingId, BuildingId, bool)>,
}

impl<'a> View<'a> {
    pub fn new(s: &'a sim::SimState, alerts: &'a [Problem]) -> Self {
        let sites = s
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
                    balanced: (b.kind.balances() || b.kind.balances_rafts()) && s.work.balanced.contains(&b.id),
                    preparing: s.ponds.provisions.contains(&b.id),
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
            .map(|b| b.id)
            .collect();
        let vacant = s
            .buildings
            .buildings
            .iter()
            .filter(|b| b.is_home_ready() && !s.colony.beavers.iter().any(|x| x.lodge == Some(b.id)))
            .count();
        let capacity = movers
            .first()
            .and_then(|&id| ponds.iter().find(|p| p.id == sim::ponds::pond_of_beaver(s, id)))
            .or_else(|| ponds.iter().max_by_key(|p| p.population))
            .map(|p| (p.id, p.water_cells));
        let hosts = ponds
            .iter()
            .filter(|p| p.workers > 0)
            .filter_map(|p| {
                let b = s.buildings.building(*p.lodges.first()?)?;
                let stocked =
                    Kind::home().row().cost.iter().all(|&(g, n)| sim::ponds::pond_stock(s, p.id, g).0.round() >= n);
                Some(Host {
                    at: (b.centre().0 as usize, b.centre().1 as usize),
                    stocked,
                    spare: p.capacity.round() as i32 - p.population as i32,
                    capacity: (p.id, p.water_cells),
                })
            })
            .collect();
        let mut docks = s.buildings.buildings.iter().filter(|b| b.kind.docks_rafts() && b.is_complete());
        let link = docks.next().zip(docks.next()).and_then(|(a, b)| {
            (sim::ponds::pond_of_building(s, a.id) != sim::ponds::pond_of_building(s, b.id))
                .then(|| (a.id, b.id, sim::raft_landing::route_operational(s, a.id, b.id)))
        });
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
                Some(Crew { pond, free: hc.free, roles })
            })
            .collect();
        let people = s.colony.beavers.iter().map(|b| (b.id, (b.pos.0 as usize, b.pos.1 as usize))).collect();
        let leaders = ponds
            .iter()
            .filter(|p| p.leader.is_none())
            .flat_map(|p| {
                s.colony
                    .beavers
                    .iter()
                    .filter(move |b| b.stage == sim::colony::Stage::Adult && sim::ponds::pond_of_beaver(s, b.id) == p.id)
                    .map(move |b| {
                        let aura = sim::traits::leader_aura(b);
                        (p.id, b.id, (aura.work * 100.).round() as i32, (aura.load * 100.).round() as i32)
                    })
            })
            .collect();
        let alerts = alerts.iter().map(|p| (p.kind, p.fix)).collect();
        Self {
            state: s,
            movers,
            vacant,
            capacity,
            hosts,
            link,
            sailing: s.fleet.rafts.iter().any(|r| r.hauler.is_some()),
            trips: s.run.raft_trips,
            date: Date::at(s.time_days),
            sites,
            people,
            crews,
            leaders,
            alerts,
            divided: !s.ponds.districts.is_empty(),
        }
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

    pub fn district(&self, a: Cell, b: Cell) -> Option<(usize, usize, usize, i32)> {
        let area = sim::work::Area { min: a, max: b };
        let (homes, stores, residents) = sim::ponds::district_preview(self.state, None, area).ok()?;
        Some((homes, stores, residents, sim::ponds::district_food(self.state, area).round() as i32))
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

    pub fn obstruction(&self) -> Option<sim::raft_landing::PotentialRoute> {
        sim::raft_landing::potential_routes(self.state).into_iter().next()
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
