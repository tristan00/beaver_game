use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::Duration;

use sim::buildings::{Building, BuildingId, BuildingKind, Good};
use sim::canals::CanalGrowth;
use sim::colony::{BeaverId, Sex, Stage};
use sim::jobs::Job;
use sim::ponds::{self, PondId};
use sim::raft_landing;
use sim::society::Answer;
use sim::water::Cell;
use sim::{Command, DamGrowth, SimState};

const TARGET_PONDS: usize = 5;
const TARGET_POP: usize = 10;

fn dist2(a: Cell, b: Cell) -> usize {
    a.0.abs_diff(b.0).pow(2) + a.1.abs_diff(b.1).pow(2)
}

fn is_field_role(r: Job) -> bool {
    matches!(r.key(), "Forager" | "Feller" | "MudDigger" | "Builder" | "Mender")
}

fn near_any_dam_box(s: &SimState, pos: Cell, fw: usize, fh: usize, min_d: usize) -> bool {
    let m2 = min_d * min_d;
    s.buildings.buildings.iter()
        .filter_map(|b| b.dam.as_deref())
        .flat_map(|d| d.cells.iter())
        .any(|dc| {
            (0..fh).any(|dy| (0..fw).any(|dx| dist2((pos.0 + dx, pos.1 + dy), dc.cell) < m2))
        })
}

fn pond_flooded(s: &SimState, pid: PondId) -> Option<&[Cell]> {
    let dam_id = pid.dam()?;
    s.buildings.building(dam_id)?.dam.as_deref()?.pond.as_ref().map(|p| p.flooded.as_slice())
}

fn pond_flooded_set(s: &SimState, pid: PondId) -> HashSet<Cell> {
    pond_flooded(s, pid).map(|f| f.iter().copied().collect()).unwrap_or_default()
}

fn all_flooded(s: &SimState) -> HashSet<Cell> {
    s.buildings.buildings.iter()
        .filter_map(|b| b.dam.as_deref()?.pond.as_ref())
        .flat_map(|p| p.flooded.iter().copied())
        .collect()
}

fn plugs_layer(s: &SimState, x: usize, y: usize, fw: usize, fh: usize, min_depth: f32) -> bool {
    let n = s.world.size as i32;
    let (x0, y0) = ((x as i32 - 3).max(0), (y as i32 - 3).max(0));
    let (x1, y1) = (((x + fw) as i32 + 2).min(n - 1), ((y + fh) as i32 + 2).min(n - 1));
    let in_b = |cx: i32, cy: i32| cx >= x as i32 && cx < (x + fw) as i32 && cy >= y as i32 && cy < (y + fh) as i32;
    let wet = |cx: i32, cy: i32| s.water.depth.get(cx as usize, cy as usize).is_some_and(|&d| d >= min_depth);
    let mut all_wet = HashSet::new();
    let mut free_wet = HashSet::new();
    for cy in y0..=y1 {
        for cx in x0..=x1 {
            if wet(cx, cy) {
                all_wet.insert((cx, cy));
                if !in_b(cx, cy) { free_wet.insert((cx, cy)); }
            }
        }
    }
    if all_wet.len() == free_wet.len() { return false; }
    let count_comps = |set: &HashSet<(i32, i32)>| {
        let mut seen = HashSet::new();
        let mut comps = 0usize;
        for &st in set {
            if !seen.insert(st) { continue; }
            comps += 1;
            let mut q = vec![st];
            while let Some((cx, cy)) = q.pop() {
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let nb = (cx + dx, cy + dy);
                    if set.contains(&nb) && seen.insert(nb) { q.push(nb); }
                }
            }
        }
        comps
    };
    count_comps(&free_wet) > count_comps(&all_wet) || free_wet.is_empty()
}

fn plugs_waterway(s: &SimState, x: usize, y: usize, fw: usize, fh: usize) -> bool {
    plugs_layer(s, x, y, fw, fh, sim::buildings::WET_DEPTH)
        || plugs_layer(s, x, y, fw, fh, raft_landing::RAFT_DEPTH)
}

fn deep_water_score(s: &SimState, x: usize, y: usize, fw: usize, fh: usize) -> (i32, i32) {
    let n = s.world.size;
    let (mut deep, mut wet) = (0i32, 0i32);
    for dy in 0..fh {
        for dx in 0..fw {
            let (cx, cy) = (x + dx, y + dy);
            for (ax, ay) in [(cx + 1, cy), (cx.wrapping_sub(1), cy), (cx, cy + 1), (cx, cy.wrapping_sub(1))] {
                if ax >= n || ay >= n || (ax >= x && ax < x + fw && ay >= y && ay < y + fh) { continue; }
                if raft_landing::raft_water(s, (ax, ay)) { deep += 1; }
                else if s.water.depth.get(ax, ay).is_some_and(|&d| d >= 0.35) { wet += 1; }
            }
        }
    }
    (deep, wet)
}

fn find_site(s: &SimState, kind: BuildingKind, around: Cell, max_r: usize, want_pond: Option<PondId>, want_deep: bool) -> Option<Cell> {
    if s.unlocked(kind).is_err() { return None; }
    let n = s.world.size;
    let (fw, fh) = kind.spec().footprint;
    let mut best: Option<(i32, usize, Cell)> = None;
    let flooded = want_pond.map(|pid| pond_flooded_set(s, pid));
    let mut cands: Vec<Cell> = Vec::new();
    if let Some(ref fset) = flooded && !fset.is_empty() {
        let mut seen = HashSet::new();
        let pad: i32 = if want_deep { 4 } else { 12 };
        for &(fx, fy) in fset {
            for dy in -pad..=pad {
                for dx in -pad..=pad {
                    let (nx, ny) = (fx as i32 + dx, fy as i32 + dy);
                    if nx >= 2 && ny >= 2 && (nx as usize) + fw + 2 < n && (ny as usize) + fh + 2 < n {
                        let c = (nx as usize, ny as usize);
                        if seen.insert(c) { cands.push(c); }
                    }
                }
            }
        }
    } else {
        let r = max_r.min(n);
        let x0 = around.0.saturating_sub(r);
        let x1 = (around.0 + r).min(n.saturating_sub(fw));
        let y0 = around.1.saturating_sub(r);
        let y1 = (around.1 + r).min(n.saturating_sub(fh));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let c = (x, y);
                if dist2(c, around) <= r * r { cands.push(c); }
            }
        }
    }
    let dam_pos = want_pond.and_then(|pid| pid.dam()).and_then(|d| s.buildings.building(d)).map(|b| b.pos);
    for c in cands {
        let (x, y) = c;
        if near_any_dam_box(s, c, fw, fh, if want_deep { 5 } else { 6 }) { continue; }
        if s.check_site(kind, c).is_err() { continue; }
        let too_deep = (0..fh).any(|dy| (0..fw).any(|dx| s.water.depth.get(x + dx, y + dy).is_some_and(|&d| d > 0.65)));
        if too_deep { continue; }
        if !want_deep && plugs_waterway(s, x, y, fw, fh) { continue; }
        if let Some(wp) = want_pond && ponds::pond_of_cell(s, (x + fw / 2, y + fh / 2)) != wp {
            continue;
        }
        let mut score = 0i32;
        if !kind.docks_rafts() {
            let max_d = (0..fh).flat_map(|dy| (0..fw).map(move |dx| s.water.depth.get(x + dx, y + dy).copied().unwrap_or(0.0))).fold(0.0f32, f32::max);
            let on_river = (0..fh).any(|dy| (0..fw).any(|dx| s.world.river.get(x + dx, y + dy).copied().unwrap_or(false)));
            if on_river { score += 25_000; }
            if max_d >= 0.14 { score += 10_000; }
            else if max_d >= 0.08 { score += 1_000; }
        }
        if let Some(ref fset) = flooded {
            let on_shore = (-2i32..=2).any(|dy| (-2i32..=2).any(|dx| {
                let (ax, ay) = (x as i32 + fw as i32 / 2 + dx, y as i32 + fh as i32 / 2 + dy);
                ax >= 0 && ay >= 0 && fset.contains(&(ax as usize, ay as usize))
            }));
            if want_deep && !on_shore { continue; }
            if on_shore { score -= 40; }
        }
        let ref_pt = if want_deep { dam_pos.unwrap_or(around) } else { around };
        let d2 = dist2(c, ref_pt);
        if want_deep {
            let (deep, wet) = deep_water_score(s, x, y, fw, fh);
            if deep == 0 { continue; }
            if d2 > 30 * 30 { continue; }
            score += (d2 as i32) * 2 - deep.min(3) * 40 - wet.min(3) * 5;
        }
        if best.is_none_or(|b| (score, d2, c) < b) {
            best = Some((score, d2, c));
        }
    }
    best.map(|b| b.2)
}

