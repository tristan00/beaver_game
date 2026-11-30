use super::colony::doing;
use super::panels::{stage_icon, Ctx, RIGHT_W};
use super::ui::*;
use super::words::*;
use super::HudAction;
use crate::flow::Selection;
use crate::icons::Icon;
use bevy::prelude::*;
use sim::buildings::{BuildingId, BuildingKind, Good};
use sim::colony::BeaverId;

#[allow(clippy::too_many_arguments)]
pub(super) fn panel_shell(
    c: &Ctx,
    sel: Selection,
    selected_here: bool,
    portrait: impl FnOnce(&mut Ui),
    title: impl FnOnce(&mut Ui),
    tools: impl FnOnce(&mut Ui),
    divider: bool,
    body: impl FnOnce(&mut Ui),
) -> VNode {
    let pinned = c.hud.pinned.contains(&sel);
    let mut ui = Ui::default();
    ui.node(Node { width: Val::Px(RIGHT_W), flex_direction: FlexDirection::Column, row_gap: Val::Px(8.0), ..default() }, |u| {
        u.row(10.0, |r| {
            portrait(r);
            title(r);
            r.spacer();
            r.row(4.0, |x| {
                tools(x);
                x.pebble(Icon::Pin, 10.0, HudAction::Pin(sel), if pinned { Peb::On } else { Peb::Bare }).tip(Tip::name(if pinned { "Unpin" } else { "Pin" }));
                x.close_button(HudAction::ClosePanel(sel, selected_here), selected_here);
            }).style(|n| n.align_self = AlignSelf::FlexStart);
        });
        if divider { u.rule(); }
        body(u);
    });
    let mut v = ui.nodes.pop().expect("panel_shell");
    panel(&mut v);
    v.node.padding = UiRect::all(Val::Px(12.0));
    v
}

#[allow(clippy::too_many_arguments)]
fn frame(c: &Ctx, sel: Selection, icon: Icon, icon_col: Color, name: String, condition: Option<f32>, tip: Tip, body: impl FnOnce(&mut Ui)) -> VNode {
    panel_shell(
        c, sel, c.sel == sel,
        |r| { r.portrait(icon, icon_col); },
        |r| {
            r.col(7.0, |x| {
                x.bold(name, 16.0, INK);
                if let Some(cond) = condition { x.pips(cond, level_color(cond)); }
            }).tip(tip);
        },
        |_| {},
        true,
        body,
    )
}

pub fn inspector(c: &Ctx, sel: Selection) -> Option<VNode> {
    match sel {
        Selection::Site(id) => {
            let b = c.s.buildings.building(id)?;
            Some(if let Some(d) = b.dam.as_deref() {
                super::dam_panel::dam_panel(c, id, d)
            } else if let Some(k) = b.canal.as_deref() {
                super::canal_panel::canal_panel(c, id, k)
            } else if let Some(k) = b.basin.as_deref() {
                super::basin_panel::basin_panel(c, id, k)
            } else {
                building(c, id)
            })
        }
        Selection::Beaver(id) => Some(beaver(c, id)),
        Selection::Tree(id) => resource(c, id),
        Selection::Field(id) => field(c, id),
        Selection::Wolf(key) => wolf(c, key),
        Selection::Animal(id) => animal(c, id),
        Selection::Cell(_) | Selection::None => None,
    }
}

pub(super) fn job(s: &sim::SimState, b: &sim::colony::Beaver) -> (Icon, Color, &'static str, Option<BuildingId>) {
    use sim::agents::Assignment;
    if !b.can_work() { return (Icon::Kit, REST, "Too young", None); }
    if let Some((bid, _, role)) = s.work.slot_of(b.id) { return (job_icon(role), GOOD, role.name(), Some(bid)); }
    let gatherer = |kind| { let j = sim::jobs::Job::gathering(kind); (job_icon(j), GOOD, j.name(), None) };
    let by_duty = |d| { let j = sim::jobs::Job::with_duty(d); (job_icon(j), GOOD, j.name()) };
    match s.agents.get(b.id).and_then(|a| a.assignment) {
        Some(Assignment::Resource(_, kind) | Assignment::Area(kind, _)) => gatherer(kind),
        Some(Assignment::Mend(target)) => { let (i, c, n) = by_duty(sim::content::Duty::Mend); (i, c, n, target) }
        Some(Assignment::Build(target)) => { let (i, c, n) = by_duty(sim::content::Duty::Build); (i, c, n, target) }
        Some(Assignment::Farm) => { let (i, c, n) = by_duty(sim::content::Duty::Farm); (i, c, n, None) }
        Some(Assignment::Go(_)) => (Icon::Walk, GOOD, "Sent", None),
        Some(Assignment::Work(_)) | None => (Icon::Idle, ACCENT, "Free", None),
    }
}

