use super::panels::Ctx;
use super::ui::*;
use super::words::num;
use super::{DamTab, HudAction, Opening, REMOVE_ARM_SECS};
use crate::flow::Selection;
use crate::icons::Icon;
use bevy::prelude::*;
use crate::flow::Cell;
use sim::buildings::BuildingId;
use sim::GateSetting;

pub const WOOD: Color = Color::srgb(0.95, 0.85, 0.66);
pub const DEEP: Color = Color::srgb(0.12, 0.54, 0.72);
pub const SHALLOW: Color = Color::srgb(0.44, 0.83, 0.88);
pub const EARTH: Color = Color::srgb(0.29, 0.23, 0.16);
pub const VIEW_W: f32 = 294.0;

pub(super) fn has_builders(s: &sim::SimState, id: BuildingId) -> bool {
    sim::agents::builders_on(s, id) > 0
        || s.agents.by_id.values().any(|a| matches!(a.assignment, Some(sim::agents::Assignment::Build(None))) && sim::agents::place_in_lodge_range(s, a.id, id))
}

pub fn history_row(u: &mut Ui, icon: Icon, col: Color, name: &str, days: usize, max_days: usize, fracs: impl IntoIterator<Item = f32>) {
    let w = ((VIEW_W - 20.0) / max_days as f32).floor().max(2.0);
    u.row(6.0, |r| {
        r.icon(icon, 13.0, col);
        r.sparkline(fracs, w - 1.0, 36.0, col);
    })
    .tip(Tip::name(name).line("Days", format!("{days}")));
}

#[allow(clippy::too_many_arguments)]
pub fn works_panel(
    c: &Ctx,
    id: BuildingId,
    title: &str,
    selected_here: bool,
    health: f32,
    cond_tip: Tip,
    portrait: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui),
) -> VNode {
    let history = c.hud.dam_tab == DamTab::History;
    super::inspect::panel_shell(
        c,
        Selection::Site(id),
        selected_here,
        |r| { r.node(Node { width: Val::Px(52.0), height: Val::Px(52.0), padding: UiRect::all(Val::Px(5.0)), flex_shrink: 0.0, ..default() }, portrait).skin(Skin::Portrait); },
        |r| {
            r.col(7.0, |x| {
                x.bold(title, 16.0, INK);
                x.row(5.0, |y| {
                    y.pips(health, level_color(health));
                    y.text(format!("{:.0}%", health * 100.0), 11.0, MUTED);
                }).tip(cond_tip);
            });
        },
        |y| {
            let next = if history { DamTab::Status } else { DamTab::History };
            y.pebble(Icon::Hourglass, 11.0, HudAction::DamTab(next), if history { Peb::On } else { Peb::Bare }).tip(Tip::name(if history { "Back" } else { "History" }));
        },
        false,
        body,
    )
}

pub fn abs_box(left: f32, top: f32, w: f32, h: f32) -> Node {
    let fin = |v: f32| if v.is_finite() { v } else { 0.0 };
    Node { position_type: PositionType::Absolute, left: Val::Px(fin(left)), top: Val::Px(fin(top)), width: Val::Px(fin(w).max(0.0)), height: Val::Px(fin(h).max(0.0)), ..default() }
}

pub fn dashes(u: &mut Ui, from: f32, to: f32, top: f32, col: Color) {
    let mut x = from;
    while x < to {
        u.add(VNode::new(abs_box(x, top, (to - x).min(6.0), 1.0))).bg(col);
        x += 10.0;
    }
}

pub fn label_left_of(u: &mut Ui, right: f32, top: f32, text: String, col: Color, tip: Tip) {
    u.node(Node { position_type: PositionType::Absolute, left: Val::Px(0.0), width: Val::Px(right.max(0.0)), top: Val::Px(top), justify_content: JustifyContent::FlexEnd, ..default() }, |l| {
        l.bold(text, 12.0, col).tip(tip);
    });
}

