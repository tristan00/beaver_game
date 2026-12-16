use rules::predators::{centre, dist, walkable};
use rules::water::Cell;
use rules::wildlife::*;
use rules::SimState;

fn berth(sim: &SimState) -> f32 {
    (AVOID_BASE + AVOID_PER_BUILDING * (sim.buildings.buildings.len() as f32).sqrt() * 2.0).min(AVOID_MAX)
}

fn to_colony(sim: &SimState, p: (f32, f32)) -> f32 {
    sim.buildings.buildings.iter()
        .flat_map(|b| b.cells())
        .map(|c| dist(p, centre(c)))
        .fold(f32::INFINITY, f32::min)
}


fn danger(sim: &SimState, a: &Animal) -> Option<(f32, f32)> {
    let wolf = sim.predators.wolves.iter().filter(|w|dist(w.pos,a.pos)<=w.kind.warning_range()).map(|w| w.pos).min_by(|x, y| dist(*x, a.pos).total_cmp(&dist(*y, a.pos)));
    if wolf.is_some() {
        return wolf;
    }
    let fear = a.kind.beaver_fear();
    if fear > 0.0 {
        let near = sim.agents.by_id.values().filter(|b| !b.inside).map(|b| centre(b.cell)).filter(|&p| dist(p, a.pos) <= fear).min_by(|x, y| dist(*x, a.pos).total_cmp(&dist(*y, a.pos)));
        if near.is_some() {
            return near;
        }
    }
    None
}

fn away(sim: &SimState, wl: &mut Wildlife, a: &Animal, from: (f32, f32), far: f32) -> Option<Cell> {
    let base = (a.pos.1 - from.1).atan2(a.pos.0 - from.0);
    let n = sim.nav.surface.width() as f32;
    for k in 0..10 {
        let ang = base + (wl.unit() - 0.5) * (0.6 + k as f32 * 0.25);
        let p = (a.pos.0 + ang.cos() * far, a.pos.1 + ang.sin() * far);
        if p.0 < 1.0 || p.1 < 1.0 || p.0 >= n - 1.0 || p.1 >= n - 1.0 {
            continue;
        }
        let c = cell_of(p);
        if walkable(sim, c) {
            return Some(c);
        }
    }
    None
}

fn find_food(sim: &SimState, wl: &mut Wildlife, a: &Animal) -> Option<(Cell, Food)> {

    let berth = berth(sim);
    let r = SEARCH_RADIUS as f32;
    if a.kind.bird() {
        for _ in 0..32 {
            let x=(a.pos.0+(wl.unit()-0.5)*r*2.0) as i32;
            let y=(a.pos.1+(wl.unit()-0.5)*r*2.0) as i32;
            if x>=0 && y>=0 && wild_food(sim,a.kind,(x as usize,y as usize)) {
                let c=(x as usize,y as usize);return Some((c,Food::Wild(c)));
            }
        }
        if a.kind.diet()!=rules::fauna::Diet::Omnivore {return None;}
    }
    if wl.unit() < PILE_CHANCE {
        let food = rules::buildings::Good::food();
        let loose = sim.work.piles.items.iter().filter(|p| p.good == food && p.amount > 0.05).map(|p| (p.cell, Food::Pile(p.id)));
        let stores = sim.buildings.buildings.iter().filter(|b| b.is_complete() && b.kind.row().exposed && sim.buildings.stores.stock_of(b.id, food) > 0.05)
            .map(|b| ((b.pos.0 + 1, b.pos.1 + 1), Food::Stockpile(b.id)));
        if let Some(target) = loose.chain(stores).filter(|(c, _)| dist(centre(*c), a.pos) <= STORE_SEARCH_RADIUS && walkable(sim, *c))
            .min_by(|x, y| dist(centre(x.0), a.pos).total_cmp(&dist(centre(y.0), a.pos))) { return Some(target); }
    }
    let seedlings = !a.kind.bird() && wl.unit() < if rules::calendar::Season::at(sim.time_days)==rules::calendar::Season::Winter {0.45} else {SEEDLING_CHANCE};
    let mut near: Vec<(Cell, rules::resources::ResourceId, bool)> = Vec::new();
    let (lo, hi) = ((a.pos.0 - r, a.pos.1 - r), (a.pos.0 + r, a.pos.1 + r));
    let across = wl.food.across;
    if across == 0 {
        return None;
    }
    let bucket = |v: f32| ((v.max(0.0) as usize) / FOOD_BUCKET).min(across - 1);
    for by in bucket(lo.1)..=bucket(hi.1) {
        for bx in bucket(lo.0)..=bucket(hi.0) {
            near.extend(wl.food.buckets[by * across + bx].iter().filter(|f| {
                f.2 == seedlings && (f.0 .0 as f32 + 0.5 - a.pos.0).abs() <= r && (f.0 .1 as f32 + 0.5 - a.pos.1).abs() <= r
            }));
        }
    }
    for _ in 0..8 {
        if near.is_empty() {
            break;
        }
        let k = (wl.unit() * near.len() as f32) as usize % near.len();
        let (c, id, seedling) = near.swap_remove(k);
        let standing=if a.kind==Kind::Moose && sim.resources.get(id).is_some_and(|r|r.kind.aquatic()) {
            [(c.0.saturating_sub(1),c.1),(c.0+1,c.1),(c.0,c.1.saturating_sub(1)),(c.0,c.1+1)].into_iter().find(|&cell|walkable(sim,cell))
        } else {walkable(sim,c).then_some(c)};
        let Some(standing)=standing else {continue;};
        if to_colony(sim, centre(standing)) < berth {continue;}
        match sim.resources.get(id).and_then(|res| browse_kind(res).map(|s| (res, s))) {
            Some((res, false)) if !seedling && (!res.kind.aquatic() || a.kind==Kind::Moose) && (!a.kind.bird() || res.plant.is_some_and(|p|p.key()=="Raspberry")) && res.amount >= 1.0 => return Some((standing, Food::Plant(id))),
            Some((_, true)) if seedling => return Some((standing, Food::Seedling(id))),
            _ => {}
        }
    }
    None
}

