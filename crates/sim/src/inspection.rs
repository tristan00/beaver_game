use crate::{SimState, water::Cell};
use serde_json::{Value, json};

pub fn profile(s: &mut SimState, steps: u32, budget_ms: u64) -> Result<Value, String> {
    use std::time::{Instant, Duration};
    if steps == 0 || steps > 100_000 || !(1..=4000).contains(&budget_ms) {
        return Err("profile requires 1..100000 steps and 1..4000 budget_ms".into());
    }
    let threads = s.water.env.water.threads;
    s.water.env.water.threads = 1;
    let start_day = s.time_days;
    let start_hyd = s.water.physics_seconds;
    let start_climate = s.water.env.climate.time_s;
    let mut ticks = Vec::new();
    let started = Instant::now();
    for _ in 0..steps {
        if started.elapsed() >= Duration::from_millis(budget_ms) { break; }
        let before = s.water.env.profile;
        let t = Instant::now();
        let slow = s.step_before_agents(crate::STEP_DAYS).map_err(|e| e.to_string())?;
        let pre = t.elapsed().as_secs_f64();
        let t = Instant::now();
        ::agents::step(s, crate::STEP_DAYS, slow);
        let agents = t.elapsed().as_secs_f64();
        let t = Instant::now();
        s.step_after_agents(crate::STEP_DAYS, slow);
        let post = t.elapsed().as_secs_f64();
        let now = s.water.env.profile;
        ticks.push(json!({"day":s.time_days,"before_ms":pre*1000.0,"agents_ms":agents*1000.0,
            "after_ms":post*1000.0,"climate_ms":(now.climate_s-before.climate_s)*1000.0,
            "groundwater_ms":(now.groundwater_s-before.groundwater_s)*1000.0,
            "flow_ms":(now.water_s-before.water_s)*1000.0,"erosion_ms":(now.erosion_s-before.erosion_s)*1000.0,
            "substeps":s.water.env.water.last_metrics.substeps,"active_cells":s.water.env.water.last_metrics.active_cells}));
    }
    s.water.env.water.threads = threads;
    Ok(json!({"start_day":start_day,"end_day":s.time_days,"population":s.colony.population(),
        "size":s.world.size,"cell_m":s.world.cell_m,"threads":1,
        "completed":ticks.len(),"remaining":steps-ticks.len() as u32,"wall_ms":started.elapsed().as_secs_f64()*1000.0,
        "hydraulic_seconds":s.water.physics_seconds-start_hyd,"climate_seconds":s.water.env.climate.time_s-start_climate,"ticks":ticks}))
}

pub fn observation(s: &SimState) -> Value {
    let beavers: Vec<_> = s.colony.beavers.iter().map(|b| json!({"id": b.id, "name": b.name,
        "health": b.health, "needs": b.needs, "mood": b.mood, "stage": b.stage,
        "lodge": b.lodge, "pond": crate::ponds::pond_of_beaver(s, b.id),
        "role": crate::jobs::role_of(s, b.id), "waiting": crate::jobs::waiting(s, b.id).map(|w| w.label()),
        "cell": s.agents.get(b.id).map(|a| a.cell)})).collect();
    let stores: Vec<_> = crate::buildings::Good::all().map(|g| {
        let t = crate::stock::totals(s, None, g);
        json!({"good": g, "usable": t.usable, "inaccessible": t.inaccessible, "in_transit": t.in_transit})
    }).collect();
    json!({"day": s.time_days, "population": s.colony.population(), "stats": s.colony.stats,
        "problems": crate::hud::problems(s), "beavers": beavers, "stock": stores,
        "ecology": ecology(s)})
}