fn setting_name(st: GateSetting) -> &'static str {
    match st {
        GateSetting::Shut => "Shut",
        GateSetting::Level(_) => "Level",
        GateSetting::Open => "Open",
        GateSetting::Direct(_) => "Switch",
    }
}

fn switch_label(mask: u8) -> String {
    let mut s = String::new();
    for (bit, ch) in [(sim::water::SWITCH_N, 'N'), (sim::water::SWITCH_E, 'E'), (sim::water::SWITCH_S, 'S'), (sim::water::SWITCH_W, 'W')] {
        if mask & bit == 0 { s.push(ch); }
    }
    if s.is_empty() { "Shut".into() } else { s }
}

fn gate_drop(s: &sim::SimState, id: BuildingId, level: f32) -> String {
    sim::gates::drop_at(s, id, level).map_or_else(|| "—".into(), |drop| format!("{drop:.2} m"))
}

pub fn gate_row(u: &mut Ui, s: &sim::SimState, id: BuildingId, g: &sim::gates::Gate, pond: Option<f32>, show_lock: bool, usable: Result<(), &str>) {
    let brought = supplied(s, id, g.cell);
    let wanted = g.wanted();
    let level_at = match wanted {
        GateSetting::Level(e) => e,
        _ => pond.unwrap_or(g.sill()),
    };
    let lock = !g.switch && sim::locks::is_lock(s, g.cell);
    let (col, tip) = if g.built && g.pending.is_none() {
        if g.switch {
            (WOOD, Tip::name("Directional switch").line("Open sides", switch_label(g.switch_mask())))
        } else {
            (WOOD, Tip::name(setting_name(g.setting)).line("Drop", gate_drop(s, id, g.sill())))
        }
    } else if g.built {
        (WARN, Tip::name(format!("To be {}", if g.switch { switch_label(g.switch_mask()) } else { setting_name(wanted).into() })).line("A builder will set it", ""))
    } else {
        (WARN, Tip::name("Not built yet").line("A builder brings its materials", "").line("Then", if g.switch { switch_label(g.switch_mask()) } else { setting_name(wanted).into() }))
    };
    let row = u.row(5.0, |r| {
        r.icon(if g.switch { Icon::Push } else if lock { Icon::LockGates } else { Icon::Lock }, 15.0, col).tip(tip);
        if let Some((got, need)) = brought {
            r.bold(format!("{}/{}", got.floor() as i64, need.round() as i64), 12.0, WARN).tip(Tip::name("Brought").line("Of what it needs", ""));
        }
        if g.switch {
            let mask = g.switch_mask();
            for (bit, label, name) in [
                (sim::water::SWITCH_N, "N", "North"),
                (sim::water::SWITCH_E, "E", "East"),
                (sim::water::SWITCH_S, "S", "South"),
                (sim::water::SWITCH_W, "W", "West"),
            ] {
                let open = mask & bit == 0;
                let next = GateSetting::Direct(mask ^ bit);
                let tip = Tip::name(format!("{name} face")).line(if open { "Open · click to block" } else { "Blocked · click to open" }, "");
                let look = if open { Small::On } else { Small::Idle };
                match usable {
                    Ok(()) => r.small_button(None, Some(label), Some(HudAction::Cmd(sim::Command::SetGate { building: id, cell: g.cell, setting: next })), tip, look),
                    Err(why) => r.small_button(None, Some(label), None, tip.line(why, ""), look),
                };
            }
        } else {
            for setting in [GateSetting::Shut, GateSetting::Level(level_at), GateSetting::Open] {
                let on = std::mem::discriminant(&wanted) == std::mem::discriminant(&setting);
                let tip = match setting {
                    GateSetting::Shut => Tip::name("Shut").line("No water gets through", ""),
                    GateSetting::Level(_) => Tip::name("Level").line("Holds the pond at the sill", "").line("Drop", gate_drop(s, id, g.sill_of(setting))),
                    GateSetting::Open => Tip::name("Open").line("Lets the pond down", "").line("Lowers the sill completely", ""),
                    GateSetting::Direct(_) => Tip::name("Switch"),
                };
                let look = if on { Small::On } else { Small::Idle };
                match usable {
                    Ok(()) => r.small_button(None, Some(setting_name(setting)), Some(HudAction::Cmd(sim::Command::SetGate { building: id, cell: g.cell, setting })), tip, look),
                    Err(why) => r.small_button(None, Some(setting_name(setting)), None, tip.line(why, ""), look),
                };
            }
            if matches!(wanted, GateSetting::Level(_)) {
                sill_steps(r, s, id, g, level_at);
            }
        }
        r.spacer();
        if show_lock && !g.switch {
            lock_button(r, s, id, g);
        }
        let what = if g.switch { "Remove the switch" } else if lock || sim::locks::pending(s, g.cell) { "Remove the gate and its lock" } else { "Remove the gate" };
        r.small_button(Some(Icon::Remove), None, Some(HudAction::Cmd(sim::Command::RemoveGate { building: id, cell: g.cell })), Tip::name(what).line("What was brought goes back", ""), Small::Danger);
    });
    row.node.padding = UiRect::axes(Val::Px(6.0), Val::Px(4.0));
    row.node.border_radius = BorderRadius::all(Val::Px(6.0));
    row.bg(FAINT);
}