fn wander_spot(sim: &SimState, wl: &mut Wildlife, a: &Animal) -> Option<Cell> {
    let berth = berth(sim);
    let n = sim.nav.surface.width() as f32;
    let r = WANDER_RADIUS;
    for _ in 0..8 {
        let p = (a.pos.0 + (wl.unit() * 2.0 - 1.0) * r, a.pos.1 + (wl.unit() * 2.0 - 1.0) * r);
        if p.0 < 1.0 || p.1 < 1.0 || p.0 >= n - 1.0 || p.1 >= n - 1.0 {
            continue;
        }
        let c = cell_of(p);
        if habitat(sim,a.kind,c) && to_colony(sim, centre(c)) >= berth {
            return Some(c);
        }
    }
    None
}

fn head_for(sim: &SimState, a: &mut Animal, to: Cell) -> bool {
    if a.kind.bird() {
        a.path = vec![to];
        return true;
    }
    let t = centre(to);
    a.path = rules::predators::land_path_toward(sim, cell_of(a.pos), |c| c == to, |c| dist(centre(c), t), SEARCH_NODES);
    !a.path.is_empty()
}

fn travel(sim: &SimState, a: &mut Animal, pace: f32, dt: f32) -> f32 {
    let budget = pace * dt;
    if a.kind.bird() {
        let Some(&to) = a.path.last() else { return 0.0 };
        let t = centre(to);
        let d = dist(a.pos, t);
        let step = budget.min(d);
        if d > 1e-4 {
            a.heading = (t.0 - a.pos.0).atan2(t.1 - a.pos.1);
            a.pos = (a.pos.0 + (t.0 - a.pos.0) / d * step, a.pos.1 + (t.1 - a.pos.1) / d * step);
        }
        if d - step < 1e-3 {
            a.path.clear();
        }
        return step;
    }
    rules::predators::walk_route(sim, &mut a.pos, &mut a.heading, &mut a.path, budget)
}

fn roost(sim: &SimState, a: &mut Animal, dt: f32) -> bool {
    if !a.kind.bird() {return false;}
    let c=cell_of(a.pos);
    if a.path.is_empty() && sim.water.depth.get(c.0,c.1).is_some_and(|&d|d>0.03) {
        let r=SEARCH_RADIUS as usize;
        let n=sim.nav.surface.width()-1;
        let bank=(c.1.saturating_sub(r)..=c.1.saturating_add(r).min(n))
            .flat_map(|y|(c.0.saturating_sub(r)..=c.0.saturating_add(r).min(n)).map(move |x|(x,y)))
            .filter(|&(x,y)|walkable(sim,(x,y)) && sim.water.depth.get(x,y).is_some_and(|&d|d<=0.03))
            .min_by(|&x,&y|dist(centre(x),a.pos).total_cmp(&dist(centre(y),a.pos)));
        if let Some(bank)=bank {head_for(sim,a,bank);}
    }
    if a.path.is_empty() {return false;}
    a.pace=travel(sim,a,a.kind.paces().0,dt)/dt.max(1e-6);
    true
}