pub fn ecology(s: &SimState) -> Value {
    let distance = |p: (f32, f32)| s.agents.by_id.values().map(|a|
        (p.0 - a.cell.0 as f32 - 0.5).hypot(p.1 - a.cell.1 as f32 - 0.5))
        .fold(f32::INFINITY, f32::min);
    let wolves: Vec<_> = s.predators.wolves.iter().map(|w| json!({"id": w.id, "kind": w.kind,
        "pos": w.pos, "state": w.state, "seen": w.seen, "nearest_beaver": distance(w.pos)})).collect();
    let animals: Vec<_> = s.wildlife.animals.iter().map(|a| json!({"id": a.id, "kind": a.kind,
        "pos": a.pos, "doing": a.doing, "nearest_beaver": distance(a.pos)})).collect();
    json!({"predator_visits": s.predators.visits, "predator_kills": s.predators.kills,
        "predators": wolves, "wildlife": animals, "wildlife_consumed": s.wildlife.eaten,
        "seedlings_eaten": s.wildlife.seedlings_eaten, "spotted": s.predators.spotted,
        "fleeing": s.agents.fleeing, "alarms": s.predators.alarms})
}

pub fn transport(s: &SimState) -> Value {
    let landings: Vec<_> = s.buildings.buildings.iter().filter(|b| b.kind.docks_rafts()).map(|b|
        json!({"id": b.id, "docks": crate::raft_landing::docks(s, b), "staffed": crate::raft_landing::route_staffed(s, b.id),
            "finished": s.finished(b), "flooded": crate::buildings::flooded(b, &s.water.depth),
            "stranded": s.buildings.stranded(b, &s.water.depth)})).collect();
    let routes: Vec<_> = crate::raft_landing::connected_routes(s).into_iter().map(|r| json!({
        "from": r.from, "to": r.to, "from_pond": r.from_pond, "to_pond": r.to_pond, "cells": r.cells, "waterworks": crate::raft_landing::waterworks_on(s, &r.cells),
        "operational": crate::raft_landing::route_operational(s, r.from, r.to)})).collect();
    let potential: Vec<_> = crate::raft_landing::potential_routes(s).into_iter().map(|r| json!({
        "from": r.from, "to": r.to, "cells": r.cells, "blocked": r.blocked,
        "shallow": r.shallow, "land": r.land, "locks": r.locks})).collect();
    let fields: Vec<_> = s.fields.items.iter().map(|f| json!({"id": f.id, "seedbed": f.seedbed,
        "species": f.species, "cells": f.cells.len(), "planted": crate::fields::planted_count(s, f),
        "seed_stock": s.fields.stock(f.seedbed, f.species), "tended": f.tended, "harvest": f.harvest})).collect();
    let stores: Vec<_> = s.buildings.buildings.iter().map(|b| json!({"id": b.id, "kind": b.kind,
        "pond": crate::ponds::pond_of_building(s, b.id), "stock": crate::buildings::Good::all().map(|g|
            json!({"good": g, "amount": s.buildings.stores.stock_of(b.id, g)})).collect::<Vec<_>>()})).collect();
    let cargo: Vec<_> = s.agents.by_id.values().filter_map(|a| {
        let crate::agents::Task::Raft { from, to, leg, raft, .. } = a.task else { return None };
        let load = a.load?;
        Some(json!({"raft": raft, "worker": a.id, "from": from, "to": to, "good": load.good, "amount": load.amount,
            "returning": leg > 4, "blocked": !crate::raft_landing::route_operational(s, from, to)}))
    }).collect();
    json!({"day": s.time_days, "cargo": cargo, "landings": landings, "routes": routes, "potential": potential, "fleet": s.fleet,
        "shipments": crate::economy::shipments(s), "fields": fields, "stores": stores, "expeditions": s.ponds.expeditions, "fill_orders": s.work.fills, "balance_orders": s.work.balanced})
}

pub fn ponds(s: &SimState) -> Value {
    json!(crate::ponds::list(s).into_iter().map(|p| json!({"id": p.id, "name": p.name,
        "orders": s.ponds.orders.get(&p.id), "project": crate::economy::project(s, p.id),
        "history": s.ponds.history.get(&p.id), "founding_lodge": s.ponds.founding.get(&p.id), "founder": p.founder,
        "center": p.center, "settled": p.settled, "water_cells": p.water_cells, "population": p.population,
        "workers": p.workers, "capacity": p.capacity, "crowding": p.crowding, "leader": p.leader,
        "lodges": p.lodges, "directive": crate::ponds::directive(s, p.id)})).collect::<Vec<_>>())
}

