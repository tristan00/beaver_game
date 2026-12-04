use super::scene::Pose;
use crate::flow::height_at_world;
use bevy::prelude::*;
use sim::agents::{Agent, Task, MOVE_COST_PER_DAY};
use sim::buildings::Good;
use sim::nav::{Gait, Surface, CLIMB_COST, SWIM_COST, WALK_COST};

use sim::SimState;

pub const WORLD_SCALE: f32 = 0.5;
pub const DAM_TOP: f32 = 0.8;

pub fn cell_xz(sim: &SimState, c: (f32, f32)) -> Vec2 {
    crate::flow::cell_xz(&sim.height, c)
}

pub fn on_water(sim: &SimState, cell: (usize, usize)) -> bool {
    matches!(sim.nav.surface_at(cell), Some(Surface::Water | Surface::Canal | Surface::LodgeEntrance | Surface::Lock))
        || sim.water.ice.get(cell.0, cell.1).is_some_and(|&t| t >= sim::tuning::water::ICE_WALK_M)
}

pub(super) fn land_lift(sim: &SimState, cx: i32, cy: i32) -> f32 {
    if cx >= 0 && cy >= 0
        && sim.water.ice.get(cx as usize, cy as usize).is_some_and(|&t| t >= sim::tuning::water::ICE_WALK_M)
    {
        return sim.water.depth.get(cx as usize, cy as usize).copied().unwrap_or(0.0).max(0.0) + 0.02;
    }
    -crate::terrain_render::channel_cut(sim, cx, cy)
}

fn lift_in(sim: &SimState, cell: (usize, usize)) -> f32 {
    match sim.nav.surface_at(cell) {
        Some(Surface::Dam) => sim.water.dam_height.get(cell.0, cell.1).copied().filter(|h| *h > 0.0).unwrap_or(DAM_TOP),
        Some(Surface::Water | Surface::Canal | Surface::LodgeEntrance) => sim.water.depth.get(cell.0, cell.1).copied().unwrap_or(0.0).max(0.0),
        Some(Surface::Lock) => {
            let depth = sim.water.depth.get(cell.0, cell.1).copied().unwrap_or(0.0).max(0.0);
            let gate = sim.water.dam_height.get(cell.0, cell.1).copied().unwrap_or(0.0).max(0.0) * 0.5;
            depth.max(gate)
        }
        _ => land_lift(sim, cell.0 as i32, cell.1 as i32),
    }
}

pub fn stand_y(sim: &SimState, cell: (usize, usize)) -> f32 {
    let p = cell_xz(sim, (cell.0 as f32 + 0.5, cell.1 as f32 + 0.5));
    height_at_world(&sim.height, p.x, p.y) + lift_in(sim, cell)
}

pub(super) fn stand_y_in(sim: &SimState, locks: &super::raft_landing::ActiveLocks, cell: (usize, usize)) -> f32 {
    if sim.nav.surface_at(cell) == Some(Surface::Lock) {
        if let Some(level) = locks.chamber_level_at(cell) {
            return level;
        }
    }
    stand_y(sim, cell)
}

pub fn gait_cost(g: Gait) -> f32 {
    match g {
        Gait::Walk => WALK_COST,
        Gait::Swim => SWIM_COST,
        Gait::Climb => CLIMB_COST,
    }
}

pub fn is_moving(ag: &Agent) -> bool {
    !ag.trail.is_empty() || ag.path.as_ref().is_some_and(|p| !p.steps.is_empty())
}

pub fn agent_world_pos(sim: &SimState, ag: &Agent, pending_days: f32) -> Vec3 {
    let base = agent_cells_pos(sim, None, ag, pending_days);
    super::raft_landing::lock_pose(sim, ag, pending_days, base).map_or(base, |p| p.0)
}

pub(super) fn agent_world_pos_in(sim: &SimState, locks: &super::raft_landing::ActiveLocks, ag: &Agent, pending_days: f32) -> Vec3 {
    let base = agent_cells_pos(sim, Some(locks), ag, pending_days);
    super::raft_landing::lock_pose_live(sim, locks, ag, pending_days, base).map_or(base, |p| p.0)
}

