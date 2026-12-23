use super::panels::Ctx;
use super::ui::*;
use super::words::*;
use super::works::{self, cap, dashes, DEEP, EARTH, SHALLOW, VIEW_W, WOOD};
use super::{DamTab, HudAction, Opening};
use crate::flow::{Cell, Selection};
use crate::icons::Icon;
use bevy::prelude::*;
use sim::buildings::{Building, BuildingId};
use sim::canals::{Canal, CanalGrowth};
use sim::content::DigShape;
use sim::GateSetting;

const PROFILE_H: f32 = 64.0;
const HEAD: f32 = 46.0;
const POND_W: f32 = 18.0;

fn portrait(p: &mut Ui, rect: bool, dry: bool) {
    p.node(Node { width: Val::Px(42.0), height: Val::Px(42.0), overflow: Overflow::clip(), ..default() }, |p| {
        p.add(VNode::new(works::abs_box(0.0, 0.0, 42.0, 42.0))).bg(EARTH);
        if rect {
            p.add(VNode::new(Node { border_radius: BorderRadius::all(Val::Px(10.0)), ..works::abs_box(5.0, 8.0, 32.0, 26.0) }))
                .bg(if dry { MUD } else { DEEP });
            if !dry {
                p.add(VNode::new(works::abs_box(12.0, 20.0, 18.0, 2.0))).bg(SHALLOW.with_alpha(0.8));
            }
        } else {
            p.add(VNode::new(works::abs_box(0.0, 14.0, 42.0, 14.0))).bg(if dry { MUD } else { DEEP });
            p.add(VNode::new(works::abs_box(0.0, 12.0, 42.0, 2.0))).bg(MUD);
            p.add(VNode::new(works::abs_box(0.0, 28.0, 42.0, 2.0))).bg(MUD);
            if !dry {
                for x in [6.0, 20.0, 32.0] {
                    p.add(VNode::new(works::abs_box(x, 20.0, 6.0, 1.5))).bg(SHALLOW.with_alpha(0.8));
                }
            }
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fix {
    None,
    Assign,
    Deepen,
    Upkeep,
}

fn status(s: &sim::SimState, id: BuildingId, b: &Building, k: &Canal, deepen_ok: bool) -> (&'static str, Color, &'static str, Fix) {
    let raise = b.kind.excavation().is_some_and(|e| e.raise);
    let waiting = sim::canals::has_work_for(s, id, false);
    if waiting && !works::has_builders(s, id) {
        return (if raise { "No builders" } else { "No diggers" }, WARN, "Work is waiting and nobody is on it", Fix::Assign);
    }
    if waiting {
        return (if raise { "Raising" } else { "Digging" }, WARN, if raise { "Builders are packing mud onto it" } else { "Diggers are at work on it" }, Fix::None);
    }
    if raise {
        return ("Raised", GOOD, "Earthwork is built to target height", Fix::None);
    }
    let rect = b.kind.excavation().is_some_and(|e| e.shape == DigShape::Rect);
    match k.status.as_ref() {
        None if rect => ("Dry", MUTED, "Connect a canal to fill this pond", Fix::None),
        None => ("No water yet", MUTED, "It fills once the intake is dug", Fix::None),
        Some(st) if st.wet == 0 && k.gates.iter().any(|g| g.built && g.setting == GateSetting::Shut) => ("Gate shut", MUTED, "No water gets past the gate", Fix::None),
        Some(st) if st.wet == 0 && rect => ("Dry", WARN, "Connect a canal from water to fill this pond", Fix::None),
        Some(st) if st.wet == 0 => ("Dry", WARN, "No water reaches it", Fix::None),
        Some(st) if !rect && st.floatable_share() < 0.5 => ("Too shallow", WARN, "Most cells are too shallow to float a load", if deepen_ok { Fix::Deepen } else { Fix::None }),
        Some(st) if st.silted > 0 && !k.upkeep => ("Silting", WARN, "Silt is filling it and nobody clears it", Fix::Upkeep),
        Some(st) if rect && st.wet * 2 < st.cells => ("Filling", WATER, "Water is entering the pond", Fix::None),
        Some(_) if rect => ("Holding", GOOD, "Canal-fed pond holding water", Fix::None),
        Some(_) => ("Flowing", GOOD, "Water runs through it", Fix::None),
    }
}

fn profile(c: &Ctx, u: &mut Ui, id: BuildingId, k: &Canal, state: (&str, Color, Tip), picks: usize) {
    let s = c.s;
    let route: Vec<&sim::canals::CanalCell> = k.route().collect();
    if route.is_empty() {
        return;
    }
    let level = k.status.as_ref().map(|st| st.source_level).filter(|l| l.is_finite());
    let n = route.len() as f32;
    let step = ((VIEW_W - POND_W - 4.0) / n).clamp(3.0, 16.0);
    let bar_w = (step - if step > 6.0 { 2.0 } else { 1.0 }).max(2.0);
    let ground = |cell: (usize, usize)| s.height.get(cell.0, cell.1).copied().unwrap_or(0.0);
    let depth = |cell: (usize, usize)| s.water.depth.get(cell.0, cell.1).copied().unwrap_or(0.0);
    let low = route.iter().map(|c| c.target.min(ground(c.cell))).fold(f32::INFINITY, f32::min);
    let high = route.iter().map(|c| c.ground.max(ground(c.cell) + depth(c.cell))).fold(f32::NEG_INFINITY, f32::max).max(level.unwrap_or(low)).max(low + 0.5);
    let px = (PROFILE_H - 6.0) / (high - low);
    let float = sim::canals::FLOAT_DEPTH * px;
    let working: Vec<_> = s.agents.by_id.values().filter_map(|a| match a.task {
        sim::agents::Task::Work { site, cell: Some(cell), kind: sim::agents::WorkKind::Dig | sim::agents::WorkKind::Gate, .. } if site == id => Some(cell),
        _ => None,
    }).collect();
    let total_h = PROFILE_H + 4.0 + HEAD;
    u.node(Node { width: Val::Px(VIEW_W), height: Val::Px(total_h), border_radius: BorderRadius::all(Val::Px(5.0)), overflow: Overflow::clip(), ..default() }, |w| {
        w.node(Node { position_type: PositionType::Absolute, left: Val::Px(0.0), bottom: Val::Px(0.0), flex_direction: FlexDirection::Row, align_items: AlignItems::FlexEnd, height: Val::Px(PROFILE_H + 4.0), ..default() }, |bars| {
            bars.node(Node { width: Val::Px(POND_W), height: Val::Px(PROFILE_H + 4.0), flex_direction: FlexDirection::Column, justify_content: JustifyContent::FlexEnd, margin: UiRect::right(Val::Px(4.0)), ..default() }, |b| {
                if let Some(l) = level {
                    b.add(VNode::new(Node { width: Val::Px(POND_W), height: Val::Px(((l - low) * px).max(2.0)), ..default() })).bg(DEEP);
                }
            })
            .tip(Tip::name("The pond it draws from").line("Level", level.map_or("-".to_string(), |l| format!("{:.2} m", l + s.world.sea_level_m))));
            for cell in &route {
                let g = ground(cell.cell);
                let d = depth(cell.cell);
                let silted = cell.done && g > cell.target + sim::canals::SILT_TOLERANCE;
                let picked = c.hud.dam_cells.contains(&cell.cell);
                let busy = working.contains(&cell.cell);
                let gate = k.gates.iter().find(|g| g.cell == cell.cell);
                let undug = (g - cell.target).max(0.0) * px;
                let water = (d * px).min(PROFILE_H);
                let base = ((cell.target.min(g) - low) * px).max(2.0);
                let shallow = d > 0.01 && d < sim::canals::FLOAT_DEPTH;
                let col = bars.node(Node { width: Val::Px(step), height: Val::Px(PROFILE_H + 4.0), flex_direction: FlexDirection::Column, justify_content: JustifyContent::FlexEnd, align_items: AlignItems::Center, ..default() }, |b| {
                    if busy && step >= 7.0 {
                        b.icon(Icon::Beaver, (step + 2.0).min(12.0), FUR);
                    }
                    if let Some(gt) = gate.filter(|gt| gt.built) {
                        let sill = (gt.sill() - g).max(0.0) * px;
                        if sill > 0.5 {
                            b.add(VNode::new(Node { width: Val::Px(bar_w), height: Val::Px(sill.min(PROFILE_H)), ..default() })).bg(WOOD);
                        }
                    }
                    if water > 0.5 {
                        b.add(VNode::new(Node { width: Val::Px(bar_w), height: Val::Px(water), ..default() })).bg(if shallow { SHALLOW.with_alpha(0.8) } else { WATER });
                    }
                    if undug > 0.5 {
                        let v = b.add(VNode::new(Node { width: Val::Px(bar_w), height: Val::Px(undug), border: UiRect::all(Val::Px(if silted || picked { 1.5 } else { 0.0 })), ..default() }));
                        v.bg = EARTH.with_alpha(0.95);
                        if silted || picked {
                            v.border = Some(BorderColor::all(if picked { SELECT } else { BAD }));
                        }
                    }
                    let bed = b.add(VNode::new(Node { width: Val::Px(bar_w), height: Val::Px(base), border: UiRect::top(Val::Px(1.5)), ..default() }));
                    bed.bg = MUD;
                    bed.border = Some(BorderColor::all(WOOD.with_alpha(0.7)));
                    if cell.done || d > 0.01 {
                        b.add(VNode::new(Node { position_type: PositionType::Absolute, bottom: Val::Px(base + undug + float), width: Val::Px(bar_w), height: Val::Px(1.0), ..default() })).bg(INK.with_alpha(0.6));
                    }
                    if shallow {
                        b.add(VNode::new(Node { position_type: PositionType::Absolute, bottom: Val::Px(base + undug + water), width: Val::Px(bar_w), height: Val::Px(3.0), border_radius: BorderRadius::all(Val::Px(1.0)), ..default() })).bg(ACCENT);
                    }
                });
                let mut tip = Tip::name(if gate.is_some() { "Gate cell" } else { "Cell" }).line("Cut", format!("{} / {} m", num((cell.ground - g).max(0.0)), num(cell.ground - cell.target)));
                if d > 0.0 {
                    tip = tip.line("Water", format!("{} m", num(d)));
                }
                if shallow {
                    tip = tip.line("Too shallow for a raft", format!("{} m", num(sim::canals::FLOAT_DEPTH)));
                }
                if silted {
                    tip = tip.line("Silted", "");
                }
                col.action(HudAction::DamCell(cell.cell)).tip(tip.line("Click", "pick").line("Shift", "add"));
            }
        });
        if let Some(l) = level {
            let top = total_h - (l - low) * px;
            dashes(w, POND_W, VIEW_W, top, WATER.with_alpha(0.7));
            let shown_gate = c.hud.gate_sel.filter(|g| g.0 == id).and_then(|(_, cell)| k.gates.iter().find(|g| g.cell == cell && g.built))
                .or_else(|| k.gates.iter().find(|g| g.built));
            let over = shown_gate.map(|g| l - g.sill());
            let (text, tip) = match over {
                Some(o) if o > 0.0 => (format!("{:.1} m over sill", o), Tip::name("Over the gate").line("The pond above the gate's sill", "")),
                Some(_) => ("Below sill".to_string(), Tip::name("Below the gate").line("The pond is lower than the gate's sill: nothing gets in", "")),
                None => ("No gate".to_string(), Tip::name("No gate yet").line("Water runs in freely", "")),
            };
            w.node(works::abs_box(POND_W + 6.0, 26.0, 160.0, 16.0), |x| {
                x.bold(text, 12.0, INK).tip(tip);
            });
            if let Some(f) = sim::canals::end_drop(s, k) {
                works::label_left_of(w, VIEW_W - 6.0, 26.0, format!("{:.1} m drop", f), INK, Tip::name("Drop").line("From the pond down to the water at the far end", ""));
            }
        }
        w.node(Node { position_type: PositionType::Absolute, left: Val::Px(8.0), top: Val::Px(6.0), flex_direction: FlexDirection::Row, column_gap: Val::Px(6.0), align_items: AlignItems::Center, ..default() }, |r| {
            r.bold(state.0, 13.0, state.1).tip(state.2);
            if picks > 0 {
                let word = format!("{picks} picked");
                r.small_button(Some(Icon::Focus), Some(&word), Some(HudAction::ClearPicks), Tip::name("Unpick all"), Small::On).style(|n| n.height = Val::Px(22.0));
            }
        });
        if !k.gates.is_empty() {
            let room = VIEW_W - if picks > 0 { 200.0 } else { 110.0 };
            w.node(Node { position_type: PositionType::Absolute, right: Val::Px(6.0), top: Val::Px(5.0), ..default() }, |r| works::chips(c, r, id, &k.gates, room));
        }
    })
    .bg(FAINT);
}

fn build(c: &Ctx, u: &mut Ui, id: BuildingId, b: &Building, picks: &[Cell], fix: Fix) {
    let s = c.s;
    let Some(exc) = b.kind.excavation() else { return };
    let picked = !picks.is_empty();
    let row1: Vec<_> = [
        (Icon::Down, "Deepen", CanalGrowth::Deepen, if picked { "The picked cells, a step deeper" } else { "A step deeper all along" }),
        (Icon::Rise, "Raise", CanalGrowth::Raise, if picked { "Raise picked cells with mud" } else { "Raise earthwork a step with mud" }),
        (Icon::Raft, "Raft depth", CanalGrowth::Raftable, if picked { "Deepen picked cells until a raft can pass" } else { "Deepen until a raft can pass through" }),
        (Icon::Widen, "Widen", CanalGrowth::Widen, if picked { "A row wider at the picked cells" } else { "A row wider all along" }),
    ].into_iter()
        .filter(|(_, _, g, _)| exc.grow.contains(g))
        .map(|(i, w, g, d)| (i, w, g, d, sim::canals::growth_labour(s, id, g, picks)))
        .collect();
    let raft_ok = row1.iter().any(|r| r.2 == CanalGrowth::Raftable && r.4.is_ok());
    if !row1.is_empty() {
        u.row(6.0, |r| {
            for (icon, word, growth, what, labour) in row1 {
                let hint = fix == Fix::Deepen && ((growth == CanalGrowth::Raftable && raft_ok) || (growth == CanalGrowth::Deepen && !raft_ok));
                let (cost, action, tip) = match labour {
                    Ok(d) => (Some((Icon::Beaver, FUR, format!("{}d", d.ceil().max(1.0) as i64))), Some(HudAction::GrowCanal(id, growth)), Tip::name(word).line(what, "").line("Beaver-days", num(d))),
                    Err(e) => (Some((Icon::Beaver, FUR, "-".into())), None, Tip::name(word).line(what, "").line(cap(&e), "")),
                };
                r.big_button(BigButton { icon, word, cost, action, tip, hint, on: false });
            }
        });
    }
    if exc.grow.contains(&CanalGrowth::Extend) || exc.gates {
        u.row(6.0, |r| {
            if exc.grow.contains(&CanalGrowth::Extend) {
                let drawing = c.hud.extending == Some(id);
                r.big_button(BigButton { icon: Icon::Extend, word: "Extend", cost: None, action: Some(HudAction::GrowCanal(id, CanalGrowth::Extend)), tip: Tip::name("Extend").line("Drag on from the open end", "").line("Click", "add a corner"), hint: false, on: drawing });
            }
            if exc.gates {
                works::opening_button(c, r, id, Opening::Gate);
                works::opening_button(c, r, id, Opening::Lock);
                works::opening_button(c, r, id, Opening::Switch);
            }
        });
    }
}

fn history(u: &mut Ui, rect: bool, k: &Canal) {
    if k.history.is_empty() {
        u.icon(Icon::Hourglass, 14.0, MUTED).tip(Tip::name("No days recorded yet"));
        return;
    }
    let silt_top = k.history.iter().map(|h| h.silted).fold(0.0, f32::max).max(1.0);
    let (n, max) = (k.history.len(), sim::canals::HISTORY_DAYS);
    if rect {
        let depth_top = k.history.iter().map(|h| h.mean_depth).fold(0.0, f32::max).max(0.5);
        works::history_row(u, Icon::Drop, WATER, "Wet share", n, max, k.history.iter().map(|h| h.wet_share));
        works::history_row(u, Icon::Gauge, SHALLOW, "Mean depth", n, max, k.history.iter().map(|h| h.mean_depth / depth_top));
    } else {
        let flow_top = k.history.iter().map(|h| h.inflow.max(h.outflow)).fold(0.0, f32::max).max(1e-3);
        works::history_row(u, Icon::Raft, WATER, "Floats a raft", n, max, k.history.iter().map(|h| h.floatable));
        works::history_row(u, Icon::Upstream, SHALLOW, "Water in", n, max, k.history.iter().map(|h| h.inflow / flow_top));
        works::history_row(u, Icon::Push, WARN, "Water out", n, max, k.history.iter().map(|h| h.outflow / flow_top));
    }
    works::history_row(u, Icon::Down, BAD, "Silted cells", n, max, k.history.iter().map(|h| h.silted / silt_top));
}

pub fn canal_panel(c: &Ctx, id: BuildingId, b: &Building, k: &Canal) -> VNode {
    let s = c.s;
    let rect = b.kind.excavation().is_some_and(|e| e.shape == DigShape::Rect);
    let health = sim::canals::health(s, k);
    let dry = k.status.as_ref().is_none_or(|st| st.wet == 0);
    let picks: Vec<Cell> = if rect { Vec::new() } else { c.hud.dam_cells.iter().copied().filter(|p| k.cells.iter().any(|x| x.cell == *p)).collect() };
    let deepen_ok = sim::canals::growth_labour(s, id, CanalGrowth::Deepen, &picks).is_ok();
    let (word, col, why, fix) = status(s, id, b, k, deepen_ok);
    let title = if b.kind.is_pond_excavation() { sim::names::pond_name(s, id).unwrap_or(b.kind.name()) } else { b.kind.name() };
    let mut state_tip = Tip::name(word).line(why, "");
    if !rect && let Some(st) = k.status.as_ref() {
        state_tip = state_tip.line("Floats a raft", format!("{} / {} cells", st.floatable, st.cells)).line("Water in", format!("{}/d", num(st.inflow))).line("Water out", format!("{}/d", num(st.outflow)));
    }
    let silted = k.status.as_ref().map_or(0, |st| st.silted);
    let cond_tip = Tip::name("Condition").with_value(format!("{:.0}%", health * 100.0)).line("Silted cells", format!("{silted}"));
    works::works_panel(c, id, title, c.sel == Selection::Site(id), health, cond_tip, |p| portrait(p, rect, dry), |u| {
        if let Some(g) = sim::canals::blocked_material(s, b) {
            u.bold(format!("No room for excavated {}", g.name()), 12.0, BAD);
        }
        if c.hud.dam_tab == DamTab::History {
            history(u, rect, k);
            return;
        }
        if rect {
            let raise = b.kind.excavation().is_some_and(|e| e.raise);
            u.node(Node { width: Val::Px(VIEW_W), padding: UiRect::all(Val::Px(10.0)), flex_direction: FlexDirection::Column, row_gap: Val::Px(6.0), border_radius: BorderRadius::all(Val::Px(5.0)), ..default() }, |box_ui| {
                box_ui.row(8.0, |r| {
                    r.bold(word, 13.0, col).tip(state_tip);
                    r.spacer();
                    if raise {
                        r.text(format!("{} cells", k.cells.len()), 12.0, INK);
                    } else if let Some(st) = k.status.as_ref() {
                        r.text(format!("{}/{} wet", st.wet, st.cells), 12.0, WATER);
                        r.text(format!("{:.1} m", st.mean_depth), 12.0, INK);
                    } else {
                        r.text(format!("{} cells", k.cells.len()), 12.0, MUTED);
                    }
                });
                let done = k.cells.iter().filter(|c| c.done).count();
                box_ui.row(8.0, |r| {
                    r.text(if raise { "Built" } else { "Excavated" }, 11.0, MUTED);
                    r.ticks(done as f32 / k.cells.len().max(1) as f32, 10, 140.0, 10.0, ACCENT);
                    r.spacer();
                    r.bold(format!("{done}/{}", k.cells.len()), 11.0, INK);
                });
            }).bg(FAINT);
        } else {
            profile(c, u, id, k, (word, col, state_tip), picks.len());
        }
        build(c, u, id, b, &picks, fix);
        let picked_gate = c.hud.gate_sel.filter(|g| g.0 == id).and_then(|(_, cell)| k.gates.iter().find(|g| g.cell == cell))
            .or_else(|| (k.gates.len() == 1).then(|| &k.gates[0]));
        if let Some(g) = picked_gate {
            let usable = if g.built || sim::canals::gates_unlocked(s) { Ok(()) } else { Err("Needs a haul mound") };
            works::gate_row(u, s, id, g, k.status.as_ref().map(|st| st.source_level), true, usable);
        }
        if b.kind.is_pond_excavation() && k.status.as_ref().is_some_and(|st| st.wet >= 4) {
            super::dam_panel::pond_resources_row(s, u, sim::ponds::pond_of_building(s, id));
        }
        super::costs::upkeep_row(c, u, id);
        let pond_ready = b.kind.is_pond_excavation() && k.status.as_ref().is_some_and(|st| st.wet >= 4);
        works::works_footer(c, u, id, b, k.upkeep, pond_ready, fix == Fix::Assign, fix == Fix::Upkeep);
    })
}