fn dam_line_at(s: &SimState, center: Cell) -> Option<Vec<Cell>> {
    let n = s.world.size as i32;
    let wet = |x: i32, y: i32| {
        x >= 3 && y >= 3 && x < n - 3 && y < n - 3
            && s.water.depth.get(x as usize, y as usize).is_some_and(|&d| d >= sim::buildings::WET_DEPTH)
    };
    let mut best: Option<(usize, Vec<Cell>)> = None;
    for (dx, dy) in [(1i32, 0i32), (0, 1), (1, 1), (1, -1)] {
        let mut neg = 0i32;
        while neg < 10 && wet(center.0 as i32 - dx * neg, center.1 as i32 - dy * neg) { neg += 1; }
        let mut pos = 0i32;
        while pos < 10 && wet(center.0 as i32 + dx * pos, center.1 as i32 + dy * pos) { pos += 1; }
        let (a, b) = (neg + 1, pos + 1);
        let len = (a + b + 1) as usize;
        if len < 4 || len > 16 { continue; }
        let mut cells = Vec::with_capacity(len);
        let mut ok = true;
        for k in -a..=b {
            let (x, y) = (center.0 as i32 + dx * k, center.1 as i32 + dy * k);
            if x < 3 || y < 3 || x >= n - 3 || y >= n - 3 { ok = false; break; }
            cells.push((x as usize, y as usize));
        }
        if !ok { continue; }
        let wet_count = cells.iter().filter(|&&(x, y)| wet(x as i32, y as i32)).count();
        if wet_count < 2 || wet_count > 12 { continue; }
        if sim::dams::check_line(s, &cells).is_err() { continue; }
        if best.as_ref().is_none_or(|cur| cells.len() < cur.0) {
            best = Some((cells.len(), cells));
        }
    }
    best.map(|b| b.1)
}

fn find_next_dam(s: &SimState, lodges: &[Cell], dams: &[Cell]) -> Option<Vec<Cell>> {
    if lodges.is_empty() { return None; }
    let flooded = all_flooded(s);
    let n = s.world.size;
    let camp = lodges[0];
    let mut buckets: BTreeMap<(usize, usize), (i32, Vec<Cell>)> = BTreeMap::new();
    for y in (4..n - 4).step_by(3) {
        for x in (4..n - 4).step_by(3) {
            let c = (x, y);
            if !s.fog.explored(c) || flooded.contains(&c) { continue; }
            let d = s.water.depth.get(x, y).copied().unwrap_or(0.0);
            if d < 0.12 { continue; }
            if dist2(c, camp) > 88 * 88 { continue; }
            let near_lodge = lodges.iter().map(|&l| dist2(c, l)).min().unwrap_or(usize::MAX);
            if near_lodge > 75 * 75 { continue; }
            if !dams.is_empty() {
                let near_dam = dams.iter().map(|&dm| dist2(c, dm)).min().unwrap_or(usize::MAX);
                if near_dam < 26 * 26 || near_dam > 72 * 72 { continue; }
            } else if near_lodge < 8 * 8 || near_lodge > 30 * 30 {
                continue;
            }
            if let Some(line) = dam_line_at(s, c) {
                if line.iter().any(|lc| flooded.contains(lc)) { continue; }
                let raft_cells = line.iter().filter(|&&lc| raft_landing::raft_water(s, lc)).count() as i32;
                let near_dam = dams.iter().map(|&dm| dist2(c, dm)).min().unwrap_or(near_lodge);
                let score = (line.len() as i32) * 25 + (near_dam.abs_diff(24 * 24) / 25) as i32 - raft_cells * 60;
                let bk = (x / 6, y / 6);
                if buckets.get(&bk).is_none_or(|cur| score < cur.0) {
                    buckets.insert(bk, (score, line));
                }
            }
        }
    }
    let mut cands: Vec<(i32, Vec<Cell>)> = buckets.into_values().collect();
    cands.sort_by_key(|x| x.0);
    let mut best: Option<(i32, Vec<Cell>, sim::dam_preview::DamPreview)> = None;
    for (base, line) in cands.into_iter().take(90) {
        let Some(pv) = sim::dam_preview::preview(s, &line, sim::dams::DEFAULT_TARGET) else { continue };
        if !pv.fills(0.90) || !pv.flooded_buildings.is_empty() || pv.flooded.len() < 55 || pv.flooded.len() > 1400 { continue; }
        if pv.flooded.iter().any(|fc| flooded.contains(fc)) { continue; }
        let max_d = pv.flooded.iter()
            .filter_map(|&(fx, fy)| s.height.get(fx, fy).map(|&g| pv.level - g))
            .fold(0.0f32, f32::max);
        if max_d < raft_landing::RAFT_DEPTH + 0.05 { continue; }
        let touches_dam = dams.iter().any(|&dm| pv.flooded.iter().any(|&fc| dist2(fc, dm) <= 10 * 10));
        let line_touches_flood = line.iter().any(|&(lx, ly)| {
            (-4i32..=4).any(|dy| (-4i32..=4).any(|dx| {
                let (ax, ay) = (lx as i32 + dx, ly as i32 + dy);
                ax >= 0 && ay >= 0 && flooded.contains(&(ax as usize, ay as usize))
            }))
        });
        let area_pen = if pv.flooded.len() > 450 { ((pv.flooded.len() - 450) / 3) as i32 } else { 0 };
        let score = base
            - if touches_dam || line_touches_flood { 220 } else { 0 }
            + area_pen;
        if best.as_ref().is_none_or(|b| score < b.0) {
            best = Some((score, line, pv));
        }
    }
    best.map(|b| b.1)
}

fn empty_lodges(s: &SimState) -> Vec<(BuildingId, PondId)> {
    s.buildings.buildings.iter()
        .filter(|b| b.is_home_ready() && !s.colony.beavers.iter().any(|bv| bv.lodge == Some(b.id)))
        .map(|b| (b.id, ponds::pond_of_building(s, b.id)))
        .collect()
}