pub(super) fn activity(s: &sim::SimState, b: &sim::colony::Beaver) -> (Icon, Color, &'static str) {
    use sim::agents::{Task, WorkKind};
    use sim::content::Duty;
    if !b.can_work() { return (Icon::Kit, REST, "Too young to work"); }
    if b.resting { return (Icon::Idle, REST, "Resting"); }
    if let Some(w) = sim::jobs::waiting(s, b.id) {
        use sim::jobs::Wait;
        return match w {
            Wait::Good(g) => (good_icon(g), WARN, good_phrase("Waiting for", g)),
            Wait::Frozen => (Icon::Winter, WARN, "Ground frozen"),
            Wait::StoreFull(g) => (good_icon(g), WARN, "Stores full"),
            Wait::Paused => (Icon::Pause, WARN, "Job paused"),
            Wait::NoWork => (Icon::Idle, WARN, "No work"),
        };
    }
    match s.agents.get(b.id).map(|a| &a.task) {
        Some(Task::Collect { target, .. }) => s.resources.get(*target).map_or((Icon::Walk, GOOD, "Going to gather"), |r| (job_icon(sim::jobs::Job::gathering(r.kind)), GOOD, r.kind.row().doing.as_str())),
        Some(Task::Move { .. }) => (Icon::Haul, GOOD, "Hauling"),
        Some(Task::Work { kind: WorkKind::Build, .. }) => (job_icon(sim::jobs::Job::with_duty(Duty::Build)), GOOD, "Building"),
        Some(Task::Work { kind: WorkKind::Mend, .. }) => (job_icon(sim::jobs::Job::with_duty(Duty::Mend)), GOOD, "Repairing"),
        Some(Task::Work { kind: WorkKind::Dam, .. }) => (building_icon(BuildingKind::dam()), GOOD, "Building the dam"),
        Some(Task::Work { kind: WorkKind::Dig, site, .. }) => {
            if s.buildings.building(*site).is_some_and(|x| x.basin.is_some()) {
                (building_icon(BuildingKind::basin()), GOOD, "Digging a pond")
            } else {
                (building_icon(BuildingKind::canal()), GOOD, "Digging a canal")
            }
        }
        Some(Task::Work { kind: WorkKind::Gate, .. }) => (building_icon(BuildingKind::dam()), GOOD, "Setting a gate"),
        Some(Task::Rest) if !sim::jobs::is_busy(s, b.id) => (Icon::Idle, ACCENT, "Free"),
        Some(Task::Rest) => (Icon::Idle, REST, "Resting"),
        Some(Task::Watch { .. }) => (job_icon(sim::jobs::Job::with_duty(Duty::Watch)), GOOD, "On watch"),
        Some(Task::Raft { .. }) => (Icon::Raft, GOOD, "Rafting"),
        Some(Task::Farm { job, .. }) => match job {
            sim::agents::FarmJob::Gather { .. } => (Icon::Seedling, GOOD, "Gathering seedlings"),
            sim::agents::FarmJob::Deposit { .. } => (Icon::Seedbed, GOOD, "Stocking seedbed"),
            sim::agents::FarmJob::FetchMud { .. } => (Icon::Loam, GOOD, "Fetching mud"),
            sim::agents::FarmJob::Plant { from: Some(_), .. } => (Icon::Seedling, GOOD, "Fetching seedling"),
            sim::agents::FarmJob::Plant { from: None, .. } => (Icon::RolePlanter, GOOD, "Planting"),
            sim::agents::FarmJob::Tend { weed: Some(_), .. } => (Icon::RolePlanter, GOOD, "Weeding field"),
            sim::agents::FarmJob::Tend { weed: None, .. } => (Icon::RolePlanter, GOOD, "Tending field"),
        },
        Some(Task::Idle) | None => match s.work.slot_of(b.id) {
            Some((_, _, role)) => (job_icon(role), GOOD, role.name()),
            None if s.agents.get(b.id).is_some_and(|a| a.assignment.is_some()) => (Icon::Walk, GOOD, "On an order"),
            None => (Icon::Idle, ACCENT, "Free"),
        },
    }
}

fn family_rows(c: &Ctx, u: &mut Ui, residents: &[&sim::colony::Beaver], room: usize) {
    let s = c.s;
    let mut members = residents.to_vec();
    members.sort_by_key(|b| (std::cmp::Reverse(b.stage), b.id.0));
    for b in members {
        let px = match b.stage { sim::colony::Stage::Adult => 22.0, sim::colony::Stage::Yearling => 18.0, sim::colony::Stage::Kit => 14.0 };
        let (icon, col, word) = activity(s, b);
        u.row(8.0, |r| {
            r.node(Node { width: Val::Px(24.0), justify_content: JustifyContent::Center, ..default() }, |t| { t.token(Icon::Beaver, px, Some(doing(s, b))); });
            r.bold(b.name.clone(), 13.0, INK);
            r.spacer();
            if let Some(l) = s.agents.get(b.id).and_then(|a| a.load.as_ref()) {
                r.icon(good_icon(l.good), 14.0, good_color(l.good)).tip(Tip::name("Carrying").line(l.good.name(), num(l.amount)));
            }
            r.icon(icon, 16.0, col).tip(Tip::name(word));
        }).action(HudAction::GoTo(super::NoticeAt::Beaver(b.id))).tip(Tip::titled(Some((stage_icon(b.stage), INK)), b.name.clone()).line(word, ""));
    }
    if residents.len() < room {
        u.row(6.0, |r| for _ in residents.len()..room { r.empty_token(16.0); }).tip(Tip::name("Room").with_value(format!("{}", room - residents.len())));
    }
}

pub(super) fn refit_tip(b: &sim::buildings::Building, refit: sim::maintenance::Refit, title: &str, show_lasts: bool) -> Tip {
    let mut tip = Tip::name(title);
    if show_lasts { tip = tip.line("Lasts", format!("{}×", num(sim::maintenance::lasts(b.kind, refit)))); }
    for (g, a) in sim::maintenance::cost(b, refit).0 { tip.push(TipLine::new(g.name(), num(a)).icon(good_icon(g), good_color(g))); }
    tip
}

fn repair_row(c: &Ctx, u: &mut Ui, id: BuildingId) {
    use sim::maintenance::{self, Refit};
    let s = c.s;
    let Some(b) = s.buildings.building(id).filter(|b| b.is_complete()) else { return };
    u.row(8.0, |r| {
        if let Some(&kind) = s.maintenance.jobs.get(&id) {
            let what = match kind { Refit::Reinforce => "Reinforcing with mud", Refit::Facing => "Facing with pebbles", _ => "Repairing" };
            r.icon(Icon::Hammer, 18.0, GOOD).tip(Tip::name(what));
            r.pebble(Icon::Undo, 12.0, HudAction::Cmd(sim::Command::Refit { building: id, refit: None }), Peb::Idle).tip(Tip::name("Stop").line("Delivered materials come back", ""));
            return;
        }
        let worn = b.condition < 0.98;
        let rlook = if !worn { Peb::Faded } else if b.condition < 0.55 { Peb::Primary } else { Peb::Good };
        let rtip = if worn { refit_tip(b, Refit::Repair, "Repair", false) } else { Tip::name("Repair").line("Full condition", "") };
        r.pebble_opt(Icon::Hammer, 15.0, worn.then_some(HudAction::Cmd(sim::Command::Refit { building: id, refit: Some(Refit::Repair) })), rlook).tip(rtip);
        if !b.reinforced && maintenance::can_reinforce(b.kind) {
            let icon = maintenance::cost(b, Refit::Reinforce).0.last().map_or(Icon::Hammer, |c| good_icon(c.0));
            r.pebble(icon, 15.0, HudAction::Cmd(sim::Command::Refit { building: id, refit: Some(Refit::Reinforce) }), Peb::Idle).tip(refit_tip(b, Refit::Reinforce, "Reinforce with mud", true));
        }
        if !b.pebbled && maintenance::can_pebble(b.kind) {
            r.pebble(Icon::Pebbles, 15.0, HudAction::Cmd(sim::Command::Refit { building: id, refit: Some(Refit::Facing) }), Peb::Idle).tip(refit_tip(b, Refit::Facing, "Face with pebbles", true));
        }
        r.spacer();
        super::costs::page_button(c, r, id);
        let armed = c.hud.remove_armed.is_some_and(|(bid, t)| bid == id && c.now - t <= super::REMOVE_ARM_SECS);
        let tip = if armed {
            Tip::name("Demolish?").line("Click again to destroy", "")
        } else {
            Tip::name("Demolish").line("Stored goods drop to the ground", "")
        };
        r.pebble(Icon::Remove, 13.0, HudAction::RemoveSite(id, true), if armed { Peb::Primary } else { Peb::Idle }).tip(tip);
    });
}