fn spawn_cell(sim: &SimState, wl: &mut Wildlife, kind: Kind, initial: bool) -> Option<Cell> {
    let n = sim.nav.surface.width();
    for _ in 0..128 {
        if initial {let c=((wl.unit()*n as f32) as usize,(wl.unit()*n as f32) as usize);if habitat(sim,kind,c) && sim.agents.by_id.values().all(|b|dist(centre(b.cell),centre(c))>8.0) {return Some(c);}continue;}
        let t = (wl.unit() * n as f32) as usize % n;
        let c = match (wl.unit() * 4.0) as u32 {
            0 => (t, 0),
            1 => (t, n - 1),
            2 => (0, t),
            _ => (n - 1, t),
        };
        if habitat(sim,kind,c) && sim.agents.by_id.values().all(|b| dist(centre(b.cell), centre(c)) > 40.0) {
            return Some(c);
        }
    }
    None
}

fn eat(sim: &mut SimState, wl: &mut Wildlife, food: Food, amount: f32) -> f32 {
    match food {
        Food::Wild(_) => 0.0,
        Food::Plant(id) => sim.resources.take(id, amount).map_or(0.0, |(_, g)| g),
        Food::Pile(id) => sim.work.piles.take(id, amount),
        Food::Stockpile(id) => {
            let food = rules::buildings::Good::food();
            let taken = amount.min(sim.buildings.stores.stock_of(id, food));
            sim.buildings.stores.withdraw_from_for(id, rules::ponds::pond_of_building(sim, id), food, taken, rules::buildings::Use::Other);
            taken
        }
        Food::Seedling(id) => {
            if sim.resources.get(id).is_some() {
                sim.resources.keep(|r| r.id != id);
                wl.seedlings_eaten += 1;
            }
            0.0
        }
    }
}

fn food_left(sim: &SimState, food: Food, kind: Kind) -> bool {
    match food {
        Food::Wild(c) => wild_food(sim,kind,c),
        Food::Plant(id) => sim.resources.get(id).is_some(),
        Food::Seedling(id) => sim.resources.get(id).is_some(),
        Food::Pile(id) => sim.work.piles.get(id).is_some_and(|p| p.amount > 0.05),
        Food::Stockpile(id) => sim.buildings.building(id).is_some_and(|b| b.kind.row().exposed) && sim.buildings.stores.stock_of(id, rules::buildings::Good::food()) > 0.05,
    }
}

fn food_cell(sim: &SimState, food: Food) -> Option<Cell> {
    match food {
        Food::Wild(c) => Some(c),
        Food::Plant(id) | Food::Seedling(id) => sim.resources.get(id).map(|r| r.cell),
        Food::Pile(id) => sim.work.piles.get(id).map(|p| p.cell),
        Food::Stockpile(id) => sim.buildings.building(id).map(|b| (b.pos.0 + 1, b.pos.1 + 1)),
    }
}


pub fn step(sim: &mut SimState, dt: f32, new_day: bool) {
    let now = sim.time_days;
    sim.wildlife.carcasses.retain(|c| now - c.died < CARCASS_DAYS);
    let initial=sim.steps<=1 && sim.wildlife.animals.is_empty();
    if new_day || initial {
        let map_size = sim.world.size;
        for &kind in rules::fauna::roster(&sim.resources.flora).iter().filter(|s|!s.beaver() && !s.predator() && s.present(now)) {
            let have = sim.wildlife.animals.iter().filter(|a| a.kind == kind).count();
            let want = kind.count(map_size);
            for _ in 0..if initial {want.saturating_sub(have)} else {usize::from(have<want)} {
                let mut wl = std::mem::take(&mut sim.wildlife);
                let roll = wl.unit();
                let at = if initial || roll < ARRIVE_CHANCE || have * 2 < want { spawn_cell(sim, &mut wl, kind, initial) } else { None };
                if let Some(c) = at {
                    let id = wl.next_id;
                    wl.next_id += 1;
                    let stay = STAY_MIN_DAYS + wl.unit() * (STAY_MAX_DAYS - STAY_MIN_DAYS);
                    let look = now + wl.unit() as f64 * 0.05;
                    wl.animals.push(Animal { id, kind, pos: centre(c), heading: 0.0, pace: 0.0, doing: Doing::Wander, leave_by: now + stay as f64, path: Vec::new(), next_look: look, track: Track::default() });
                }
                sim.wildlife = wl;
            }
        }
    }
    let mut wl = std::mem::take(&mut sim.wildlife);
    wl.food.refresh(sim);
    let mut animals = std::mem::take(&mut wl.animals);
    let mut gone = Vec::new();
    for a in &mut animals {
        if !a.kind.present(now) { a.leave_by=now; }
        act(sim, &mut wl, a, dt, now);
        if a.doing == Doing::Leave && a.path.is_empty() {
            gone.push(a.id);
        }
    }
    animals.retain(|a| !gone.contains(&a.id));
    wl.animals = animals;
    sim.wildlife = wl;
}