fn pond_pop(s: &SimState, pid: PondId) -> usize {
    ponds::list(s).into_iter().find(|p| p.id == pid)
        .map_or_else(|| sim::jobs::headcount_pond(s, Some(pid)).total, |p| p.population)
}

fn building_sites_in_pond(s: &SimState, pid: PondId) -> usize {
    s.buildings.buildings.iter().filter(|b| {
        if ponds::pond_of_building(s, b.id) != pid { return false; }
        !s.finished(b) || b.gates().iter().any(|g| !g.built || g.lock == sim::gates::LockState::Pending)
    }).count()
}

fn sites_need_good(s: &SimState, pid: PondId, good: Good) -> bool {
    s.buildings.buildings.iter().any(|b| {
        if ponds::pond_of_building(s, b.id) != pid { return false; }
        if !b.is_complete() && s.work.place(b.id).and_then(|p| p.site.as_ref()).is_some_and(|st| st.missing(good) > 0.1) {
            return true;
        }
        b.dam.is_some() && !s.finished(b) && good == sim::dams::material()
    })
}

fn pond_center(s: &SimState, pid: PondId) -> Option<Cell> {
    ponds::pond_focus(s, pid).or_else(|| s.buildings.buildings.first().map(|b| b.pos))
}

fn needs_mending(s: &SimState, pid: PondId) -> bool {
    s.buildings.buildings.iter().any(|b| {
        ponds::pond_of_building(s, b.id) == pid && (
            sim::maintenance::needs_mending(s, b)
            || b.dam.as_deref().is_some_and(|d| {
                d.upkeep && (sim::dams::has_work_for(s, b.id, true)
                    || d.cells.iter().any(|c| sim::dams::built(s, c.cell) > 0.0 && sim::dams::integrity(s, c.cell) < 0.85))
            })
        )
    })
}

fn near_dam_end(s: &SimState, c: Cell) -> bool {
    s.buildings.buildings.iter().any(|b| {
        let Some(d) = b.dam.as_deref() else { return false };
        let line: Vec<Cell> = d.line().map(|dc| dc.cell).collect();
        let near_end = [line.first(), line.last()].into_iter().flatten().any(|&e| dist2(c, e) <= 5);
        let near_lock = d.gates.iter().any(|g| dist2(c, g.cell) <= 4);
        near_end && !near_lock
    })
}

fn cell_has_structure(s: &SimState, c: Cell) -> bool {
    s.buildings.buildings.iter().any(|b| b.dam.is_some() && b.dam.as_deref().is_some_and(|d| d.cells.iter().any(|dc| dc.cell == c))
        || (b.dam.is_none() && b.canal.is_none() && b.cells().any(|x| x == c)))
        || sim::locks::all(s).any(|l| sim::locks::lock_cells(s, &l).contains(&c) || sim::locks::wall_cells(s, &l).contains(&c))
        || near_dam_end(s, c)
        || s.resources.boulder_at(c)
        || s.work.supplies == Some(c)
}

fn canal_for_blocked(s: &SimState, rt: &raft_landing::PotentialRoute) -> Option<Vec<Cell>> {
    if rt.blocked.is_empty() { return None; }
    let blocked: HashSet<Cell> = rt.blocked.iter().copied().collect();
    let n = rt.cells.len();
    let mut i = 0;
    while i < n {
        if !blocked.contains(&rt.cells[i]) {
            i += 1;
            continue;
        }
        let is_dock = s.buildings.buildings.iter().any(|b| b.kind.docks_rafts() && b.cells().any(|x| x == rt.cells[i]));
        if is_dock {
            i += 1;
            continue;
        }
        let i0 = i;
        while i + 1 < n && (blocked.contains(&rt.cells[i + 1]) || (i + 2 < n && blocked.contains(&rt.cells[i + 2]))) {
            let next_dock = s.buildings.buildings.iter().any(|b| b.kind.docks_rafts() && b.cells().any(|x| x == rt.cells[i + 1]));
            if next_dock { break; }
            i += 1;
        }
        let i1 = i;
        i += 1;
        let a_min = i0.saturating_sub(1);
        let b_max = (i1 + 1).min(n - 1);
        for a in a_min..=i0 {
            let b_top = b_max.min(a + 24);
            for b in ((a + 1)..=b_top).rev() {
                let mut run = rt.cells[a..=b].to_vec();
                if run.iter().any(|&c| cell_has_structure(s, c)) { continue; }
                if !run.iter().any(|c| blocked.contains(c)) { continue; }
                if let Ok(p) = sim::canals::plan(s, &run) && sim::canals::check(&p).is_ok() {
                    return Some(run);
                }
                run.reverse();
                if let Ok(p) = sim::canals::plan(s, &run) && sim::canals::check(&p).is_ok() {
                    return Some(run);
                }
            }
        }
        for (ox, oy) in [(0i32, 1i32), (0, -1), (1, 0), (-1, 0), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let shifted: Option<Vec<Cell>> = rt.cells[a_min..=b_max.min(a_min + 20)].iter().map(|&(x, y)| {
                let (nx, ny) = (x as i32 + ox, y as i32 + oy);
                (nx >= 2 && ny >= 2 && (nx as usize) + 2 < s.world.size && (ny as usize) + 2 < s.world.size)
                    .then_some((nx as usize, ny as usize))
            }).collect();
            if let Some(mut run) = shifted && run.len() >= 2 && !run.iter().any(|&c| cell_has_structure(s, c)) {
                if let Ok(p) = sim::canals::plan(s, &run) && sim::canals::check(&p).is_ok() {
                    return Some(run);
                }
                run.reverse();
                if let Ok(p) = sim::canals::plan(s, &run) && sim::canals::check(&p).is_ok() {
                    return Some(run);
                }
            }
        }
    }
    None
}

fn find_river_scout_target(s: &SimState, lodges: &[Cell]) -> Option<Cell> {
    if lodges.is_empty() { return None; }
    let n = s.world.size;
    let mut best: Option<(usize, Cell)> = None;
    for y in (5..n - 5).step_by(3) {
        for x in (5..n - 5).step_by(3) {
            let c = (x, y);
            if !s.fog.explored(c) { continue; }
            if s.water.depth.get(x, y).copied().unwrap_or(0.0) < sim::buildings::WET_DEPTH { continue; }
            let near_fog = [(-3i32, 0), (3, 0), (0, -3), (0, 3)].into_iter().any(|(dx, dy)| {
                let (nx, ny) = ((x as i32 + dx) as usize, (y as i32 + dy) as usize);
                !s.fog.explored((nx, ny))
            });
            if !near_fog { continue; }
            let d2 = lodges.iter().map(|&l| dist2(c, l)).min().unwrap_or(usize::MAX);
            if d2 <= 90 * 90 && best.is_none_or(|b| d2 < b.0) {
                best = Some((d2, c));
            }
        }
    }
    best.map(|b| b.1)
}

struct PolicyMem {
    last_migrate: f64,
    last_scout: f64,
    last_clear: f64,
}