fn site_rows(c: &Ctx, u: &mut Ui, id: BuildingId) -> bool {
    let s = c.s;
    let Some(site) = s.work.place(id).and_then(|pl| pl.site.as_ref()).filter(|_| !s.maintenance.jobs.contains_key(&id)) else { return false };
    let mut tip = Tip::name("Built").line("Labour", format!("{} / {}", num(site.labour_done), num(site.labour_needed)));
    let (crew, rate) = sim::agents::site_crew(s, id);
    if crew > 0 && rate > 0.0 { tip = tip.line("Builders", format!("{crew}")).line("A day", num(rate)).line("Done in", days((site.labour_needed - site.labour_done).max(0.0) / rate)); }
    u.row(8.0, |r| { r.icon(Icon::Hammer, 16.0, MUTED); r.ticks(site.fraction(), 10, 200.0, 12.0, ACCENT); r.spacer(); cancel_build(r, s, id); }).tip(tip);
    u.row(14.0, |r| {
        for &(g, need) in &site.needed {
            let got = need - site.missing(g);
            r.row(4.0, |x| { x.icon(good_icon(g), 16.0, good_color(g)); x.bold(format!("{}/{}", got.round() as i64, need.round() as i64), 13.0, if site.missing(g) > 0.0 { WARN } else { INK }); })
                .tip(Tip::name(g.name()).line("Delivered of needed", ""));
        }
    });
    true
}

fn toggle_row(u: &mut Ui, icon: Icon, on: bool, tip: Tip, action: HudAction, off_word: &str, on_word: &str) {
    u.row(8.0, |r| {
        r.icon(icon, 17.0, if on { GOOD } else { MUTED }).tip(tip);
        r.spacer();
        r.pebble(if on { Icon::Pause } else { Icon::Play }, 11.0, action, if on { Peb::Good } else { Peb::Idle }).tip(Tip::name(if on { off_word } else { on_word }));
    });
}

