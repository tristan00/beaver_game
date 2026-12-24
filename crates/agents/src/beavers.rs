use std::collections::{BTreeMap, BTreeSet};

use rules::agents::*;
use rules::buildings::{BuildingId, Good, Use};
use rules::colony::{BeaverId, Stage};
use rules::content::Duty as JobDuty;
use rules::jobs::Job;
use rules::nav::{Gait, Goal, NavGrid, Surface};
use rules::resources::ResourceKind;
use rules::supply::Spot;
use rules::water::Cell;
use rules::work::{Area, EPS as WORK_EPS, LABOUR_PER_DAY};
use rules::works::Spend;
use rules::SimState;

#[allow(clippy::too_many_arguments)]
fn step_move(sim: &mut SimState, ag: &mut Agent, dt: f32, duty: &Duty, from: Option<Source>, to: Dest, good: Good, haul: bool) {
    let pond = rules::ponds::pond_of_beaver(sim, ag.id);
    let can_build = |site| sim.ponds.expedition(ag.id) == Some(site) || rules::ponds::can_work_site(sim, pond, site);
    if matches!(to, Dest::Work(spot) if !can_build(spot.building) || spot.cell.is_some_and(|c| !work_cell_in_range(sim, ag.id, spot.building, c)))
        || matches!(to, Dest::Carry(Some(site)) if !can_build(site)) {
        return abandon(ag);
    }
    if ag.load.is_none() {
        let Some(src) = from else { return abandon(ag) };
        let cap = load_cap(sim, ag.id, good);
        let (ok, want) = match to {
            Dest::Carry(target) => {
                let ok = match target {
                    Some(b) => matches!(duty, Duty::Build(x) | Duty::Mend(x) if *x == b) && rules::work::needs_work(sim, b, ag.is_mender()),
                    None => matches!(duty, Duty::Farm) && !frozen(sim),
                };
                (ok, rules::work::carry_want(sim, target, cap))
            }
            Dest::Work(spot) => {
                let out = rules::supply::missing(sim, spot, good) - promised(sim, to, good, Some(ag.id));
                let allowed = matches!(duty, Duty::Build(b) | Duty::Mend(b) if *b == spot.building);
                (allowed && out > WORK_EPS, out.min(cap))
            }
            Dest::Store(dest) => {
                let room = cap.min(sim.buildings.store_space(dest, good));
                if !haul {
                    (matches!(duty, Duty::Collect(_)), room)
                } else {
                    if !matches!(duty, Duty::Haul(_)) || rules::ponds::pond_of_building(sim, dest) != pond { return abandon(ag); }
                    match src {
                        Source::Pile(_) => (true, room),
                        Source::Store(_) if sim.work.fills.contains(&dest) => (true, room),
                        Source::Store(id) if sim.buildings.building(dest).is_some_and(|b| b.kind.docks_rafts()) => {
                            let loads = rules::economy::shipments(sim);
                            let needed = rules::economy::staging(sim, &loads, dest, good);
                            (true, room.min(needed).min(rules::economy::spare(sim, &loads, id, good)))
                        }
                        Source::Store(id) if sim.buildings.building(id).is_some_and(|b| b.kind.docks_rafts()) =>
                            (rules::economy::policy(sim, pond, good).mode == rules::economy::Mode::Import, room),
                        _ => (rules::stock::balancing_pond(sim, pond), room),
                    }
                }
            }
        };
        let want = if matches!(to, Dest::Work(_) | Dest::Carry(_)) && rules::jobs::delegated(sim, ag.id) {
            let reserve = rules::economy::policy(sim, pond, good).reserve as f32;
            want.min(rules::ponds::pond_stock(sim, pond, good).0 - reserve)
        } else { want };
        if !ok || want <= WORK_EPS { return abandon(ag); }
        let (cells, booked) = match src {
            Source::Pile(pid) => match sim.work.piles.get(pid).filter(|p| p.good == good && rules::stock::pile_open(sim, pond, p)) {
                Some(p) => (vec![p.cell], p.booked),
                None => return abandon(ag),
            },
            Source::Store(id) => {
                if !open_stores_in_pond(sim, pond, good).any(|b| b.id == id) { return abandon(ag); }
                (place_cells(sim, id), true)
            }
        };
        match walk_beside(sim, ag, dt, &cells) {
            None => return abandon(ag),
            Some(false) => return,
            Some(true) => {}
        }
        let got = match src {
            Source::Pile(pid) => sim.work.piles.take(pid, want),
            Source::Store(id) => sim.buildings.stores.take_from(id, good, want),
        };
        if got <= WORK_EPS { return abandon(ag); }
        set_load(sim, ag, Load::new(good, got, booked), pond);
        note(ag, true);
        ag.path = None;
        ag.task = match to {
            Dest::Carry(_) => next_task(sim, duty, ag).unwrap_or_else(|| carry_task(ag.load)),
            _ => Task::Move { from: None, to, good, haul },
        };
        return;
    }

    let load = ag.load.unwrap();
    if load_pond(sim, ag.id) != pond && !matches!(to, Dest::Store(_)) {
        return abandon(ag);
    }
    match to {
        Dest::Carry(_) => {
            ag.task = next_task(sim, duty, ag).unwrap_or_else(|| carry_task(ag.load));
        }
        Dest::Work(spot) => {
            if rules::supply::missing(sim, spot, load.good) <= WORK_EPS { ag.task = carry_task(ag.load); return; }
            let cells = rules::supply::cells(sim, spot);
            match walk_beside(sim, ag, dt, &cells) {
                None => return abandon(ag),
                Some(false) => return,
                Some(true) => {}
            }
            let put = rules::supply::deposit_owned(sim, spot, load.good, load.amount, load_pond(sim, ag.id));
            let at = spot.building;
            if put > 0.0 {
                let spend = spend_of(sim, ag, at);
                let use_kind = if spend == Spend::Upkeep { Use::Repairs } else { Use::Sites };
                let pond = rules::ponds::pond_of_beaver(sim, ag.id);
                sim.buildings.stores.book_delivery(pond, load.good, put, (!load.booked).then(|| producer(sim, ag)), use_kind);
                rules::works::note(sim, at, spend, 0.0, Some((load.good, put)));
            }
            record_carry_deeds(sim, ag, at, load.good, put, load.booked);
            note(ag, true);
            ag.load = (load.amount - put > WORK_EPS).then_some(Load { amount: load.amount - put, ..load });
            ag.path = None;
            ag.task = carry_task(ag.load);
        }
        Dest::Store(dest) => {
            let pond = load_pond(sim, ag.id);
            if rules::ponds::pond_store_space(sim, pond, load.good) <= EPS {
                return drop_load(sim, ag);
            }
            let target = if open_stores_in_pond(sim, pond, load.good).any(|b| b.id == dest && sim.buildings.store_space(b.id, load.good) > WORK_EPS && place_in_lodge_range(sim, ag.id, b.id) && !rules::predators::building_in_view(sim, b.id)) {
                dest
            } else {
                let clear: Vec<_> = open_stores_in_pond(sim, pond, load.good)
                    .filter(|b| sim.buildings.store_space(b.id, load.good) > WORK_EPS && place_in_lodge_range(sim, ag.id, b.id) && !rules::predators::building_in_view(sim, b.id) && reaches_place(sim, ag.id, ag.cell, b.id))
                    .map(|b| (b.id, b.cells().collect::<Vec<_>>())).collect();
                let protected = clear.iter().filter(|(id, _)| sim.buildings.building(*id).is_some_and(|b| !b.kind.row().exposed)).cloned();
                if let Some((id, path)) = nearest_by_route(sim, ag, &[], protected).or_else(|| nearest_by_route(sim, ag, &[], clear.into_iter())) {
                    (ag.task, ag.path) = (Task::Move { from: None, to: Dest::Store(id), good: load.good, haul }, Some(path));
                    id
                } else {
                    return drop_load(sim, ag);
                }
            };
            let cells = place_cells(sim, target);
            match walk_beside(sim, ag, dt, &cells) {
                None => return abandon(ag),
                Some(false) => return,
                Some(true) => {}
            }
            let who = producer(sim, ag);
            let res = if haul && load.booked {
                let amt = load.amount.min(sim.buildings.store_space(target, load.good));
                sim.buildings.stores.put_at(target, load.good, amt)
            } else {
                stow(sim, target, load, who)
            };
            let taken = *res.as_ref().unwrap_or(&0.0);
            record_carry_deeds(sim, ag, target, load.good, taken, haul);
            match res {
                Ok(got) if got >= load.amount - WORK_EPS => { ag.load = None; ag.task = Task::Idle; note(ag, true); }
                Ok(got) if got > WORK_EPS => { ag.load = Some(Load { amount: load.amount - got, ..load }); ag.task = Task::Move { from: None, to: Dest::Store(NO_STORE), good, haul }; }
                _ => drop_load(sim, ag),
            }
        }
    }
}