fn decide(s: &SimState, mem: &mut PolicyMem, out: &mut Vec<Command>) {
    let ponds_list = ponds::list(s);
    let active = ponds::active_ponds(s);
    let empty = empty_lodges(s);
    let frozen = s.water.sky.at(s.time_days).ground_frozen() || s.water.ice.as_slice().iter().any(|&v| v >= raft_landing::RAFT_ICE_M);

    let mut accepted_join = false;
    let total_pop = s.colony.population();
    if total_pop < 52 {
        for req in s.society.pending() {
            let opp_home = s.colony.beavers.iter().any(|b| {
                b.stage == Stage::Adult && b.mate.is_none() && b.sex != req.candidate.sex
                    && b.lodge.is_some_and(|lid| s.buildings.building(lid).is_some_and(|l| l.is_home_ready()))
            });
            if empty.is_empty() && !opp_home { continue; }
            let mut target_ponds: Vec<PondId> = empty.iter().map(|x| x.1).collect();
            target_ponds.sort_by_key(|&p| (pond_pop(s, p) >= TARGET_POP, pond_pop(s, p), p));
            let chosen = target_ponds.first().copied();
            out.push(Command::AnswerJoin { id: req.id, answer: Answer::Accept, pond: chosen });
            accepted_join = true;
        }
    }

    let mut used_beavers: BTreeSet<BeaverId> = BTreeSet::new();
    let mut used_lodges: BTreeSet<BuildingId> = BTreeSet::new();
    let mut sorted_empty = empty.clone();
    sorted_empty.sort_by_key(|&(_, pid)| (pond_pop(s, pid) >= TARGET_POP, pond_pop(s, pid), pid));
    let need_more_pop = total_pop < 60 || ponds_list.iter().any(|p| p.population < TARGET_POP);
    if !accepted_join && need_more_pop {
        let can_leave = |bv: &sim::colony::Beaver, dst: PondId| {
            bv.lodge.is_none_or(|l| {
                let sp = ponds::pond_of_building(s, l);
                sp == dst || sp == PondId::HOME || pond_pop(s, sp) >= TARGET_POP + 2
            })
        };
        let males: Vec<&sim::colony::Beaver> = s.colony.beavers.iter()
            .filter(|b| b.stage == Stage::Adult && b.sex == Sex::Male && b.mate.is_none())
            .collect();
        let females: Vec<&sim::colony::Beaver> = s.colony.beavers.iter()
            .filter(|b| b.stage == Stage::Adult && b.sex == Sex::Female && b.mate.is_none())
            .collect();

        for &(lodge_id, pid) in &sorted_empty {
            if used_lodges.contains(&lodge_id) || (ponds_list.len() >= 2 && pond_pop(s, pid) >= 14) { continue; }
            if total_pop >= 60 && pond_pop(s, pid) >= TARGET_POP { continue; }
            let pair = males.iter().copied()
                .filter(|m| !used_beavers.contains(&m.id) && can_leave(m, pid))
                .find_map(|m| {
                    females.iter().copied()
                        .find(|f| !used_beavers.contains(&f.id) && can_leave(f, pid) && !s.colony.close_kin(m.id, f.id))
                        .map(|f| (m.id, f.id))
                });
            if let Some((a, b)) = pair {
                used_beavers.insert(a);
                used_beavers.insert(b);
                used_lodges.insert(lodge_id);
                out.push(Command::PairBeavers { a, b, lodge: lodge_id });
            }
        }

        for l in s.buildings.buildings.iter().filter(|b| b.is_home_ready()) {
            if used_lodges.contains(&l.id) { continue; }
            let lpid = ponds::pond_of_building(s, l.id);
            if ponds_list.len() >= 2 && pond_pop(s, lpid) >= 14 { continue; }
            if total_pop >= 60 && pond_pop(s, lpid) >= TARGET_POP { continue; }
            let occ: Vec<&sim::colony::Beaver> = s.colony.beavers.iter()
                .filter(|bv| bv.lodge == Some(l.id) && bv.stage == Stage::Adult).collect();
            if occ.len() == 1 && occ[0].mate.is_none() && !used_beavers.contains(&occ[0].id) {
                let a = occ[0].id;
                let other = s.colony.beavers.iter()
                    .find(|bv| bv.stage == Stage::Adult && bv.sex != occ[0].sex && bv.mate.is_none()
                        && !used_beavers.contains(&bv.id) && can_leave(bv, lpid) && !s.colony.close_kin(a, bv.id))
                    .map(|bv| bv.id);
                if let Some(b) = other {
                    used_beavers.insert(a);
                    used_beavers.insert(b);
                    used_lodges.insert(l.id);
                    out.push(Command::PairBeavers { a, b, lodge: l.id });
                }
            }
        }
    }

    if !accepted_join && s.time_days - mem.last_migrate >= 8.0 {
        for &(lodge_id, dst_pond) in &sorted_empty {
            if used_lodges.contains(&lodge_id) || dst_pond == PondId::HOME || pond_pop(s, dst_pond) >= TARGET_POP { continue; }
            let dst_pop = pond_pop(s, dst_pond);
            let donor = s.colony.families.iter()
                .filter_map(|f| {
                    let src_lodge = s.colony.beavers.iter().find_map(|b| (b.family == f.id).then_some(b.lodge).flatten())?;
                    let src_pond = ponds::pond_of_building(s, src_lodge);
                    if src_pond == dst_pond { return None; }
                    let members: usize = s.colony.beavers.iter().filter(|b| b.family == f.id).count();
                    let src_pop = pond_pop(s, src_pond);
                    let src_fams: usize = s.colony.families.iter().filter(|of| {
                        s.colony.beavers.iter().any(|b| b.family == of.id && b.lodge.is_some_and(|l| ponds::pond_of_building(s, l) == src_pond))
                    }).count();
                    if members == 0 { return None; }
                    if src_pond != PondId::HOME {
                        if src_fams < 2 { return None; }
                        let min_keep = if dst_pop == 0 { 4 } else { TARGET_POP };
                        if src_pop < min_keep + members || src_pop < dst_pop + 2 * members {
                            return None;
                        }
                    }
                    let adults = s.colony.beavers.iter().filter(|b| b.family == f.id && b.stage == Stage::Adult).count();
                    if dst_pop == 0 && adults == 0 { return None; }
                    Some((src_pond != PondId::HOME, src_pop.saturating_sub(dst_pop), members, f.id))
                })
                .max_by_key(|x| (!x.0, x.1, x.2));
            if let Some((_, _, _, fid)) = donor {
                used_lodges.insert(lodge_id);
                mem.last_migrate = s.time_days;
                out.push(Command::MigrateFamily { family: fid, lodge: lodge_id });
                break;
            }
        }
    }

    for b in &s.buildings.buildings {
        if b.is_complete() && (b.kind.balances() || b.kind.balances_rafts()) && !s.work.balanced.contains(&b.id) {
            out.push(Command::SetBalance { building: b.id, on: true });
        }
    }

    let mut placed_any = false;
    let total_sites = s.buildings.buildings.iter().filter(|b| !b.is_complete()).count();
    let total_dams = s.buildings.buildings.iter().filter(|b| b.dam.is_some()).count();
    let unfilled_dams = s.buildings.buildings.iter()
        .filter(|b| b.dam.as_deref().is_some_and(|d| d.pond.as_ref().is_none_or(|p| p.flooded.len() < 30)))
        .count();
    let unfinished_dams = s.buildings.buildings.iter()
        .filter(|b| b.dam.is_some() && (b.dam.as_deref().is_some_and(|d| d.pond.as_ref().is_none_or(|p| p.flooded.len() < 12)) || sim::dams::has_work_for(s, b.id, false)))
        .count();
    let unfinished_canals = s.buildings.buildings.iter()
        .filter(|b| b.canal.is_some() && sim::canals::has_work_for(s, b.id, false))
        .count();

    let all_lodges: Vec<Cell> = s.buildings.buildings.iter().filter(|b| b.kind.is_home()).map(|b| b.pos).collect();
    let all_dams: Vec<Cell> = s.buildings.buildings.iter().filter(|b| b.dam.is_some()).map(|b| b.pos).collect();

    if all_lodges.is_empty() && total_sites == 0 {
        if let Some(camp) = s.work.supplies.or_else(|| s.colony.beavers.first().map(|b| (b.pos.0 as usize, b.pos.1 as usize))) {
            if let Some(c) = find_site(s, BuildingKind::home(), camp, 18, None, false) {
                out.push(Command::PlaceSite { kind: BuildingKind::home(), pos: c });
                placed_any = true;
            }
        }
    }

    let food_g = Good::food();
    let sticks_g = sim::dams::material();
    let mud_g = Good::all().find(|g| g.key() == "Mud");
    let cache_k = BuildingKind::of("FoodCache");
    let pile_k = BuildingKind::of("StickPile");
    let haul_k = BuildingKind::of("HaulMound");
    let raft_k = BuildingKind::of("RaftLanding");

    let has_first_stores = s.buildings.buildings.iter().any(|b| b.kind == cache_k && b.is_complete())
        && s.buildings.buildings.iter().any(|b| b.kind == pile_k && b.is_complete());
    if !placed_any && has_first_stores && unfilled_dams == 0 && ponds_list.len() < TARGET_PONDS && total_dams < TARGET_PONDS + 2 {
        let ready = total_dams == 0 || s.colony.population() >= (ponds_list.len() * 2 + 4).min(10);
        if ready {
            if let Some(line) = find_next_dam(s, &all_lodges, &all_dams) {
                out.push(Command::PlaceDam { cells: line });
                placed_any = true;
            } else if s.time_days - mem.last_scout >= 25.0
                && let Some(target) = find_river_scout_target(s, &all_lodges)
                && let Some(scout) = s.colony.beavers.iter()
                    .filter(|b| b.stage == Stage::Adult && !b.resting)
                    .filter_map(|b| {
                        let lp = b.lodge.and_then(|l| s.buildings.building(l)).map(|l| l.pos)?;
                        let d2 = dist2(lp, target);
                        (d2 <= 88 * 88).then_some((d2, b.id))
                    })
                    .min_by_key(|x| x.0)
                    .map(|x| x.1)
            {
                mem.last_scout = s.time_days;
                out.push(Command::Assign { who: vec![scout], to: Some(sim::agents::Assignment::Go(target)), queue: false });
            }
        }
    }

    let mut pond_targets: Vec<PondId> = ponds_list.iter().map(|p| p.id).collect();
    if pond_targets.is_empty() { pond_targets.push(PondId::HOME); }
    let any_under_pop = ponds_list.len() >= 2 && ponds_list.iter().any(|p| p.population < TARGET_POP);
    pond_targets.sort_by_key(|&pid| {
        let has_lodge = s.buildings.buildings.iter().any(|b| b.kind.is_home() && ponds::pond_of_building(s, b.id) == pid);
        let has_raft = s.buildings.buildings.iter().any(|b| b.kind == raft_k && ponds::pond_of_building(s, b.id) == pid);
        let pop = pond_pop(s, pid);
        (has_lodge, has_raft, pop >= TARGET_POP, pop, pid)
    });

    for &pid in &pond_targets {
        if placed_any || total_sites >= 8 { break; }
        let Some(ctr) = pond_center(s, pid) else { continue };
        let pop = pond_pop(s, pid);
        let in_pond = |k: BuildingKind| s.buildings.buildings.iter().filter(|b| b.kind == k && ponds::pond_of_building(s, b.id) == pid).count();
        let sites_here = s.buildings.buildings.iter().filter(|b| !b.is_complete() && ponds::pond_of_building(s, b.id) == pid).count();
        if sites_here >= 2 { continue; }
        let want_pond = (pid != PondId::HOME).then_some(pid);

        let empty_here = empty.iter().filter(|x| x.1 == pid).count();
        let lodges_here = in_pond(BuildingKind::home());
        let want_lodges = if pop < TARGET_POP {
            4
        } else if (any_under_pop && pop >= 12) || pop >= 14 {
            lodges_here
        } else {
            (pop / 4 + 1).min(4)
        };
        let caches_here = in_pond(cache_k);
        let piles_here = in_pond(pile_k);
        let hauls_here = in_pond(haul_k);
        let rafts_here = in_pond(raft_k);

        let want_kind = if lodges_here == 0 {
            Some((BuildingKind::home(), false))
        } else if caches_here == 0 {
            Some((cache_k, false))
        } else if piles_here == 0 {
            Some((pile_k, false))
        } else if pop < TARGET_POP && lodges_here < want_lodges && empty_here == 0 {
            Some((BuildingKind::home(), false))
        } else if hauls_here == 0 && s.unlocked(haul_k).is_ok() {
            Some((haul_k, false))
        } else if rafts_here == 0 && pid != PondId::HOME && s.unlocked(raft_k).is_ok() && !frozen {
            Some((raft_k, true))
        } else if caches_here < 3 && (pop >= 8 || ponds::pond_stock(s, pid, food_g).0 > 200.0) {
            Some((cache_k, false))
        } else if lodges_here < want_lodges && empty_here < 2 {
            Some((BuildingKind::home(), false))
        } else {
            None
        };
        if let Some((kind, deep)) = want_kind {
            if let Some(pos) = find_site(s, kind, ctr, 28, want_pond, deep) {
                out.push(Command::PlaceSite { kind, pos });
                placed_any = true;
            }
        }
    }

    let mut linked_pairs: HashSet<(PondId, PondId)> = HashSet::new();
    let mut linked_ponds: HashSet<PondId> = HashSet::new();
    for r in raft_landing::connected_routes(s) {
        if r.from_pond != r.to_pond {
            linked_pairs.insert((r.from_pond, r.to_pond));
            linked_pairs.insert((r.to_pond, r.from_pond));
            linked_ponds.insert(r.from_pond);
            linked_ponds.insert(r.to_pond);
        }
    }

    if !placed_any && sim::locks::unlocked(s) {
        let n = s.world.size as i32;
        for b in &s.buildings.buildings {
            let Some(d) = b.dam.as_deref() else { continue };
            if sim::dams::has_work_for(s, b.id, false) || !d.gates.is_empty() { continue; }
            let mut cands: Vec<(i32, Cell)> = d.line().map(|dc| {
                let (cx, cy) = (dc.cell.0 as i32, dc.cell.1 as i32);
                let mut side_score = 0i32;
                for dir in [-1i32, 1i32] {
                    let mut best_d = 0.0f32;
                    let mut deep_n = 0i32;
                    for step in 2..=4 {
                        let (nx, ny) = (cx + d.downstream.0 * dir * step, cy + d.downstream.1 * dir * step);
                        if nx >= 0 && ny >= 0 && nx < n && ny < n {
                            let c = (nx as usize, ny as usize);
                            let dep = s.water.depth.get(c.0, c.1).copied().unwrap_or(0.0);
                            best_d = best_d.max(dep);
                            if raft_landing::raft_water(s, c) { deep_n += 1; }
                        }
                    }
                    side_score -= deep_n * 80 + (best_d * 200.0) as i32;
                }
                let g = s.height.get(dc.cell.0, dc.cell.1).copied().unwrap_or(99.0);
                (side_score + (g * 50.0) as i32, dc.cell)
            }).collect();
            cands.sort_by_key(|x| x.0);
            for (_, cell) in cands {
                if sim::locks::check_order(s, b.id, cell).is_ok() {
                    out.push(Command::UpgradeLock { building: b.id, cell });
                    placed_any = true;
                    break;
                }
            }
            if placed_any { break; }
        }
    }

    if !placed_any && unfinished_dams == 0 {
        for b in &s.buildings.buildings {
            let Some(d) = b.dam.as_deref() else { continue };
            let pid = ponds::pond_of_building(s, b.id);
            let unlinked_with_dock = !frozen && !linked_ponds.contains(&pid)
                && s.buildings.buildings.iter().any(|x| x.is_complete() && x.kind.docks_rafts() && ponds::pond_of_building(s, x.id) == pid);
            let need_depth = d.pond.as_ref().is_some_and(|p| {
                p.max_depth < raft_landing::RAFT_DEPTH + 0.15
                    || (unlinked_with_dock && p.max_depth < 1.0)
            });
            if d.pond.as_ref().is_some_and(|p| matches!(p.spill, sim::dams::Spill::Around(_))) {
                if let Ok(plan) = sim::dams::plan_extend(s, b.id) {
                    let added = plan.added(d);
                    if !added.is_empty() && added.len() <= 6 {
                        out.push(Command::GrowDam { dam: b.id, growth: DamGrowth::Extend, cells: added });
                        placed_any = true;
                        break;
                    }
                }
            } else if need_depth {
                let other_flooded: HashSet<Cell> = s.buildings.buildings.iter()
                    .filter(|o| o.id != b.id)
                    .filter_map(|o| o.dam.as_deref()?.pond.as_ref())
                    .flat_map(|p| p.flooded.iter().copied())
                    .collect();
                let safe_plan = |plan: &sim::dams::Plan| {
                    let cells: Vec<Cell> = plan.cells.iter().map(|c| c.cell).collect();
                    let heights: Vec<f32> = plan.cells.iter().map(|c| c.target).collect();
                    sim::dam_preview::preview_heights(s, &cells, &heights)
                        .is_some_and(|pv| pv.flooded_buildings.is_empty() && pv.flooded.iter().all(|c| !other_flooded.contains(c)))
                };
                if let Ok(plan) = sim::dams::plan_raise(s, b.id, &[]) && safe_plan(&plan) {
                    out.push(Command::GrowDam { dam: b.id, growth: DamGrowth::Raise, cells: Vec::new() });
                    placed_any = true;
                    break;
                } else if let Ok(plan) = sim::dams::plan_widen(s, b.id) && safe_plan(&plan) {
                    out.push(Command::GrowDam { dam: b.id, growth: DamGrowth::Widen, cells: Vec::new() });
                    placed_any = true;
                    break;
                }
            }
        }
    }

    if !placed_any && unfinished_canals == 0 && !frozen {
        for b in &s.buildings.buildings {
            if b.canal.is_some() && !sim::canals::has_work_for(s, b.id, false) && sim::canals::plan_growth(s, b.id, CanalGrowth::Raftable, &[]).is_ok() {
                out.push(Command::GrowCanal { canal: b.id, growth: CanalGrowth::Raftable, cells: Vec::new() });
                placed_any = true;
                break;
            }
        }
    }

    let total_canals = s.buildings.buildings.iter().filter(|b| b.canal.is_some()).count();
    if !placed_any && unfinished_canals == 0 && !frozen && total_canals < 55 {
        let mut rts: Vec<raft_landing::PotentialRoute> = raft_landing::potential_routes(s).into_iter().filter(|rt| {
            let pa = ponds::pond_of_building(s, rt.from);
            let pb = ponds::pond_of_building(s, rt.to);
            pa != pb && !linked_pairs.contains(&(pa, pb))
        }).collect();
        rts.sort_by_key(|rt| {
            let pa = ponds::pond_of_building(s, rt.from);
            let pb = ponds::pond_of_building(s, rt.to);
            (linked_ponds.contains(&pa) && linked_ponds.contains(&pb), rt.locks > 0, rt.blocked.len())
        });
        let mut dug = false;
        if sim::locks::unlocked(s) {
            'lock_search: for rt in &rts {
                if rt.locks == 0 { continue; }
                for &bc in &rt.blocked {
                    for b in &s.buildings.buildings {
                        let Some(d) = b.dam.as_deref() else { continue };
                        if !d.gates.is_empty() || sim::dams::has_work_for(s, b.id, false) { continue; }
                        if !d.cells.iter().any(|dc| dc.cell == bc) { continue; }
                        let mut cands: Vec<(usize, Cell)> = d.line()
                            .map(|dc| (dist2(dc.cell, bc), dc.cell))
                            .filter(|&(d2, _)| d2 <= 9)
                            .collect();
                        cands.sort_by_key(|x| x.0);
                        for (_, cell) in cands {
                            if sim::locks::check_order(s, b.id, cell).is_ok() {
                                out.push(Command::UpgradeLock { building: b.id, cell });
                                dug = true;
                                break 'lock_search;
                            }
                        }
                    }
                }
            }
        }
        if !dug {
            for rt in &rts {
                if !rt.blocked.is_empty() && rt.blocked.len() <= 70 {
                    if let Some(run) = canal_for_blocked(s, rt) {
                        out.push(Command::PlaceCanal { cells: run });
                        dug = true;
                        break;
                    }
                }
            }
        }
        if !dug && s.time_days - mem.last_clear >= 60.0 {
            for rt in &rts {
                if rt.locks == 0 && rt.blocked.len() <= 10 {
                    let blocker = rt.blocked.iter().find_map(|&bc| {
                        s.buildings.buildings.iter().find(|b| {
                            !b.kind.is_home() && !b.kind.docks_rafts() && b.dam.is_none() && b.canal.is_none()
                                && b.cells().any(|x| x == bc)
                        }).map(|b| b.id)
                    });
                    if let Some(bid) = blocker {
                        mem.last_clear = s.time_days;
                        out.push(Command::CancelSite { building: bid });
                        break;
                    }
                }
            }
        }
    }

    let unfinished_empty_sites = s.buildings.buildings.iter().any(|b| {
        (!s.finished(b) || b.gates().iter().any(|g| !g.built || g.lock == sim::gates::LockState::Pending))
            && pond_pop(s, ponds::pond_of_building(s, b.id)) < 2
    });
    let unfinished_work_anywhere = unfinished_dams > 0 || unfinished_canals > 0 || unfinished_empty_sites;
    let ground_frozen = s.water.sky.at(s.time_days).ground_frozen();
    for (pidx, &pid) in active.iter().enumerate() {
        let hc = sim::jobs::headcount_pond(s, Some(pid));
        let workers = hc.working + hc.free;
        if workers == 0 { continue; }
        let mut avail_free = hc.free;

        let mut staffed_slots = 0usize;
        let raft_landings: Vec<&Building> = s.buildings.buildings.iter()
            .filter(|b| b.is_complete() && b.kind.docks_rafts() && ponds::pond_of_building(s, b.id) == pid)
            .collect();
        let haul_mounds: Vec<&Building> = s.buildings.buildings.iter()
            .filter(|b| b.is_complete() && b.kind.balances() && ponds::pond_of_building(s, b.id) == pid)
            .collect();

        for b in &raft_landings {
            let filled = s.work.place(b.id).map_or(0, |p| p.filled());
            let want = if workers >= 9 || (filled >= 2 && workers >= 7) {
                2
            } else if workers >= 5 || (filled >= 1 && workers >= 2) {
                1
            } else {
                0
            };
            if filled < want && avail_free > 0 && !sim::buildings::flooded(b, &s.water.depth) && sim::jobs::add_beaver_check(s, b.id).is_ok() {
                out.push(Command::StaffBuilding { building: b.id, delta: 1 });
                avail_free -= 1;
                staffed_slots += filled + 1;
            } else if filled > want {
                out.push(Command::StaffBuilding { building: b.id, delta: -1 });
                avail_free += 1;
                staffed_slots += filled - 1;
            } else {
                staffed_slots += filled;
            }
        }
        for b in &haul_mounds {
            let filled = s.work.place(b.id).map_or(0, |p| p.filled());
            let stores_here = s.buildings.buildings.iter()
                .filter(|x| x.is_complete() && sim::agents::is_store(x.kind) && ponds::pond_of_building(s, x.id) == pid)
                .count();
            let want = usize::from((workers >= 5 || (filled >= 1 && workers >= 2)) && (!raft_landings.is_empty() || stores_here >= 3));
            if filled < want && avail_free > 0 && !sim::buildings::flooded(b, &s.water.depth) && sim::jobs::add_beaver_check(s, b.id).is_ok() {
                out.push(Command::StaffBuilding { building: b.id, delta: 1 });
                avail_free -= 1;
                staffed_slots += filled + 1;
            } else if filled > want {
                out.push(Command::StaffBuilding { building: b.id, delta: -1 });
                avail_free += 1;
                staffed_slots += filled - 1;
            } else {
                staffed_slots += filled;
            }
        }

        let pool = workers.saturating_sub(staffed_slots);
        let (food_have, food_cap) = ponds::pond_stock(s, pid, food_g);
        let (sticks_have, sticks_cap) = ponds::pond_stock(s, pid, sticks_g);
        let (mud_have, _) = mud_g.map_or((0.0, 0.0), |m| ponds::pond_stock(s, pid, m));
        let sites = building_sites_in_pond(s, pid);
        let need_sticks = sites_need_good(s, pid, sticks_g) || unfinished_dams > 0;
        let need_mud = mud_g.is_some_and(|m| sites_need_good(s, pid, m));
        let mend = needs_mending(s, pid);

        let mut want: BTreeMap<Job, usize> = BTreeMap::new();
        let mut rem = pool;
        let alloc = |want: &mut BTreeMap<Job, usize>, rem: &mut usize, role: Job, n: usize| {
            let take = n.min(*rem);
            if take > 0 {
                *want.entry(role).or_default() += take;
                *rem -= take;
            }
        };

        let food_urgent = food_have < 16.0 * hc.total.max(1) as f32;
        alloc(&mut want, &mut rem, Job::of("Forager"), if food_urgent && pool >= 4 { 3 } else if food_urgent && pool >= 2 { 2 } else { 1 });
        if need_sticks || sticks_have < 40.0 {
            alloc(&mut want, &mut rem, Job::of("Feller"), 1);
        }
        if !ground_frozen && (need_mud || mud_have < 20.0) {
            alloc(&mut want, &mut rem, Job::of("MudDigger"), 1);
        }
        if sites > 0 || unfinished_work_anywhere {
            alloc(&mut want, &mut rem, Job::of("Builder"), 1);
        }
        if mend {
            alloc(&mut want, &mut rem, Job::of("Mender"), 1);
        }
        let extra_food = if food_cap > 0.0 && food_have > food_cap * 0.90 && food_have > 20.0 * hc.total as f32 {
            0
        } else {
            ((hc.total + 3) / 4).saturating_sub(want.get(&Job::of("Forager")).copied().unwrap_or(0))
        };
        if extra_food > 0 { alloc(&mut want, &mut rem, Job::of("Forager"), extra_food); }
        if sites >= 2 || unfinished_work_anywhere { alloc(&mut want, &mut rem, Job::of("Builder"), if pool >= 7 { 2 } else { 1 }); }
        if sticks_have < 160.0 || unfinished_dams > 0 || (sticks_cap > 0.0 && sticks_have < sticks_cap * 0.7) { alloc(&mut want, &mut rem, Job::of("Feller"), 1); }
        if !ground_frozen && mud_have < 60.0 { alloc(&mut want, &mut rem, Job::of("MudDigger"), 1); }
        if rem > 0 {
            if pidx % 2 == 0 {
                let f = (rem * 2 + 2) / 3;
                alloc(&mut want, &mut rem, Job::of("Forager"), f);
                let rest = rem;
                alloc(&mut want, &mut rem, Job::of("Feller"), rest);
            } else {
                let w = (rem * 2 + 2) / 3;
                alloc(&mut want, &mut rem, Job::of("Feller"), w);
                let rest = rem;
                alloc(&mut want, &mut rem, Job::of("Forager"), rest);
            }
        }

        let board = sim::jobs::jobs_board_pond(s, Some(pid));
        for row in &board {
            if !is_field_role(row.role) { continue; }
            let tgt = want.get(&row.role).copied().unwrap_or(0);
            if row.filled > tgt {
                out.push(Command::AdjustRole { pond: pid, role: row.role, delta: -1 });
                avail_free += 1;
            }
        }
        for row in &board {
            if !is_field_role(row.role) { continue; }
            let tgt = want.get(&row.role).copied().unwrap_or(0);
            if row.filled < tgt && avail_free > 0 && sim::jobs::role_add_check_pond(s, Some(pid), row.role).is_ok() {
                out.push(Command::AdjustRole { pond: pid, role: row.role, delta: 1 });
                avail_free -= 1;
            }
        }
    }
}

