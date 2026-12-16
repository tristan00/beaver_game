use rules::agents::{Agent, Task};
use rules::buildings::BuildingId;
use rules::colony::{BeaverId, DeathCause};
use rules::nav::Goal;
use rules::predators::*;
use rules::water::Cell;
use rules::SimState;

pub fn summon(sim: &mut SimState) -> bool {
    let (w, h) = (sim.nav.surface.width(), sim.nav.surface.height());
    let limit = rules::fauna::predator(&sim.resources.flora).predation().limit;
    if sim.predators.wolves.len() >= limit || w < 3 || h < 3 { return false; }
    let beavers: Vec<(f32, f32)> = sim.agents.by_id.values().map(|a| centre(a.cell)).collect();
    let mut pick: Option<(f32, Cell)> = None;
    for _ in 0..400 {
        let c = (((w - 1) as f32 * sim.predators.unit()) as usize, ((h - 1) as f32 * sim.predators.unit()) as usize);
        if !walkable(sim, c) { continue; }
        let far = beavers.iter().map(|&b| dist(b, centre(c))).fold(f32::INFINITY, f32::min);
        if far >= WOLF_SPAWN_MIN_DIST { pick = Some((far, c)); break; }
        if pick.is_none_or(|(d, _)| far > d) { pick = Some((far, c)); }
    }
    let Some((_, at)) = pick else { return false };
    let now = sim.time_days;
    let p = &mut sim.predators;
    let id = p.next_id;
    p.next_id += 1;
    p.wolves.push(Wolf { kind: rules::fauna::predator(&sim.resources.flora), id, pos: centre(at), heading: 0.0, pace: 0.0, state: WolfState::Roam, arrived: now, leave_by: now + WOLF_VISIT_DAYS, path: Vec::new(), rest_until: 0.0, seen: false, last_seen: None, track: Default::default() });
    p.visits += 1;
    true
}

pub fn step(sim: &mut SimState, dt_days: f32, new_day: bool) {
    if sim.predators.wolves.len() < rules::fauna::predator(&sim.resources.flora).predation().limit && sim.time_days >= WOLF_GRACE_DAYS
        && new_day
        && sim.predators.unit() < sim.predators.chance_per_day.max(WOLF_CHANCE_PER_DAY)
    {
        summon(sim);
    }
    let mut wolves = std::mem::take(&mut sim.predators.wolves);
    wolves.retain_mut(|w| {
        let gone = act(sim, w, dt_days);
        !gone
    });
    sim.predators.wolves = wolves;
    look(sim);
}


fn look(sim: &mut SimState) {
    let mut wolves = std::mem::take(&mut sim.predators.wolves);
    let sentries = |id: BuildingId| -> Vec<BeaverId> {
        sim.work.place(id).map(|p| p.slots.iter().filter(|s| s.role.duty() == rules::content::Duty::Watch).filter_map(|s| s.beaver).collect()).unwrap_or_default()
    };
    let watching: Vec<(BuildingId, (f32, f32), f32)> = if wolves.is_empty() { Vec::new() } else {
        sim.buildings.buildings.iter().filter(|b| on_watch(sim, b)).map(|b| (b.id, lookout_centre(b), lookout_sight(sim, b))).collect()
    };
    let alarms: Vec<BuildingId> = watching.iter().filter(|(_, at, s)| wolves.iter().any(|w| dist(*at, w.pos) <= *s)).map(|l| l.0).collect();
    let in_range = |id: BuildingId| sim.buildings.building(id).map_or(0, |b| {
        let (at, r) = (lookout_centre(b), lookout_sight(sim, b));
        sim.agents.by_id.values().filter(|a| !a.inside && dist(at, centre(a.cell)) <= r).count() as u32
    });
    let mut spotted: Vec<(BeaverId, u32, u32)> = Vec::new();
    for w in &mut wolves {
        let by_lookout = watching.iter().any(|(_, at, s)| dist(*at, w.pos) <= *s);
        w.seen = by_lookout || sim.agents.by_id.values().any(|a| sees(sim, a, w));
        if w.seen || (sim.predators.spotted && w.last_seen.is_none()) { w.last_seen = Some((w.pos, sim.time_days)); }
        if w.seen {
            let wid = w.id;
            spotted.extend(sim.agents.by_id.values().filter(|a| sees(sim, a, w)).map(|a| (a.id, wid, 0)));
            for &(id, _, _) in watching.iter().filter(|(_, at, s)| dist(*at, w.pos) <= *s) {
                let n = in_range(id);
                spotted.extend(sentries(id).into_iter().map(|g| (g, wid, n)));
            }
        }
    }
    for (id, wid, warned) in spotted {
        if sim.deeds.spotted(id, wid) && warned > 0 { sim.deeds.of(id).warned += warned; }
    }
    let now = sim.time_days;
    let p = &mut sim.predators;
    (p.alarms, p.in_sight, p.spotted, p.wolves) = (
        alarms,
        wolves.iter().any(|w| w.seen),
        wolves.iter().any(|w| w.last_seen.is_some_and(|(_, t)| now - t <= WOLF_SEEN_DAYS)),
        wolves,
    );
}


