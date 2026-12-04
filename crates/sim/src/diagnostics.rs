use std::{collections::{BTreeMap, BTreeSet}, fs::{File, OpenOptions}, io::{self, BufWriter, Write}, path::{Path, PathBuf}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use serde_json::{json, Value};
use crate::SimState;

const FILE_BYTES: u64 = 64 * 1024 * 1024;
const KEEP_FILES: usize = 8;

pub struct DiagnosticLog {
    directory: PathBuf,
    session: String,
    part: u32,
    sequence: u64,
    bytes: u64,
    writer: BufWriter<File>,
    entities: BTreeMap<(String, u64), Value>,
    day: i64,
    last_tick: Option<u64>,
    baseline: bool,
    flushed: Instant,
}

fn unix_ms() -> u128 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() }

impl DiagnosticLog {
    pub fn open(directory: &Path, sim: &SimState) -> io::Result<Self> {
        std::fs::create_dir_all(directory)?;
        let session = format!("{}-{}-{}", unix_ms(), std::process::id(), sim.instance);
        let file = OpenOptions::new().write(true).create_new(true).open(directory.join(format!("beaver-{session}-0000.jsonl")))?;
        let mut log = Self { directory: directory.into(), session, part: 0, sequence: 0, bytes: 0, writer: BufWriter::new(file), entities: BTreeMap::new(), day: -1, last_tick: None, baseline: true, flushed: Instant::now() };
        log.prune()?;
        log.event(sim, "session_started", json!({"version": env!("CARGO_PKG_VERSION"), "seed": sim.seed, "world_size": sim.world.size, "flora": sim.resources.flora}))?;
        log.capture(sim)?;
        log.flush()?;
        Ok(log)
    }

