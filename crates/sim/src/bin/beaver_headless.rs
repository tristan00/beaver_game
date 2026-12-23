use serde::Deserialize;
use serde_json::{Value, json};
use sim::{Command, SimState, buildings::{BuildingKind, Good}, water::Cell};
use std::{io::{self, BufRead, Write}, path::PathBuf, time::{Duration, Instant}};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Maps,
    New { map: String },
    Load { path: PathBuf },
    Save { path: PathBuf },
    Status,
    Inspect,
    Observe,
    Ecology,
    Transport,
    FieldSites { seedbed: sim::buildings::BuildingId, species: sim::fields::Species, near: Cell, radius: usize },
    Environment { #[serde(default)] points: Vec<Cell> },
    Profile { steps: u32, #[serde(default = "default_budget")] budget_ms: u64 },
    PlanArea { kind: BuildingKind, area: sim::work::Area },
    PlanCanal { cells: Vec<Cell> },
    Area { min: Cell, max: Cell },
    Sites { kind: BuildingKind, near: Cell, radius: usize },
    Command { command: Command },
    Step { steps: u32, #[serde(default = "default_budget")] budget_ms: u64,
        #[serde(default)] sample_every: u32, #[serde(default = "default_stop")] stop_on_collapse: bool },
    Validate,
}

fn default_budget() -> u64 { 1000 }
fn default_stop() -> bool { true }

#[derive(Default)]
struct Session { world: Option<SimState>, map: String }

fn stock(s: &SimState) -> Value {
    json!(Good::all().map(|good| {
        let t = sim::stock::totals(s, None, good);
        json!({"good": good, "usable": t.usable, "inaccessible": t.inaccessible,
            "in_transit": t.in_transit, "capacity": t.capacity})
    }).collect::<Vec<_>>())
}

fn status(s: &SimState) -> Value {
    json!({"day": s.time_days, "steps": s.steps, "size": s.world.size,
        "population": s.colony.population(), "collapsed": s.colony.is_collapsed(),
        "stats": s.colony.stats, "buildings": s.buildings.buildings.len(),
        "resources": s.resources.items().len(), "stock": stock(s)})
}

fn validate(s: &SimState) -> Vec<String> {
    let mut errors = Vec::new();
    if !s.time_days.is_finite() { errors.push("nonfinite simulation time".into()); }
    for y in 0..s.world.size {
        for x in 0..s.world.size {
            if s.water.depth.get(x, y).is_none_or(|v| !v.is_finite() || *v < -0.0001)
                || s.height.get(x, y).is_none_or(|v| !v.is_finite()) {
                errors.push(format!("invalid terrain or water at {x},{y}"));
                if errors.len() >= 20 { return errors; }
            }
        }
    }
    for b in &s.colony.beavers {
        if ![b.health, b.mood, b.needs.food, b.needs.rest, b.needs.warmth, b.needs.safety, b.needs.social]
            .into_iter().all(|v| v.is_finite() && (-0.0001..=1.0001).contains(&v)) {
            errors.push(format!("invalid needs or health for beaver {}", b.id.0));
        }
        match s.agents.get(b.id) {
            Some(a) if a.cell.0 < s.world.size && a.cell.1 < s.world.size => {},
            _ => errors.push(format!("missing or out of bounds agent {}", b.id.0)),
        }
    }
    for b in &s.buildings.buildings {
        for good in Good::all() {
            let amount = s.buildings.stores.stock_of(b.id, good);
            if !amount.is_finite() || amount < -0.0001 {
                errors.push(format!("invalid {} in building {}", good.key(), b.id.0));
            }
        }
    }
    errors
}

impl Session {
    fn execute(&mut self, request: Request) -> Result<Value, String> {
        match request {
            Request::Maps => return Ok(json!(sim::maps::all())),
            Request::New { map } => {
                let s = sim::starts::new_game_on_map(&map)?;
                self.world = Some(s);
                self.map = map;
                return Ok(status(self.world.as_ref().unwrap()));
            }
            Request::Load { path } => {
                let (header, s) = sim::save::load(&path)?;
                self.world = Some(s);
                self.map = header.map;
                return Ok(status(self.world.as_ref().unwrap()));
            }
            _ => {}
        }
        let s = self.world.as_mut().ok_or("start or load a world first")?;
        match request {
            Request::Status => Ok(status(s)),
            Request::Save { path } => sim::save::save(s, &self.map, &path).map(|h| json!(h)),
            Request::Command { command } => {
                s.apply(command).map_err(|e| e.to_string())?;
                Ok(status(s))
            }
            Request::Step { steps, budget_ms, sample_every, stop_on_collapse } => {
                if steps > 1_000_000 || !(1..=4000).contains(&budget_ms) {
                    return Err("steps must be <= 1000000 and budget_ms must be 1..4000".into());
                }
                let started = Instant::now();
                let start_day = s.time_days;
                let mut observations = Vec::new();
                let mut completed = 0;
                while completed < steps && (!stop_on_collapse || !s.colony.is_collapsed())
                    && started.elapsed() < Duration::from_millis(budget_ms) {
                    sim::step(s, sim::STEP_DAYS).map_err(|e| e.to_string())?;
                    completed += 1;
                    if sample_every > 0 && s.steps % sample_every as u64 == 0 {
                        observations.push(sim::inspection::observation(s));
                    }
                }
                Ok(json!({"completed": completed, "remaining": steps - completed,
                    "elapsed_ms": started.elapsed().as_secs_f64() * 1000.0, "state": status(s),
                    "observations": observations,
                    "events": s.colony.events.iter().filter(|e| e.day > start_day).collect::<Vec<_>>()}))
            }
            Request::Observe => Ok(sim::inspection::observation(s)),
            Request::Ecology => Ok(sim::inspection::ecology(s)),
            Request::Transport => Ok(sim::inspection::transport(s)),
            Request::FieldSites { seedbed, species, near, radius } => {
                if radius > 32 || near.0 >= s.world.size || near.1 >= s.world.size {
                    return Err("near must be in bounds and radius must be <= 32".into());
                }
                let cells: Vec<_> = (near.1.saturating_sub(radius)..=near.1.saturating_add(radius).min(s.world.size - 1))
                    .flat_map(|y| (near.0.saturating_sub(radius)..=near.0.saturating_add(radius).min(s.world.size - 1)).map(move |x| (x, y)))
                    .filter_map(|c| match sim::fields::cell_fit(s, seedbed, species, c) {
                        sim::fields::CellFit::Invalid => None,
                        fit => Some(json!({"cell": c, "ideal": fit == sim::fields::CellFit::Ideal})),
                    }).collect();
                Ok(json!(cells))
            }
            Request::Environment { points } => sim::inspection::environment(s, &points),
            Request::Profile { steps, budget_ms } => sim::inspection::profile(s, steps, budget_ms),
            Request::PlanArea { kind, area } => {
                if [area.min, area.max].iter().any(|&(x, y)| x >= s.world.size || y >= s.world.size) {
                    return Err("area must be in bounds".into());
                }
                s.unlocked(kind).map_err(|e| e.to_string())?;
                let plan = sim::canals::plan_area(s, kind, area)?;
                sim::canals::check(&plan)?;
                Ok(json!({"labour_days": plan.labour_days(), "visits": plan.visits(), "materials": plan.materials(s), "plan": plan}))
            }
            Request::PlanCanal { cells } => {
                let plan = sim::canals::plan(s, &cells)?;
                sim::canals::check(&plan)?;
                Ok(json!({"labour_days": plan.labour_days(), "visits": plan.visits(), "materials": plan.materials(s), "plan": plan}))
            }
            Request::Inspect => {
                let beavers: Vec<_> = s.colony.beavers.iter().map(|b| json!({"beaver": b,
                    "agent": s.agents.get(b.id), "waiting": sim::jobs::waiting(s, b.id).map(|w| w.label()),
                    "pond": sim::ponds::pond_of_beaver(s, b.id)})).collect();
                let buildings: Vec<_> = s.buildings.buildings.iter().map(|b| json!({"building": b,
                    "work": s.work.place(b.id), "pond": sim::ponds::pond_of_building(s, b.id),
                    "finished": s.finished(b), "unusable": s.buildings.unusable(b, &s.water.depth)})).collect();
                let seedbeds: Vec<_> = s.fields.stocks.iter().map(|(id, stocks)|
                    json!({"building": id, "stocks": stocks.iter().collect::<Vec<_>>()})).collect();
                Ok(json!({"state": status(s), "beavers": beavers, "buildings": buildings,
                    "events": s.colony.events, "society": s.society, "ledger": s.ledger.colony,
                    "fleet": s.fleet, "fields": s.fields.items, "seedbeds": seedbeds,
                    "ponds": sim::inspection::ponds(s), "roles": sim::jobs::jobs_board_pond(s, None),
                    "problems": sim::hud::problems(s)}))
            }
            Request::Area { min, max } => {
                if min.0 > max.0 || min.1 > max.1 || max.0 >= s.world.size || max.1 >= s.world.size
                    || (max.0 - min.0 + 1).saturating_mul(max.1 - min.1 + 1) > 4096 {
                    return Err("area must be in bounds and contain at most 4096 cells".into());
                }
                let cells: Vec<_> = (min.1..=max.1).flat_map(|y| (min.0..=max.0).map(move |x| (x, y)))
                    .map(|(x, y)| json!({"cell": [x, y], "height": s.height.get(x, y),
                        "depth": s.water.depth.get(x, y), "dam": s.water.dam_height.get(x, y),
                        "ice": s.water.ice.get(x, y), "surface": s.nav.surface_at((x, y)),
                        "boulder": s.resources.boulder_at((x, y)), "explored": s.fog.explored((x, y)),
                        "blockers": s.buildings.buildings.iter().filter(|b| b.blocks_cell((x, y))).map(|b| b.id).collect::<Vec<_>>()})).collect();
                Ok(json!({"cells": cells, "resources": s.resources.in_area(min, max).collect::<Vec<_>>()}))
            }
            Request::Sites { kind, near, radius } => {
                if radius > 32 || near.0 >= s.world.size || near.1 >= s.world.size {
                    return Err("near must be in bounds and radius must be <= 32".into());
                }
                let mut cells = Vec::new();
                for y in near.1.saturating_sub(radius)..=near.1.saturating_add(radius).min(s.world.size - 1) {
                    for x in near.0.saturating_sub(radius)..=near.0.saturating_add(radius).min(s.world.size - 1) {
                        if s.check_site(kind, (x, y)).is_ok() { cells.push((x, y)); }
                    }
                }
                cells.sort_by_key(|&c| (sim::starts::dist2(c, near), c));
                Ok(json!(cells))
            }
            Request::Validate => {
                let errors = validate(s);
                let conservation = s.water.env.conservation_report();
                Ok(json!({"valid": errors.is_empty(), "errors": errors,
                    "water_relative_error": conservation.water_rel_error,
                    "sediment_relative_error": conservation.max_sediment_rel_error}))
            }
            Request::Maps | Request::New { .. } | Request::Load { .. } => unreachable!(),
        }
    }
}

fn main() -> io::Result<()> {
    let mut session = Session::default();
    let mut output = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let line = line?;
        let started = Instant::now();
        let result = serde_json::from_str::<Request>(&line).map_err(|e| e.to_string())
            .and_then(|request| session.execute(request));
        let response = match result {
            Ok(data) => json!({"ok": true, "data": data, "elapsed_ms": started.elapsed().as_secs_f64() * 1000.0}),
            Err(error) => json!({"ok": false, "error": error, "elapsed_ms": started.elapsed().as_secs_f64() * 1000.0}),
        };
        writeln!(output, "{response}")?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let (header, world) = sim::save::decode(include_bytes!("../../tests/fixtures/format-28.sav")).unwrap();
        Session { world: Some(world), map: header.map }
    }

    #[test]
    fn invalid_requests_preserve_the_current_world() {
        let mut session = session();
        let before = session.execute(Request::Status).unwrap();
        assert!(session.execute(Request::New { map: "missing".into() }).is_err());
        assert!(session.execute(Request::Step { steps: 1, budget_ms: 0, sample_every: 0, stop_on_collapse: true }).is_err());
        assert!(session.execute(Request::Area { min: (0, 0), max: (usize::MAX, usize::MAX) }).is_err());
        assert_eq!(session.execute(Request::Status).unwrap(), before);
        assert!(serde_json::from_str::<Request>(r#"{"op":"step","steps":1,"typo":2}"#).is_err());
    }

    #[test]
    fn commands_and_steps_use_gameplay_rules() {
        let mut session = session();
        session.execute(Request::Command { command: Command::SetAutoAssign { pond: sim::ponds::PondId::NONE, on: true } }).unwrap();
        let result = session.execute(Request::Step { steps: 8, budget_ms: 4000, sample_every: 4, stop_on_collapse: true }).unwrap();
        assert_eq!(result["completed"], 8);
        assert_eq!(result["remaining"], 0);
        assert_eq!(result["observations"].as_array().unwrap().len(), 2);
        assert_eq!(session.world.as_ref().unwrap().steps, 8);
        assert!(session.execute(Request::Validate).unwrap()["valid"].as_bool().unwrap());
        assert!(session.execute(Request::Inspect).unwrap()["beavers"].as_array().is_some());
    }

    #[test]
    fn profiling_preserves_step_results_and_the_thread_setting() {
        let mut measured = session();
        let mut ordinary = session();
        measured.world.as_mut().unwrap().water.env.water.threads = 3;
        ordinary.world.as_mut().unwrap().water.env.water.threads = 1;
        assert!(measured.execute(Request::Profile { steps: 0, budget_ms: 1000 }).is_err());
        assert!(measured.execute(Request::Profile { steps: 1, budget_ms: 0 }).is_err());
        let report = measured.execute(Request::Profile { steps: 48, budget_ms: 1000 }).unwrap();
        ordinary.execute(Request::Step { steps: 48, budget_ms: 1000, sample_every: 0, stop_on_collapse: false }).unwrap();
        assert_eq!(report["completed"], 48);
        assert_eq!(report["ticks"].as_array().unwrap().len(), 48);
        assert_eq!(measured.execute(Request::Status).unwrap(), ordinary.execute(Request::Status).unwrap());
        assert_eq!(measured.world.as_ref().unwrap().water.env.water.threads, 3);
    }

    #[test]
    fn diagnostic_queries_are_bounded_and_preserve_progress() {
        let mut session = session();
        let before = session.execute(Request::Status).unwrap();
        assert!(session.execute(Request::Environment { points: vec![(0, 0); 129] }).is_err());
        assert!(session.execute(Request::PlanArea { kind: BuildingKind::of("Reshape"),
            area: sim::work::Area { min: (0, 0), max: (usize::MAX, usize::MAX) } }).is_err());
        assert!(session.execute(Request::FieldSites { seedbed: sim::buildings::BuildingId(0),
            species: sim::fields::Species::parse("Willow").unwrap(), near: (0, 0), radius: 33 }).is_err());
        assert!(session.execute(Request::Observe).unwrap()["ecology"]["predators"].is_array());
        assert!(session.execute(Request::Transport).unwrap()["landings"].is_array());
        assert!(session.execute(Request::Ecology).unwrap()["wildlife"].is_array());
        assert!(session.execute(Request::Environment { points: vec![(0, 0)] }).unwrap()["points"][0]["floating_ice_head_m"].is_number());
        assert_eq!(session.execute(Request::Status).unwrap(), before);
    }

    #[test]
    fn save_load_preserves_observable_progress() {
        let mut session = session();
        session.execute(Request::Step { steps: 8, budget_ms: 4000, sample_every: 0, stop_on_collapse: true }).unwrap();
        let before = session.execute(Request::Status).unwrap();
        let path = std::env::temp_dir().join(format!("beaver-headless-{}.sav", std::process::id()));
        session.execute(Request::Save { path: path.clone() }).unwrap();
        let mut loaded = Session::default();
        assert_eq!(loaded.execute(Request::Load { path: path.clone() }).unwrap(), before);
        std::fs::remove_file(path).unwrap();
    }
}