fn sill_steps(r: &mut Ui, s: &sim::SimState, id: BuildingId, g: &sim::gates::Gate, level_at: f32) {
    let sill = g.sill_of(GateSetting::Level(level_at));
    let step = sim::canals::GATE_STEP;
    let down = sill > g.floor + 1e-3;
    let up = sill < g.top - 1e-3;
    let cm = format!("{:.0} cm", step * 100.0);
    r.small_button(Some(Icon::Minus), None, down.then_some(HudAction::Cmd(sim::Command::SetGate { building: id, cell: g.cell, setting: GateSetting::Level(sill - step) })), Tip::name("Lower the sill").line(if down { cm.as_str() } else { "As low as it goes" }, ""), Small::Idle);
    r.bold(gate_drop(s, id, sill), 12.0, INK).tip(Tip::name("Drop").line("From the selected sill down to the water below", ""));
    r.small_button(Some(Icon::Plus), None, up.then_some(HudAction::Cmd(sim::Command::SetGate { building: id, cell: g.cell, setting: GateSetting::Level(sill + step) })), Tip::name("Raise the sill").line(if up { cm.as_str() } else { "As high as it goes" }, ""), Small::Idle);
}

fn lock_button(r: &mut Ui, s: &sim::SimState, id: BuildingId, g: &sim::gates::Gate) {
    use sim::locks;
    let what = Tip::name("Lock").line("Beavers and rafts get past", "");
    if locks::is_lock(s, g.cell) {
        r.icon(Icon::LockGates, 15.0, GOOD).tip(what);
        return;
    }
    if locks::pending(s, g.cell) {
        r.icon(Icon::LockGates, 15.0, WARN).tip(what.line("A builder will build it", ""));
        return;
    }
    let tip = super::words::cost_lines(what, &locks::order_cost(s, id, g.cell));
    match locks::check_order(s, id, g.cell) {
        Ok(()) => r.small_button(Some(Icon::LockGates), None, Some(HudAction::Cmd(sim::Command::UpgradeLock { building: id, cell: g.cell })), tip, Small::Idle),
        Err(why) => r.small_button(Some(Icon::LockGates), None, None, tip.line(cap(&why), ""), Small::Idle),
    };
}

pub fn upkeep_button(r: &mut Ui, on: bool, action: HudAction, what: &str, hint: bool) {
    let look = if hint { Small::Hint } else if on { Small::On } else { Small::Idle };
    r.small_button(Some(Icon::Hammer), Some("Mend"), Some(action), Tip::name("Mend").line(if on { "On" } else { "Off" }, "").line(what, ""), look);
}