    fn prune(&self) -> io::Result<()> {
        let mut files: Vec<_> = std::fs::read_dir(&self.directory)?.filter_map(Result::ok)
            .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("beaver-") && n.ends_with(".jsonl")))
            .map(|e| e.path()).collect();
        files.sort();
        let remove = files.len().saturating_sub(KEEP_FILES);
        for path in files.into_iter().take(remove) { std::fs::remove_file(path)?; }
        Ok(())
    }

    pub fn event(&mut self, sim: &SimState, event: &str, data: Value) -> io::Result<()> {
        if self.bytes >= FILE_BYTES {
            self.flush()?;
            self.part += 1;
            let file = OpenOptions::new().write(true).create_new(true).open(self.directory.join(format!("beaver-{}-{:04}.jsonl", self.session, self.part)))?;
            self.writer = BufWriter::new(file);
            self.bytes = 0;
            self.baseline = true;
            self.prune()?;
        }
        self.sequence += 1;
        let record = json!({"session": self.session, "sequence": self.sequence, "timestamp_unix_ms": unix_ms(), "game_day": sim.time_days, "game_date": crate::calendar::Date::at(sim.time_days), "tick": sim.steps, "event": event, "data": data});
        let bytes = serde_json::to_vec(&record)?;
        self.writer.write_all(&bytes)?;
        self.writer.write_all(b"\n")?;
        self.bytes += bytes.len() as u64 + 1;
        Ok(())
    }

    fn entity(&mut self, sim: &SimState, kind: &str, id: u64, data: Value, key: Value, force: bool) -> io::Result<()> {
        let entry = (kind.to_owned(), id);
        let prior = self.entities.get(&entry);
        if force || prior != Some(&key) {
            let changed: Vec<_> = key.as_object().into_iter().flatten().filter(|(k, v)| prior.and_then(|p| p.get(*k)) != Some(*v)).map(|(k, _)| k.clone()).collect();
            let event = if prior.is_none() { "entity_added" } else if changed.is_empty() { "snapshot" } else { "entity_changed" };
            self.event(sim, event, json!({"entity": kind, "id": id, "changed": changed, "state": data}))?;
        }
        self.entities.insert(entry, key);
        Ok(())
    }

    pub fn capture(&mut self, sim: &SimState) -> io::Result<()> {
        let day = sim.time_days.floor() as i64;
        let force = std::mem::take(&mut self.baseline) || self.day != day;
        self.day = day;
        let roles = crate::jobs::slot_jobs(sim);
        let mut seen = BTreeSet::new();
        for b in &sim.colony.beavers {
            let Some(a) = sim.agents.get(b.id) else { continue };
            let pond = crate::ponds::pond_of_beaver(sim, b.id);
            let role = roles.get(&b.id).map(|r| r.0.name());
            let target = a.path.as_ref().and_then(|p| p.steps.last().map(|s| s.0));
            let mut data = json!({"name": b.name, "role": role, "pond": pond, "pond_name": crate::ponds::pond_name(sim, pond), "family": b.family, "lodge": b.lodge, "cell": a.cell,
                "assignment": a.assignment, "task": a.task, "source": a.source, "cargo": a.load, "queue": a.queue, "travel_target": target,
                "move_state": a.move_state, "stuck_ticks": a.stuck_ticks, "cargo_pond": a.load.map(|_| crate::agents::load_pond(sim, b.id)), "target_resource": match a.task { crate::agents::Task::Collect { target: crate::agents::CollectTarget::Resource(id), .. } => sim.resources.get(id), _ => None }, "inside": a.inside, "resting": b.resting, "stage": b.stage, "health": b.health, "needs": b.needs,
                "waiting": crate::jobs::waiting(sim, b.id).map(|w| w.label()), "next_work_probe": a.next_work_probe,
                "retarget": a.retarget, "watch_days": a.watch_days});
            data["target_resource_kind"] = data["target_resource"]["kind"].clone();
            let mut key = data.clone();
            if let Some(map) = key.as_object_mut() {
                map.remove("needs"); map.remove("next_work_probe"); map.remove("target_resource"); map.remove("watch_days");
                map.insert("health".into(), json!((b.health * 100.0).floor()));
            }
            if let Some(task) = key.get_mut("task").and_then(Value::as_object_mut) {
                for value in task.values_mut() { if let Some(fields) = value.as_object_mut() { fields.remove("progress"); } }
            }
            let old = self.entities.get(&("beaver".into(), b.id.0));
            let old_target = old.and_then(|v| v.get("travel_target")).cloned().unwrap_or(Value::Null);
            let new_target = json!(target);
            if old_target != new_target {
                if !old_target.is_null() {
                    self.event(sim, "trip_ended", json!({"id": b.id, "name": b.name, "role": role, "target": old_target, "cell": a.cell, "arrived": old_target == json!(a.cell), "task": a.task, "cargo": a.load}))?;
                }
                if target.is_some() { self.event(sim, "trip_started", json!({"id": b.id, "name": b.name, "role": role, "from": a.cell, "target": target, "task": a.task, "cargo": a.load}))?; }
            }
            if self.last_tick.is_some_and(|tick| tick != sim.steps) && !a.trail.is_empty() {
                self.event(sim, "travel", json!({"id": b.id, "name": b.name, "role": role, "cells": a.trail, "to": a.cell, "task": a.task, "cargo": a.load}))?;
            }
            self.entity(sim, "beaver", b.id.0, data, key, force)?;
            seen.insert(("beaver".to_owned(), b.id.0));
        }
        for b in &sim.buildings.buildings {
            let work = sim.work.place(b.id);
            let pond = crate::ponds::pond_of_building(sim, b.id);
            let stores: Vec<_> = b.kind.spec().stores.iter().map(|&g| (g.name(), sim.buildings.stores.stock_of(b.id, g))).collect();
            let cells: Vec<_> = b.dam.as_deref().map_or_else(Vec::new, |d| d.cells.iter().map(|c| json!({"cell": c.cell, "height": crate::dams::built(sim, c.cell), "target": c.target, "integrity": crate::dams::integrity(sim, c.cell), "needs_repair": crate::dams::cell_needs_work(sim, b.id, c.cell, true)})).collect());
            let canal = b.canal.as_deref().map(|c| json!({"upkeep": c.upkeep, "cells": c.cells, "status": c.status}));
            let data = json!({"name": format!("{} #{}", b.kind.name(), b.id.0), "kind": b.kind, "cell": b.pos, "pond": pond, "pond_name": crate::ponds::pond_name(sim, pond), "status": b.status,
                "condition": b.condition, "operational": b.operational(), "unusable": sim.buildings.unusable(b, &sim.water.depth), "paused": work.is_some_and(|p| p.paused),
                "refit": sim.maintenance.jobs.get(&b.id), "construction": work.and_then(|p| p.site.as_ref()), "slots": work.map(|p| &p.slots), "needs_repairs": crate::work::needs_work(sim, b.id, true),
                "repair_wait": work.and_then(|p| crate::work::wait_reason(sim, p, true)).map(|w| w.label()), "build_wait": work.and_then(|p| crate::work::wait_reason(sim, p, false)).map(|w| w.label()),
                "pebbled": b.pebbled, "reinforced": b.reinforced, "stores": stores, "dam_upkeep": b.dam.as_deref().map(|d| d.upkeep), "dam_cells": cells, "canal": canal, "gates": b.gates()});
            let mut key = data.clone();
            quantize(&mut key);
            self.entity(sim, "building", b.id.0, data, key, force)?;
            seen.insert(("building".to_owned(), b.id.0));
        }
        for pond in crate::ponds::list(sim) {
            let mut data = json!({"name": pond.name, "directive": crate::ponds::directive(sim, pond.id), "auto_assign": crate::ponds::auto_assign(sim, pond.id), "leader": pond.leader, "population": pond.population, "workers": pond.workers, "water_cells": pond.water_cells, "crowding": pond.crowding});
            let mut key = data.clone(); quantize(&mut key);
            if force {
                data["resources"] = json!(crate::buildings::Good::all().map(|good| {
                    let stock = crate::stock::totals(sim, Some(pond.id), good);
                    json!({"good": good, "usable": stock.usable, "inaccessible": stock.inaccessible, "in_transit": stock.in_transit, "capacity": stock.capacity})
                }).collect::<Vec<_>>());
            }
            self.entity(sim, "pond", pond.id.0, data, key, force)?;
            seen.insert(("pond".to_owned(), pond.id.0));
        }
        let removed: Vec<_> = self.entities.keys().filter(|k| !seen.contains(*k)).cloned().collect();
        for (kind, id) in removed {
            let state = self.entities.remove(&(kind.clone(), id));
            let death = (kind == "beaver").then(|| sim.agents.remains.bodies.iter().find(|b| b.id.0 == id)).flatten();
            self.event(sim, "entity_removed", json!({"entity": kind, "id": id, "last_state": state, "death": death}))?;
        }
        self.last_tick = Some(sim.steps);
        self.flush_due()
    }

    pub fn flush(&mut self) -> io::Result<()> { self.writer.flush()?; self.flushed = Instant::now(); Ok(()) }
    pub fn flush_due(&mut self) -> io::Result<()> { if self.flushed.elapsed() >= Duration::from_secs(1) { self.flush()?; } Ok(()) }
    pub fn finish(&mut self, sim: &SimState) -> io::Result<()> { self.event(sim, "session_ended", json!({}))?; self.flush() }
}

