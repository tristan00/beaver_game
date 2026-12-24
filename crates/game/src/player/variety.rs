use super::{BeaverId, BuildingId, Cell, Kind, view::{Community, View}};
use crate::hud::Opening;
use sim::{CanalGrowth, Command as C, DamGrowth, PondDirective as Focus, buildings::Good, economy::{Mode, Policy}, fields::Species, maintenance::Refit};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub enum Action {
    Order(C),
    Work(BeaverId, BuildingId, Cell),
    Found(BeaverId, BeaverId, u8, Cell),
    Plant(Species, Cell, Cell),
    Dig(Kind, Cell, Cell),
    Opening(BuildingId, Cell, Opening),
    Level(BuildingId, Cell),
    Dam(BuildingId, DamGrowth),
    Canal(BuildingId, CanalGrowth),
}

type Key = (&'static str, u64);

#[derive(Default)]
pub struct Variety {
    turn: usize,
    tried: HashMap<Key, (usize, usize)>,
    covered: HashSet<Key>,
    topics: HashSet<&'static str>,
    pending: Option<(Key, Action)>,
    best: Option<(i32, Key, Action)>,
}

impl Variety {
    pub fn observe(&mut self, v: &View) {
        self.turn += 1;
        if let Some((key, action)) = self.pending.take() {
            if v.confirmed(&action) {
                self.topics.insert(key.0);
                if !matches!(action, Action::Order(C::SetSupply { .. })) { self.covered.insert(key); }
                self.tried.remove(&key);
                bevy::log::info!("Pilot observed {} on {} ({})", key.0, key.1, self.topics.len());
            } else {
                let (failures, retry) = self.tried.entry(key).or_default();
                *failures += 1;
                *retry = self.turn + (4 << (*failures).min(4));
            }
        }
    }

    fn offer(&mut self, topic: &'static str, id: u64, importance: i32, make: impl FnOnce(usize) -> Option<Action>) {
        let key = (topic, id);
        let (failed, retry) = self.tried.get(&key).copied().unwrap_or_default();
        if self.turn < retry || self.covered.contains(&key) { return; }
        let new = !self.topics.contains(topic);
        let rank = importance + if new { 30 } else { 0 } - 4 * failed as i32;
        if self.best.as_ref().is_some_and(|b| b.0 >= rank) { return; }
        if let Some(action) = make(failed) {
            self.best = Some((rank, key, action));
        } else {
            self.tried.insert(key, (failed, self.turn + 6));
        }
    }

    fn order(&mut self, topic: &'static str, id: u64, importance: i32, cmd: C) {
        self.offer(topic, id, importance, |_| Some(Action::Order(cmd)));
    }

    pub fn choose(&mut self, v: &View, safe: bool, active: usize) -> Option<(&'static str, Action)> {
        self.trade(v);
        for p in &v.communities { self.settlement(v, p, safe, active); }
        if safe && v.communities.len() == 1 && let Some(c) = v.crews.iter().find(|c| !c.managed && !c.automatic && c.free > 1) {
            self.order("Staff spare hands", c.pond.0, 23, C::SetAutoAssign { pond: c.pond, on: true });
        }
        if safe && !v.travelling && let Some((a, b, lodge)) = v.pair() {
            self.order("Start a household", a.0, 32, C::PairBeavers { a, b, lodge });
        }
        if safe && !v.travelling && let Some(cmd @ C::MigrateFamily { lodge, .. }) = v.migration() {
            self.order("Relieve a crowded pond", lodge.0, 28, cmd);
        }
        for b in &v.sites {
            if b.expedition { continue; }
            let id = b.id;
            if b.working || b.paused {
                let defer = b.working && b.kind.is_waterworks() && v.sites.iter().any(|other| other.working && !other.expedition
                    && other.pond == b.pond && other.kind.is_home());
                if b.paused != defer {
                    self.order(if defer { "Pause for urgent housing" } else { "Resume construction" },
                        id.0, 80, C::SetPaused { building: id, paused: defer });
                } else if !b.paused && b.progress.is_some() && !b.kind.is_waterworks()
                    && let Some(p) = v.communities.iter().find(|p| p.id == b.pond && v.local(p.id, Good::food()) >= p.population) {
                    self.offer("Send an idle builder", id.0, 34, |_| v.builder(p, b));
                }
                continue;
            }
            if b.kind.balances() && !b.balancing {
                self.order("Balance local stores", id.0, 20, C::SetBalance { building: id, on: true });
            }
            if b.kind.docks_rafts() && !b.filled && v.traffic(b.pond)
                && v.crews.iter().any(|c| c.pond == b.pond && c.free > 1 && !c.managed) {
                self.order("Crew a landing", id.0, 36, C::StaffBuilding { building: id, delta: 1 });
            }
            if b.kind.is_waterworks() && !b.upkeep {
                self.order("Maintain the waterway", id.0, 26, C::SetUpkeep { building: id, on: true });
            }
            if !safe { continue; }
            if b.kind.key() == "FoodCache" && !b.filling && v.local(b.pond, Good::food()) > 0 {
                self.order("Shelter food from spoilage", id.0, 25, C::FillStore { store: id, on: true });
            }
            if b.kind.key() == "Seedbed" && v.available(Kind::field()) {
                for (name, tree) in [("Plant a food field", false), ("Start a woodlot", true)] {
                    self.offer(name, id.0, 35, |_| v.field(id, tree));
                }
            }
            if active > 0 || b.upgrading { continue; }
            if b.kind.is_waterworks() {
                self.waterworks(v, id, b.kind);
            } else if !b.reinforced && sim::maintenance::can_reinforce(b.kind) && v.local(b.pond, Good::of("Mud")) >= 10 {
                self.order("Reinforce with mud", id.0, 12, C::Refit { building: id, refit: Some(Refit::Reinforce) });
            } else if !b.faced && sim::maintenance::can_pebble(b.kind) && v.local(b.pond, Good::of("Pebbles")) >= 10 {
                self.order("Face with pebbles", id.0, 12, C::Refit { building: id, refit: Some(Refit::Facing) });
            }
        }
        let (_, key, action) = self.best.take()?;
        self.pending = Some((key, action.clone()));
        Some((key.0, action))
    }

    fn settlement(&mut self, v: &View, p: &Community, safe: bool, active: usize) {
        let pond = p.id;
        let local = |g| v.local(pond, g);
        let food = Good::food();
        if local(food) > 10 && v.policy(pond, food) == Policy::default() {
            self.order("Set a local food reserve", pond.0, 16, C::SetSupply { pond, good: food, policy: Policy { reserve: 10, ..Policy::default() } });
        }
        if p.project.is_none() && let Some(id) = v.project(pond) {
            self.order("Prioritize local construction", id.0, 33, C::SetPondProject { pond, building: Some(id) });
        }
        if let Some(&(adult, _, skill)) = p.adults.iter().max_by_key(|a| a.2) {
            let current = p.adults.iter().find(|a| Some(a.0) == p.leader).map_or(0, |a| a.2);
            if p.leader.is_none() || (skill > current + 5 && p.successor.is_none() && safe) {
                self.order("Appoint a skilled leader", pond.0, 29, C::SetPondLeader { pond, beaver: Some(adult) });
            } else if p.successor.is_none() && let Some(teacher) = p.adults.iter().find(|a| Some(a.0) == p.leader)
                && let Some(&(heir, _, _)) = p.adults.iter().filter(|a| a.0 != teacher.0)
                    .max_by_key(|a| (a.1 == teacher.1, a.2 < teacher.2, a.2)) {
                self.order("Name a successor", pond.0, 18, C::SetSuccessor { pond, beaver: Some(heir) });
            }
        }
        if v.communities.len() >= 2 && p.leader.is_some() {
            if p.focus == Focus::None {
                let focus = Good::all().find(|&g| v.policy(pond, g).mode == Mode::Share).map(Focus::Supply)
                    .unwrap_or(if p.project.is_some() { Focus::Projects } else { Focus::Balanced });
                self.order("Delegate local work", pond.0, 21, C::SetPondDirective { pond, directive: focus });
            } else {
                if let Some(good) = Good::all().find(|&g| v.policy(pond, g).mode == Mode::Share)
                    && p.focus != Focus::Supply(good) {
                    self.order("Specialize an exporter", pond.0, 24, C::SetPondDirective { pond, directive: Focus::Supply(good) });
                }
                let (housing, storage) = p.routine;
                if !storage { self.order("Authorize stores", pond.0, 17, C::SetRoutine { pond, housing, storage: true }); }
                if !housing && (p.crowded || v.movers.len() > v.vacant) {
                    self.order("Authorize homes", pond.0, 22, C::SetRoutine { pond, housing: true, storage });
                }
            }
        }
        if p.docks.is_empty() {
            for other in v.communities.iter().filter(|q| q.docks.len() > 1) {
                if let Some(&building) = other.docks.iter()
                    .filter(|&&id| v.transfer(id, pond))
                    .min_by_key(|&&id| v.sites.iter().find(|b| b.id == id).map(|b| sim::agents::dist2(b.at, p.home))) {
                    self.order("Transfer a landing to its neighbours", pond.0, 60, C::TransferBuilding { building, pond });
                }
            }
        }
        if !safe || active > 0 { return; }
        if !v.travelling && p.adults.len() >= 4 && local(Good::food()) >= p.population * 2 {
            let dock = v.sites.iter().filter(|b| p.docks.contains(&b.id)).max_by_key(|b| sim::agents::dist2(p.home, b.at));
            if let Some(dock) = dock {
                self.offer("Found a neighbouring pond", pond.0, 46, |n| v.expedition(p, dock.at, n));
            }
        }
        if v.sites.iter().any(|b| b.kind.is_dam() && !b.working) {
            for (key, topic) in [("Pond", "Excavate a pond"), ("Hill", "Raise a bank"), ("Reshape", "Reshape land")] {
                let k = Kind::of(key);
                if v.available(k) && !v.sites.iter().any(|b| b.kind == k) && (key != "Hill" || local(Good::of("Mud")) >= 20) {
                    self.offer(topic, pond.0, 8, |_| v.area(k, p.home));
                }
            }
        }
    }

    fn waterworks(&mut self, v: &View, id: BuildingId, kind: Kind) {
        if let Some(cell) = v.gate(id) {
            self.offer("Regulate the water level", id.0, 38, |_| Some(Action::Level(id, cell)));
        }
        if kind.is_dam() || kind.excavation().is_some_and(|k| k.gates) {
            for (name, o) in [("Fit a gate", Opening::Gate), ("Provide a lock", Opening::Lock), ("Route a channel with a switch", Opening::Switch)] {
                if o != Opening::Lock && !v.expandable(id) { continue; }
                self.offer(name, id.0, 20, |_| v.opening(id, o).map(|c| Action::Opening(id, c, o)));
            }
        }
        if kind.is_dam() {
            for (name, growth) in [("Widen a dam", DamGrowth::Widen), ("Raise the crest", DamGrowth::Raise), ("Extend a dam", DamGrowth::Extend)] {
                self.offer(name, id.0, 14, |_| v.grow_dam(id, growth).then_some(Action::Dam(id, growth)));
            }
        } else if let Some(exc) = kind.excavation() {
            for (name, growth) in [("Reach raft depth", CanalGrowth::Raftable), ("Widen a canal", CanalGrowth::Widen), ("Deepen a cut", CanalGrowth::Deepen), ("Raise the earthworks", CanalGrowth::Raise)] {
                if exc.grow.contains(&growth) {
                    self.offer(name, id.0, 14, |_| v.grow_canal(id, growth).then_some(Action::Canal(id, growth)));
                }
            }
        }
    }

    fn trade(&mut self, v: &View) {
        for link in v.links.iter().filter(|l| l.open) {
            let (Some(left), Some(right)) = (v.owner(link.a), v.owner(link.b)) else { continue };
            for (source, dest) in [(left, right), (right, left)] {
                let residents = |id| v.communities.iter().find(|p| p.id == id).map_or(0, |p| p.population);
                for good in Good::all() {
                    let food = good == Good::food();
                    let floor = |id| if food { (residents(id) * 2).max(10) } else { 10 };
                    let share = v.policy(source, good);
                    let import = v.policy(dest, good);
                    if share.mode == Mode::Import || import.mode == Mode::Share { continue; }
                    let have = v.local(source, good) - v.needed(source, good);
                    let need = if import.mode == Mode::Import && import.reserve >= floor(dest) as u32 {
                        v.shortfall(dest, good)
                    } else { floor(dest) + v.needed(dest, good) - v.local(dest, good) };
                    if need <= 0 { continue; }
                    let score = if food && v.local(dest, good) < residents(dest) { 100 } else { 40 };
                    let reserve = |n: i32| (n as u32).div_ceil(10) * 10;
                    let source_min = reserve(floor(source));
                    if have <= source_min.max(share.reserve) as i32 { continue; }
                    let request = reserve(floor(dest));
                    let (topic, pond, target) = if share.reserve < source_min {
                        ("Protect local supplies", source, Policy { reserve: share.reserve + 10, ..share })
                    } else if share.mode != Mode::Share {
                        ("Share surplus", source, Policy { mode: Mode::Share, ..share })
                    } else if import.reserve < request {
                        ("Set a receiving reserve", dest, Policy { reserve: import.reserve + 10, ..import })
                    } else if import.mode != Mode::Import {
                        ("Request imports", dest, Policy { mode: Mode::Import, ..import })
                    } else if share.priority.is_none() && v.communities.iter().any(|p| p.id != dest
                        && v.policy(p.id, good).mode == Mode::Import && v.shortfall(p.id, good) > 0) {
                        ("Prefer the short pond", source, Policy { priority: Some(dest), ..share })
                    } else { continue };
                    self.order(topic, pond.0, score, C::SetSupply { pond, good, policy: target });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{Step, Steps, demonstrate};
    use crate::hud::{HudAction as H, PondOptions, pond_button};
    use sim::buildings::{Building, Status};

    fn valley() -> sim::SimState {
        let mut s = crate::terrain_render::test_flat_sim(32);
        s.time_days = 130.;
        s.colony = sim::colony::Colony::new(1);
        s.resources.keep(|_| false);
        s.fog.reveal_all();
        s.water.depth.as_mut_slice().fill(0.);
        s.water.ice.as_mut_slice().fill(0.);
        for y in 4..29 {
            s.water.depth[32 * y + 16] = 0.7;
            s.nav.surface[32 * y + 16] = sim::nav::Surface::Water;
        }
        for y in [5, 24] {
            let id = BuildingId(s.buildings.fresh_id());
            let dock = Building::new(id, Kind::of("RaftLanding"), (17, y), Status::Complete);
            s.water.depth[32 * y + 17] = 0.15;
            s.work.add_complete(&dock).unwrap();
            s.buildings.buildings.push(dock);
        }
        crate::hud::test_settlements(&mut s);
        sim::agents::place_beavers(&mut s);
        sim::names::step(&mut s);
        s
    }

    #[test]
    fn actual_shortage_drives_both_orders_through_available_reserve_steps() {
        let mut s = valley();
        let mut variety = Variety::default();
        let view = View::new(&s, &[]);
        let [link] = view.links[..] else { panic!("expected two settlements") };
        assert!(link.open);
        let source = view.owner(link.a).unwrap();
        let dest = view.owner(link.b).unwrap();
        let food = Good::food();
        s.buildings.stores.put_at(link.a, food, 60.).unwrap();
        for _ in 0..8 {
            let v = View::new(&s, &[]);
            variety.observe(&v);
            if !sim::economy::shipments(&s).is_empty() { break; }
            let (_, Action::Order(cmd @ C::SetSupply { pond, good, policy })) = variety.choose(&v, false, 0).unwrap()
                else { panic!("food should take precedence") };
            let old = v.policy(pond, good);
            assert_eq!(food, good);
            assert!(policy.reserve == old.reserve + 10 || policy.reserve == old.reserve && policy.mode != old.mode);
            let mut steps = Steps::new();
            demonstrate(&mut steps, Action::Order(cmd.clone()));
            assert!(matches!(steps[0].1, Step::Show(H::OpenSupply(p)) if p == pond));
            assert!(matches!(&steps[1].1, Step::Button(H::Cmd(c)) if c == &cmd));
            assert!(pond_button(&s, pond, PondOptions::Supply, &H::Cmd(cmd.clone())));
            s.apply(cmd).unwrap();
        }
        let v = View::new(&s, &[]);
        assert_eq!(v.policy(source, food).mode, Mode::Share);
        assert_eq!(v.policy(dest, food).mode, Mode::Import);
        assert_eq!(sim::economy::shipments(&s)[0].to, link.b);
        assert_eq!(variety.topics.len(), 4);
    }

    #[test]
    fn earthworks_need_a_whole_explored_plot_and_a_real_drag() {
        let mut s = valley();
        let kind = Kind::of("Pond");
        let v = View::new(&s, &[]);
        let home = v.communities[0].home;
        let action = v.area(kind, home).unwrap();
        let Action::Dig(_, a, b) = action else { panic!() };
        let mut steps = Steps::new();
        demonstrate(&mut steps, action);
        assert!(matches!(steps[1].1, Step::Button(H::Pick(k)) if k == kind));
        assert!(matches!(steps[3].1, Step::Mouse(c, true) if c == a));
        assert!(matches!(steps[4].1, Step::Mouse(c, false) if c == b));
        s.fog.seen.fill(0.);
        s.fog.disabled = false;
        s.fog.reveal((a.0 as f32, a.1 as f32), 1.);
        assert!(View::new(&s, &[]).area(kind, home).is_none());
    }

    #[test]
    fn individual_order_targets_a_visible_local_site() {
        let mut s = valley();
        let kind = Kind::of("StickPile");
        let v = View::new(&s, &[]);
        let at = v.nearby(v.communities[0].home, 8).into_iter()
            .find(|&c| v.site(kind, c) && v.in_territory(c, v.communities[0].id)).unwrap();
        let site = s.place_site(kind, crate::build_logic::anchor(kind, at)).unwrap();
        let v = View::new(&s, &[]);
        let b = v.sites.iter().find(|b| b.id == site).unwrap();
        let action = v.builder(&v.communities[0], b).unwrap();
        let Action::Work(who, id, cell) = action else { panic!() };
        assert_eq!(site, id);
        assert!(s.fog.explored(cell));
        assert!(!v.confirmed(&action));
        let mut steps = Steps::new();
        demonstrate(&mut steps, action.clone());
        assert!(matches!(steps.back().unwrap().1, Step::Work(a, b) if (a,b) == (who, id)));
        s.apply(C::Assign { who: vec![who], to: Some(sim::agents::Assignment::Work(id)), queue: false }).unwrap();
        assert!(View::new(&s, &[]).confirmed(&action));
    }

    #[test]
    fn leadership_and_delegation_use_the_current_pond_menu() {
        let mut s = valley();
        let mut variety = Variety::default();
        for _ in 0..15 {
            let v = View::new(&s, &[]);
            variety.observe(&v);
            let Some((_, Action::Order(cmd))) = variety.choose(&v, false, 0) else { break };
            let mut steps = Steps::new();
            demonstrate(&mut steps, Action::Order(cmd.clone()));
            if let Step::Show(H::ManagePond(id)) = steps[0].1 {
                let Step::Button(H::TogglePondOptions(p, panel)) = steps[1].1 else { panic!() };
                assert_eq!(id, p);
                assert!(pond_button(&s, id, panel, &H::Cmd(cmd.clone())), "{cmd:?}");
            }
            s.apply(cmd).unwrap();
        }
        let v = View::new(&s, &[]);
        assert!(v.communities.iter().all(|p| p.focus != Focus::None && p.routine.1 && p.successor.is_some()));
    }

    #[test]
    fn no_trade_through_a_closed_channel_and_no_phantom_coverage() {
        let mut s = valley();
        let dock = View::new(&s, &[]).links[0].a;
        s.buildings.stores.put_at(dock, Good::food(), 60.).unwrap();
        s.water.set_switch((16, 15), sim::water::SWITCH_ALL, 10.).unwrap();
        sim::raft_landing::step(&mut s);
        let v = View::new(&s, &[]);
        assert!(!v.links[0].open);
        let mut variety = Variety::default();
        let (first, action) = variety.choose(&v, false, 0).unwrap();
        assert!(!matches!(action, Action::Order(C::SetSupply { .. })));
        variety.observe(&v);
        assert!(variety.topics.is_empty());
        let failed = *variety.tried.keys().next().unwrap();
        assert_eq!(failed.0, first);
        let _ = variety.choose(&v, false, 0);
        assert_ne!(variety.pending.as_ref().map(|p| p.0), Some(failed));
    }

    #[test]
    fn novelty_prefers_new_experiences_and_does_not_repeat_completed_experiments() {
        let mut variety = Variety::default();
        variety.covered.insert(("A", 1));
        variety.topics.insert("A");
        let sample = |_| Some(Action::Dam(BuildingId(1), DamGrowth::Widen));
        variety.offer("A", 1, 200, sample);
        assert!(variety.best.is_none());
        variety.offer("A", 2, 20, sample);
        variety.offer("B", 2, 15, sample);
        assert!(matches!(variety.best, Some((_, ("B", _), _))));
        variety.offer("A", 2, 100, sample);
        assert!(matches!(variety.best, Some((_, ("A", _), _))));
    }

    #[test]
    fn founding_is_a_household_selection_and_an_explored_shore_click() {
        let mut s = valley();
        let a = View::new(&s, &[]).links[0].a;
        s.buildings.stores.put_at(a, Good::food(), 30.).unwrap();
        let v = View::new(&s, &[]);
        let action = v.expedition(&v.communities[0], (16, 15), 0).unwrap();
        let Action::Found(one, two, food, cell) = action else { panic!() };
        assert!(v.water(cell).is_some());
        let mut steps = Steps::new();
        demonstrate(&mut steps, action);
        assert!(steps.iter().any(|(_, step)| matches!(step, Step::Button(H::ChooseShore(x,y,f,None)) if (*x,*y,*f) == (one,two,food))));
        assert!(steps.iter().any(|(_, step)| matches!(step, Step::Mouse(c, true) if *c == cell)));
        assert!(!steps.iter().any(|(_, step)| matches!(step, Step::Button(H::Cmd(_)))));
    }
}