pub fn pause_button(r: &mut Ui, s: &sim::SimState, id: BuildingId) {
    let paused = s.work.place(id).is_some_and(|p| p.paused);
    r.small_button(Some(if paused { Icon::Play } else { Icon::Pause }), None, Some(HudAction::Cmd(sim::Command::SetPaused { building: id, paused: !paused })), Tip::name(if paused { "Resume work" } else { "Pause work" }), if paused { Small::On } else { Small::Idle });
}

pub fn remove_button(c: &Ctx, r: &mut Ui, id: BuildingId) {
    let s = c.s;
    let Some(b) = s.buildings.building(id) else { return };
    let dam = b.dam.is_some();
    let what = b.kind.name().to_lowercase();
    let armed = c.hud.remove_armed.is_some_and(|(x, t)| x == id && c.now - t <= REMOVE_ARM_SECS);
    let finished = s.finished(b);
    let tip = if armed {
        Tip::name("Click again")
    } else {
        let effect = match (dam, finished) {
            (true, true) => "The whole dam comes down",
            (true, false) => "Built cells come down",
            (false, _) => "Dug ground stays dug",
        };
        Tip::name(format!("{} the {what}", if finished { "Remove" } else { "Cancel" })).line(effect, "")
    };
    r.small_button(Some(Icon::Remove), armed.then_some("Sure?"), Some(HudAction::RemoveSite(id, true)), tip, if armed { Small::Armed } else { Small::Danger });
}

pub fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

pub fn supplied(s: &sim::SimState, id: BuildingId, cell: Cell) -> Option<(f32, f32)> {
    let spot = sim::supply::Spot::cell(id, cell);
    let needs = sim::supply::needs(s, spot);
    let need: f32 = needs.iter().map(|a| a.1).sum();
    let got: f32 = needs.iter().map(|&(g, a)| sim::supply::delivered(s, spot, g).min(a)).sum();
    (need > 0.0).then_some((got, need))
}

pub fn opening_cell(s: &sim::SimState, id: BuildingId, c: Cell) -> Option<Cell> {
    if let Some(d) = sim::dams::dam(s, id) {
        d.line().find(|x| x.cell == c).map(|x| x.cell)
    } else if let Some(k) = sim::canals::canal(s, id) {
        k.route().find(|x| x.cell == c)
            .or_else(|| k.route().find(|x| x.cell.0.abs_diff(c.0) + x.cell.1.abs_diff(c.1) == 1))
            .map(|x| x.cell)
    } else {
        None
    }
}

pub fn place_opening(s: &mut sim::SimState, hud: &mut super::HudState, id: BuildingId, cell: Cell, o: Opening, shift: bool) {
    match opening_fits(s, id, cell, o) {
        Ok(()) => {
            let c = match o {
                Opening::Gate => sim::Command::AddDamGate { dam: id, cell },
                Opening::Lock => sim::Command::UpgradeLock { building: id, cell },
                Opening::Switch => sim::Command::AddSwitch { building: id, cell, mask: sim::water::SWITCH_E | sim::water::SWITCH_W },
            };
            match s.apply(c) {
                Ok(_) => {
                    hud.gate_sel = Some((id, cell));
                    if !shift { hud.set_tool(super::Tool::None); }
                }
                Err(e) => hud.refuse(super::sim_error(&e.to_string())),
            }
        }
        Err(e) => hud.refuse(e),
    }
}

pub fn opening_fits(s: &sim::SimState, id: BuildingId, cell: Cell, o: Opening) -> Result<(), String> {
    match o {
        Opening::Gate | Opening::Switch if sim::canals::canal(s, id).is_some() => sim::canals::plan_gate(s, id, cell).map(|_| ()).map_err(|e| cap(&e)),
        Opening::Gate | Opening::Switch => sim::dams::plan_gate(s, id, cell).map(|_| ()).map_err(|e| cap(&e)),
        Opening::Lock => sim::locks::check_order(s, id, cell).map_err(|e| cap(&e)),
    }
}