fn inspect_save(path: &str) {
    let (_, mut s) = sim::save::load(std::path::Path::new(path)).expect("load save");
    raft_landing::step(&mut s);
    let ponds_list = ponds::list(&s);
    let ice_any = s.water.ice.as_slice().iter().any(|&v| v >= raft_landing::RAFT_ICE_M);
    let date = sim::calendar::Date::at(s.time_days);
    println!("day={:.1} (Y{} {} D{}) pop={} ponds={} dams={} raft_trips={} flows={} ice_any={}",
        s.time_days, date.year, date.season.name(), date.day, s.colony.population(), ponds_list.len(),
        s.buildings.buildings.iter().filter(|b| b.dam.is_some()).count(),
        s.run.raft_trips, s.fleet.flows.len(), ice_any);
    for b in &s.buildings.buildings {
        if let Some(d) = b.dam.as_deref() {
            let area = d.pond.as_ref().map_or(0, |p| p.flooded.len());
            let md = d.pond.as_ref().map_or(0.0, |p| p.max_depth);
            let locks: Vec<String> = d.gates.iter().map(|g| format!("{:?}:built={}:lock={:?}", g.cell, g.built, g.lock)).collect();
            println!("  dam #{} pos={:?} fin={} area={} max_d={:.2} locks=[{}]", b.id.0, b.pos, s.finished(b), area, md, locks.join(","));
        }
        if let Some(c) = b.canal.as_deref() {
            println!("  canal #{} cells={} fin={} raftable_ok={}", b.id.0, c.cells.len(), s.finished(b),
                sim::canals::plan_growth(&s, b.id, CanalGrowth::Raftable, &[]).is_ok());
        }
    }
    let landings: Vec<&Building> = s.buildings.buildings.iter().filter(|b| b.kind.docks_rafts()).collect();
    for b in &landings {
        let docks = raft_landing::docks(&s, b);
        let filled = s.work.place(b.id).map_or(0, |pl| pl.filled());
        let food = s.buildings.stores.stock_of(b.id, Good::food());
        let sticks = s.buildings.stores.stock_of(b.id, sim::dams::material());
        println!("  landing #{} pond={} pos={:?} comp={} docks={} staff={} bal={} food={:.0} sticks={:.0}",
            b.id.0, ponds::pond_label(&s, ponds::pond_of_building(&s, b.id)), b.pos, b.is_complete(),
            docks.len(), filled, s.work.balanced.contains(&b.id), food, sticks);
    }
    for p in &ponds_list {
        let food = ponds::pond_stock(&s, p.id, Good::food());
        let sticks = ponds::pond_stock(&s, p.id, sim::dams::material());
        let my_landings: Vec<&Building> = landings.iter().copied().filter(|b| b.is_complete() && ponds::pond_of_building(&s, b.id) == p.id).collect();
        let rafters: usize = my_landings.iter().map(|b| s.work.place(b.id).map_or(0, |pl| pl.filled())).sum();
        let mut linked = BTreeSet::new();
        for a in &my_landings {
            for b in &landings {
                if b.is_complete() && b.id != a.id && raft_landing::joined(&s, a.id, b.id) {
                    let op = ponds::pond_of_building(&s, b.id);
                    if op != p.id { linked.insert(op); }
                }
            }
        }
        let auto = ponds::auto_assign(&s, p.id);
        println!("  pond {:<18} id={} pop={:>2}/{:<2.0} area={:<4} food={:>4.0}/{:<4.0} sticks={:>4.0}/{:<4.0} landings={} rafters={} linked={} auto={}",
            p.name, p.id.0, p.population, p.capacity, p.water_cells, food.0, food.1, sticks.0, sticks.1, my_landings.len(), rafters, linked.len(), auto);
    }
    if ice_any {
        s.water.ice.as_mut_slice().fill(0.0);
        raft_landing::step(&mut s);
        let conn = raft_landing::connected_routes(&s);
        println!("  ice-free connected_routes={}", conn.len());
        for r in &conn {
            println!("    ice-free route {} -> {} len={}", ponds::pond_label(&s, r.from_pond), ponds::pond_label(&s, r.to_pond), r.cells.len());
        }
    }
    for f in raft_landing::flow_edges(&s).iter().take(12) {
        println!("  flow {} -> {} good={} amt={:.1} trips={} active={}",
            ponds::pond_label(&s, f.from_pond), ponds::pond_label(&s, f.to_pond), f.good.name(), f.amount, f.trips, f.active);
    }
    for rt in raft_landing::potential_routes(&s).iter().take(6) {
        let c = canal_for_blocked(&s, rt);
        println!("  blocked {} <-> {} shallow={} land={} locks={} total_blocked={} canal_ok={} cells={:?}",
            ponds::pond_label(&s, ponds::pond_of_building(&s, rt.from)),
            ponds::pond_label(&s, ponds::pond_of_building(&s, rt.to)),
            rt.shallow, rt.land, rt.locks, rt.blocked.len(), c.is_some(), &rt.blocked[..rt.blocked.len().min(10)]);
        for &bc in rt.blocked.iter().take(6) {
            let d = s.water.depth.get(bc.0, bc.1).copied().unwrap_or(0.0);
            let h = s.height.get(bc.0, bc.1).copied().unwrap_or(0.0);
            let st = cell_has_structure(&s, bc);
            let bld: Vec<String> = s.buildings.buildings.iter().filter(|b| b.cells().any(|x| x == bc)).map(|b| format!("{:?}#{}", b.kind.key(), b.id.0)).collect();
            println!("      cell {:?} d={:.2} h={:.2} struct={} blds={:?} boulder={}", bc, d, h, st, bld, s.resources.boulder_at(bc));
        }
    }
    let mut ranked: Vec<(u32, u32, i64, usize)> = s.colony.beavers.iter().enumerate().map(|(i, b)| {
        let ep_sum: u32 = b.epithets.iter().map(|e| u32::from(e.tier())).sum();
        let ep_max: u32 = b.epithets.iter().map(|e| u32::from(e.tier())).max().unwrap_or(0);
        let work = s.deeds.get(b.id).map_or(0, |r| {
            let g: f32 = Good::all().map(|k| r.gathered[k] + r.rafted[k] * 2.0).sum();
            (g + r.hauled + r.dam_loads as f32 * 5.0 + r.canal_cells as f32 * 4.0 + r.days_leading).round() as i64
        });
        (ep_max, ep_sum, work, i)
    }).collect();
    ranked.sort_by(|a, b| b.cmp(a));
    for (ep_max, ep_sum, work, idx) in ranked.into_iter().take(5) {
        let bv = &s.colony.beavers[idx];
        let pname = bv.lodge.map_or("?".to_string(), |l| ponds::pond_label(&s, ponds::pond_of_building(&s, l)));
        let eps: Vec<String> = bv.epithets.iter().map(|e| format!("{:?}", e)).collect();
        println!("  top #{} {} pond={} age={:.1}y job={:?} score=({},{},{}) epithets=[{}]",
            bv.id.0, bv.name, pname, bv.age_years(), sim::jobs::role_of(&s, bv.id), ep_max, ep_sum, work, eps.join(","));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--inspect") && let Some(p) = args.get(2) {
        inspect_save(p);
        return;
    }
    let mut pol = runner::Policy::new();
    let mut mem = PolicyMem { last_migrate: -100.0, last_scout: -100.0, last_clear: -100.0 };
    let mut last_day = -10.0f64;
    let mut last_note = -100.0f64;
    let mut cmds = Vec::new();
    while let Some(s) = pol.next_state() {
        if s.time_days - last_day < 2.0 {
            std::thread::sleep(Duration::from_millis(25));
            continue;
        }
        last_day = s.time_days;
        if s.time_days - last_note >= 100.0 {
            last_note = s.time_days;
            let pl = ponds::list(&s);
            let conn = raft_landing::connected_routes(&s);
            let mut linked_ponds = BTreeSet::new();
            for r in &conn { linked_ponds.insert(r.from_pond); linked_ponds.insert(r.to_pond); }
            let pops: Vec<String> = pl.iter().map(|p| format!("{}:{}", p.name, p.population)).collect();
            let pot: Vec<String> = raft_landing::potential_routes(&s).into_iter().take(4)
                .map(|r| format!("s{}l{}k{}", r.shallow, r.land, r.locks)).collect();
            eprintln!("policy day={:.0} pop={} ponds={}({}) dams={} landings={} linked_ponds={} trips={} flows={} blk=[{}]",
                s.time_days, s.colony.population(), pl.len(), pops.join(","),
                s.buildings.buildings.iter().filter(|b| b.dam.is_some()).count(),
                s.buildings.buildings.iter().filter(|b| b.is_complete() && b.kind.docks_rafts()).count(),
                linked_ponds.len(), s.run.raft_trips, s.fleet.flows.len(), pot.join(","));
        }
        cmds.clear();
        decide(&s, &mut mem, &mut cmds);
        for c in &cmds {
            if pol.send(c).is_err() { return; }
        }
    }
}