fn fetch_spot(sim: &SimState, ag: &Agent, spot: Spot) -> Option<Task> {
    if rules::supply::in_view(sim, spot) { return None; }
    let floor = rules::supply::fetch_floor(sim, spot);
    let is_site = rules::supply::is_site(sim, spot);
    let pond = rules::ponds::pond_of_beaver(sim, ag.id);
    let mut wants: Vec<(Good, f32, f32)> = rules::supply::needs(sim, spot).into_iter().filter_map(|(good, need)| {
        let have = rules::supply::delivered(sim, spot, good) + promised(sim, Dest::Work(spot), good, Some(ag.id));
        let out = need - have;
        let carry = ag.load.is_some_and(|l| l.good == good);
        (out > WORK_EPS && (carry || floor >= 1.0 || have + 1e-6 < need * floor)).then(|| (good, out, have / need.max(WORK_EPS)))
    }).collect();
    if !is_site { wants.sort_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0))); }
    let cells = rules::supply::cells(sim, spot);
    for (good, out, _) in wants {
        if ag.load.is_some_and(|l| l.good == good) { return Some(Task::Move { from: None, to: Dest::Work(spot), good, haul: false }); }
        if ag.load.is_some() { continue; }
        if is_site && rules::economy::project(sim, pond) != Some(spot.building) {
            let in_stock: f32 = open_stores_in_pond(sim, pond, good).map(|b| b.id)
                .map(|h| sim.buildings.stores.stock_of(h, good)).sum();
            if in_stock < SITE_RESERVE_LOADS * load_size(good) {
                let older = sim.work.places.iter().filter(|p| p.building < spot.building && rules::ponds::pond_of_building(sim, p.building) == pond)
                    .filter_map(|p| p.site.as_ref().map(|s| (p.building, s)))
                    .any(|(b, s)| sim.buildings.building(b).is_some_and(|bd| !bd.is_complete()) && s.missing(good) - promised(sim, Dest::Work(Spot::building(b)), good, None) > WORK_EPS);
                if older { continue; }
            }
        }
        if let Some(src) = find_source(sim, ag, &cells, good, out.min(load_cap(sim, ag.id, good))) {
            return Some(Task::Move { from: Some(src), to: Dest::Work(spot), good, haul: false });
        }
    }
    None
}

fn has_store_for(sim: &SimState, ag: &Agent, good: Good) -> bool {
    let pond = rules::ponds::pond_of_beaver(sim, ag.id);
    open_stores_in_pond(sim, pond, good).any(|b| {
        sim.buildings.store_space(b.id, good) > WORK_EPS
            && place_in_lodge_range(sim, ag.id, b.id)
            && !rules::predators::building_in_view(sim, b.id)
            && reaches_place(sim, ag.id, ag.cell, b.id)
    })
}

fn pick_ground_pile(sim: &SimState, ag: &Agent, j: &Gather) -> Option<Task> {
    if j.only.is_some() { return None; }
    let g = j.ground_good()?;
    if !has_store_for(sim, ag, g) { return None; }
    let pond = rules::ponds::pond_of_beaver(sim, ag.id);
    let claimed = |pid: u64| -> f32 {
        sim.agents.by_id.values()
            .filter(|a| a.id != ag.id && matches!(a.task, Task::Move { from: Some(Source::Pile(p)), to: Dest::Store(_), .. } if p == pid))
            .map(|a| load_cap(sim, a.id, g))
            .sum()
    };
    let p = sim.work.piles.items.iter()
        .filter(|p| p.good == g && rules::stock::pile_open(sim, pond, p) && in_lodge_range(sim, ag.id, p.cell) && !rules::predators::in_view(sim, p.cell))
        .filter(|p| p.amount > claimed(p.id) + WORK_EPS && can_reach_beside(sim, Some(ag.id), ag.cell, &[p.cell]))
        .min_by_key(|p| ((cell_dist(ag.cell, p.cell) * 16.0) as u32, p.id))?;
    Some(Task::Move { from: Some(Source::Pile(p.id)), to: Dest::Store(NO_STORE), good: g, haul: false })
}

fn order_task(sim: &SimState, site: BuildingId, ag: &Agent, upkeep: bool) -> Option<Task> {
    rules::work::orders(sim, site, ag, upkeep).into_iter().find_map(|o| match o {
        rules::work::Order::Work { cell, kind } => {
            let ok = match cell {
                Some(c) => can_reach_beside(sim, Some(ag.id), ag.cell, &[c]),
                None => reaches_place(sim, ag.id, ag.cell, site),
            };
            ok.then_some(Task::Work { site, cell, kind, progress: 0.0 })
        }
        rules::work::Order::Supply(spot) => fetch_spot(sim, ag, spot),
        rules::work::Order::Carry { good, want, target } => {
            if !can_reach_beside(sim, Some(ag.id), ag.cell, &[target]) { return None; }
            let src = find_source(sim, ag, &[target], good, want.min(load_cap(sim, ag.id, good)))?;
            Some(Task::Move { from: Some(src), to: Dest::Carry(Some(site)), good, haul: false })
        }
    })
}

fn haul_choice(sim: &SimState, mound: BuildingId, ag: &Agent) -> Option<Task> {
    let pond = rules::ponds::pond_of_building(sim, mound);
    let ok_pair = |from: BuildingId, to: BuildingId| {
        place_in_lodge_range(sim, ag.id, from)
            && place_in_lodge_range(sim, ag.id, to)
            && reaches_place(sim, ag.id, ag.cell, from)
            && reaches_place(sim, ag.id, ag.cell, to)
    };
    let store_source = |(from, to, good)| (Source::Store(from), to, good);
    let (from, to, good) = rules::stock::trade_move(sim, pond, ok_pair).map(store_source)
        .or_else(|| rules::stock::fill_move(sim, pond, ok_pair).map(store_source))
        .or_else(|| {
            sim.work.piles.items.iter().filter(|p| matches!(p.good.key(), "Mud" | "Pebbles") && !p.booked && p.amount > WORK_EPS)
                .filter(|p| in_lodge_range(sim, ag.id, p.cell) && rules::stock::pile_open(sim, pond, p)
                    && can_reach_beside(sim, Some(ag.id), ag.cell, &[p.cell]))
                .filter(|p| !sim.agents.by_id.values().any(|a| matches!(a.task, Task::Move { from: Some(Source::Pile(i)), .. } if i == p.id)))
                .filter_map(|p| {
                    let dest = open_stores_in_pond(sim, pond, p.good)
                        .filter(|b| !b.kind.docks_rafts() && sim.buildings.store_space(b.id, p.good) > WORK_EPS && ok_pair(b.id, b.id))
                        .min_by_key(|b| (rules::stock::dist(p.cell, b), b.id))?;
                    Some((rules::agents::dist2(ag.cell, p.cell), p.id, dest.id, p.good))
                }).min_by_key(|x| (x.0, x.1)).map(|(_, id, to, good)| (Source::Pile(id), to, good))
        })
        .or_else(|| rules::stock::balance_move(sim, pond, Some(mound).filter(|b| sim.work.balanced.contains(b)), ok_pair).map(store_source))?;
    Some(Task::Move { from: Some(from), to: Dest::Store(to), good, haul: true })
}

fn raft_choice(sim: &SimState, dock: BuildingId, ag: &Agent) -> Option<Task> {
    if frozen(sim) || ag.load.is_some() { return None; }
    let raft = rules::raft_landing::free_raft_at(sim, dock, ag.cell)
        .filter(|&r| sim.fleet.get(r).is_some_and(|x| {
            in_lodge_range(sim, ag.id, x.cell)
                && rules::raft_landing::raft_water(sim, x.cell)
                && rules::predators::may_reach_safe(sim, ag.cell, &[x.cell])
        }))?;
    let rules::economy::Shipment { from, to, good, .. } = rules::economy::dispatch(sim, dock)?;
    if sim.buildings.store_space(to, good) <= WORK_EPS { return None; }
    let cell = sim.fleet.get(raft)?.cell;
    if !rules::raft_landing::joined_cell(sim, cell, from) {
        return None;
    }
    let from_docks = rules::raft_landing::docks(sim, sim.buildings.building(from)?);
    let to_docks = rules::raft_landing::docks(sim, sim.buildings.building(to)?);
    let leg1 = rules::raft_landing::route(sim, cell, &from_docks)?;
    let dock_cell = leg1.steps.last().map_or(cell, |s| s.0);
    rules::raft_landing::route(sim, dock_cell, &to_docks)?;
    Some(Task::Raft { raft, from, to, good, leg: 0 })
}