fn walk(sim: &SimState, w: &mut Wolf, speed: f32, dt: f32) {
    w.pace = walk_route(sim, &mut w.pos, &mut w.heading, &mut w.path, speed * dt) / dt.max(1e-6);
}

fn find_prey(sim: &SimState, wolf: &Wolf) -> Option<Prey> {
    if sim.time_days<wolf.rest_until || !wolf.kind.awake(sim.time_days) {return None;}
    let skip: Vec<u32> = sim.predators.given_up.iter().filter(|g| sim.time_days < g.1)
        .filter_map(|g| match g.0 { Prey::Animal(id) => Some(id), _ => None }).collect();
    let animal = rules::wildlife::prey_for_wolf(sim, wolf.kind, wolf.pos, wolf.kind.hunt_range(), &skip).map(Prey::Animal);
    if !wolf.kind.predation().prefer_beavers && animal.is_some() { return animal; }
    if let Some(id) = sim.agents.by_id.values()
        .filter(|a| wolf.kind.hunts(rules::fauna::beaver(&sim.resources.flora)) && on_land(sim, a) && !sim.predators.given_up.iter().any(|&(p, u)| p == Prey::Beaver(a.id) && sim.time_days < u))
        .map(|a| (dist(centre(a.cell), wolf.pos), a.id))
        .filter(|(d, _)| *d <= wolf.kind.hunt_range())
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))).map(|(_, id)| id)
    {
        return Some(Prey::Beaver(id));
    }
    animal
}

fn prey_pos(sim: &SimState, prey: Prey) -> Option<(f32, f32)> {
    match prey {
        Prey::Beaver(id) => sim.agents.get(id).filter(|a| on_land(sim, a)).map(|a| centre(a.cell)),
        Prey::Animal(id) => sim.wildlife.get(id)
            .filter(|a| !matches!(a.doing, rules::wildlife::Doing::Leave | rules::wildlife::Doing::Caught))
            .filter(|a| walkable(sim, (a.pos.0.max(0.0) as usize, a.pos.1.max(0.0) as usize)))
            .map(|a| a.pos),
    }
}

fn pursue(sim: &SimState, wolf: &mut Wolf, dt: f32, since: f64, target_pos: Option<(f32, f32)>) -> Option<bool> {
    let p = target_pos.filter(|_| sim.time_days - since <= wolf.kind.predation().chase_days)?;
    let cell = (p.0.max(0.0) as usize, p.1.max(0.0) as usize);
    let reuse = wolf.path.last().is_some_and(|&end| end.0.abs_diff(cell.0).max(end.1.abs_diff(cell.1)) <= 1);
    if !reuse {
        wolf.path = path_within_reach(sim, wolf.cell(), cell, 6000)?;
    }
    walk(sim, wolf, wolf.kind.predator_speed(true), dt);
    if dist(wolf.pos, p) <= WOLF_CATCH {
        wolf.path.clear();
        wolf.face(p);
        return Some(true);
    }
    Some(false)
}