fn quantize(value: &mut Value) {
    match value {
        Value::Number(n) if n.is_f64() => { if let Some(v) = n.as_f64() { *value = json!((v * 100.0).floor() / 100.0); } }
        Value::Array(a) => { for v in a { quantize(v); } }
        Value::Object(o) => { for v in o.values_mut() { quantize(v); } }
        _ => {}
    }
}

pub(crate) fn write(log: &mut Option<DiagnosticLog>, error: &mut Option<String>, action: impl FnOnce(&mut DiagnosticLog) -> io::Result<()>) {
    if let Some(logger) = log && let Err(e) = action(logger) {
        *error = Some(format!("Diagnostic logging stopped: {e}"));
        *log = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_limits_log_files_and_preserves_unrelated_files() {
        let dir = std::env::temp_dir().join(format!("beaver_log_rotation_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..10 { std::fs::write(dir.join(format!("beaver-0000000000000-{i:04}.jsonl")), "old").unwrap(); }
        std::fs::write(dir.join("keep.txt"), "keep").unwrap();
        let (_, sim) = crate::save::decode(include_bytes!("../tests/fixtures/format-28.sav")).unwrap();
        let mut log = DiagnosticLog::open(&dir, &sim).unwrap();
        log.bytes = FILE_BYTES;
        log.event(&sim, "rollover_test", json!({})).unwrap();
        log.finish(&sim).unwrap();
        drop(log);
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(files.iter().filter(|p| p.extension().is_some_and(|e| e == "jsonl")).count(), KEEP_FILES);
        assert!(dir.join("keep.txt").exists());
        assert!(files.iter().any(|p| p.file_name().unwrap().to_string_lossy().ends_with("-0001.jsonl")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