fn building(c: &Ctx, id: BuildingId) -> VNode {
    let s = c.s;
    let b = s.buildings.building(id).expect("building");
    let residents: Vec<_> = if b.is_home_ready() { s.colony.beavers.iter().filter(|x| x.lodge == Some(id)).collect() } else { Vec::new() };
    let name = if b.is_home_ready() {
        s.colony.lodge_family(id).and_then(|f| s.colony.family(f)).map_or_else(|| b.kind.spec().name.to_string(), |f| f.name.clone())
    } else {
        b.kind.spec().name.to_string()
    };
    let made = if b.pebbled { "Pebble faced" } else if b.reinforced { "Mud reinforced" } else { b.kind.spec().cost.first().map_or("", |c| c.0.name()) };
    let mut tip = Tip::titled(Some((building_icon(b.kind), INK)), b.kind.spec().name.as_str()).line(made, format!("{:.0}%", b.condition * 100.0));
    if let Some(w) = sim::maintenance::wear(s, b) {
        tip = tip.line("Wear", format!("{:.2}%/day", w.per_day() * 100.0)).line("Base", format!("{:.2}%/day", w.base * 100.0));
        for (label, f, op) in [("Cold", w.cold, "×"), ("Flooded", w.flooded, "×"), ("Mud reinforced", w.reinforced, "÷"), ("Pebble faced", w.pebbled, "÷")] {
            if (f - 1.0).abs() > 0.005 { tip = tip.line(label, format!("{op}{f:.2}")); }
        }
    }
    frame(c, Selection::Site(id), building_icon(b.kind), MUD, name, b.is_complete().then_some(b.condition), tip, |u| {
        let building = site_rows(c, u, id);
        let pid = sim::ponds::pond_of_building(s, id);
        if b.is_complete() && !b.kind.is_home() && pid.dam().is_some() {
            u.row(6.0, |r| {
                r.icon(Icon::Drop, 13.0, WATER);
                r.text(sim::ponds::pond_name(s, pid), 12.0, MUTED).action(HudAction::ManagePond(pid)).tip(Tip::name("Open pond"));
            });
        }
        if b.kind.is_home() {
            if b.is_complete() {
                let can_migrate = residents.is_empty() || !super::colony::empty_lodges(s).is_empty();
                let tip = if can_migrate { Tip::name("Migrate") } else { Tip::name("Migrate").line("No empty lodge", "") };
                u.row(6.0, |r| {
                    if pid.dam().is_some() {
                        r.icon(Icon::Drop, 13.0, WATER);
                        r.text(sim::ponds::pond_name(s, pid), 12.0, MUTED).action(HudAction::ManagePond(pid)).tip(Tip::name("Open pond"));
                    }
                    r.spacer();
                    r.small_button(Some(Icon::Walk), Some("Migrate"), can_migrate.then_some(HudAction::Overlay(Some(super::Overlay::Colony(super::ColonyTab::Families)))), tip, Small::Idle);
                });
                family_rows(c, u, &residents, sim::colony::LODGE_CAPACITY);
                u.row(6.0, |r| {
                    r.spacer();
                    r.pebble(Icon::Journal, 13.0, HudAction::Overlay(Some(super::Overlay::Ledger(super::LedgerView::lodge(id)))), if c.hud.detail() == Some(super::Detail::Lodge(id)) { Peb::On } else { Peb::Idle }).tip(Tip::name("Family page in Ledger").line("Who lives here, and the family tree", ""));
                });
            } else if !building { u.empty_token(22.0).tip(Tip::name("No family yet")); }
        }
        if !b.is_complete() { return; }
        super::costs::upkeep_row(c, u, id);
        if b.kind.docks_rafts() {
            let pid = sim::ponds::pond_of_building(s, id);
            let docks = sim::raft_landing::docks(s, b);
            let rafts: Vec<_> = s.fleet.rafts.iter().filter(|r| r.raft_landing == id).collect();
            let active = rafts.iter().filter(|r| r.hauler.is_some()).count();
            let mut linked_ponds: Vec<sim::ponds::PondId> = s.buildings.buildings.iter()
                .filter(|o| o.id != id && o.is_complete() && o.kind.docks_rafts() && sim::raft_landing::joined(s, id, o.id))
                .map(|o| sim::ponds::pond_of_building(s, o.id))
                .filter(|&p| p != pid)
                .collect();
            linked_ponds.sort();
            linked_ponds.dedup();
            u.rule();
            u.row(8.0, |r| {
                r.icon(Icon::Raft, 15.0, if docks.is_empty() { WARN } else { WATER });
                r.bold(format!("{active}/{} sailing", rafts.len()), 12.0, if docks.is_empty() { WARN } else { INK });
                r.spacer();
                r.text(if docks.is_empty() { "No deep water".into() } else { format!("{} linked", linked_ponds.len()) }, 11.0, if docks.is_empty() { WARN } else if !linked_ponds.is_empty() { GOOD } else { MUTED });
            });
            if !linked_ponds.is_empty() {
                let names: Vec<_> = linked_ponds.iter().map(|&p| sim::ponds::pond_label(s, p)).collect();
                u.text(format!("Routes: {}", names.join(", ")), 11.0, MUTED);
            }
            for rf in &rafts {
                if let Some(who) = rf.hauler {
                    let who_name = s.colony.beaver(who).map_or_else(|| "Rafter".into(), |x| x.name.clone());
                    let cargo = s.agents.get(who).and_then(|a| match a.task {
                        sim::agents::Task::Raft { good, from, to, .. } => Some((good, sim::ponds::pond_label(s, sim::ponds::pond_of_building(s, from)), sim::ponds::pond_label(s, sim::ponds::pond_of_building(s, to)))),
                        _ => None,
                    });
                    u.row(6.0, |r| {
                        r.icon(Icon::Raft, 13.0, WATER);
                        r.text(who_name, 11.0, INK);
                        r.spacer();
                        if let Some((g, src, dst)) = cargo {
                            r.icon(good_icon(g), 13.0, good_color(g));
                            r.text(format!("{src} → {dst}"), 11.0, MUTED);
                        }
                    }).action(HudAction::GoTo(super::NoticeAt::Beaver(who)));
                }
            }
            let flows: Vec<_> = sim::raft_landing::flow_edges(s).into_iter().filter(|f| f.from_pond == pid || f.to_pond == pid).take(5).collect();
            for f in flows {
                let (dir, other, col) = if f.from_pond == pid { ("→", f.to_pond, WARN) } else { ("←", f.from_pond, GOOD) };
                u.row(5.0, |r| {
                    r.bold(dir, 11.0, col);
                    r.icon(good_icon(f.good), 13.0, good_color(f.good));
                    r.text(sim::ponds::pond_label(s, other), 11.0, INK);
                    r.spacer();
                    r.bold(format!("{}", f.amount.round() as i64), 11.0, good_color(f.good));
                }).action(HudAction::GoTo(super::NoticeAt::Pond(other)));
            }
            u.row(6.0, |r| {
                let on = c.lens == super::MapLens::Rafts;
                r.small_button(Some(Icon::Raft), Some("Rafts map"), Some(HudAction::SetLens(if on { super::MapLens::World } else { super::MapLens::Rafts })), Tip::name("Show raft routes").key("F6"), if on { Small::On } else { Small::Idle });
                r.spacer();
                r.small_button(Some(Icon::Ledger), Some("Manage rafts"), Some(HudAction::OpenRafts), Tip::name("Open Rafts in Ledger"), Small::Idle);
            });
        }
        if b.kind.balances() || b.kind.balances_rafts() {
            let on = s.work.balanced.contains(&id);
            let (icon, tip) = if b.kind.balances_rafts() {
                (Icon::Raft, Tip::name("Balance ponds").line("Rafters balance goods across connected docks", ""))
            } else {
                (Icon::Haul, Tip::name("Balance stores").line("Haulers balance stores in this pond", ""))
            };
            toggle_row(u, icon, on, tip, HudAction::Cmd(sim::Command::SetBalance { building: id, on: !on }), "Stop balancing", "Balance");
        }
        if sim::agents::is_store(b.kind) {
            let cap = b.kind.spec().capacity.max(1.0);
            for g in Good::all().filter(|&g| sim::agents::accepts(b.kind, g)) {
                let have = s.buildings.stores.stock_of(id, g);
                u.row(10.0, |r| { r.icon(good_icon(g), 18.0, good_color(g)); r.ticks(have / cap, 8, 170.0, 12.0, ACCENT); r.spacer(); r.bold(format!("{}", have.round() as i64), 14.0, INK); })
                    .tip(Tip::name(g.name()).with_value(format!("{} / {}", have.round() as i64, cap.round() as i64)));
            }
            let on = s.work.fills.contains(&id);
            toggle_row(u, Icon::Up, on, Tip::name("Fill").line("Haulers bring it from stores in this pond", ""), HudAction::Cmd(sim::Command::FillStore { store: id, on: !on }), "Stop filling", "Fill");
        }
        if b.kind.is_seedbed() {
            seedbed_rows(c, u, id);
        }
        if let Some(pl) = s.work.place(id).filter(|pl| !pl.slots.is_empty() && pl.site.is_none() && !b.kind.is_waterworks()) {
            u.rule();
            u.row(8.0, |r| {
                for sl in &pl.slots {
                    match sl.beaver.and_then(|w| s.colony.beaver(w)) {
                        Some(bv) => { r.token(Icon::Beaver, 22.0, Some(GOOD)).action(HudAction::GoTo(super::NoticeAt::Beaver(bv.id))).tip(Tip::titled(Some((stage_icon(bv.stage), INK)), bv.name.clone()).line(sl.role.name(), "")); }
                        None => { r.empty_token(22.0).tip(Tip::name("Nobody yet").line(sl.role.name(), "")); }
                    }
                }
                r.spacer();
                r.pebble(Icon::Minus, 10.0, HudAction::Cmd(sim::Command::StaffBuilding { building: id, delta: -1 }), if pl.filled() > 0 { Peb::Idle } else { Peb::Faded }).tip(Tip::name("Free a beaver"));
                r.pebble(Icon::Plus, 10.0, HudAction::Cmd(sim::Command::StaffBuilding { building: id, delta: 1 }), if sim::jobs::add_beaver_check(s, id).is_ok() { Peb::Idle } else { Peb::Faded }).tip(super::add_beaver_tip(s, id));
            });
        }
        repair_row(c, u, id);
    })
}