fn agent_cells_pos(sim: &SimState, locks: Option<&super::raft_landing::ActiveLocks>, ag: &Agent, pending_days: f32) -> Vec3 {
    let here = (ag.cell.0 as f32 + 0.5, ag.cell.1 as f32 + 0.5);
    let (mut frac, mut next) = (0.0, ag.cell);
    if let Some(&(n, _)) = ag.path.as_ref().and_then(|p| p.steps.first()) {
        frac = step_progress(sim, ag, n, pending_days);
        next = n;
    }
    let to = (next.0 as f32 + 0.5, next.1 as f32 + 0.5);
    let xz = cell_xz(sim, (here.0 + (to.0 - here.0) * frac, here.1 + (to.1 - here.1) * frac));
    let y = if on_water(sim, ag.cell) || on_water(sim, next) {
        let (y0, y1) = match locks {
            Some(l) => (stand_y_in(sim, l, ag.cell), stand_y_in(sim, l, next)),
            None => (stand_y(sim, ag.cell), stand_y(sim, next)),
        };
        y0 + (y1 - y0) * frac
    } else {
        let (l0, l1) = (lift_in(sim, ag.cell), lift_in(sim, next));
        height_at_world(&sim.height, xz.x, xz.y) + l0 + (l1 - l0) * frac
    };
    Vec3::new(xz.x, y, xz.y)
}

pub fn moving_gait(ag: &Agent) -> Gait {
    [Gait::Climb, Gait::Swim].into_iter().find(|g| ag.trail.iter().any(|t| t.1 == *g)).unwrap_or(ag.gait)
}

pub fn pose_of(sim: &SimState, ag: &Agent, moving: bool) -> Pose {
    if is_pushing_raft(ag) {
        return Pose::Push;
    }
    if moving {
        return match moving_gait(ag) {
            Gait::Swim => Pose::Swim,
            Gait::Climb => Pose::Climb,
            Gait::Walk if sim.agents.fleeing.contains(&ag.id) => Pose::Run,
            Gait::Walk if ag.load.is_some() => Pose::Carry,
            Gait::Walk => Pose::Walk,
        };
    }
    use sim::agents::WorkKind;
    let in_water = matches!(sim.nav.surface_at(ag.cell), Some(Surface::Water | Surface::Canal | Surface::Lock));
    match &ag.task {
        Task::Collect { target: sim::agents::CollectTarget::Resource(target), .. } => match sim.resources.get(*target).map(|r| r.kind) {
            Some(k) if k.is_felled() => Pose::Buck,
            Some(k) if k.row().pose == "Gnaw" => Pose::Gnaw,
            Some(k) if k.row().pose == "Dig" => Pose::Dig,
            Some(k) if k.row().pose == "Forage" => Pose::Forage,
            _ => Pose::Work,
        },
        Task::Collect { target: sim::agents::CollectTarget::Strata(..), .. } => Pose::Dig,
        Task::Work { kind: WorkKind::Build | WorkKind::Dam | WorkKind::Gate, .. } => Pose::Work,
        Task::Work { kind: WorkKind::Mend, .. } => Pose::Mend,
        Task::Work { kind: WorkKind::Dig, .. } => Pose::Dig,
        Task::Watch { .. } => Pose::Watch,
        Task::Farm { job, .. } => match job {
            sim::agents::FarmJob::Deposit { .. }
            | sim::agents::FarmJob::Plant { from: Some(_), .. } => Pose::Handle,
            sim::agents::FarmJob::Plant { from: None, .. } => Pose::Dig,
            sim::agents::FarmJob::Gather { .. } | sim::agents::FarmJob::Tend { .. } => Pose::Forage,
        },
        _ if in_water => Pose::Swim,
        Task::Move { .. } | Task::Raft { leg: 2 | 4, .. } => Pose::Handle,
        Task::Raft { .. } => Pose::Swim,
        Task::Rest => Pose::Rest,
        Task::Idle => Pose::Idle,
    }
}

pub(super) fn step_progress(sim: &SimState, ag: &Agent, next: (usize, usize), pending_days: f32) -> f32 {
    let pace = sim::agents::travel_pace(&sim.nav, ag);
    let gait = ag.path.as_ref().and_then(|p| p.steps.first()).filter(|s| s.0 == next).map_or(ag.gait, |s| s.1);
    let cost = sim.nav.move_cost(ag.cell, next, pace).unwrap_or_else(|| gait_cost(gait) * sim::nav::step_length(ag.cell, next)).max(1e-3);
    ((ag.step_frac + pending_days.max(0.0) * MOVE_COST_PER_DAY * pace) / cost).clamp(0.0, 1.0)
}

pub fn is_wet(sim: &SimState, ag: &Agent) -> bool {
    let wet = |c| matches!(sim.nav.surface_at(c), Some(Surface::Water | Surface::Canal | Surface::Lock));
    if wet(ag.cell) {
        return true;
    }
    match ag.path.as_ref().and_then(|p| p.steps.first()) {
        Some(&(n, _)) => step_progress(sim, ag, n, 0.0) >= 0.5 && wet(n),
        None => false,
    }
}

pub(super) fn is_pushing_raft(ag: &Agent) -> bool {
    matches!(ag.task, Task::Raft { leg: 1 | 3 | 5, .. })
}