fn act(sim: &mut SimState, wl: &mut Wildlife, a: &mut Animal, dt: f32, now: f64) {
    let (amble, bolt) = a.kind.paces();
    a.pace = 0.0;
    if a.doing == Doing::Caught {
        return;
    }
    if now >= a.next_look {
        a.next_look = now + LOOK_DAYS as f64;
        if let Some(from) = danger(sim, a) {
            if a.doing != Doing::Flee || a.path.is_empty() {
                let far = if a.kind.bird() { 40.0 } else { 18.0 };
                if let Some(to) = away(sim, wl, a, from, far) {
                    if head_for(sim, a, to) {
                        a.doing = Doing::Flee;
                    }
                }
            }
        } else if a.doing == Doing::Flee && a.path.is_empty() {
            a.doing = Doing::Rest { until: now + 0.05 };
        }
        if now >= a.leave_by && !matches!(a.doing, Doing::Flee | Doing::Leave) {
            let ok = if a.kind.bird() {
                let n = sim.nav.surface.width();
                let edge = [(cell_of(a.pos).0, 0), (cell_of(a.pos).0, n - 1), (0, cell_of(a.pos).1), (n - 1, cell_of(a.pos).1)]
                    .into_iter()
                    .min_by(|x, y| dist(centre(*x), a.pos).total_cmp(&dist(centre(*y), a.pos)));
                edge.is_some_and(|e| head_for(sim, a, e))
            } else {
                a.path = rules::predators::land_path(sim, cell_of(a.pos), |c| rules::predators::edge_gap(&sim.nav, c) == 0, |c| rules::predators::edge_gap(&sim.nav, c) as f32, SEARCH_NODES * 4).unwrap_or_default();
                !a.path.is_empty()
            };
            a.doing = Doing::Leave;
            if !ok { a.path.clear(); }
        }
    }
    if !a.kind.awake(now) && !matches!(a.doing,Doing::Flee|Doing::Leave|Doing::Caught|Doing::Rest {..}) {
        a.path.clear();
        a.doing=Doing::Rest {until:now+0.04};
    }
    match a.doing {
        Doing::Flee => {
            a.pace = travel(sim, a, bolt, dt) / dt.max(1e-6);
        }
        Doing::Leave => {
            a.pace = travel(sim, a, if a.kind.bird() { bolt * 0.5 } else { amble }, dt) / dt.max(1e-6);
        }
        Doing::Feed { food, until } => {
            if !a.path.is_empty() {
                a.pace = travel(sim, a, amble, dt) / dt.max(1e-6);
                return;
            }
            if food_cell(sim, food).is_none_or(|c| dist(centre(c), a.pos) > 1.5) {
                a.doing = Doing::Wander;
                return;
            }
            let got = eat(sim, wl, food, a.kind.appetite() * dt);
            wl.eaten += got;
            if !food_left(sim, food, a.kind) {
                a.doing = Doing::Rest { until: now + REST_DAYS as f64 * (0.5 + wl.unit() as f64) };
            } else if now >= until {
                a.doing = Doing::Digest { food, until: now + REST_DAYS as f64 * (0.5 + wl.unit() as f64) };
            }
        }
        Doing::Digest { food, until } => {
            if roost(sim,a,dt) {return;}
            if !food_left(sim, food, a.kind) {
                a.doing = Doing::Wander;
            } else if now >= until {
                if let Food::Wild(c)=food {head_for(sim,a,c);}
                a.doing = Doing::Feed { food, until: now + FEED_DAYS as f64 * (0.5 + wl.unit() as f64) };
            }
        }
        Doing::Rest { until } => {
            if roost(sim,a,dt) {return;}
            if now >= until && a.kind.awake(now) {
                a.doing = Doing::Wander;
            }
        }
        Doing::Wander => {
            if a.path.is_empty() {
                if let Some((c, food)) = find_food(sim, wl, a) {
                    if head_for(sim, a, c) || cell_of(a.pos) == c {
                        a.doing = Doing::Feed { food, until: now + FEED_DAYS as f64 * (0.5 + wl.unit() as f64) };
                        return;
                    }
                }
                match wander_spot(sim, wl, a) {
                    Some(c) if head_for(sim, a, c) => {}
                    _ => a.doing = Doing::Rest { until: now + REST_DAYS as f64 },
                }
            }
            a.pace = travel(sim, a, amble, dt) / dt.max(1e-6);
            if a.path.is_empty() {
                a.doing = Doing::Rest { until: now + REST_DAYS as f64 * wl.unit() as f64 };
            }
        }
        Doing::Caught => {}
    }
}