fn beaver(c: &Ctx, id: BeaverId) -> VNode {
    let (s, sel) = (c.s, Selection::Beaver(id));
    let Some(b) = s.colony.beaver(id) else { return frame(c, sel, Icon::Beaver, MUTED, "-".into(), None, Tip::name("Gone"), |_| {}); };
    let name = full_name(s, id, &b.name);
    let tip = Tip::titled(Some((stage_icon(b.stage), INK)), name.clone()).line("Age", span(b.age_days as f64)).line("Health", format!("{:.0}", b.health * 100.0));
    frame(c, sel, Icon::Beaver, FUR, name, Some(b.health), tip, |u| {
        let ((job_i, job_col, job_name, place), (now_i, now_col, now_name)) = (job(s, b), activity(s, b));
        u.row(10.0, |r| {
            r.node(Node { width: Val::Px(40.0), height: Val::Px(40.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, flex_shrink: 0.0, ..default() }, |p| { p.icon(job_i, 26.0, job_col); })
                .skin(Skin::Portrait).tip(Tip::name(job_name));
            r.col(4.0, |x| { x.bold(job_name, 14.0, job_col); if now_i != job_i { x.icon(now_i, 14.0, now_col).tip(Tip::name(now_name)); } });
            if let Some(bb) = place.and_then(|bid| s.buildings.building(bid)) {
                r.pebble(building_icon(bb.kind), 14.0, HudAction::GoTo(super::NoticeAt::Building(bb.id)), Peb::Idle).tip(Tip::name(bb.kind.spec().name.as_str()).line("Show", ""));
            }
            r.spacer();
            if let Some(l) = s.agents.get(id).and_then(|a| a.load.as_ref()) {
                r.row(4.0, |x| { x.icon(good_icon(l.good), 16.0, good_color(l.good)); x.bold(num(l.amount), 13.0, INK); }).tip(Tip::name("Carrying").line(l.good.name(), num(l.amount)));
            }
        });
        u.rule();
        let pid = sim::ponds::pond_of_beaver(s, id);
        let is_leader = pid.dam().is_some() && s.ponds.leaders.get(&pid) == Some(&id);
        if pid.dam().is_some() {
            u.row(6.0, |r| {
                r.icon(Icon::Drop, 13.0, WATER);
                r.text(sim::ponds::pond_name(s, pid), 11.0, MUTED).action(HudAction::ManagePond(pid)).tip(Tip::name("Open pond"));
                if is_leader { r.bold("Leader", 11.0, ACCENT); }
            });
        }
        if !b.genetic_traits.is_empty() || b.outbred {
            u.row(6.0, |r| { super::life::genetic_icons(r, b, 15.0); })
                .style(|n| { n.flex_wrap = FlexWrap::Wrap; n.row_gap = Val::Px(2.0); });
        }
        if !b.epithets.is_empty() {
            u.row(6.0, |r| { super::life::epithet_icons(r, b, 15.0); })
                .style(|n| { n.flex_wrap = FlexWrap::Wrap; n.row_gap = Val::Px(2.0); });
        }
        let (n, rates) = (&b.needs, s.beaver_rates(id));
        for (icon, col, v, tip) in [
            (good_icon(Good::food()), good_color(Good::food()), n.food, rates.as_ref().map_or_else(|| Tip::name(Good::food().name()).with_value(format!("{:.0}", n.food * 100.0)), |r| super::life::food_tip(b, r))),
            (Icon::Idle, REST, n.rest, rates.as_ref().map_or_else(|| Tip::name("Rest").with_value(format!("{:.0}", n.rest * 100.0)), |r| super::life::rest_tip(b, r))),
            (Icon::Home, MUD, n.safety, rates.as_ref().map_or_else(|| Tip::name("Safety").with_value(format!("{:.0}", n.safety * 100.0)), |r| super::life::safety_tip(b, r))),
        ] { u.row(10.0, |r| { r.icon(icon, 16.0, col); r.pips(v, level_color(v)); }).tip(tip); }
        u.rule();
        u.row(8.0, |r| {
            r.node(Node { flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, flex_grow: 1.0, flex_shrink: 1.0, min_width: Val::Px(0.0), column_gap: Val::Px(8.0), row_gap: Val::Px(4.0), align_items: AlignItems::Center, ..default() }, |r| {
                if let Some(f) = s.colony.family(b.family) { r.icon(Icon::Home, 16.0, MUD).tip(Tip::name(f.name.clone())); }
                if let Some(m) = b.mate.and_then(|m| s.colony.beaver(m)) { r.token(Icon::Beaver, 20.0, None).action(HudAction::GoTo(super::NoticeAt::Beaver(m.id))).tip(Tip::name(m.name.clone()).line("Mate", "")); }
                for k in s.colony.beavers.iter().filter(|k| k.stage != sim::colony::Stage::Adult && (k.mother == Some(id) || k.father == Some(id))) {
                    r.token(Icon::Beaver, 14.0, None).action(HudAction::GoTo(super::NoticeAt::Beaver(k.id))).tip(Tip::name(k.name.clone()).line("Young", ""));
                }
                if let Some(p) = &b.pregnancy { r.icon(Icon::Kit, 14.0, GOOD); r.bold(format!("{:.0}d", (p.due_day - s.time_days).max(0.0)), 12.0, INK).tip(Tip::name(format!("{} kits on the way", p.litter))); }
            });
            if sim::jobs::is_busy(s, id) {
                r.pebble(Icon::Minus, 11.0, HudAction::Cmd(sim::Command::Assign { who: vec![id], to: None, queue: false }), Peb::Idle).tip(Tip::name("Free"));
            }
            r.pebble(Icon::Journal, 13.0, HudAction::Overlay(Some(super::Overlay::Ledger(super::LedgerView::beaver(id)))), if c.hud.detail() == Some(super::Detail::Beaver(id)) { Peb::On } else { Peb::Idle }).tip(Tip::name("Details in Ledger").line("Life, traits, family, skills", ""));
            r.pebble(Icon::Follow, 13.0, HudAction::Follow(id), if c.hud.follow == Some(id) { Peb::On } else { Peb::Idle }).tip(Tip::name("Follow"));
        });
    })
}

fn stage_name(st: sim::forestry::TreeStage) -> &'static str {
    use sim::forestry::TreeStage::*;
    match st { Seedling => "Seedling", Young => "Young", Mature => "Mature", Old => "Old", Snag => "Dead" }
}