fn task_for_duty(sim: &SimState, duty: &Duty, ag: &Agent) -> Option<Task> {
    match duty {
        Duty::None => None,
        Duty::Build(site) => order_task(sim, *site, ag, false),
        Duty::Mend(site) => order_task(sim, *site, ag, true),
        Duty::Sentry(b) => reaches_place(sim, ag.id, ag.cell, *b).then_some(Task::Watch { lookout: *b }),
        Duty::Haul(b) => haul_choice(sim, *b, ag),
        Duty::Raft(b) => raft_choice(sim, *b, ag),
        Duty::Farm => farm_task_for(sim, ag),
        Duty::Collect(j) => {
            if ag.load.is_some_and(|l| l.amount >= load_cap(sim, ag.id, l.good) - EPS) { return None; }
            if ag.load.is_none() && let Some(t) = pick_ground_pile(sim, ag, j) { return Some(t); }
            if let Some(src) = ag.source && ag.excluded_target.is_none_or(|c| match src { CollectTarget::Resource(id) => sim.resources.get(id).is_none_or(|r| r.cell != c), CollectTarget::Strata(cell, _) => cell != c }) && j.open_target(sim, src, ag.id) {
                return Some(Task::Collect { target: src, progress: 0.0 });
            }
            j.pick(sim, ag.cell, ag.excluded_target)
                .filter(|target| ag.load.is_none() || !matches!(target, CollectTarget::Resource(id) if sim.resources.get(*id).is_some_and(|r| r.kind.is_tree())))
                .map(|target| Task::Collect { target, progress: ag.load.map_or(0.0, |l| l.amount / load_cap(sim, ag.id, l.good)) })
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn step_work(sim: &mut SimState, ag: &mut Agent, dt: f32, duty: &Duty, site: BuildingId, cell: Option<Cell>, kind: WorkKind, progress: f32) {
    let is_upkeep = ag.is_mender();
    let on_site = matches!(duty, Duty::Build(b) | Duty::Mend(b) if *b == site);
    let is_mend = matches!(duty, Duty::Mend(b) if *b == site);
    if !rules::work::validate_work(sim, ag, on_site, is_mend, site, cell, kind, is_upkeep) {
        return;
    }
    let cells = match cell { Some(c) => vec![c], None => place_cells(sim, site) };
    match walk_beside(sim, ag, dt, &cells) {
        None => return abandon(ag),
        Some(false) => return,
        Some(true) => {}
    }
    let spend = spend_of(sim, ag, site);
    let job = Job::with_duty(if spend == Spend::Upkeep { JobDuty::Mend } else { JobDuty::Build });
    let labour = dt * LABOUR_PER_DAY * beaver_effort(sim, ag, job);
    let ok = rules::work::apply_labour(sim, ag, site, cell, kind, progress, labour, spend, is_upkeep);
    if kind == WorkKind::Build && sim.work.place(site).is_some_and(|p| p.site.as_ref().is_some_and(|s| s.is_done())) {
        ag.task = Task::Idle;
    }
    note(ag, ok);
}

fn try_start_work(sim: &mut SimState, ag: &mut Agent, fit: bool, force: bool) -> bool {
    if !fit { ag.next_work_probe = 0.0; return false; }
    if !force && sim.time_days < ag.next_work_probe { return false; }
    let duty = duty_of(sim, ag, fit);
    let task = next_task(sim, &duty, ag);
    ag.next_work_probe = sim.time_days + if task.is_some() { WORK_PROBE_DAYS } else { WORK_PROBE_DAYS * 3.0 };
    match task {
        Some(t) => { ag.path = None; ag.task = t; true }
        None => false,
    }
}

fn step_expedition(sim: &mut SimState, ag: &mut Agent, dt: f32, lodge: BuildingId, resting: bool) {
    let e = &sim.ponds.expeditions[&lodge];
    if e.phase != rules::expedition::Phase::Building {
        let target = e.target(lodge);
        walk_beside(sim, ag, dt, &place_cells(sim, target));
        return;
    }
    if resting || !e.members[..2].contains(&ag.id) { return; }
    let Some(place) = sim.work.place(lodge).filter(|p| !p.paused) else { return };
    let Some(site) = place.site.as_ref() else { return };
    let spot = Spot::building(lodge);
    let duty = Duty::Build(lodge);
    if let Some(load) = ag.load && (!matches!(ag.task, Task::Collect { .. }) || load.amount >= site.missing(load.good)) {
        if site.missing(load.good) <= WORK_EPS { return drop_load(sim, ag); }
        if !matches!(ag.task, Task::Move { to: Dest::Work(_), .. }) { ag.path = None; }
        ag.task = Task::Move { from: None, to: Dest::Work(spot), good: load.good, haul: false };
        return step_move(sim, ag, dt, &duty, None, Dest::Work(spot), load.good, false);
    }
    if site.labour_open() && ag.load.is_none() {
        if !matches!(ag.task, Task::Work { .. }) { ag.path = None; }
        ag.task = Task::Work { site: lodge, cell: None, kind: WorkKind::Build, progress: 0.0 };
        return step_work(sim, ag, dt, &duty, lodge, None, WorkKind::Build, 0.0);
    }
    let at = rules::ponds::centre(sim.buildings.building(lodge).unwrap());
    let r = rules::colony::LODGE_RADIUS;
    let area = Area { min: (at.0.saturating_sub(r), at.1.saturating_sub(r)), max: (at.0 + r, at.1 + r) };
    for &(good, _) in &site.needed {
        if site.missing(good) <= WORK_EPS || ag.load.is_some_and(|l| l.good != good) { continue; }
        let order = if good == Good::of("Sticks") { Assignment::Area(ResourceKind::tree(), area) }
            else { Assignment::Strata(Job::of("MudDigger"), area) };
        let Some(gather) = Gather::resolve(sim, Some(ag.id), order) else { continue };
        let target = match ag.task {
            Task::Collect { target, .. } => target,
            _ => {
                if sim.time_days < ag.next_work_probe { return; }
                let Some(t) = gather.pick(sim, ag.cell, ag.excluded_target) else { continue };
                ag.path = None;
                ag.task = Task::Collect { target: t, progress: 0.0 };
                t
            }
        };
        return step_collect(sim, ag, dt, &Duty::Collect(gather), target);
    }
    ag.excluded_target = None;
    ag.next_work_probe = sim.time_days + WORK_PROBE_DAYS;
    abandon(ag);
}

fn tick(sim: &mut SimState, ag: &mut Agent, dt: f32) {
    ag.trail.clear();
    let (can_work, resting, is_kit) = if let Some(b) = sim.colony.beaver(ag.id) {
        ag.speed = rules::growth::move_x(b);
        ag.swim_speed = rules::growth::swim_x(b);
        ag.load_ease = rules::growth::load_ease(b);
        ag.sight = rules::fog::BEAVER_SIGHT * rules::growth::sight_x(b);
        (b.can_work(), b.resting, b.stage == Stage::Kit)
    } else {
        (false, false, false)
    };
    if crate::predators::flee(sim, ag, dt) { ag.source = None; return; }
    if let Some(lodge) = sim.ponds.expedition(ag.id) {
        step_expedition(sim, ag, dt, lodge, resting);
        return;
    }
    if let Some(Assignment::Go(to)) = ag.assignment { ag.source = None; step_go(sim, ag, dt, to); return; }
    if step_court(sim, ag, dt) || (is_kit && !resting && step_follow_parent(sim, ag, dt)) { ag.source = None; return; }
    if ag.load.is_some() && !matches!(ag.task, Task::Raft { .. } | Task::Move { to: Dest::Store(_), .. })
        && load_pond(sim, ag.id) != rules::ponds::pond_of_beaver(sim, ag.id) {
        abandon(ag);
    }
    let fit = can_work && !resting;
    if matches!(ag.task, Task::Raft { .. }) && ag.load.is_some() && resting { return; }
    if fit && ag.load.is_none() && !ag.queue.is_empty() && matches!(ag.assignment, Some(Assignment::Build(None) | Assignment::Mend(None))) {
        advance_queue(sim, ag);
    }
    let was_active = !matches!(ag.task, Task::Idle | Task::Rest);
    if resting && ag.load.is_none() && !ag.inside
        && !matches!(ag.task, Task::Rest | Task::Move { from: None, to: Dest::Store(_), .. } | Task::Farm { job: FarmJob::Deposit { .. } | FarmJob::Plant { from: None, .. }, .. })
    {
        ag.path = None;
        ag.task = Task::Rest;
    }
    if matches!(ag.task, Task::Rest) && !matches!(ag.assignment, Some(Assignment::Resource(_, _))) {
        step_rest(sim, ag, dt, fit);
        return;
    }
    let duty = duty_of(sim, ag, fit);
    if matches!(duty, Duty::None) && fit
        && let Some(Assignment::Resource(_, kind)) = ag.assignment
        && !advance_queue(sim, ag)
    {
        ag.assignment = next_resource(sim, Some(ag.id), kind, ag.cell, ORDER_REACH).map(|id| Assignment::Resource(id, kind));
        ag.task = carry_task(ag.load);
        ag.path = None;
    }
    if !matches!(ag.task, Task::Idle | Task::Collect { .. } | Task::Move { from: None, to: Dest::Store(_), .. }) { ag.source = None; }

    let previous = ag.task.clone();
    let had_load = ag.load.is_some();
    match previous.clone() {
        Task::Idle => {
            ag.path = None;
            if ag.load.is_some() && load_pond(sim, ag.id) != rules::ponds::pond_of_beaver(sim, ag.id) {
                ag.task = carry_task(ag.load);
                return;
            }
            let keep = ag.load.is_some_and(|l| match duty {
                Duty::Build(b) | Duty::Mend(b) => rules::work::keeps_load(sim, b, l),
                Duty::Farm => l.good.key() == "Mud" && l.amount >= rules::fields::MUD_PER_CELL - EPS,
                _ => false,
            });
            if keep && try_start_work(sim, ag, fit, true) {}
            else if ag.load.is_some() { ag.task = carry_task(ag.load); }
            else if !try_start_work(sim, ag, fit, false) && has_lodge(sim) { ag.task = Task::Rest; }
        }
        Task::Rest => step_rest(sim, ag, dt, fit),
        Task::Move { from, to, good, haul } => step_move(sim, ag, dt, &duty, from, to, good, haul),
        Task::Work { site, cell, kind, progress } => step_work(sim, ag, dt, &duty, site, cell, kind, progress),
        Task::Collect { target, .. } => step_collect(sim, ag, dt, &duty, target),
        Task::Raft { raft, from, to, good, leg } => step_raft(sim, ag, dt, &duty, raft, from, to, good, leg),
        Task::Farm { seedbed, job, progress } => step_farm(sim, ag, dt, &duty, seedbed, job, progress),
        Task::Watch { lookout } => {
            if !matches!(duty, Duty::Sentry(b) if b == lookout) { ag.path = None; ag.task = Task::Idle; }
            else if match walk_beside(sim, ag, dt, &place_cells(sim, lookout)) { Some(true) => true, Some(false) => false, None => { abandon(ag); false } } {
                note(ag, true);
                ag.watch_days += dt;
                if ag.watch_days >= WATCH_DAYS { ag.task = Task::Idle; }
            }
        }
    }
    let retarget = match previous {
        Task::Collect { .. } => !matches!(ag.task, Task::Collect { .. }),
        Task::Work { site, cell, kind, .. } => !matches!(ag.task, Task::Work { site: s, cell: c, kind: k, .. } if (s, c, k) == (site, cell, kind)),
        Task::Farm { .. } => !matches!(ag.task, Task::Farm { .. }),
        Task::Raft { .. } => !matches!(ag.task, Task::Raft { .. }),
        Task::Watch { .. } => !matches!(ag.task, Task::Watch { .. }),
        Task::Move { haul: true, .. } => matches!(ag.task, Task::Idle),
        Task::Move { from: Some(Source::Pile(_)), .. } if matches!(duty, Duty::Collect(_)) =>
            (!had_load && ag.load.is_some()) || matches!(ag.task, Task::Idle),
        _ => false,
    };
    ag.retarget |= retarget;
    if ag.retarget && fit {
        ag.path = None;
        ag.task = next_task(sim, &duty, ag).unwrap_or_else(|| carry_task(ag.load));
    }
    if was_active && matches!(ag.task, Task::Idle) && ag.next_work_probe <= sim.time_days { ag.next_work_probe = 0.0; }
}

fn step_go(sim: &mut SimState, ag: &mut Agent, dt: f32, to: Cell) {
    let finish = |sim: &mut SimState, ag: &mut Agent, state: MoveState| {
        (ag.move_state, ag.assignment, ag.path, ag.task) = (state, None, None, Task::Idle);
        advance_queue(sim, ag);
    };
    if ag.cell == to { return finish(sim, ag, MoveState::Arrived); }
    if ag.inside { ag.path = None; }
    ag.task = Task::Idle;
    if walk(sim, ag, dt, |sim, ag| safe_path(sim, ag.id, ag.sight, ag.cell, Goal::Cell(to))).is_none() { return finish(sim, ag, MoveState::Blocked); }
    if ag.cell == to { finish(sim, ag, MoveState::Arrived); }
}

fn step_rest(sim: &mut SimState, ag: &mut Agent, dt: f32, fit: bool) {
    if ag.load.is_some() { ag.path = None; ag.task = carry_task(ag.load); return; }
    if try_start_work(sim, ag, fit, false) { return; }
    if ag.inside { ag.path = None; note(ag, true); return; }
    if ag.path.is_none() && sim.time_days < ag.next_home_probe { return; }
    if walk(sim, ag, dt, |sim, ag| route_home(sim, ag.id, ag.sight, ag.cell)).is_none() {
        let wait = if rules::predators::has_threat(sim, Some(ag.id), ag.cell) { WORK_PROBE_DAYS } else { rules::STEP_DAYS as f64 };
        ag.next_home_probe = sim.time_days + wait;
    }
}

fn step_collect(sim: &mut SimState, ag: &mut Agent, dt: f32, duty: &Duty, target: CollectTarget) {
    let job = match duty { Duty::Collect(j) => Some(j), _ => None };
    let (cell, res) = match target {
        CollectTarget::Strata(cell, role) => {
            if !job.is_some_and(|j| j.permits_strata(sim, cell, role)) || rules::predators::in_view(sim, cell) {
                ag.source = Some(target);
                return abandon(ag);
            }
            (cell, None)
        }
        CollectTarget::Resource(rid) => {
            let Some(res) = sim.resources.get(rid).filter(|r| job.is_some_and(|j| j.permits(&sim.fields, r, true)) && !rules::predators::in_view(sim, r.cell)).cloned() else {
                ag.source = Some(target);
                return abandon(ag);
            };
            if sim.ponds.expedition(ag.id).is_none() && ag.load.is_none() && res.kind.is_tree() && res.amount >= res.max_amount - EPS
                && job.is_some_and(|j| pick_ground_pile(sim, ag, j).is_some())
            {
                ag.path = None;
                ag.task = Task::Idle;
                return;
            }
            (res.cell, Some((rid, res)))
        }
    };
    if !gather_range(sim, ag.id, cell) { return abandon(ag); }
    match walk_beside(sim, ag, dt, &[cell]) {
        None => {
            if !rules::predators::has_threat(sim, Some(ag.id), ag.cell) {
                ag.excluded_target = Some(cell);
            } else {
                ag.next_work_probe = sim.time_days + WORK_PROBE_DAYS * 3.0;
            }
            ag.task = carry_task(ag.load);
            return;
        }
        Some(false) => return,
        Some(true) => {}
    }
    note(ag, true);
    ag.source = Some(target);
    if let Some((rid, ref res)) = res && res.kind.is_tree() {
        if !job.unwrap().wants(sim, rules::ponds::pond_of_beaver(sim, ag.id), job.unwrap().good_of(res)) { ag.excluded_target = Some(cell); return abandon(ag); }
        if sim.resources.fell(rid, dt * beaver_effort(sim, ag, Job::gathering(ResourceKind::tree())) * FELL_PER_DAY).expect("tree checked") {
            sim.nav.set(res.cell, Surface::Land);
            let rec = sim.deeds.of(ag.id);
            *rec.felled.entry(res.species.expect("tree has species")).or_default() += 1;
            if res.age_days >= rules::deeds::GREAT_TREE_DAYS { rec.great_trees += 1; }
        }
        return;
    }
    let bark = res.as_ref().is_some_and(|(_, r)| r.kind.is_felled()) && job.is_some_and(|j| j.forages());
    let good = match (target, &res) {
        (CollectTarget::Strata(_, role), _) => role.strata().expect("strata role").good,
        (_, Some((_, r))) => if bark { Good::food() } else { r.kind.yields()[0] },
        _ => unreachable!(),
    };
    if ag.load.is_none() && !job.unwrap().wants(sim, rules::ponds::pond_of_beaver(sim, ag.id), good) {
        ag.excluded_target = Some(cell);
        ag.task = Task::Idle;
        return;
    }
    if ag.load.is_some_and(|l| l.good != good) { ag.task = carry_task(ag.load); return; }
    let have = ag.load.map_or(0.0, |l| l.amount);
    let full = load_cap(sim, ag.id, good);
    let taken = match (target, res) {
        (CollectTarget::Strata(c, role), _) => {
            let st = role.strata().expect("strata role");
            let want = (dt * beaver_effort(sim, ag, role) * st.rate).min(full - have);
            let area = sim.water.cell_m * sim.water.cell_m;
            let cap_dz = rules::agents::strata_harvest_limit(sim, c, role);
            let dz = (want * st.m3_per_unit / area).min(cap_dz);
            let got = sim.water.harvest_strata(&mut sim.height, c, st.material, dz) * area / st.m3_per_unit;
            (got > 0.0).then_some((good, got, None))
        }
        (_, Some((rid, r))) => {
            let left = if bark { r.bark } else if r.kind.is_felled() && r.amount <= 0.0 { r.branches } else { r.amount };
            let (rate, role) = if bark { (FOOD_GATHER_PER_DAY, ResourceKind::food_plant(false).row().role) } else { (r.kind.row().gather_rate, r.kind.row().role) };
            let mut want = (dt * beaver_effort(sim, ag, role) * rate).min(full - have);
            if left - want < EPS { want = left; }
            let got = if bark { sim.resources.strip(rid, want).ok().filter(|t| t.1 > 0.0) } else { sim.resources.take(rid, want) };
            got.map(|(g, amt)| (g, amt, r.plant))
        }
        _ => None,
    };
    if let Some((g, got, plant)) = taken {
        let winter = rules::calendar::Season::at(sim.time_days) == rules::calendar::Season::Winter;
        let rec = sim.deeds.of(ag.id);
        rec.gathered[g] += got;
        if g == Good::food() && winter { rec.winter_food += got; }
        if bark { rec.bark += got; }
        else if let (true, Some(p)) = (g == Good::food(), plant) { *rec.harvested.entry(p).or_default() += got; }
        let amount = have + got;
        set_load(sim, ag, Load::new(g, amount, false), rules::ponds::pond_of_beaver(sim, ag.id));
        ag.task = if amount >= full - EPS { carry_task(ag.load) } else { Task::Collect { target, progress: amount / full } };
    } else {
        abandon(ag);
    }
}

#[allow(clippy::too_many_arguments)]
fn step_raft(sim: &mut SimState, ag: &mut Agent, dt: f32, duty: &Duty, raft: u32, from: BuildingId, to: BuildingId, good: Good, leg: u8) {
    use rules::raft_landing;
    let let_go = |sim: &mut SimState, ag: &mut Agent| {
        let on_water = raft_landing::raft_water(sim, ag.cell);
        if let Some(b) = sim.fleet.get_mut(raft).filter(|b| b.hauler == Some(ag.id)) {
            b.hauler = None;
            if on_water { b.cell = ag.cell; }
        }
        ag.path = None;
        ag.task = carry_task(ag.load);
    };
    let Some(b) = sim.fleet.get(raft).copied() else { return let_go(sim, ag) };
    let home = b.raft_landing;
    if !matches!(duty, Duty::Raft(dock) if *dock == home) || b.hauler.is_some_and(|h| h != ag.id) {
        return let_go(sim, ag);
    }
    if leg <= 4 && !raft_landing::route_operational(sim, from, to) {
        if ag.load.is_some() && sim.buildings.building(to).is_some() {
            ag.path = None;
            return;
        }
        return let_go(sim, ag);
    }
    let next = |ag: &mut Agent, leg: u8| { ag.path = None; ag.task = Task::Raft { raft, from, to, good, leg }; };
    match leg {
        0 => {
            if frozen(sim) || !raft_landing::raft_water(sim, b.cell) { return let_go(sim, ag); }
            if let Some(x) = sim.fleet.get_mut(raft) { x.hauler = Some(ag.id); }
            if ag.cell == b.cell { return next(ag, 1); }
            if walk(sim, ag, dt, |sim, ag| safe_path(sim, ag.id, ag.sight, ag.cell, Goal::Cell(b.cell))).is_none() { return let_go(sim, ag); }
        }
        1 | 3 | 5 => {
            let dest_id = match leg { 1 => from, 3 => to, _ if ag.load.is_some() => from, _ => b.raft_landing };
            let target = sim.buildings.building(dest_id).map(|x| raft_landing::docks(sim, x)).unwrap_or_default();
            if target.contains(&ag.cell) { return next(ag, leg + 1); }
            if ag.path.as_ref().and_then(|p| p.steps.first()).is_some_and(|st| !raft_landing::can_sail_step(sim, ag.cell, st.0)) { ag.path = None; }
            let had_path = ag.path.is_some();
            if walk(sim, ag, dt, |sim, ag| raft_landing::route(sim, ag.cell, &target)).is_none() {
                if ag.load.is_some() && sim.buildings.building(dest_id).is_some() { ag.path = None; return; }
                return let_go(sim, ag);
            }
            if !had_path && let Some(p) = ag.path.as_ref() {
                let mut pts = vec![ag.cell];
                pts.extend(p.steps.iter().map(|s| s.0));
                if leg == 3 {
                    sim.fleet.record_path(from, to, pts.clone());
                }
                sim.fleet.record_route(sim.time_days, pts);
            }
            if let Some(x) = sim.fleet.get_mut(raft) { x.cell = ag.cell; }
        }
        2 => {
            let ready = rules::economy::shipments(sim).into_iter()
                .find(|s| (s.from, s.to, s.good) == (from, to, good)).map_or(0.0, |s| s.ready);
            let want = (raft_landing::RAFT_LOADS * load_cap(sim, ag.id, good)).min(ready);
            let got = if want > WORK_EPS { sim.buildings.stores.take_from(from, good, want) } else { 0.0 };
            if got > WORK_EPS { set_load(sim, ag, Load::new(good, got, true), rules::ponds::pond_of_building(sim, from)); next(ag, 3); } else { next(ag, 5); }
            note(ag, true);
        }
        4 => {
            if let Some(load) = ag.load {
                let who = producer(sim, ag);
                let taken = stow(sim, to, load, who).unwrap_or(0.0);
                let (from_pond, to_pond) = (load_pond(sim, ag.id), rules::ponds::pond_of_building(sim, to));
                if from_pond != to_pond && taken > 0.0 {
                    sim.buildings.stores.book_pond_out(from_pond, load.good, taken);
                    sim.buildings.stores.book_pond_in(to_pond, load.good, taken);
                    if load.good == Good::food() {
                        *sim.ponds.history.entry(from_pond).or_default().food_sent.entry(to_pond).or_default() += taken;
                    }
                    let source = sim.ponds.orders.entry(from_pond).or_default();
                    source.first_delivery.get_or_insert((sim.time_days as u32, ag.id, to_pond, load.good));
                    *source.delivered.entry(load.good).or_default() += taken;
                    *sim.ponds.orders.entry(to_pond).or_default().received.entry(load.good).or_default() += taken;
                    sim.fleet.record_flow(sim.time_days, from, to, from_pond, to_pond, load.good, taken);
                }
                sim.run.raft_delivered(load.good, taken);
                record_carry_deeds(sim, ag, to, load.good, taken, true);
                sim.deeds.of(ag.id).rafted[load.good] += taken;
                ag.load = (load.amount - taken > WORK_EPS).then(|| Load { amount: load.amount - taken, ..load });
            }
            note(ag, true);
            next(ag, 5);
        }
        6 if ag.load.is_some() => {
            let load = ag.load.unwrap();
            let taken = stow(sim, from, load, producer(sim, ag)).unwrap_or(0.0);
            ag.load = (load.amount - taken > WORK_EPS).then_some(Load { amount: load.amount - taken, ..load });
            if ag.load.is_some() { drop_load(sim, ag); }
            next(ag, 5);
        }
        _ => let_go(sim, ag),
    }
}

fn mud_good() -> Option<Good> {
    Good::all().find(|g| g.key() == "Mud")
}

fn has_adjacent_tree(sim: &SimState, c: Cell) -> bool {
    let (x0, x1) = (c.0.saturating_sub(1), c.0 + 1);
    let (y0, y1) = (c.1.saturating_sub(1), c.1 + 1);
    sim.resources.in_area((x0, y0), (x1, y1)).any(|r| {
        r.kind.is_tree() && r.cell != c && r.cell.0 >= x0 && r.cell.0 <= x1 && r.cell.1 >= y0 && r.cell.1 <= y1
    })
}

fn farm_task_for(sim: &SimState, ag: &Agent) -> Option<Task> {
    let my_pond = rules::ponds::pond_of_beaver(sim, ag.id);
    let mut sbs: Vec<(usize, BuildingId)> = sim.buildings.buildings.iter()
        .filter(|b| b.kind.is_seedbed() && usable_building(sim, b)
            && rules::ponds::pond_of_building(sim, b.id) == my_pond
            && place_in_lodge_range(sim, ag.id, b.id))
        .map(|b| (place_dist(sim, ag.cell, b.id), b.id))
        .collect();
    sbs.sort_unstable();
    sbs.into_iter().find_map(|(_, sb)| farm_task(sim, sb, ag))
}

fn farm_task(sim: &SimState, seedbed: BuildingId, ag: &Agent) -> Option<Task> {
    if frozen(sim) { return None; }
    let mud = mud_good();
    if ag.load.is_some_and(|l| Some(l.good) != mud) { return None; }
    let mut claimed_cells = BTreeSet::new();
    let mut claimed_res = BTreeSet::new();
    let mut in_flight: BTreeMap<rules::fields::Species, usize> = BTreeMap::new();
    let mut reserved: BTreeMap<(BuildingId, rules::fields::Species), usize> = BTreeMap::new();
    for a in sim.agents.by_id.values() {
        if a.id == ag.id { continue; }
        if let Task::Farm { seedbed: sb, job, .. } = a.task {
            match job {
                FarmJob::Plant { cell, species, from, .. } => {
                    claimed_cells.insert(cell);
                    if let Some(src) = from { *reserved.entry((src, species)).or_default() += 1; }
                }
                FarmJob::Tend { cell, weed, .. } => {
                    claimed_cells.insert(cell);
                    if let Some(w) = weed { claimed_res.insert(w); }
                }
                FarmJob::Gather { target, species } => {
                    claimed_res.insert(target);
                    if sb == seedbed { *in_flight.entry(species).or_default() += 1; }
                }
                FarmJob::Deposit { species } if sb == seedbed => { *in_flight.entry(species).or_default() += 1; }
                _ => {}
            }
        }
    }
    let find_mud = |to: Cell| -> Option<Source> {
        let g = mud.filter(|_| ag.load.is_none())?;
        find_source_min(sim, ag, &[to], g, rules::fields::MUD_PER_CELL, rules::fields::MUD_PER_CELL - EPS)
    };
    let seedbed_pond = rules::ponds::pond_of_building(sim, seedbed);
    let stock_source = |cell: Cell, sp: rules::fields::Species| -> Option<BuildingId> {
        let ok = |sb: BuildingId| {
            rules::ponds::pond_of_building(sim, sb) == seedbed_pond
                && rules::fields::in_seedbed_range(sim, sb, cell)
                && place_in_lodge_range(sim, ag.id, sb)
                && !rules::predators::building_in_view(sim, sb)
                && reaches_place(sim, ag.id, ag.cell, sb)
                && sim.fields.stock(sb, sp) as usize > reserved.get(&(sb, sp)).copied().unwrap_or(0)
        };
        if ok(seedbed) { return Some(seedbed); }
        rules::fields::completed_seedbeds(sim)
            .filter(|b| b.id != seedbed && ok(b.id))
            .min_by_key(|b| (place_dist(sim, ag.cell, b.id), b.id))
            .map(|b| b.id)
    };

    for f in sim.fields.of_seedbed(seedbed) {
        for fc in &f.cells {
            if claimed_cells.contains(&fc.cell) || rules::predators::in_view(sim, fc.cell) { continue; }
            if let Some(r) = sim.resources.at(fc.cell).find(|r| {
                !f.species.matches_resource(r)
                    && (r.kind.is_food_plant() || (r.kind.is_tree() && r.stage() == Some(rules::forestry::TreeStage::Seedling)))
                    && !claimed_res.contains(&r.id)
            }) && can_reach_beside(sim, Some(ag.id), ag.cell, &[fc.cell]) {
                return Some(Task::Farm { seedbed, job: FarmJob::Tend { field: f.id, cell: fc.cell, weed: Some(r.id) }, progress: 0.0 });
            }
        }
    }

    let total_in_flight: usize = in_flight.values().sum();
    let gather_for = |target: fn(usize) -> usize| -> Option<Task> {
        if ag.load.is_some() || (sim.fields.total_stock(seedbed) as usize + total_in_flight) >= rules::fields::SEEDBED_CAPACITY {
            return None;
        }
        let mut need: BTreeMap<rules::fields::Species, usize> = BTreeMap::new();
        for f in sim.fields.of_seedbed(seedbed) {
            let empty = f.cells.iter().filter(|fc| sim.resources.at(fc.cell).next().is_none()).count();
            *need.entry(f.species).or_default() += target(empty);
        }
        let mut want: Vec<(usize, rules::fields::Species)> = need.into_iter().filter_map(|(sp, cap)| {
            let have = sim.fields.stock(seedbed, sp) as usize + in_flight.get(&sp).copied().unwrap_or(0);
            (have < cap).then_some((have, sp))
        }).collect();
        want.sort();
        let area = lodge_area(sim, ag.id);
        for (_, sp) in want {
            let matches = |r: &rules::resources::Resource| {
                rules::fields::is_wild_source(sim, sp, r)
                    && !claimed_res.contains(&r.id)
                    && in_lodge_range(sim, ag.id, r.cell)
                    && !rules::predators::in_view(sim, r.cell)
                    && ag.excluded_target != Some(r.cell)
                    && can_reach_beside(sim, Some(ag.id), ag.cell, &[r.cell])
            };
            let target = match area {
                Some(a) => sim.resources.in_area(a.min, a.max).filter(|r| matches(r)).min_by_key(|r| (dist2(ag.cell, r.cell), r.id)).map(|r| r.id),
                None => sim.resources.items().iter().filter(|r| matches(r)).min_by_key(|r| (dist2(ag.cell, r.cell), r.id)).map(|r| r.id),
            };
            if let Some(target) = target {
                return Some(Task::Farm { seedbed, job: FarmJob::Gather { target, species: sp }, progress: 0.0 });
            }
        }
        None
    };

    let tend = sim.fields.of_seedbed(seedbed)
        .filter(|f| f.tended < 0.8 && rules::fields::planted_count(sim, f) > 0)
        .filter_map(|f| {
            let cell = f.cells.iter()
                .filter(|fc| !claimed_cells.contains(&fc.cell) && !rules::predators::in_view(sim, fc.cell) && can_reach_beside(sim, Some(ag.id), ag.cell, &[fc.cell]))
                .min_by_key(|fc| (if f.species.aquatic() { 0u32 } else { (fc.loam * 100.0) as u32 }, dist2(ag.cell, fc.cell)))?.cell;
            Some(((f.tended * 1000.0) as u32, f.id, cell))
        })
        .min_by_key(|t| (t.0, t.1));
    if let Some((_, field, cell)) = tend {
        return Some(Task::Farm { seedbed, job: FarmJob::Tend { field, cell, weed: None }, progress: 0.0 });
    }

    let mut best_loam: Option<(usize, rules::fields::FieldId, Cell)> = None;
    for f in sim.fields.of_seedbed(seedbed) {
        if f.species.aquatic() { continue; }
        for fc in &f.cells {
            if fc.loam >= 0.7
                || !sim.resources.at(fc.cell).any(|r| f.species.matches_resource(r))
                || claimed_cells.contains(&fc.cell)
                || rules::predators::in_view(sim, fc.cell)
                || !can_reach_beside(sim, Some(ag.id), ag.cell, &[fc.cell])
            {
                continue;
            }
            let d = dist2(ag.cell, fc.cell);
            if best_loam.is_none_or(|b| d < b.0) { best_loam = Some((d, f.id, fc.cell)); }
        }
    }
    if let Some((_, field, cell)) = best_loam {
        if ag.load.is_some_and(|l| Some(l.good) == mud && l.amount >= rules::fields::MUD_PER_CELL - EPS) {
            return Some(Task::Farm { seedbed, job: FarmJob::Tend { field, cell, weed: None }, progress: 0.0 });
        }
        if let Some(from) = find_mud(cell) {
            return Some(Task::Move { from: Some(from), to: Dest::Carry(None), good: mud.unwrap(), haul: false });
        }
    }

    let pick_plant = || -> Option<Task> {
        let mut best_plant: Option<((usize, usize, Cell), rules::fields::FieldId, Cell, rules::fields::Species, BuildingId, f32)> = None;
        for f in sim.fields.of_seedbed(seedbed) {
            for fc in &f.cells {
                if claimed_cells.contains(&fc.cell)
                    || sim.resources.at(fc.cell).next().is_some()
                    || !rules::fields::can_plant(sim, f.species, fc.cell)
                    || rules::predators::in_view(sim, fc.cell)
                    || !can_reach_beside(sim, Some(ag.id), ag.cell, &[fc.cell])
                {
                    continue;
                }
                let Some(src) = stock_source(fc.cell, f.species) else { continue };
                let crowded = usize::from(f.species.is_tree() && has_adjacent_tree(sim, fc.cell));
                let key = (crowded, dist2(ag.cell, fc.cell), fc.cell);
                if best_plant.as_ref().is_none_or(|b| key < b.0) {
                    best_plant = Some((key, f.id, fc.cell, f.species, src, fc.loam));
                }
            }
        }
        let (_, field, cell, species, src, loam) = best_plant?;
        if !species.aquatic() && loam < 0.5 && let Some(from) = find_mud(cell) {
            return Some(Task::Move { from: Some(from), to: Dest::Carry(None), good: mud.unwrap(), haul: false });
        }
        Some(Task::Farm { seedbed, job: FarmJob::Plant { field, cell, species, from: Some(src) }, progress: 0.0 })
    };

    if ag.load.is_some() {
        return pick_plant();
    }
    if let Some(t) = gather_for(|e| e.min(rules::fields::BUFFER_PER_FIELD)) {
        return Some(t);
    }
    if let Some(t) = pick_plant() {
        return Some(t);
    }
    gather_for(|e| e + rules::fields::BUFFER_PER_FIELD)
}

fn spend_mud_loam(sim: &mut SimState, ag: &mut Agent) -> bool {
    let Some(mud) = mud_good() else { return false };
    let Some(load) = ag.load.filter(|l| l.good == mud && l.amount >= rules::fields::MUD_PER_CELL - EPS) else { return false };
    let used = rules::fields::MUD_PER_CELL.min(load.amount);
    let pond = rules::ponds::pond_of_beaver(sim, ag.id);
    sim.buildings.stores.book_delivery(pond, mud, used, (!load.booked).then(|| producer(sim, ag)), Use::Other);
    ag.load = (load.amount - used > WORK_EPS).then_some(Load { amount: load.amount - used, ..load });
    true
}

fn finish_field_cell(sim: &mut SimState, ag: &mut Agent, field: rules::fields::FieldId, cell: Cell, tend: f32, enrich: bool) {
    let enriched = enrich && spend_mud_loam(sim, ag);
    if let Some(f) = sim.fields.get_mut(field) {
        f.tended = if tend >= 1.0 { 1.0 } else { (f.tended + tend).min(1.0) };
        if enriched && let Some(fc) = f.cells.iter_mut().find(|fc| fc.cell == cell) {
            fc.loam = 1.0;
        }
    }
    if enriched {
        sim.fields.revision = sim.fields.revision.wrapping_add(1);
    }
    ag.path = None;
    ag.task = Task::Idle;
}

fn return_seedling(sim: &mut SimState, ag: &mut Agent, seedbed: BuildingId, species: rules::fields::Species, seated: bool) {
    ag.path = None;
    if seated && reaches_place(sim, ag.id, ag.cell, seedbed) {
        ag.task = Task::Farm { seedbed, job: FarmJob::Deposit { species }, progress: 0.0 };
    } else {
        sim.fields.add_stock(seedbed, species, 1);
        abandon(ag);
    }
}

#[allow(clippy::too_many_arguments)]
fn step_farm(sim: &mut SimState, ag: &mut Agent, dt: f32, duty: &Duty, seedbed: BuildingId, job: FarmJob, progress: f32) {
    let carrying = matches!(job, FarmJob::Deposit { .. } | FarmJob::Plant { from: None, .. });
    let usable = sim.buildings.building(seedbed).is_some_and(|b| b.kind.is_seedbed() && usable_building(sim, b)) && place_in_lodge_range(sim, ag.id, seedbed);
    let seated = (matches!(duty, Duty::Farm) && usable)
        || (carrying && ag.assignment == Some(Assignment::Farm) && sim.buildings.building(seedbed).is_some_and(|b| b.is_complete()));
    if !seated || (frozen(sim) && !matches!(job, FarmJob::Deposit { .. })) {
        if let FarmJob::Plant { species, from: None, .. } = job {
            return return_seedling(sim, ag, seedbed, species, seated);
        }
        return abandon(ag);
    }
    let effort = dt * LABOUR_PER_DAY * beaver_effort(sim, ag, Job::with_duty(JobDuty::Farm));
    match job {
        FarmJob::Gather { target, species } => {
            let Some(cell) = sim.resources.get(target)
                .filter(|r| rules::fields::is_wild_source(sim, species, r) && !rules::predators::in_view(sim, r.cell))
                .map(|r| r.cell) else { return abandon(ag) };
            match walk_beside(sim, ag, dt, &[cell]) {
                None => {
                    if !rules::predators::has_threat(sim, Some(ag.id), ag.cell) {
                        ag.excluded_target = Some(cell);
                    } else {
                        ag.next_work_probe = sim.time_days + WORK_PROBE_DAYS * 3.0;
                    }
                    return abandon(ag);
                }
                Some(false) => return,
                Some(true) => {}
            }
            note(ag, true);
            let p = progress + effort;
            if p + WORK_EPS < rules::fields::GATHER_WORK {
                ag.task = Task::Farm { seedbed, job, progress: p };
                return;
            }
            match species {
                rules::fields::Species::Tree(_) => {
                    sim.resources.keep(|r| r.id != target);
                }
                rules::fields::Species::Plant(_) => {
                    let take = sim.resources.get(target).map_or(0.0, |r| rules::fields::SLIP_FOOD.min(r.amount * 0.4));
                    if take > WORK_EPS {
                        let _ = sim.resources.take(target, take);
                    }
                }
            }
            ag.path = None;
            ag.task = Task::Farm { seedbed, job: FarmJob::Deposit { species }, progress: 0.0 };
        }
        FarmJob::Deposit { species } => {
            let cells = place_cells(sim, seedbed);
            match walk_beside(sim, ag, dt, &cells) {
                None => return return_seedling(sim, ag, seedbed, species, false),
                Some(false) => return,
                Some(true) => {}
            }
            sim.fields.add_stock(seedbed, species, 1);
            ag.path = None;
            ag.task = Task::Idle;
            note(ag, true);
        }
        FarmJob::Plant { field, cell, species, from } => {
            let valid = sim.fields.get(field)
                .is_some_and(|f| f.seedbed == seedbed && f.species == species && f.cells.iter().any(|fc| fc.cell == cell))
                && sim.resources.at(cell).next().is_none()
                && rules::fields::can_plant(sim, species, cell)
                && !rules::predators::in_view(sim, cell);
            match from {
                Some(stock_sb) => {
                    if !valid
                        || !rules::fields::in_seedbed_range(sim, stock_sb, cell)
                        || sim.fields.stock(stock_sb, species) == 0
                        || rules::predators::building_in_view(sim, stock_sb)
                    {
                        return abandon(ag);
                    }
                    let cells = place_cells(sim, stock_sb);
                    match walk_beside(sim, ag, dt, &cells) {
                        None => return abandon(ag),
                        Some(false) => return,
                        Some(true) => {}
                    }
                    if !sim.fields.take_stock(stock_sb, species) {
                        return abandon(ag);
                    }
                    ag.path = None;
                    ag.task = Task::Farm { seedbed, job: FarmJob::Plant { field, cell, species, from: None }, progress: 0.0 };
                    note(ag, true);
                }
                None => {
                    if !valid {
                        return return_seedling(sim, ag, seedbed, species, seated);
                    }
                    match walk_beside(sim, ag, dt, &[cell]) {
                        None => return return_seedling(sim, ag, seedbed, species, seated),
                        Some(false) => return,
                        Some(true) => {}
                    }
                    note(ag, true);
                    let p = progress + effort;
                    if p + WORK_EPS < rules::fields::PLANT_WORK {
                        ag.task = Task::Farm { seedbed, job, progress: p };
                        return;
                    }
                    match species {
                        rules::fields::Species::Tree(t) => { sim.resources.add_tree(cell, 0.0, t); }
                        rules::fields::Species::Plant(p) => { rules::wetland::add_sprout(sim, cell, p); }
                    }
                    finish_field_cell(sim, ag, field, cell, 0.25, !species.aquatic());
                }
            }
        }
        FarmJob::Tend { field, cell, weed } => {
            let Some(aquatic) = sim.fields.get(field)
                .filter(|f| f.seedbed == seedbed && f.cells.iter().any(|fc| fc.cell == cell))
                .map(|f| f.species.aquatic()) else { return abandon(ag) };
            if rules::predators::in_view(sim, cell) || weed.is_some_and(|w| sim.resources.get(w).is_none()) {
                return abandon(ag);
            }
            match walk_beside(sim, ag, dt, &[cell]) {
                None => return abandon(ag),
                Some(false) => return,
                Some(true) => {}
            }
            note(ag, true);
            let p = progress + effort;
            if p + WORK_EPS < rules::fields::TEND_WORK {
                ag.task = Task::Farm { seedbed, job, progress: p };
                return;
            }
            if let Some(wid) = weed {
                sim.resources.keep(|r| r.id != wid);
            }
            let needs_loam = !aquatic && sim.fields.get(field)
                .and_then(|f| f.cells.iter().find(|fc| fc.cell == cell))
                .is_some_and(|fc| fc.loam < 0.7);
            finish_field_cell(sim, ag, field, cell, 1.0, needs_loam);
        }
    }
}

fn step_court(sim: &mut SimState, ag: &mut Agent, dt: f32) -> bool {
    let Some(c) = sim.agents.courting.get(&ag.id).copied() else { return false };
    let now = sim.time_days;
    let sentry = |id: BeaverId| sim.work.slot_of(id).is_some_and(|(_, _, r)| r.duty() == JobDuty::Watch);
    let home = home_of(sim, ag.id).map(|b| b.id);
    if c.met.is_some_and(|m| now >= m + COURT_DAYS) || (c.met.is_none() && now >= c.started + COURT_WAIT_DAYS)
        || !sim.agents.courting.get(&c.partner).is_some_and(|p| p.partner == ag.id) || sentry(ag.id) || sentry(c.partner) || home.is_none()
    {
        sim.agents.courting.remove(&ag.id); ag.path = None; ag.task = Task::Idle; return false;
    }
    if c.met.is_some() { ag.path = None; note(ag, true); return true; }
    let home = home.unwrap();
    if ag.inside {
        walk(sim, ag, dt, |sim, ag| {
            let cells = place_cells(sim, home);
            let ring: Vec<Cell> = cells.iter().flat_map(|&(x, y)| [(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y.wrapping_sub(1))])
                .filter(|c| !cells.contains(c) && matches!(sim.nav.surface_at(*c), Some(Surface::Land | Surface::Water | Surface::Canal | Surface::LodgeEntrance))).collect();
            safe_path_onto(sim, ag.id, ag.sight, ag.cell, &ring)
        });
    } else if match walk_beside(sim, ag, dt, &place_cells(sim, home)) { Some(true) => true, Some(false) => false, None => { abandon(ag); false } } {
        ag.task = Task::Idle;
        if sim.agents.by_id.get(&c.partner).is_some_and(|p| !p.inside && p.cell.0.abs_diff(ag.cell.0).max(p.cell.1.abs_diff(ag.cell.1)) <= 3) {
            for who in [ag.id, c.partner] { if let Some(x) = sim.agents.courting.get_mut(&who) { x.met = Some(now); } }
        }
    }
    true
}

fn step_follow_parent(sim: &mut SimState, ag: &mut Agent, dt: f32) -> bool {
    let Some(b) = sim.colony.beaver(ag.id).filter(|b| b.stage == Stage::Kit && !b.resting) else { return false };
    if sim.work.slot_of(ag.id).is_some() || ag.assignment.is_some() { return false; }
    let home = home_of(sim, ag.id).map(|h| h.pos);
    let Some(target) = [b.mother, b.father].into_iter().flatten().filter_map(|p| sim.agents.by_id.get(&p))
        .find(|p| !p.inside && home.is_some_and(|h| h.0.abs_diff(p.cell.0).max(h.1.abs_diff(p.cell.1)) <= KIT_FOLLOW_RANGE) && !sim.agents.fleeing.contains(&p.id))
        .map(|p| p.cell) else { return false };
    ag.task = Task::Idle;
    if target.0.abs_diff(ag.cell.0).max(target.1.abs_diff(ag.cell.1)) <= 1 { ag.path = None; note(ag, true); return true; }
    if ag.path.as_ref().and_then(|p| p.steps.last()).is_none_or(|s| s.0.0.abs_diff(target.0).max(s.0.1.abs_diff(target.1)) > 2) { ag.path = None; }
    walk(sim, ag, dt, |sim, ag| safe_path_beside(sim, ag.id, ag.sight, ag.cell, &[target]));
    true
}


fn tidy(sim: &mut SimState) {
    let alive: std::collections::HashSet<BeaverId> = sim.colony.beavers.iter().map(|b| b.id).collect();
    let mut standing: std::collections::HashMap<BuildingId, bool> = std::collections::HashMap::with_capacity(sim.buildings.buildings.len());
    for b in &sim.buildings.buildings {
        let closed = sim.buildings.unusable(b, &sim.water.depth) || (b.is_complete() && !b.operational());
        standing.insert(b.id, closed);
    }
    let mut freed = Vec::new();
    for p in &mut sim.work.places {
        let refit = sim.maintenance.jobs.get(&p.building).is_some_and(|&r| r != rules::maintenance::Refit::Repair);
        let closed = p.paused || refit || standing.get(&p.building).copied().unwrap_or(false);
        for s in &mut p.slots {
            if let Some(w) = s.beaver {
                if !alive.contains(&w) || closed {
                    s.beaver = None;
                    if alive.contains(&w) {
                        freed.push(w);
                    }
                }
            }
        }
    }
    let keep_mending: BTreeSet<BuildingId> = sim.maintenance.mending.iter().copied()
        .filter(|&b| menders_on(sim, b) > 0 && sim.buildings.building(b).is_some_and(|x| x.condition < 1.0 - 1e-4))
        .collect();
    sim.maintenance.mending = keep_mending;
    let stale: Vec<(BeaverId, BuildingId)> = sim.agents.by_id.values().filter_map(|ag| match ag.assignment {
        Some(Assignment::Build(Some(b))) if !place_needs_builders(sim, b) => Some((ag.id, b)),
        Some(Assignment::Mend(Some(b))) if !place_needs_menders(sim, b) => Some((ag.id, b)),
        _ => None,
    }).collect();
    for (id, b) in stale {
        if sim.agents.by_id.get_mut(&id).is_some_and(|ag| ag.clear_target(b)) { freed.push(id); }
    }
    for w in freed { wake(sim, w); }
    sim.work.balanced.retain(|b| standing.contains_key(b));
}

fn reaches_place(sim: &SimState, who: BeaverId, from: Cell, b: BuildingId) -> bool {
    can_reach_beside(sim, Some(who), from, &place_cells(sim, b))
}

fn next_task(sim: &mut SimState, duty: &Duty, ag: &mut Agent) -> Option<Task> {
    if !sim.colony.beaver(ag.id).is_some_and(|b| b.can_work() && !b.resting) { return None; }
    let result = (|| {
        let delegated = rules::jobs::delegated(sim, ag.id);
        if ag.retarget && ag.load.is_none() && delegated {
            ag.retarget = false;
            ag.next_work_probe = sim.time_days + WORK_PROBE_DAYS;
            return None;
        }
        let next = task_for_duty(sim, duty, ag);
        if ag.retarget { ag.watch_days = 0.0; }
        ag.retarget = false;
        if next.is_some() { return next; }
        if ag.load.is_some() { return Some(carry_task(ag.load)); }
        if delegated { return None; }
        let (who, at) = (ag.id, ag.cell);
        let seat = sim.work.slot_of(who);
        let (current, role) = match (seat, ag.assignment) {
            (Some((b, _, r)), _) => (Some(b), r.duty()),
            (None, Some(Assignment::Build(None))) => (None, JobDuty::Build),
            (None, Some(Assignment::Mend(None))) => (None, JobDuty::Mend),
            _ => return None,
        };
        if !matches!(role, JobDuty::Build | JobDuty::Gather | JobDuty::Mend) { return None; }
        let mut places: Vec<BuildingId> = sim.work.places.iter().map(|p| p.building).collect();
        if role == JobDuty::Mend {
            places.extend(sim.buildings.buildings.iter().filter(|b| rules::maintenance::needs_mending(sim, b) && sim.work.place(b.id).is_none()).map(|b| b.id));
        }
        let mut crowds: std::collections::HashMap<BuildingId, usize> = std::collections::HashMap::new();
        for p in &sim.work.places {
            let n = p.slots.iter().filter(|s| s.beaver.is_some_and(|w| w != who)).count();
            if n > 0 { *crowds.entry(p.building).or_insert(0) += n; }
        }
        for a in sim.agents.by_id.values() {
            if a.id == who { continue; }
            if let Some(Assignment::Build(Some(b)) | Assignment::Mend(Some(b))) = a.assignment {
                *crowds.entry(b).or_insert(0) += 1;
            }
        }
        let crowd = |b: BuildingId| crowds.get(&b).copied().unwrap_or(0);
        let my_pond = rules::ponds::pond_of_beaver(sim, who);
        let pond_ok = |b: BuildingId| {
            let site = rules::ponds::pond_of_building(sim, b);
            site == my_pond || matches!(role, JobDuty::Build | JobDuty::Mend) && rules::ponds::can_work_site(sim, my_pond, b)
        };
        let pick = if role == JobDuty::Mend {
            let mut cands: Vec<(f32, BuildingId)> = places.into_iter()
                .filter(|&b| Some(b) != current && pond_ok(b) && place_in_lodge_range(sim, who, b) && place_needs_menders(sim, b) && reaches_place(sim, who, at, b))
                .map(|b| {
                    let d = (place_dist(sim, at, b) as f32).sqrt();
                    (rules::work::urgency(sim, b) / ((1.0 + d / 40.0) * (1.0 + crowd(b) as f32 * 0.5)), b)
                })
                .collect();
            cands.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            cands.into_iter().find_map(|(_, b)| task_for_duty(sim, &duty_at(sim, who, b, 0, role), ag).map(|t| (b, 0, t)))
        } else {
            let mut best: Option<((std::cmp::Reverse<bool>, usize, usize, BuildingId), usize, Task)> = None;
            for b in places {
                if Some(b) == current || !pond_ok(b) || !place_in_lodge_range(sim, who, b) || (role == JobDuty::Build && !place_needs_builders(sim, b)) { continue; }
                let slot = match seat {
                    Some((_, _, r)) => {
                        let Some(s) = sim.work.place(b).filter(|p| place_open(sim, p) && p.site.is_none()).and_then(|p| p.open_seat(|x| x == r)) else { continue };
                        s.0
                    }
                    None => 0,
                };
                if sim.buildings.building(b).is_some_and(|x| sim.buildings.unusable(x, &sim.water.depth)) || !reaches_place(sim, who, at, b) { continue; }
                let key = (std::cmp::Reverse(sim.maintenance.jobs.contains_key(&b)), crowd(b), place_dist(sim, at, b), b);
                if best.as_ref().is_some_and(|(cur, _, _)| key >= *cur) { continue; }
                if let Some(t) = task_for_duty(sim, &duty_at(sim, who, b, slot, role), ag) {
                    best = Some((key, slot, t));
                }
            }
            best.map(|((_, _, _, to), slot, t)| (to, slot, t))
        };
        let (to, slot, task) = pick?;
        match seat {
            Some(_) => {
                if rules::jobs::seat_in_workplace(sim, to, slot, who).is_err() { return None; }
                ag.assignment = None;
            }
            None if role == JobDuty::Build => ag.assignment = Some(Assignment::Build(Some(to))),
            None => { ag.assignment = Some(Assignment::Mend(Some(to))); mark_mending(sim, to); }
        }
        Some(task)
    })();
    ag.excluded_target = None;
    result
}

fn finish_sites(sim: &mut SimState) {
    let done: Vec<BuildingId> = sim.work.places.iter().filter(|p| p.site.as_ref().is_some_and(|s| s.is_done())).map(|p| p.building).collect();
    let mut completed = false;
    for id in done {
        if rules::maintenance::finish(sim, id) { completed = true; continue; }
        let Some(cells) = sim.buildings.building(id).filter(|b| b.status == rules::buildings::Status::Site).map(|b| (b.kind.is_dam(), b.cells().collect::<Vec<_>>())) else { continue };
        if !cells.0 {
            let occ: Vec<_> = sim.agents.by_id.values().filter(|a| cells.1.contains(&a.cell)).map(|a| a.id).collect();
            if !occ.is_empty() {
                let mut exits = Vec::new();
                for &(x, y) in &cells.1 {
                    for c in [x.checked_sub(1).map(|x| (x, y)), y.checked_sub(1).map(|y| (x, y)), Some((x + 1, y)), Some((x, y + 1))].into_iter().flatten() {
                        if !cells.1.contains(&c) && !exits.contains(&c) { exits.push(c); }
                    }
                }
                let mut nav = std::mem::replace(&mut sim.nav, NavGrid::new(1, 1));
                nav.refresh(sim);
                sim.nav = nav;
                let mut ok = true;
                for who in occ {
                    let ag = sim.agents.by_id.get_mut(&who).expect("site occupant");
                    let Some(path) = sim.nav.find_path_onto_any(who, ag.cell, &exits) else { ok = false; break; };
                    for (c, g) in path.steps {
                        if sim.nav.advance(who, ag.cell, c).is_err() { ok = false; break; }
                        (ag.cell, ag.gait) = (c, g);
                        ag.trail.push((c, g));
                        ag.history.push_back((sim.time_days, c, g));
                    }
                    (ag.path, ag.step_frac, ag.inside, ag.stuck_ticks) = (None, 0.0, sim.nav.surface_at(ag.cell) == Some(Surface::LodgeInside), 0);
                }
                if !ok { continue; }
            }
        }
        let Some(b) = sim.buildings.buildings.iter_mut().find(|b| b.id == id && b.status == rules::buildings::Status::Site) else { continue };
        b.status = rules::buildings::Status::Complete;
        let (area, def) = (b.work_area(), b.kind.spec());
        sim.work.finish_site(id, &def.slots, area).expect("workplace exists");
        for ag in sim.agents.by_id.values_mut() { ag.clear_target(id); }
        completed = true;
    }
    if completed { rules::ponds::invalidate(sim); wake_idle(sim); }
}

pub fn step(sim: &mut SimState, dt_days: f32) {
    if sim.colony.beavers.is_empty() {
        rules::expedition::advance(sim);
        return;
    }
    rules::stock::retire_fills(sim);
    let now = sim.time_days;
    sim.work.piles.spoil(now);
    rules::predators::refresh_safety(sim);
    sync_agents(sim);
    tidy(sim);
    rules::jobs::step_auto_assign(sim);
    rules::supply::tidy(sim);

    for id in sim.agents.by_id.keys().copied().collect::<Vec<_>>() {
        let Some(mut ag) = sim.agents.by_id.remove(&id) else { continue };
        tick(sim, &mut ag, dt_days);
        if !ag.trail.is_empty() {
            let rec = sim.deeds.of(id);
            for &(_, g) in &ag.trail { if g == Gait::Swim { rec.swum += 1.0 } else { rec.walked += 1.0 } }
        }
        ag.keep_history(now);
        sim.agents.by_id.insert(id, ag);
    }

    sim.agents.remains.bodies.retain(|b| now - b.died < REMAINS_DAYS);
    let mut leaving = std::mem::take(&mut sim.agents.remains.leaving);
    leaving.retain_mut(|(ag, _)| {
        ag.trail.clear();
        if let Some(Assignment::Go(to)) = ag.assignment { step_go(sim, ag, dt_days, to); }
        ag.keep_history(now);
        ag.assignment.is_some()
    });
    leaving.append(&mut sim.agents.remains.leaving);
    sim.agents.remains.leaving = leaving;
    finish_sites(sim);
    rules::expedition::advance(sim);
}