pub fn opening_button(c: &Ctx, r: &mut Ui, id: BuildingId, o: Opening) {
    let s = c.s;
    let cells: Vec<Cell> = if let Some(d) = sim::dams::dam(s, id) {
        d.line().map(|x| x.cell).collect()
    } else if let Some(k) = sim::canals::canal(s, id) {
        k.route().map(|x| x.cell).collect()
    } else {
        Vec::new()
    };
    let fits: Vec<Result<(), String>> = cells.iter().map(|&cell| opening_fits(s, id, cell, o)).collect();
    let ok = fits.iter().any(|f| f.is_ok());
    let why = fits.iter().find_map(|f| f.clone().err()).unwrap_or_else(|| "No valid cell".into());
    let on = c.hud.opening() == Some((id, o));
    let w = &sim::content::content().works;
    let (icon, word, cost, tip) = match o {
        Opening::Gate => (Icon::Lock, "Gate", w.gate.clone(), Tip::name("Gate").line("Let water through here", "")),
        Opening::Lock => (Icon::LockGates, "Lock", super::words::cost_sum(&w.gate, &w.lock), Tip::name("Lock").line("A gate beavers and rafts get past", "")),
        Opening::Switch => (Icon::Push, "Switch", w.switch.clone(), Tip::name("Directional switch").line("Routes water and rafts by cardinal face", "")),
    };
    let tip = super::words::cost_lines(tip, &cost);
    let tip = if ok { tip.line("Click a lit cell", "").line("Shift", "place more").key("Esc") } else { tip.line(why, "") };
    let action = (ok || on).then_some(HudAction::Opening(id, o));
    r.big_button(BigButton { icon, word, cost: super::words::cost_chip(&cost), action, tip, hint: false, on });
}

pub fn chips(c: &Ctx, u: &mut Ui, id: BuildingId, gates: &[sim::gates::Gate], room: f32) {
    let s = c.s;
    const CHIP_W: f32 = 52.0;
    let fit = ((room / (CHIP_W + 4.0)).floor() as usize).max(1);
    let shown = if gates.len() > fit { fit - 1 } else { gates.len() };
    u.node(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(4.0), ..default() }, |r| {
        for g in &gates[..shown] {
            let lock = !g.switch && sim::locks::has(s, g.cell);
            let brought = supplied(s, id, g.cell);
            let busy = s.agents.by_id.values().any(|a| matches!(a.task, sim::agents::Task::Work { site, cell: Some(cell), kind: sim::agents::WorkKind::Gate, .. } if site == id && cell == g.cell));
            let (text, col) = match brought {
                Some((got, need)) => (format!("{}/{}", got.floor() as i64, need.round() as i64), WARN),
                None if g.switch => (switch_label(g.switch_mask()), INK),
                None => (gate_drop(s, id, g.sill()), INK),
            };
            let picked = c.hud.gate_sel == Some((id, g.cell));
            let v = r.row(3.0, |x| {
                x.icon(if g.switch { Icon::Push } else if lock { Icon::LockGates } else { Icon::Lock }, 12.0, col);
                x.bold(text, 11.0, col);
                if busy {
                    x.icon(Icon::Beaver, 11.0, FUR);
                }
            });
            v.node.height = Val::Px(22.0);
            v.node.padding = UiRect::axes(Val::Px(6.0), Val::Px(0.0));
            v.node.flex_shrink = 0.0;
            v.skin(if picked { Skin::PebbleOn } else { Skin::Pebble });
            let name = if g.switch { "Switch" } else if lock { "Lock" } else { "Gate" };
            let tip = match brought {
                Some(_) => Tip::name(name).line("Brought", "of what it needs"),
                None if g.switch => Tip::name(name).line("Open sides", switch_label(g.switch_mask())),
                None => Tip::name(name).line(setting_name(g.setting), format!("{} drop", gate_drop(s, id, g.sill()))),
            };
            v.tip(tip).action(HudAction::GateChip(id, g.cell));
        }
        if gates.len() > shown {
            let rest = &gates[shown..];
            let v = r.row(3.0, |x| {
                x.icon(Icon::Lock, 12.0, INK);
                x.bold(format!("+{}", rest.len()), 11.0, INK);
            });
            v.node.height = Val::Px(22.0);
            v.node.padding = UiRect::axes(Val::Px(6.0), Val::Px(0.0));
            v.skin(Skin::Pebble);
            v.tip(Tip::name(format!("{} more", rest.len())).line("Click", "the next one")).action(HudAction::GateChip(id, rest[0].cell));
        }
    });
}