fn water_status(aquatic: bool, gb: sim::fields::GrowthBreakdown) -> (Icon, Color, &'static str) {
    if aquatic {
        (Icon::WaterPlant, if gb.irrigated { WATER } else { WARN }, if gb.irrigated { "Calm water" } else { "Low water" })
    } else if gb.irrigated {
        (Icon::Irrigated, WATER, "Irrigated")
    } else if gb.moist {
        (Icon::Drop, GOOD, "Moist ground")
    } else {
        (Icon::DrySummer, WARN, "Dry ground")
    }
}

fn field_bonus_rows(u: &mut Ui, aquatic: bool, gb: sim::fields::GrowthBreakdown) {
    let (wi, wc, wt) = water_status(aquatic, gb);
    let loam_x = 1.0 + gb.loam_avg * sim::fields::LOAM_BONUS;
    let tend_x = 1.0 + gb.tended * sim::fields::TENDED_BONUS;
    let mut tip = Tip::name("Field growth").with_value(format!("×{:.2}", gb.total)).line(wt, format!("×{:.2}", gb.water_x));
    if !aquatic { tip = tip.line("Mixed soil", format!("×{loam_x:.2}")); }
    tip = tip.line("Tended", format!("×{tend_x:.2}"));
    u.row(8.0, |r| {
        r.icon(Icon::Field, 16.0, ACCENT);
        r.text("Field", 13.0, INK);
        r.spacer();
        r.icon(wi, 14.0, wc).tip(Tip::name(wt).with_value(format!("×{:.2}", gb.water_x)));
        if !aquatic {
            r.icon(Icon::Loam, 14.0, if gb.loam_avg > 0.01 { MUD } else { MUTED })
                .tip(Tip::name("Mixed soil").with_value(format!("+{:.0}%", gb.loam_avg * sim::fields::LOAM_BONUS * 100.0)));
        }
        r.icon(Icon::RolePlanter, 14.0, if gb.tended > 0.01 { GOOD } else { MUTED })
            .tip(Tip::name("Tended").with_value(format!("+{:.0}%", gb.tended * sim::fields::TENDED_BONUS * 100.0)));
        r.bold(format!("×{:.2}", gb.total), 13.0, GOOD);
    }).tip(tip);
}

fn yield_row(u: &mut Ui, sticks: f32, food: f32, tip: Tip) {
    u.row(14.0, |r| {
        for (g, a) in [(sim::resources::ResourceKind::felled().yields()[0], sticks), (Good::food(), food)] {
            if a > 0.0 { r.row(4.0, |x| { x.icon(good_icon(g), 16.0, good_color(g)); x.bold(num(a), 13.0, INK); }); }
        }
    }).tip(tip);
}

fn resource(c: &Ctx, id: sim::resources::ResourceId) -> Option<VNode> {
    use sim::forestry::{self, TreeStage};
    let (s, r, sel) = (c.s, c.s.resources.get(id)?, Selection::Tree(id));
    let ti = resource_icon(sim::resources::ResourceKind::tree());
    if r.kind.is_tree() {
        let (sp, stage, drown) = (r.species?, r.stage()?, forestry::drowning(s, r));
        let mut tip = Tip::titled(Some((ti, GOOD)), sp.name()).line(stage_name(stage), "");
        if stage != TreeStage::Snag { tip = tip.line("Age", span(r.age_days as f64)); }
        let name = if stage == TreeStage::Snag { format!("Dead {}", sp.name().to_lowercase()) } else { sp.name().into() };
        let field_gb = sim::fields::cell_breakdown(s, r.cell, sim::fields::Species::Tree(sp));
        return Some(frame(c, sel, ti, if stage == TreeStage::Snag { MUTED } else { GOOD }, name, drown.map(|d| 1.0 - d), tip, |u| {
            if let Some((next, left)) = forestry::days_to_next_stage(s, r) {
                let (from, to) = match stage { TreeStage::Seedling => (0.0, forestry::YOUNG_AGE), TreeStage::Young => (forestry::YOUNG_AGE, forestry::MATURE_AGE), _ => (forestry::MATURE_AGE, forestry::OLD_AGE) };
                let mut grow = Tip::name(format!("{} in", stage_name(next))).with_value(days(left));
                if (sp.spec().growth - 1.0).abs() > 0.005 { grow = grow.line("Species", format!("×{}", num(sp.spec().growth))); }
                if let Some((_, gb)) = field_gb {
                    let (_, _, wt) = water_status(false, gb);
                    grow = grow.line(wt, format!("×{:.2}", gb.water_x));
                    if gb.loam_avg > 0.01 { grow = grow.line("Mixed soil", format!("×{:.2}", 1.0 + gb.loam_avg * sim::fields::LOAM_BONUS)); }
                    if gb.tended > 0.01 { grow = grow.line("Tended", format!("×{:.2}", 1.0 + gb.tended * sim::fields::TENDED_BONUS)); }
                } else {
                    let g = forestry::ground_growth(s, r.cell);
                    if (g - 1.0).abs() > 0.005 { grow = grow.line("Ground", format!("×{}", num(g))); }
                }
                if sim::calendar::Season::at(s.time_days) == sim::calendar::Season::Winter { grow = grow.line("Winter", "×0"); }
                u.row(8.0, |x| { x.icon(Icon::Hourglass, 16.0, MUTED); x.ticks((r.age_days - from) / (to - from), 10, 170.0, 12.0, GOOD); x.spacer(); x.bold(days(left), 13.0, INK); }).tip(grow);
            }
            if let Some((_, gb)) = field_gb {
                field_bonus_rows(u, false, gb);
            }
            if let Some((logs, branches, bark)) = stage.fell_yield(sp) {
                yield_row(u, logs + branches, bark, Tip::name("Felled now").line(sim::resources::ResourceKind::felled().yields()[0].name(), num(logs + branches)).line(Good::food().name(), num(bark)).line("Felling work", format!("×{}", num(sp.spec().fell_work))));
            } else {
                u.row(8.0, |x| { x.icon(ti, 16.0, MUTED); }).tip(Tip::name("Too young to fell"));
            }
            let (depth, limit) = (s.water.depth.get(r.cell.0, r.cell.1).copied().unwrap_or(0.0), sp.spec().max_depth);
            let mut wtip = Tip::name(if drown.is_some() { "Drowning" } else { "Water" }).line("Here", format!("{depth:.2} m")).line("Stands up to", format!("{} m", num(limit)));
            if let Some(d) = drown { wtip = wtip.line("Dies in", days((1.0 - d) * forestry::drown_days(stage, sp))); }
            u.row(8.0, |x| {
                match drown {
                    Some(d) => { x.icon(Icon::Flood, 16.0, BAD); x.ticks(d, 10, 170.0, 12.0, BAD); }
                    None => { x.icon(Icon::Drop, 16.0, WATER); x.ticks((depth / limit).min(1.0), 10, 170.0, 12.0, WATER); }
                }
                x.spacer();
                x.bold(format!("{} m", num(limit)), 13.0, INK);
            }).tip(wtip);
        }));
    }
    if r.kind.is_felled() {
        let name = r.species.map_or_else(|| resource_name(r.kind).into(), |t| format!("Felled {}", t.name().to_lowercase()));
        return Some(frame(c, sel, ti, MUD, name, None, Tip::name(resource_name(r.kind)), |u| yield_row(u, r.amount + r.branches, r.bark, Tip::name("Left to gather"))));
    }
    let good = r.kind.yields().first().copied().unwrap_or(Good::food());
    let mut amount = Tip::name(good.name()).with_value(format!("{} / {}", num(r.amount), num(r.max_amount)));
    if r.kind.is_food_plant() {
        let growth = s.water.sky.vegetation_growth(s.time_days);
        let boost = r.plant.and_then(|p| s.fields.plant_boost(r.cell, p)).unwrap_or(1.0);
        amount = amount.line("A day", format!("{:+.2}", sim::resources::plant_regrow(r, growth) * boost - sim::resources::plant_decay(growth) * r.amount));
        if (boost - 1.0).abs() > 0.005 { amount = amount.line("Field", format!("×{boost:.2}")); }
        if !r.wet { amount = amount.line("Dry ground", "×0"); } else if (growth - 1.0).abs() > 0.005 { amount = amount.line("Season", format!("×{growth:.2}")); }
    } else if r.kind.flowing() {
        amount = if r.wet { amount.line("A day", format!("+{:.2}", sim::resources::RIVER_MUD_PER_DAY)) } else { amount.line("Not flowing", "×0") };
    }
    let name = r.plant.map_or(resource_name(r.kind), |p| p.name());
    let plant_gb = r.plant.and_then(|p| sim::fields::cell_breakdown(s, r.cell, sim::fields::Species::Plant(p)).map(|(_, gb)| (p.aquatic(), gb)));
    Some(frame(c, sel, resource_icon(r.kind), good_color(good), name.into(), None, Tip::name(name), |u| {
        u.row(8.0, |x| { x.icon(good_icon(good), 16.0, good_color(good)); x.ticks(r.amount / r.max_amount.max(0.01), 10, 170.0, 12.0, ACCENT); x.spacer(); x.bold(num(r.amount), 13.0, INK); }).tip(amount);
        if let Some((aq, gb)) = plant_gb { field_bonus_rows(u, aq, gb); }
    }))
}