pub fn load_of(ag: &Agent) -> Option<(Good, f32)> {
    if matches!(ag.task, Task::Raft { .. }) { None } else { ag.load.map(|l| (l.good, l.amount)) }
}

pub fn work_target(sim: &SimState, ag: &Agent) -> Option<(Vec2, f32)> {
    let at_cell = |c: (usize, usize)| cell_xz(sim, (c.0 as f32 + 0.5, c.1 as f32 + 0.5));
    let building = |id| sim.buildings.building(id).map(|b| {
        let (w, h) = b.kind.spec().footprint;
        let center = cell_xz(sim, (b.pos.0 as f32 + w as f32 * 0.5, b.pos.1 as f32 + h as f32 * 0.5));
        (center, (w.min(h) as f32 * 0.45 + 0.42).min(1.6))
    });
    match &ag.task {
        Task::Collect { target: sim::agents::CollectTarget::Resource(target), .. } => {
            sim.resources.get(*target).map(|r| {
                let mut c = (r.cell.0 as f32 + 0.5, r.cell.1 as f32 + 0.5);
                if r.kind.is_felled() && r.has_yield() {
                    let yaw = super::sim_sync::tree_yaw(r.cell);
                    c.0 += yaw.cos() * 0.45;
                    c.1 -= yaw.sin() * 0.45;
                }
                let standoff = if r.kind.is_tree() { 0.58 } else if r.kind.is_felled() { 0.50 } else { 0.42 };
                (cell_xz(sim, c), standoff)
            })
        }
        Task::Collect { target: sim::agents::CollectTarget::Strata(cell, _), .. } => Some((at_cell(*cell), 0.46)),
        Task::Work { cell: Some(c), .. } => Some((at_cell(*c), 0.52)),
        Task::Work { site, .. } => building(*site),
        Task::Farm { seedbed, job, .. } => match job {
            sim::agents::FarmJob::Plant { cell, from: None, .. } | sim::agents::FarmJob::Tend { cell, .. } => Some((at_cell(*cell), 0.44)),
            sim::agents::FarmJob::Gather { target, .. } => sim.resources.get(*target).map(|r| (at_cell(r.cell), 0.42)),
            sim::agents::FarmJob::Deposit { .. } => building(*seedbed),
            sim::agents::FarmJob::Plant { from: Some(sb), .. } => building(*sb),
        },
        _ => None,
    }
}

pub fn facing_of(sim: &SimState, ag: &Agent) -> Option<f32> {
    let here = (ag.cell.0 as f32 + 0.5, ag.cell.1 as f32 + 0.5);
    let toward = |c: (f32, f32)| {
        let d = (c.0 - here.0, c.1 - here.1);
        (d.0.abs() + d.1.abs() > 1e-3).then(|| d.0.atan2(d.1))
    };
    if let Some(&(n, _)) = ag.path.as_ref().and_then(|p| p.steps.first()) {
        return toward((n.0 as f32 + 0.5, n.1 as f32 + 0.5));
    }
    let building = |id| sim.buildings.building(id).and_then(|b| {
        let (w, h) = b.kind.spec().footprint;
        toward((b.pos.0 as f32 + w as f32 / 2.0, b.pos.1 as f32 + h as f32 / 2.0))
    });
    match &ag.task {
        Task::Collect { target: sim::agents::CollectTarget::Resource(target), .. } => {
            sim.resources.get(*target).and_then(|r| {
                let (mut x, mut z) = (r.cell.0 as f32 + 0.5, r.cell.1 as f32 + 0.5);
                if r.kind.is_felled() && r.has_yield() {
                    let yaw = super::sim_sync::tree_yaw(r.cell);
                    x += yaw.cos() * 0.45;
                    z -= yaw.sin() * 0.45;
                }
                toward((x, z))
            })
        }
        Task::Collect { target: sim::agents::CollectTarget::Strata(cell, _), .. } => toward((cell.0 as f32 + 0.5, cell.1 as f32 + 0.5)),
        Task::Work { cell: Some(c), .. } => toward((c.0 as f32 + 0.5, c.1 as f32 + 0.5)),
        Task::Work { site, .. } => building(*site),
        Task::Farm { seedbed, job, .. } => match job {
            sim::agents::FarmJob::Plant { cell, from: None, .. } | sim::agents::FarmJob::Tend { cell, .. } => toward((cell.0 as f32 + 0.5, cell.1 as f32 + 0.5)),
            sim::agents::FarmJob::Gather { target, .. } => sim.resources.get(*target).and_then(|r| toward((r.cell.0 as f32 + 0.5, r.cell.1 as f32 + 0.5))),
            sim::agents::FarmJob::Deposit { .. } => building(*seedbed),
            sim::agents::FarmJob::Plant { from: Some(sb), .. } => building(*sb),
        },
        _ => None,
    }
}