pub fn environment(s: &SimState, points: &[Cell]) -> Result<Value, String> {
    if points.len() > 128 || points.iter().any(|&(x, y)| x >= s.world.size || y >= s.world.size) {
        return Err("at most 128 in-bounds probe points are allowed".into());
    }
    let e = &s.water.env;
    let game = s.weather_now();
    let physical = e.weather_now();
    let report = e.conservation_report();
    let sum = |values: &[f32]| values.iter().map(|&v| v as f64).sum::<f64>();
    let samples: Vec<_> = points.iter().map(|&(x, y)| {
        let i = y * s.world.size + x;
        let z = e.strata.z[i];
        let h = e.water.h[i];
        let ice = e.climate.ice_m[i];
        json!({"cell": [x, y], "bed_m": z, "terrain_m": s.height[i],
            "liquid_depth_m": h, "physical_ice_m": ice, "game_ice_m": s.water.ice[i],
            "render_base_m": s.height[i] + s.water.dam_height[i] + s.water.surface_depth(x, y),
            "floating_ice_head_m": crate::env::water::pressure_head(z, h, ice),
            "floating_ice_top_m": z + h + ice, "speed_m_s": e.water.vx[i].hypot(e.water.vy[i]),
            "snow_swe_m": e.climate.snow_swe[i], "moisture": e.groundwater.moisture[i]})
    }).collect();
    let force = s.water.forcing();
    Ok(json!({"day": s.time_days, "physical_day": e.climate.start_day + e.climate.time_s / crate::env::climate::DAY_S,
        "physics_seconds": s.water.physics_seconds, "climate_seconds": e.climate.time_s,
        "pending_weather_seconds": s.water.pending_weather_seconds(),
        "game_clock_seconds": crate::weather::seconds(s.water.time_days), "game_weather": {"temp_c": game.temp_c,
            "ground_c": game.ground_c, "rain_m_day": game.rain, "snow_m_day": game.snow, "kind": game.kind},
        "physical_weather": physical,
        "weather_at_game_time": e.climate.sample_weather(crate::weather::seconds(s.water.time_days)),
        "game_inflow_multiplier": force.inflow, "applied_inflow_multiplier": physical.inflow_scale,
        "volumes_m3": {"liquid": e.water.total_volume_m3(), "ice_water": e.climate.ice_water_volume_m3(e.cell_area()),
            "snow_water": e.climate.snow_volume_m3(e.cell_area()), "groundwater": e.groundwater.total_volume_m3(),
            "total": e.total_water_m3()},
        "cumulative_m3": {"inflow": e.water.cum_inflow_m3, "outflow": e.water.cum_outflow_m3,
            "precipitation": e.climate.cum_precip_m3, "evaporation": e.climate.cum_evap_m3,
            "groundwater_export": e.groundwater.cum_gw_out_m3, "manual_water": e.cum_manual_water_m3},
        "wet_cells": e.water.h.iter().filter(|&&h| h > 0.05).count(),
        "physical_ice_cells": e.climate.ice_m.iter().filter(|&&h| h > 0.03).count(),
        "game_ice_cells": s.water.ice.as_slice().iter().filter(|&&h| h > 0.03).count(),
        "mean_moisture": sum(&e.groundwater.moisture) / e.groundwater.moisture.len() as f64,
        "eroded_m3": e.erosion.cum_eroded_m3.iter().sum::<f64>(),
        "deposited_m3": e.erosion.cum_deposited_m3.iter().sum::<f64>(),
        "water_relative_error": report.water_rel_error, "sediment_relative_error": report.max_sediment_rel_error,
        "points": samples}))
}