fn line(u: &mut Ui, icon: Icon, col: Color, words: impl Into<String>, value: String) -> &mut VNode {
    u.row(8.0, |x| { x.icon(icon, 16.0, col); x.text(words, 13.0, INK); x.spacer(); x.bold(value, 13.0, INK); })
}

fn animal(c: &Ctx, id: u32) -> Option<VNode> {
    let (s, a) = (c.s, c.s.wildlife.get(id)?);
    let ((icon, doing), name) = (animal_doing(a), animal_name(a.kind));
    let tip = Tip::titled(Some((animal_icon(a.kind), INK)), name).line(if a.kind.prey() { "Prey for wolves" } else { "Flies from wolves" }, "");
    Some(frame(c, Selection::Animal(id), animal_icon(a.kind), FUR, name.into(), None, tip, |u| {
        line(u, icon, MUTED, doing, if a.pace > 0.0 { format!("{}/d", num(a.pace)) } else { String::new() }).tip(Tip::name(doing).line("Cells a day", num(a.pace)));
        line(u, good_icon(Good::food()), good_color(Good::food()), "Eats", format!("{}/d", num(a.kind.appetite()))).tip(Tip::name("Eats while feeding").line("Food a day", num(a.kind.appetite())));
        if !matches!(a.doing, sim::wildlife::Doing::Leave | sim::wildlife::Doing::Caught) {
            line(u, Icon::Hourglass, MUTED, "Moves on in", days((a.leave_by - s.time_days) as f32)).tip(Tip::name("Wanders off the map"));
        }
    }))
}

fn wolf(c: &Ctx, id: u32) -> Option<VNode> {
    use sim::predators::{Prey, WolfState};
    let (s, w) = (c.s, c.s.predators.wolf(id)?);
    let beaver = |id| s.colony.beaver(id).map_or_else(|| "a beaver".into(), |b| b.name.clone());
    let prey = |id| s.wildlife.get(id).map_or("animal", |a| animal_name(a.kind)).to_lowercase();
    let (icon, col, doing) = match w.state {
        WolfState::Roam => (Icon::Walk, MUTED, "Roaming".into()),
        WolfState::Pursue { prey: Prey::Beaver(target), .. } => (Icon::Fast2, BAD, format!("Charging {}", beaver(target))),
        WolfState::Attack { prey: Prey::Beaver(target), .. } => (Icon::Cross, BAD, format!("Killing {}", beaver(target))),
        WolfState::Pursue { prey: Prey::Animal(animal), .. } => (Icon::Fast2, WARN, format!("Hunting a {}", prey(animal))),
        WolfState::Attack { prey: Prey::Animal(animal), .. } => (good_icon(Good::food()), WARN, format!("Eating a {}", prey(animal))),
        WolfState::Leave => (Icon::Walk, MUTED, "Leaving".into()),
    };
    Some(frame(c, Selection::Wolf(id), Icon::Wolf, BAD, "Wolf".into(), None, Tip::titled(Some((Icon::Wolf, BAD)), "Wolf").line("Hunts beavers on land", ""), |u| {
        line(u, icon, col, doing, if w.pace > 0.0 { format!("{}/d", num(w.pace)) } else { String::new() });
        if w.state != WolfState::Leave { line(u, Icon::Hourglass, MUTED, "Leaves in", days((w.leave_by - s.time_days) as f32)).tip(Tip::name("Heads off the map")); }
        line(u, Icon::Focus, MUTED, "Sees", format!("{} cells", num(sim::predators::WOLF_SIGHT))).tip(Tip::name("Sight").line("Circle on the map", ""));
    }))
}