pub fn crew_button(r: &mut Ui, n: usize, icon: Icon, what: &str, hint: bool) {
    let word = format!("{n}");
    r.small_button(Some(icon), Some(&word), Some(HudAction::Overlay(Some(super::Overlay::Colony(super::ColonyTab::Work)))), Tip::name(what).line("Open work", ""), if hint { Small::Hint } else { Small::Idle });
}

pub fn face_button(s: &sim::SimState, r: &mut Ui, b: &sim::buildings::Building) {
    if !sim::maintenance::can_pebble(b.kind) { return; }
    let id = b.id;
    let dam = b.kind.is_dam();
    let (done_lbl, done_tip, done_sub, ing_tip, btn_lbl, btn_tip) = if dam {
        ("Faced", "Pebble faced", "Wears", "Facing with pebbles", "Face", "Face with pebbles")
    } else {
        ("Lined", "Pebble-lined banks", "Silts", "Lining with pebbles", "Line", "Line banks with pebbles")
    };
    if b.pebbled {
        let slower = format!("{}× slower", num(sim::maintenance::lasts(b.kind, sim::maintenance::Refit::Facing)));
        r.stat(Icon::Pebbles, GOOD, done_lbl, None, GOOD, Tip::name(done_tip).line(done_sub, slower));
    } else if s.maintenance.jobs.get(&id) == Some(&sim::maintenance::Refit::Facing) {
        r.small_button(Some(Icon::Pebbles), Some("Stop"), Some(HudAction::Cmd(sim::Command::Refit { building: id, refit: None })), Tip::name(ing_tip).line("Stop", "").line("Delivered pebbles come back", ""), Small::On);
    } else {
        let tip = super::inspect::refit_tip(b, sim::maintenance::Refit::Facing, btn_tip, true);
        if b.is_complete() || !dam {
            r.small_button(Some(Icon::Pebbles), Some(btn_lbl), Some(HudAction::Cmd(sim::Command::Refit { building: id, refit: Some(sim::maintenance::Refit::Facing) })), tip, Small::Idle);
        } else {
            r.small_button(Some(Icon::Pebbles), Some(btn_lbl), None, tip.line("Finish the dam first", ""), Small::Idle);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn works_footer(c: &Ctx, u: &mut Ui, id: BuildingId, b: &sim::buildings::Building, upkeep: bool, has_pond: bool, assign_hint: bool, upkeep_hint: bool) {
    let s = c.s;
    let dam = b.kind.is_dam();
    let crew = sim::agents::builders_on(s, id);
    let crew_icon = if dam { super::words::job_icon(sim::jobs::Job::with_duty(sim::content::Duty::Build)) } else { Icon::Beaver };
    u.row(6.0, |r| {
        crew_button(r, crew, crew_icon, if dam { "Builders here" } else { "Diggers here" }, assign_hint);
        upkeep_button(r, upkeep, HudAction::Cmd(sim::Command::SetUpkeep { building: id, on: !upkeep }), if dam { "Menders repair worn cells" } else { "Menders clear silt" }, upkeep_hint);
        face_button(s, r, b);
        pause_button(r, s, id);
        r.spacer();
        if dam || b.kind.is_pond_excavation() {
            let ptip = if has_pond { Tip::name("Pond jobs & leader") } else { Tip::name("Pond jobs & leader").line("No pond yet", "") };
            r.pebble_opt(Icon::Drop, 12.0, has_pond.then_some(HudAction::ManagePond(sim::ponds::pond_of_building(s, id))), if has_pond { Peb::Idle } else { Peb::Faded }).tip(ptip);
        }
        super::costs::page_button(c, r, id);
        remove_button(c, r, id);
    });
}