fn act(sim: &mut SimState, wolf: &mut Wolf, dt: f32) -> bool {
    let now = sim.time_days;
    wolf.pace = 0.0;
    match wolf.state {
        WolfState::Roam => {
            if now >= wolf.leave_by {
                wolf.state = WolfState::Leave;
                wolf.path = land_path(sim, wolf.cell(), |c| edge_gap(&sim.nav, c) == 0, |c| edge_gap(&sim.nav, c) as f32, 40_000).unwrap_or_default();
                return wolf.path.is_empty();
            }
            if now<wolf.rest_until || !wolf.kind.awake(now) {return false;}
            if let Some(prey) = find_prey(sim, wolf) {
                (wolf.state, wolf.path) = (WolfState::Pursue { prey, since: now }, Vec::new());
                if let Prey::Beaver(id) = prey && let Some(a) = sim.agents.by_id.get_mut(&id) { (a.path, a.task) = (None, Task::Idle); }
                return false;
            }
            if wolf.path.is_empty() && now >= wolf.rest_until {
                wolf.path = roam_goal(sim, wolf);
                if wolf.path.is_empty() {
                    wolf.rest_until = now + WOLF_STUCK_WAIT_DAYS;
                }
            }
            walk(sim, wolf, wolf.kind.predator_speed(false), dt);
            false
        }
        WolfState::Pursue { prey, since } => {
            match pursue(sim, wolf, dt, since, prey_pos(sim, prey)) {
                Some(true) => {
                    if let Prey::Animal(id) = prey { rules::wildlife::catch(sim, id); }
                    wolf.state = WolfState::Attack { prey, until: now + WOLF_KILL_DAYS };
                }
                Some(false) => {}
                None => {
                    sim.predators.given_up.retain(|&(p, u)| p != prey && now < u);
                    sim.predators.given_up.push((prey, now + WOLF_STUCK_WAIT_DAYS));
                    (wolf.state, wolf.path) = (WolfState::Roam, Vec::new());
                    if let Prey::Beaver(id) = prey && let Some(a) = sim.agents.by_id.get_mut(&id) { (a.path, a.task) = (None, Task::Idle); }
                }
            }
            false
        }
        WolfState::Attack { prey, until } if now + 1e-9 >= until => {
            match prey {
                Prey::Beaver(id) => {
                    let killed = sim.colony.kill(id, DeathCause::Predator);
                    if killed { sim.predators.kills += 1; }
                }
                Prey::Animal(id) => {
                    rules::wildlife::kill(sim, id);
                }
            }
            (wolf.state, wolf.path) = (WolfState::Roam, Vec::new());
            wolf.rest_until = now + wolf.kind.predation().rest_days;
            false
        }
        WolfState::Attack { .. } => false,
        WolfState::Leave => {
            if wolf.path.is_empty() { return true; }
            walk(sim, wolf, wolf.kind.predator_speed(false), dt);
            false
        }
    }
}

fn roam_goal(sim: &mut SimState, wolf: &Wolf) -> Vec<Cell> {
    let ((w, h), here) = ((sim.nav.surface.width(), sim.nav.surface.height()), wolf.cell());
    for _ in 0..6 {
        let (u, v) = (sim.predators.unit(), sim.predators.unit());
        let c = (
            (here.0 as f32 + (u * 2.0 - 1.0) * wolf.kind.predation().roam_radius).clamp(0.0, (w - 1) as f32) as usize,
            (here.1 as f32 + (v * 2.0 - 1.0) * wolf.kind.predation().roam_radius).clamp(0.0, (h - 1) as f32) as usize,
        );
        if walkable(sim, c) && c != here {
            let p = land_path_toward(sim, here, |x| x == c, |x| dist(centre(x), centre(c)), WOLF_ROAM_SEARCH);
            if !p.is_empty() { return p; }
        }
    }
    Vec::new()
}


pub fn flee(sim: &mut SimState, ag: &mut Agent, dt: f32) -> bool {
    if sim.predators.wolves.is_empty() && sim.agents.fleeing.is_empty() {
        return false;
    }
    if sim.predators.wolves.iter().any(|w| matches!(w.state, WolfState::Attack { prey: Prey::Beaver(target), .. } if target == ag.id)) {
        ag.path = None;
        ag.trail.clear();
        return true;
    }
    if let Task::Watch { lookout } = ag.task
        && sim.buildings.building(lookout).is_some_and(|b| b.cells().any(|c| c.0.abs_diff(ag.cell.0).max(c.1.abs_diff(ag.cell.1)) <= SENTRY_POST_REACH as usize))
    {
        sim.agents.fleeing.remove(&ag.id);
        return false;
    }
    if ag.inside || is_refuge_fast(sim, ag.cell) || !wolf_near_beaver(sim, ag) {
        if sim.agents.fleeing.remove(&ag.id) { (ag.path, ag.task) = (None, Task::Idle); }
        return false;
    }
    let started = sim.agents.fleeing.insert(ag.id);
    if started || !matches!(ag.task, Task::Idle | Task::Rest) {
        (ag.path, ag.task) = (None, Task::Idle);
        if started { ag.next_home_probe = 0.0; }
    }
    ag.trail.clear();
    if !ag.path.as_ref().and_then(|p| p.steps.last()).is_some_and(|s| is_refuge_fast(sim, s.0)) { ag.path = None; }
    if ag.path.is_none() && sim.time_days < ag.next_home_probe { return false; }
    let (load, boost) = (ag.load.take(), dt * rules::agents::MOVE_COST_PER_DAY * (FLEE_PACE - 1.0));
    ag.step_frac += boost;
    let went = rules::agents::walk_raw(sim, ag, dt, |sim, ag| sim.nav.find_path(ag.id, ag.cell, Goal::Cell(nearest_water(sim, ag.cell)?)));
    if went.is_none() {
        ag.step_frac -= boost;
        ag.next_home_probe = sim.time_days + rules::STEP_DAYS as f64 * 8.0;
    }
    ag.load = load;
    if is_refuge_fast(sim, ag.cell) {
        sim.agents.fleeing.remove(&ag.id);
        (ag.path, ag.task) = (None, Task::Idle);
    }
    went.is_some()
}