fn seedbed_rows(c: &Ctx, u: &mut Ui, id: BuildingId) {
    let s = c.s;
    let species = s.fields.seedbed_species(id);
    u.rule();
    u.row(6.0, |r| {
        r.icon(Icon::Seedling, 15.0, GOOD);
        r.bold("Seed stock", 12.0, INK);
        r.spacer();
        r.text(format!("{}/{}", s.fields.total_stock(id), sim::fields::SEEDBED_CAPACITY), 11.0, MUTED);
    });
    if species.is_empty() {
        u.text("Empty", 11.0, MUTED);
    } else {
        for (sp, have) in species {
            let wild = sim::fields::wild_count(s, sp);
            u.row(6.0, |r| {
                r.icon(species_icon(sp), 15.0, species_color(sp));
                r.text(sp.name(), 12.0, INK);
                r.spacer();
                r.bold(format!("{have}"), 12.0, if have > 0 { INK } else { MUTED });
            }).tip(Tip::titled(Some((species_icon(sp), species_color(sp))), sp.name())
                .line("Stored here", format!("{have}"))
                .line("Wild available", format!("{wild}")));
        }
    }
}

fn field(c: &Ctx, id: sim::fields::FieldId) -> Option<VNode> {
    let s = c.s;
    let f = s.fields.get(id)?;
    let planted = sim::fields::planted_count(s, f);
    let total = f.cells.len().max(1);
    let gb = sim::fields::growth_breakdown(s, f);
    let (wi, wc, wt) = water_status(f.species.aquatic(), gb);
    let mut gtip = Tip::name("Growth speed").with_value(format!("×{:.2}", gb.total)).line(wt, format!("×{:.2}", gb.water_x));
    if !f.species.aquatic() {
        gtip = gtip.line("Mixed soil", format!("×{:.2}", 1.0 + gb.loam_avg * sim::fields::LOAM_BONUS));
    }
    gtip = gtip.line("Tended", format!("×{:.2}", 1.0 + gb.tended * sim::fields::TENDED_BONUS));

    let sel = Selection::Field(id);
    Some(panel_shell(
        c, sel, c.sel == sel,
        |r| { r.portrait(Icon::Field, ACCENT); },
        |r| {
            r.col(4.0, |x| {
                x.bold("Field", 15.0, INK);
                x.row(5.0, |s| {
                    s.icon(species_icon(f.species), 13.0, species_color(f.species));
                    s.text(format!("{} · {planted}/{} · ×{:.2}", f.species.name(), f.cells.len(), gb.total), 12.0, GOOD);
                });
            }).tip(gtip);
        },
        |r| {
            r.pebble(Icon::Seedbed, 12.0, HudAction::GoTo(super::NoticeAt::Building(f.seedbed)), Peb::Idle)
                .tip(Tip::name("Open seedbed"));
            r.pebble(Icon::Remove, 12.0, HudAction::RemoveField(id), Peb::Idle)
                .tip(Tip::name("Remove field").line("Planted trees and plants stay", ""));
        },
        true,
        |u| {
            u.row(8.0, |r| {
                r.icon(species_icon(f.species), 15.0, species_color(f.species));
                r.ticks(planted as f32 / total as f32, 10, 170.0, 12.0, GOOD);
                r.spacer();
                r.bold(format!("{planted}/{}", f.cells.len()), 12.0, INK);
            }).tip(Tip::name("Planted").with_value(format!("{planted} / {}", f.cells.len())));
            let mut wtip = Tip::name(wt).line("Growth", format!("×{:.2}", gb.water_x));
            if !f.species.aquatic() && !gb.irrigated {
                wtip = wtip.line("Dig a canal beside this field to irrigate", "");
            }
            line(u, wi, wc, wt, format!("×{:.2}", gb.water_x)).tip(wtip);
            if !f.species.aquatic() {
                u.row(8.0, |r| {
                    r.icon(Icon::Loam, 15.0, MUD);
                    r.text("Mixed soil", 12.0, INK);
                    r.spacer();
                    r.ticks(gb.loam_avg, 8, 95.0, 10.0, MUD);
                    r.bold(format!("{:.0}%", gb.loam_avg * 100.0), 12.0, INK);
                }).tip(Tip::name("Mixed soil")
                    .line("Planters mix colony mud into furrows", "")
                    .line("Bonus", format!("+{:.0}%", gb.loam_avg * sim::fields::LOAM_BONUS * 100.0)));
            }
            u.row(8.0, |r| {
                r.icon(Icon::RolePlanter, 15.0, GOOD);
                r.text("Tended", 12.0, INK);
                r.spacer();
                r.ticks(gb.tended, 8, 95.0, 10.0, GOOD);
                r.bold(format!("{:.0}%", gb.tended * 100.0), 12.0, INK);
            }).tip(Tip::name("Tended")
                .line("Planters weed and maintain this field", "")
                .line("Bonus", format!("+{:.0}%", gb.tended * sim::fields::TENDED_BONUS * 100.0)));
            let stock = s.fields.stock(f.seedbed, f.species);
            let wild = sim::fields::wild_count(s, f.species);
            line(u, Icon::Seedling, GOOD, "Seed stock", format!("{stock}"))
                .tip(Tip::name("Seed stock")
                    .line("In tending seedbed", format!("{stock}"))
                    .line("Wild starts on map", format!("{wild}")));
            u.rule();
            let opts: [(sim::fields::HarvestAt, &str, &str); 4] = if f.species.is_tree() {
                [
                    (sim::fields::HarvestAt::Early, "Young", "Fell young trees (240d+)"),
                    (sim::fields::HarvestAt::Mature, "Mature", "Fell mature trees (1080d+)"),
                    (sim::fields::HarvestAt::Full, "Old", "Fell old trees (5400d+)"),
                    (sim::fields::HarvestAt::Never, "Hold", "Do not fell automatically"),
                ]
            } else {
                [
                    (sim::fields::HarvestAt::Early, "Any", "Harvest once grown"),
                    (sim::fields::HarvestAt::Mature, "75%", "Harvest at 75% food or more"),
                    (sim::fields::HarvestAt::Full, "Full", "Harvest when full (95%+)"),
                    (sim::fields::HarvestAt::Never, "Hold", "Do not harvest automatically"),
                ]
            };
            u.row(4.0, |r| {
                r.text("Harvest", 12.0, MUTED);
                r.spacer();
                for (h, lbl, desc) in opts {
                    super::ledger::chip(r, lbl, f.harvest == h, HudAction::Cmd(sim::Command::SetFieldHarvest { field: id, harvest: h }))
                        .tip(Tip::name(lbl).line(desc, ""));
                }
            });
        },
    ))
}
