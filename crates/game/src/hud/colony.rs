use super::panels::{stage_icon, Ctx};
use super::ui::*;
use super::words::*;
use super::{ColonyTab, HudAction, LedgerView, NoticeAt, Overlay, PondOptions};
use crate::icons::Icon;
use bevy::prelude::*;
use sim::buildings::{BuildingId, Good};
use sim::colony::Stage;
use sim::ponds::PondId;

pub const DRAWER_W: f32 = 460.0;

const TABS: [(ColonyTab, Icon, &str); 4] = [
    (ColonyTab::Work, Icon::Hammer, "Work"),
    (ColonyTab::Ponds, Icon::Pond, "Ponds"),
    (ColonyTab::Families, Icon::Home, "Families"),
    (ColonyTab::Pairing, Icon::Pairing, "Pairing"),
];

pub fn screen(c: &Ctx, tab: ColonyTab) -> Vec<VNode> {
    let w = match tab {
        ColonyTab::Work => DRAWER_W,
        ColonyTab::Families => 520.0,
        ColonyTab::Ponds => 760.0,
        ColonyTab::Pairing => 820.0,
    };
    Ui::book_shell(
        w,
        |r| {
            for (t, icon, name) in TABS {
                let on = t == tab;
                r.small_button(Some(icon), Some(name), Some(HudAction::Overlay(Some(Overlay::Colony(t)))), Tip::name(name), if on { Small::On } else { Small::Idle });
            }
            r.spacer();
            r.close_button(HudAction::Overlay(None), true);
        },
        |body| match tab {
            ColonyTab::Work => work_tab(c, body),
            ColonyTab::Ponds => ponds_tab(c, body),
            ColonyTab::Families => families_tab(c, body),
            ColonyTab::Pairing => pairing_tab(c, body),
        },
    )
}

pub(super) fn doing(s: &sim::SimState, b: &sim::colony::Beaver) -> Color {
    if !b.can_work() || b.resting {
        REST
    } else if sim::jobs::waiting(s, b.id).is_some() {
        WARN
    } else if sim::jobs::is_busy(s, b.id) {
        GOOD
    } else {
        ACCENT
    }
}

pub(super) fn token_px(st: Stage) -> f32 {
    match st {
        Stage::Adult => 24.0,
        Stage::Yearling => 19.0,
        Stage::Kit => 15.0,
    }
}

pub(super) fn empty_lodges(s: &sim::SimState) -> Vec<(BuildingId, PondId, String)> {
    s.buildings.buildings.iter()
        .filter(|b| b.is_home_ready() && !s.colony.beavers.iter().any(|bv| bv.lodge == Some(b.id)))
        .map(|b| {
            let pid = sim::ponds::pond_of_building(s, b.id);
            let label = if pid.dam().is_some() {
                let name = sim::ponds::pond_name(s, pid);
                if sim::ponds::is_settled(s, pid) { name } else { format!("{name} (unsettled)") }
            } else {
                format!("Lodge #{}", b.id.0)
            };
            (b.id, pid, label)
        }).collect()
}

pub(super) fn aura_summary(m: sim::traits::Modifier) -> String {
    let mut parts = Vec::new();
    for (lbl, v) in [
        ("work", m.work), ("load", m.load), ("load ease", m.load_ease), ("steady", m.steady),
        ("swim", m.move_swim), ("walk", m.move_land), ("hunger", m.hunger), ("cold", m.cold),
        ("sight", m.sight), ("heal", m.heal), ("rest", m.rest), ("mood", m.mood),
        ("learn", m.learn), ("calm", m.crowd_ease),
    ] {
        if v.abs() >= 0.005 {
            parts.push(format!("{lbl} {:+.0}%", v * 100.0));
        }
    }
    if parts.is_empty() { "None".into() } else { parts.join(", ") }
}

fn aura_score(m: sim::traits::Modifier) -> f32 {
    m.work.abs() + m.load.abs() + m.load_ease.abs() + m.steady.abs() + m.move_swim.abs()
        + m.move_land.abs() + m.hunger.abs() + m.cold.abs() + m.sight.abs() + m.heal.abs()
        + m.rest.abs() + m.mood.abs() + m.learn.abs() + m.crowd_ease.abs()
}


fn free_dot(r: &mut Ui) {
    r.add(VNode::new(Node { width: Val::Px(7.0), height: Val::Px(7.0), border_radius: BorderRadius::all(Val::Px(3.5)), ..default() })).bg(ACCENT);
}

fn pond_chip(r: &mut Ui, label: &str, on: bool, hc: sim::jobs::Headcount, a: HudAction) {
    let tip = Tip::name(label).line("Working", format!("{}", hc.working)).line("Free", format!("{}", hc.free));
    let v = r.node(Node { padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)), column_gap: Val::Px(5.0), align_items: AlignItems::Center, ..default() }, |x| {
        x.bold(label, 11.0, if on { INK } else { MUTED });
        if hc.free > 0 {
            free_dot(x);
            x.bold(format!("{}", hc.free), 11.0, ACCENT);
        }
    });
    v.skin(if on { Skin::PebbleOn } else { Skin::Pebble }).action(a).tip(tip);
}

fn work_tab(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let ponds = sim::ponds::list(s);
    let has_home = s.colony.beavers.iter().any(|b| sim::ponds::pond_of_beaver(s, b.id) == PondId::NONE);
    let pid = if !has_home && !ponds.iter().any(|p| p.id == c.hud.selected_pond) {
        ponds.first().map_or(c.hud.selected_pond, |p| p.id)
    } else {
        c.hud.selected_pond
    };

    if !ponds.is_empty() {
        let mut choices: Vec<PondId> = if has_home { vec![PondId::NONE] } else { Vec::new() };
        choices.extend(ponds.iter().map(|p| p.id));
        if choices.len() <= 4 {
            u.row(4.0, |r| {
                for &p in &choices {
                    pond_chip(r, &sim::ponds::pond_label(s, p), pid == p, sim::jobs::headcount_pond(s, Some(p)), HudAction::SelectPond(p));
                }
            });
        } else {
            let idx = choices.iter().position(|p| *p == pid).unwrap_or(0);
            let prev = choices[(idx + choices.len() - 1) % choices.len()];
            let next = choices[(idx + 1) % choices.len()];
            u.row(5.0, |r| {
                super::ledger::chip(r, "<", false, HudAction::SelectPond(prev)).tip(Tip::name("Previous pond"));
                pond_chip(r, &sim::ponds::pond_label(s, pid), true, sim::jobs::headcount_pond(s, Some(pid)), HudAction::GoTo(NoticeAt::Pond(pid)));
                super::ledger::chip(r, ">", false, HudAction::SelectPond(next)).tip(Tip::name("Next pond"));
                r.text(format!("{}/{}", idx + 1, choices.len()), 11.0, MUTED);
            });
        }
        u.rule();
    }

    let hc = sim::jobs::headcount_pond(s, Some(pid));
    let auto = sim::ponds::auto_assign(s, pid);
    u.row(6.0, |r| {
        r.icon(Icon::Beaver, 14.0, FUR);
        r.text(format!("{} working ·", hc.working), 11.0, MUTED);
        if hc.free > 0 {
            free_dot(r);
            r.bold(format!("{} free", hc.free), 11.0, ACCENT);
        } else {
            r.text("0 free", 11.0, MUTED);
        }
        if hc.kits > 0 {
            r.text(format!("· {} young", hc.kits), 11.0, MUTED);
        }
        r.spacer();
        if sim::ponds::directive(s, pid) == sim::PondDirective::None {
            r.small_button(
                Some(Icon::Jobs),
                Some("Auto assign"),
                Some(HudAction::Cmd(sim::Command::SetAutoAssign { pond: pid, on: !auto })),
                Tip::name("Auto assign").with_value(if auto { "On" } else { "Off" }),
                if auto { Small::On } else { Small::Idle },
            );
        }
    });

    for row in sim::jobs::jobs_board_pond(s, Some(pid)) {
        let role = row.role;
        u.row(6.0, |r| {
            r.icon(job_icon(role), 19.0, MUTED).tip(Tip::name(role.name()));
            r.text(role.name(), 12.0, INK).style(|n| n.width = Val::Px(74.0));
            r.node(Node { flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(5.0), row_gap: Val::Px(3.0), flex_grow: 1.0, min_width: Val::Px(0.0), align_items: AlignItems::Center, ..default() }, |t| {
                for i in 0..row.slots.min(6) {
                    match row.beavers.get(i).and_then(|id| s.colony.beaver(*id)) {
                        Some(b) => {
                            let tip = Tip::titled(Some((stage_icon(b.stage), INK)), full_name(s, b.id, &b.name));
                            t.token(Icon::Beaver, 17.0, None).action(HudAction::GoTo(NoticeAt::Beaver(b.id))).peek(b.id).tip(tip);
                        }
                        None if i < row.filled => {
                            t.token(Icon::Beaver, 17.0, None);
                        }
                        None => {
                            t.empty_token(17.0);
                        }
                    }
                }
                if row.filled > 6 {
                    t.bold(format!("+{}", row.filled - 6), 11.0, MUTED);
                }
            });
            let (add_look, add_tip) = match sim::jobs::role_add_check_pond(s, Some(pid), role) {
                Ok(p) => (Peb::Idle, Tip::name("Add one").line(s.colony.beaver(p.who).map(|b| b.name.clone()).unwrap_or_default(), "free")),
                Err(why) => (Peb::Faded, Tip::name("Can't add").line(why, "")),
            };
            r.pebble(Icon::Minus, 10.0, HudAction::Cmd(sim::Command::AdjustRole { pond: pid, role, delta: -1 }), if row.filled > 0 { Peb::Idle } else { Peb::Faded }).tip(Tip::name("Free one"));
            r.pebble(Icon::Plus, 10.0, HudAction::Cmd(sim::Command::AdjustRole { pond: pid, role, delta: 1 }), add_look).tip(add_tip);
        });
    }
}

fn directive_choices() -> impl Iterator<Item = (sim::PondDirective, &'static str, Option<Icon>, String)> {
    std::iter::once((sim::PondDirective::None, "No directive", None, "Keep assignments under your control".into()))
        .chain(sim::content::content().directives.iter().map(|row| {
            let weights = sim::jobs::Job::by_priority().into_iter()
                .map(|job| format!("{} x{}", job.name(), row.jobs[&job])).collect::<Vec<_>>().join(", ");
            (sim::PondDirective::from_config(row), row.name.as_str(), row.good.map(good_icon).or(Some(Icon::Jobs)), weights)
        }))
}

fn pond_column(r: &mut Ui, label: impl Into<String>, width: f32, color: Color) {
    r.text(label.into(), 11.0, color).style(|n| { n.width = Val::Px(width); n.flex_shrink = 0.0; });
}

fn ponds_tab(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let ponds = sim::ponds::list(s);
    if ponds.is_empty() {
        u.row(8.0, |r| {
            r.icon(Icon::Pond, 16.0, MUTED);
            r.text("No ponds yet. Build a dam to hold water.", 12.0, MUTED);
        });
        return;
    }

    u.row(8.0, |r| {
        r.small_button(Some(Icon::Pond), Some("Draw new pond district"), Some(HudAction::DrawDistrict(None)),
            Tip::name("Separate a local economy").line("Drag around lodges and stores", "Families follow their lodge"), Small::Idle);
        if s.ponds.districts.contains_key(&c.hud.selected_pond) {
            r.small_button(Some(Icon::Area), Some("Redraw"), Some(HudAction::DrawDistrict(Some(c.hud.selected_pond))),
                Tip::name("Move the boundary").line("Keep the name and founding family", ""), Small::Idle);
        }
    });
    let choices: Vec<_> = directive_choices().collect();
    u.row(8.0, |r| {
        for (label, width) in [("Pond", 170.0), ("Pop / Cap", 100.0), ("Leader", 145.0), ("Directive", 125.0)] {
            pond_column(r, label, width, MUTED);
        }
    }).style(|n| n.padding = UiRect::axes(Val::Px(6.0), Val::Px(2.0)));
    u.rule();
    for p in &ponds {
        let on = p.id == c.hud.selected_pond;
        let leader = p.leader.and_then(|id| s.colony.beaver(id)).map_or("—", |b| b.name.as_str());
        let dir = sim::ponds::directive(s, p.id);
        let label = choices.iter().find(|(d, _, _, _)| *d == dir).map_or("—", |(_, label, _, _)| *label);
        let name = if p.population > 0 { p.name.clone() } else { format!("{} · Empty", p.name) };
        let row = u.row(8.0, |r| {
            pond_column(r, name, 170.0, if on { ACCENT } else { INK });
            pond_column(r, format!("{} / {:.0}", p.population, p.capacity), 100.0,
                if p.crowding >= sim::ponds::OVERCROWD_WARN { WARN } else { INK });
            pond_column(r, leader, 145.0, INK);
            pond_column(r, label, 125.0, if dir == sim::PondDirective::None { MUTED } else { ACCENT });
            r.spacer();
            r.pebble(Icon::Focus, 10.0, HudAction::GoTo(NoticeAt::Pond(p.id)), Peb::Idle).tip(Tip::name("Focus pond"));
        });
        row.style(|n| { n.padding = UiRect::axes(Val::Px(6.0), Val::Px(4.0)); n.border_radius = BorderRadius::all(Val::Px(4.0)); });
        if on { row.bg(Color::srgba(0.91, 0.52, 0.23, 0.14)); }
        row.action(HudAction::SelectPond(p.id));
    }

    let Some(pond) = ponds.iter().find(|p| p.id == c.hud.selected_pond).or_else(|| ponds.first()) else { return };
    let pid = pond.id;
    u.rule();
    u.row(8.0, |r| {
        r.bold(pond.name.clone(), 14.0, if pond.settled { INK } else { MUTED });
        if let Some(f) = &pond.founder {
            r.text(format!("Founded by {} clan", f.name), 11.0, MUTED);
        } else if !pond.settled {
            r.text("Unsettled · build a lodge to claim", 11.0, MUTED);
        }
        r.spacer();
        r.text(format!("{} water cells", pond.water_cells), 11.0, MUTED);
    });

    if let Some(h) = s.ponds.history.get(&pid) {
        let mut notes = Vec::new();
        if let Some(day) = h.founded { notes.push(format!("Founded day {day}")); }
        if let Some((day, clan)) = h.restorations.last() { notes.push(format!("Resettled by {clan} on day {day}")); }
        if let Some((family, visits)) = h.earthwork.iter().max_by_key(|(_, n)| **n) {
            notes.push(format!("{family} led earthworks · {visits} visits"));
        }
        if !notes.is_empty() {
            let mut tip = Tip::name("Pond history");
            for (day, clan) in &h.restorations { tip = tip.line(format!("Resettled on day {day}"), clan.clone()); }
            for (clan, visits) in &h.earthwork { tip = tip.line(clan.clone(), format!("{visits} earthwork visits")); }
            u.text(notes.join("  ·  "), 11.0, INK).tip(tip);
        }
        if !h.food_sent.is_empty() {
            let trade = h.food_sent.iter().map(|(to, amount)| format!("{amount:.1} to {}", sim::ponds::pond_name(s, *to))).collect::<Vec<_>>();
            u.text(format!("Food delivered by raft · {}", trade.join(", ")), 11.0, INK);
        }
    }
    let food = sim::stock::totals(s, Some(pid), Good::food());
    if food.inaccessible >= 0.1 {
        let danger = s.buildings.buildings.iter().filter(|b| sim::ponds::pond_of_building(s, b.id) == pid
            && sim::predators::building_in_view(s, b.id)).map(|b| s.buildings.stores.stock_of(b.id, Good::food())).sum::<f32>();
        let cause = if danger > 0.0 { format!(" · {danger:.1} near predators") } else { String::new() };
        u.bold(format!("{:.1} food out of reach{cause}", food.inaccessible), 11.0, BAD);
    }
    let dir = sim::ponds::directive(s, pid);
    let active = dir != sim::PondDirective::None;
    u.row(8.0, |r| {
        pond_column(r, "Stock", 125.0, MUTED);
        pond_column(r, "Usable / Cap", 100.0, MUTED);
        pond_column(r, "Net / day", 85.0, MUTED);
    });
    for g in Good::all() {
        let (have, cap) = sim::ponds::pond_stock(s, pid, g);
        if !super::panels::staple(g) && have < 0.5 && cap < 0.5 { continue; }
        let net = s.ledger.pond_net_per_day(pid, g);
        u.row(8.0, |r| {
            r.row(5.0, |x| {
                x.icon(good_icon(g), 13.0, good_color(g));
                x.text(g.name(), 11.0, INK);
            }).style(|n| n.width = Val::Px(125.0));
            pond_column(r, format!("{have:.0} / {cap:.0}"), 100.0, INK);
            pond_column(r, if s.ledger.has_data() { signed(net) } else { "—".into() }, 85.0, MUTED);
        }).tip(super::panels::pond_good_tip(s, pid, g));
    }

    let linked: Vec<sim::ponds::PondId> = {
        let mut v: Vec<_> = sim::raft_landing::connected_routes(s).into_iter()
            .filter_map(|r| if r.from_pond == pid { Some(r.to_pond) } else if r.to_pond == pid { Some(r.from_pond) } else { None })
            .collect();
        v.sort();
        v.dedup();
        v
    };
    let flows: Vec<_> = sim::raft_landing::flow_edges(s).into_iter().filter(|f| f.from_pond == pid || f.to_pond == pid).take(4).collect();
    if !linked.is_empty() || !flows.is_empty() {
        u.row(6.0, |r| {
            r.icon(Icon::Raft, 14.0, WATER);
            if linked.is_empty() {
                r.text("No raft links", 11.0, MUTED);
            } else {
                let names: Vec<_> = linked.iter().map(|&p| sim::ponds::pond_label(s, p)).collect();
                r.text(format!("Rafts: {}", names.join(", ")), 11.0, INK);
            }
            r.spacer();
            r.small_button(Some(Icon::Raft), Some("Routes"), Some(HudAction::OpenRafts), Tip::name("Open Rafts ledger"), Small::Idle);
        });
    }

    u.rule();
    let blocker = sim::ponds::directive_blocker(s, pid);
    let show_directives = c.hud.pond_options == Some((pid, PondOptions::Directive));
    let show_leaders = c.hud.pond_options == Some((pid, PondOptions::Leader));
    u.row(6.0, |r| {
        pond_column(r, "Directive", 125.0, MUTED);
        r.text(choices.iter().find(|(d, _, _, _)| *d == dir).map_or("No directive", |(_, label, _, _)| *label), 12.0, INK);
        r.spacer();
        r.small_button(None, Some(if show_directives { "Close" } else { "Change directive" }),
            Some(HudAction::TogglePondOptions(pid, PondOptions::Directive)), Tip::name("Choose a pond directive"),
            if show_directives { Small::On } else { Small::Idle });
    });
    if show_directives {
        if let Some(reason) = blocker { u.text(reason, 11.0, MUTED); }
        u.row(5.0, |r| {
            for (d, label, icon, desc) in choices {
                let enabled = d == sim::PondDirective::None || blocker.is_none();
                let action = enabled.then_some(HudAction::Cmd(sim::Command::SetPondDirective { pond: pid, directive: d }));
                r.small_button(icon, Some(label), action, Tip::name(label).line(desc, ""),
                    if dir == d { Small::On } else { Small::Idle });
            }
        }).style(|n| { n.flex_wrap = FlexWrap::Wrap; n.row_gap = Val::Px(4.0); });
    }

    if active && show_directives {
        u.row(8.0, |r| {
            pond_column(r, "Role", 125.0, MUTED);
            pond_column(r, "Assigned", 100.0, MUTED);
            pond_column(r, "Target", 85.0, MUTED);
        });
        for job in sim::jobs::staffing_plan(s, pid).into_iter().filter(|job| job.target > 0 || job.current > 0) {
            u.row(8.0, |r| {
                r.row(5.0, |x| {
                    x.icon(job_icon(job.role), 13.0, MUTED);
                    x.text(job.role.name(), 11.0, INK);
                }).style(|n| n.width = Val::Px(125.0));
                pond_column(r, job.current.to_string(), 100.0, INK);
                pond_column(r, job.target.to_string(), 85.0, MUTED);
            }).tip(Tip::name(job.role.name()).line("Weight", job.weight.to_string()));
        }
    }
    u.rule();

    u.row(6.0, |r| {
        pond_column(r, "Leader", 125.0, MUTED);
        r.text(pond.leader.and_then(|id| s.colony.beaver(id)).map_or("No leader", |b| b.name.as_str()), 12.0, INK);
        r.spacer();
        r.small_button(None, Some(if show_leaders { "Close" } else { "Change leader" }),
            Some(HudAction::TogglePondOptions(pid, PondOptions::Leader)), Tip::name("Choose a pond leader"),
            if show_leaders { Small::On } else { Small::Idle });
    });
    if !show_leaders { return; }
    let mut adults: Vec<&sim::colony::Beaver> = s.colony.beavers.iter()
        .filter(|b| b.stage == Stage::Adult && sim::ponds::pond_of_beaver(s, b.id) == pid).collect();
    if !adults.is_empty() {
        adults.sort_by(|a, b| {
            let la = pond.leader == Some(a.id);
            let lb = pond.leader == Some(b.id);
            let sa = aura_score(sim::traits::leader_aura(a));
            let sb = aura_score(sim::traits::leader_aura(b));
            let ta = a.epithets.iter().map(|e| e.tier()).max().unwrap_or(0);
            let tb = b.epithets.iter().map(|e| e.tier()).max().unwrap_or(0);
            lb.cmp(&la).then(sb.total_cmp(&sa)).then(tb.cmp(&ta)).then(a.name.cmp(&b.name)).then(a.id.cmp(&b.id))
        });
        u.row(6.0, |r| {
            r.text("Beaver", 11.0, MUTED).style(|n| n.width = Val::Px(170.0));
            r.text("Traits", 11.0, MUTED).style(|n| n.width = Val::Px(150.0));
            r.text("Pond aura", 11.0, MUTED).style(|n| n.flex_grow = 1.0);
            r.text(format!("{} adults", adults.len()), 11.0, MUTED);
        });
        u.rule();
        u.col(3.0, |rows| {
            for (idx, a) in adults.into_iter().enumerate() {
                let is_l = pond.leader == Some(a.id);
                let aura = sim::traits::leader_aura(a);
                let aura_txt = aura_summary(aura);
                let has_aura = aura_score(aura) > 0.001;
                let row = rows.row(6.0, |r| {
                    r.node(Node { width: Val::Px(170.0), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(4.0) }, |x| {
                        x.bold(full_name(s, a.id, &a.name), 11.0, if is_l { ACCENT } else { INK });
                    }).action(HudAction::GoTo(NoticeAt::Beaver(a.id))).tip(Tip::name(full_name(s, a.id, &a.name)).line("Age", span(a.age_days as f64)).line("Click", "Select and locate"));
                    r.node(Node { width: Val::Px(150.0), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(5.0) }, |x| {
                        let g = super::life::genetic_icons(x, a, 13.0);
                        let e = super::life::epithet_icons(x, a, 13.0);
                        if !g && !e { x.text("—", 10.0, MUTED); }
                    });
                    r.node(Node { flex_grow: 1.0, min_width: Val::Px(0.0), overflow: Overflow::clip(), ..row_node(3.0) }, |x| {
                        x.text(aura_txt.clone(), 10.0, if has_aura { GOOD } else { MUTED });
                    }).tip(Tip::name("Pond aura").line(aura_txt, ""));
                    if is_l {
                        r.bold("Leader", 11.0, ACCENT);
                    } else {
                        r.small_button(None, Some("Appoint"), Some(HudAction::Cmd(sim::Command::SetPondLeader { pond: pid, beaver: Some(a.id) })), Tip::name(format!("Appoint {}", a.name)), Small::Idle);
                    }
                });
                row.style(|n| { n.padding = UiRect::axes(Val::Px(4.0), Val::Px(3.0)); n.border_radius = BorderRadius::all(Val::Px(4.0)); });
                if is_l { row.bg(Color::srgba(0.91, 0.52, 0.23, 0.14)); }
                else if idx % 2 == 1 { row.bg(Color::srgba(1.0, 1.0, 1.0, 0.03)); }
            }
        });
    }
}

fn families_tab(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    if let Some(lodge) = c.hud.migrate_lodge {
        let pond = sim::ponds::pond_of_building(s, lodge);
        u.bold(format!("Move a family into this lodge · {}", sim::ponds::pond_label(s, pond)), 14.0, INK);
        u.rule();
        if !s.buildings.building(lodge).is_some_and(|b| b.is_home_ready()) {
            u.text("This lodge is not ready.", 12.0, MUTED);
        } else if s.colony.beavers.iter().any(|b| b.lodge == Some(lodge)) {
            u.text("This lodge is occupied.", 12.0, MUTED);
        } else {
            for f in &s.colony.families {
                let members: Vec<_> = s.colony.beavers.iter().filter(|b| b.family == f.id).collect();
                let Some(first) = members.first() else { continue };
                u.row(8.0, |r| {
                    r.small_button(Some(Icon::Home), Some(&f.name),
                        Some(HudAction::Cmd(sim::Command::MigrateFamily { family: f.id, lodge })),
                        Tip::name("Move this family into the selected lodge"), Small::Idle);
                    r.text(format!("{} beavers · {}", members.len(), sim::ponds::pond_label(s, sim::ponds::pond_of_beaver(s, first.id))), 11.0, MUTED);
                });
            }
        }
        return;
    }
    let pending = s.society.pending();
    if !pending.is_empty() {
        for req in pending {
            let b = &req.candidate;
            u.row(8.0, |r| {
                r.icon(stage_icon(b.stage), 15.0, ACCENT);
                r.bold(sim::deeds::beaver_full_name(b), 12.0, INK);
                r.text("asks to join", 11.0, MUTED);
                r.spacer();
                r.small_button(Some(Icon::Journal), Some("Inspect"), Some(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::candidate(req.id))))), Tip::name("Inspect newcomer"), Small::On);
            });
        }
        u.rule();
    }

    let empty = empty_lodges(s);
    let ponds = sim::ponds::list(s);
    let mut shown_families = Vec::new();
    for p in &ponds {
        let fams: Vec<_> = s.colony.families.iter().filter(|f| {
            let mems: Vec<_> = s.colony.beavers.iter().filter(|b| b.family == f.id).collect();
            !mems.is_empty() && mems.iter().find_map(|b| b.lodge).map_or(PondId::NONE, |l| sim::ponds::pond_of_building(s, l)) == p.id
        }).collect();
        if fams.is_empty() { continue; }
        if ponds.len() > 1 {
            u.row(6.0, |r| {
                r.icon(Icon::Pond, 12.0, WATER);
                r.bold(p.name.clone(), 11.0, WATER);
            });
        }
        for f in fams {
            shown_families.push(f.id);
            family_block(c, u, f, &empty);
        }
    }
    for f in s.colony.families.iter().filter(|f| !shown_families.contains(&f.id)) {
        if s.colony.beavers.iter().any(|b| b.family == f.id) {
            family_block(c, u, f, &empty);
        }
    }

    let due: Vec<(f64, u32)> = s.colony.beavers.iter().filter_map(|b| b.pregnancy.as_ref()).map(|p| (p.due_day, p.litter as u32)).collect();
    if let Some(next) = due.iter().map(|p| p.0).reduce(f64::min) {
        let kits: u32 = due.iter().map(|p| p.1).sum();
        u.row(6.0, |r| {
            for _ in 0..kits.min(6) { r.icon(Icon::Beaver, 15.0, FUR); }
            r.bold(format!("{:.0}d", (next - s.time_days).max(0.0)), 13.0, INK);
        }).tip(Tip::name(format!("{kits} kits on the way")).line("First due in", format!("{:.0} days", (next - s.time_days).max(0.0))));
    }
}

pub(super) fn migrate_button(r: &mut Ui, fid: Option<sim::colony::FamilyId>, picking: bool, empty: bool) {
    let act = fid.filter(|_| !empty).map(|id| HudAction::PickMigrate(Some(id)));
    let tip = match (fid, empty) {
        (None, _) => Tip::name("Migrate").line("No family here", ""),
        (_, true) => Tip::name("Migrate").line("No empty lodge", ""),
        _ => Tip::name("Migrate"),
    };
    r.small_button(Some(Icon::Walk), Some(if picking { "Cancel" } else { "Migrate" }), act, tip, if picking { Small::On } else { Small::Idle });
}

pub(super) fn migrate_chips(u: &mut Ui, fid: sim::colony::FamilyId, empty: &[(BuildingId, PondId, String)]) {
    let mut ponds = std::collections::BTreeMap::new();
    for (lid, pid, label) in empty {
        let entry = ponds.entry(*pid).or_insert((*lid, label));
        if *lid < entry.0 { *entry = (*lid, label); }
    }
    u.row(4.0, |r| {
        r.text("Migrate to:", 11.0, MUTED);
        for (pid, (lid, label)) in ponds {
            r.small_button(Some(Icon::Pond), Some(if pid == PondId::NONE { "No pond" } else { label }),
                Some(HudAction::Cmd(sim::Command::MigrateFamily { family: fid, lodge: lid })),
                Tip::name("Migrate to this pond").line("Lodge", "Automatically choose an empty lodge"), Small::On);
        }
    }).style(|n| { n.flex_wrap = FlexWrap::Wrap; n.row_gap = Val::Px(4.0); });
}

pub(super) fn lodge_migrate_button(r: &mut Ui, s: &sim::SimState, lodge: BuildingId) {
    let ready = s.buildings.building(lodge).is_some_and(|b| b.is_home_ready());
    let empty = !s.colony.beavers.iter().any(|b| b.lodge == Some(lodge));
    let tip = Tip::name("Migrate a family here").line(
        if !ready { "Lodge is not ready" } else if !empty { "Lodge is occupied" } else { "Choose a family for this lodge" }, "");
    r.small_button(Some(Icon::Walk), Some("Migrate"), (ready && empty).then_some(HudAction::MigrateInto(lodge)), tip, Small::Idle);
}

fn family_block(c: &Ctx, u: &mut Ui, f: &sim::colony::Family, empty: &[(BuildingId, PondId, String)]) {
    let s = c.s;
    let members: Vec<&sim::colony::Beaver> = s.colony.beavers.iter().filter(|b| b.family == f.id).collect();
    let cur_lodge = members.iter().find_map(|b| b.lodge);
    let picking = c.hud.migrate_pick == Some(f.id) && !empty.is_empty();
    u.row(8.0, |r| {
        r.icon(Icon::Home, 14.0, MUD);
        let name_node = r.bold(f.name.clone(), 13.0, INK);
        if let Some(l) = cur_lodge {
            name_node.action(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::lodge(l))))).tip(Tip::name("Open family page"));
        }
        r.text(format!("{}/{}", members.len(), sim::colony::LODGE_CAPACITY), 11.0, MUTED);
        r.spacer();
        migrate_button(r, Some(f.id), picking, empty.is_empty());
    });
    if picking {
        migrate_chips(u, f.id, empty);
    }
    u.node(Node { flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(10.0), row_gap: Val::Px(8.0), align_items: AlignItems::FlexEnd, padding: UiRect::left(Val::Px(4.0)), ..default() }, |r| {
        for b in &members {
            let t = Tip::titled(Some((stage_icon(b.stage), INK)), b.name.clone())
                .line("Age", span(b.age_days as f64))
                .line("Health", format!("{:.0}", b.health * 100.0))
                .line("Mood", format!("{:.0}", b.mood * 100.0));
            r.token(Icon::Beaver, token_px(b.stage), Some(doing(s, b))).action(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::beaver(b.id))))).peek(b.id).tip(t);
        }
    });
    u.rule();
}

fn best_pair_lodge(s: &sim::SimState, a: sim::colony::BeaverId, b: sim::colony::BeaverId) -> Option<BuildingId> {
    for id in [a, b] {
        if let Some(lid) = s.colony.beaver(id).and_then(|x| x.lodge) {
            let ready = s.buildings.building(lid).is_some_and(|l| l.is_home_ready());
            let solo = s.colony.beavers.iter().filter(|x| x.lodge == Some(lid) && x.stage == Stage::Adult).all(|x| x.id == a || x.id == b);
            if ready && solo { return Some(lid); }
        }
    }
    let pa = sim::ponds::pond_of_beaver(s, a);
    let pb = sim::ponds::pond_of_beaver(s, b);
    let pos_a = s.colony.beaver(a).map_or((0.0, 0.0), |x| x.pos);
    s.buildings.buildings.iter()
        .filter(|l| l.is_home_ready() && !s.colony.beavers.iter().any(|x| x.lodge == Some(l.id)))
        .min_by(|x, y| {
            let sx = sim::ponds::pond_of_building(s, x.id);
            let sy = sim::ponds::pond_of_building(s, y.id);
            let same_x = sx == pa || sx == pb;
            let same_y = sy == pa || sy == pb;
            let dx = (x.centre().0 - pos_a.0).powi(2) + (x.centre().1 - pos_a.1).powi(2);
            let dy = (y.centre().0 - pos_a.0).powi(2) + (y.centre().1 - pos_a.1).powi(2);
            same_y.cmp(&same_x).then(dx.total_cmp(&dy)).then(x.id.cmp(&y.id))
        })
        .map(|l| l.id)
}

fn top_skill(b: &sim::colony::Beaver) -> Option<(sim::colony::Job, f32)> {
    sim::colony::Job::all().map(|j| (j, b.skills[j])).max_by(|a, b| a.1.total_cmp(&b.1)).filter(|x| x.1 >= 0.05)
}

fn shared_traits(a: &sim::colony::Beaver, b: &sim::colony::Beaver) -> usize {
    a.genetic_traits.iter().filter(|t| b.genetic_traits.contains(t)).count()
}

fn offspring_forecast(s: &sim::SimState, a: &sim::colony::Beaver, b: &sim::colony::Beaver) -> (Vec<(Option<sim::traits::GeneticTrait>, String, Color)>, Tip) {
    let outbred = s.colony.is_outbred(a.id, b.id);
    let mut chips = Vec::new();
    let mut tip = Tip::name("Expected kit genetics")
        .line("Lineage", if outbred { "Outbred (+8% healing)" } else { "Shared ancestors (no outbred bonus)" });
    for &t in &sim::traits::GeneticTrait::ALL {
        let (ha, hb) = (a.genetic_traits.contains(&t), b.genetic_traits.contains(&t));
        if ha && hb {
            chips.push((Some(t), "75%".into(), GOOD));
            tip = tip.line(format!("{} (both)", t.name()), format!("75% · {}", t.summary()));
        } else if ha || hb {
            let opposed = t.opposes().is_some_and(|o| a.genetic_traits.contains(&o) || b.genetic_traits.contains(&o));
            chips.push((Some(t), "40%".into(), if opposed { WARN } else { INK }));
            tip = tip.line(format!("{} (one)", t.name()), format!("40% · {}", t.summary()));
        }
    }
    if chips.is_empty() {
        chips.push((None, "—".into(), MUTED));
        tip = tip.line("Genetics", "1–2 random traits rolled at birth");
    } else {
        tip = tip.line("New mutation", "10% chance if under 2 traits");
    }
    (chips, tip)
}

fn pairing_tab(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let empty = empty_lodges(s);
    let singles: Vec<&sim::colony::Beaver> = s.colony.beavers.iter()
        .filter(|b| b.stage == Stage::Adult && b.mate.is_none()).collect();
    if singles.len() < 2 {
        u.row(8.0, |r| {
            r.icon(Icon::Pairing, 16.0, MUTED);
            r.text("Need at least two unmated adults.", 12.0, MUTED);
        });
        return;
    }
    let females = singles.iter().filter(|b| b.sex == sim::colony::Sex::Female).count();
    let males = singles.len() - females;
    u.row(10.0, |r| {
        r.icon(Icon::Pairing, 15.0, ACCENT);
        r.bold(format!("{} unmated adults", singles.len()), 12.0, INK);
        r.text(format!("· {females} F · {males} M"), 11.0, MUTED);
        r.spacer();
        if empty.is_empty() {
            r.icon(Icon::Warn, 13.0, WARN);
            r.text("No empty lodge ready (pairs can still reuse a solo lodge)", 11.0, WARN);
        } else {
            r.icon(Icon::Home, 13.0, GOOD);
            r.text(format!("{} open {}", empty.len(), if empty.len() == 1 { "lodge" } else { "lodges" }), 11.0, GOOD);
        }
    });
    u.rule();
    let cell = |w: f32| Node { width: Val::Px(w), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(4.0) };
    let picked = c.hud.pair_pick.and_then(|id| s.colony.beaver(id)).filter(|b| b.stage == Stage::Adult && b.mate.is_none());
    if let Some(a) = picked {
        let sex = if a.sex == sim::colony::Sex::Male { "Male" } else { "Female" };
        let pid = sim::ponds::pond_of_beaver(s, a.id);
        let pbox = u.row(10.0, |r| {
            r.token(Icon::Beaver, 20.0, Some(doing(s, a))).action(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::beaver(a.id))))).peek(a.id).tip(Tip::name("Inspect beaver"));
            r.col(2.0, |x| {
                x.row(6.0, |t| {
                    t.bold(full_name(s, a.id, &a.name), 13.0, ACCENT).action(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::beaver(a.id)))));
                    t.text(format!("· {sex} · {:.1}y", a.age_years()), 11.0, MUTED);
                    if pid.dam().is_some() { t.text(format!("· {}", sim::ponds::pond_name(s, pid)), 11.0, WATER); }
                });
                x.row(6.0, |g| {
                    g.text("Genetics", 11.0, MUTED);
                    if !super::life::genetic_icons(g, a, 14.0) { g.text("—", 11.0, MUTED); }
                });
            });
            r.spacer();
            r.small_button(Some(Icon::Back), Some("All singles"), Some(HudAction::PickPair(None)), Tip::name("Pick a different beaver"), Small::Idle);
        });
        pbox.style(|n| { n.padding = UiRect::axes(Val::Px(8.0), Val::Px(6.0)); n.border_radius = BorderRadius::all(Val::Px(5.0)); });
        pbox.bg(Color::srgba(0.91, 0.52, 0.23, 0.12));

        let mut matches: Vec<&sim::colony::Beaver> = singles.iter().copied()
            .filter(|b| s.colony.can_pair(a.id, b.id)).collect();
        if matches.is_empty() {
            u.text("No unrelated opposite-sex adult available to pair with.", 12.0, MUTED);
            return;
        }
        matches.sort_by(|x, y| {
            let (ox, oy) = (s.colony.is_outbred(a.id, x.id), s.colony.is_outbred(a.id, y.id));
            oy.cmp(&ox)
                .then(shared_traits(a, y).cmp(&shared_traits(a, x)))
                .then(y.genetic_traits.len().cmp(&x.genetic_traits.len()))
                .then(x.age_days.total_cmp(&y.age_days))
                .then(x.id.cmp(&y.id))
        });
        u.row(8.0, |r| {
            for (lbl, w) in [("Partner", 155.0), ("Age", 46.0), ("Lineage", 118.0), ("Partner traits", 128.0), ("Kit genetics", 230.0)] {
                r.text(lbl, 11.0, MUTED).style(move |n| n.width = Val::Px(w));
            }
            r.spacer();
            r.text(format!("{} matches", matches.len()), 11.0, MUTED);
        });
        u.rule();
        u.col(3.0, |rows| {
            for (idx, b) in matches.into_iter().enumerate() {
                let outbred = s.colony.is_outbred(a.id, b.id);
                let lineage_lbl = if outbred { "Outbred (+8%)" } else { super::kin::kinship(s, a.id, b.id).map_or("Distant kin", |(_, w)| w) };
                let lineage_col = if outbred { GOOD } else { WARN };
                let (chips, ftip) = offspring_forecast(s, a, b);
                let b_pid = sim::ponds::pond_of_beaver(s, b.id);
                let home = best_pair_lodge(s, a.id, b.id);
                let pair_act = home.map(|lodge| HudAction::Cmd(sim::Command::PairBeavers { a: a.id, b: b.id, lodge }));
                let pair_tip = match home {
                    Some(_) => Tip::name(format!("Pair {} & {}", a.name, b.name))
                        .line("Lineage", if outbred { "Outbred (+8% kit healing)" } else { "Shared ancestry" })
                        .line("Housing", "Moves into an available lodge automatically"),
                    None => Tip::name("Cannot pair yet").line("Housing", "Build an empty lodge first"),
                };
                let row = rows.row(8.0, |r| {
                    r.node(cell(155.0), |x| {
                        x.token(Icon::Beaver, 16.0, Some(doing(s, b))).peek(b.id);
                        x.col(0.0, |nm| {
                            nm.bold(full_name(s, b.id, &b.name), 12.0, INK);
                            if b_pid.dam().is_some() { nm.text(sim::ponds::pond_name(s, b_pid), 10.0, WATER); }
                        });
                    }).action(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::beaver(b.id))))).tip(Tip::name(full_name(s, b.id, &b.name)).line("Health", format!("{:.0}%", b.health * 100.0)).line("Click", "Inspect beaver"));
                    r.text(format!("{:.1}y", b.age_years()), 12.0, INK).style(|n| n.width = Val::Px(46.0));
                    r.bold(lineage_lbl, 11.0, lineage_col).style(|n| n.width = Val::Px(118.0))
                        .tip(Tip::name(if outbred { "Outbred pairing" } else { "Related lineage" }).line("Effect", if outbred { "Kits receive Outbred (+8% healing)" } else { "Kits do not receive Outbred bonus" }));
                    r.node(cell(128.0), |x| {
                        if !super::life::genetic_icons(x, b, 14.0) { x.text("—", 11.0, MUTED); }
                    });
                    r.node(Node { width: Val::Px(230.0), flex_shrink: 0.0, flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(8.0), row_gap: Val::Px(2.0), align_items: AlignItems::Center, ..default() }, |x| {
                        for (t, txt, col) in chips {
                            match t {
                                Some(gt) => {
                                    let (ic, ic_col) = super::life::genetic_icon(gt);
                                    x.row(3.0, |c| { c.icon(ic, 13.0, ic_col); c.bold(txt, 11.0, col); }).tip(super::life::genetic_tip(gt));
                                }
                                None => { x.text(txt, 11.0, col); }
                            }
                        }
                    }).tip(ftip);
                    r.spacer();
                    r.small_button(Some(Icon::Pairing), Some("Pair"), pair_act, pair_tip, if home.is_some() { Small::On } else { Small::Idle });
                });
                row.style(|n| { n.padding = UiRect::axes(Val::Px(6.0), Val::Px(4.0)); n.border_radius = BorderRadius::all(Val::Px(4.0)); });
                if idx % 2 == 1 { row.bg(Color::srgba(1.0, 1.0, 1.0, 0.03)); }
            }
        });
    } else {
        let mut entries: Vec<(&sim::colony::Beaver, usize)> = singles.iter()
            .map(|&b| (b, singles.iter().filter(|x| s.colony.can_pair(b.id, x.id)).count()))
            .collect();
        entries.sort_by(|&(a, ma), &(b, mb)| {
            mb.cmp(&ma).then(b.genetic_traits.len().cmp(&a.genetic_traits.len())).then(a.age_days.total_cmp(&b.age_days)).then(a.id.cmp(&b.id))
        });
        u.row(8.0, |r| {
            for (lbl, w) in [("Beaver", 168.0), ("Sex", 34.0), ("Age", 46.0), ("Pond", 112.0), ("Genetic traits", 162.0), ("Top skill", 104.0), ("Matches", 56.0)] {
                r.text(lbl, 11.0, MUTED).style(move |n| n.width = Val::Px(w));
            }
        });
        u.rule();
        u.col(3.0, |rows| {
            for (idx, &(b, match_n)) in entries.iter().enumerate() {
                let sex = if b.sex == sim::colony::Sex::Male { "M" } else { "F" };
                let pid = sim::ponds::pond_of_beaver(s, b.id);
                let sk = top_skill(b);
                let row = rows.row(8.0, |r| {
                    r.node(cell(168.0), |x| {
                        x.token(Icon::Beaver, 16.0, Some(doing(s, b))).peek(b.id);
                        x.bold(full_name(s, b.id, &b.name), 12.0, INK);
                    }).action(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::beaver(b.id))))).tip(Tip::name(full_name(s, b.id, &b.name)).line("Click", "Inspect beaver"));
                    r.bold(sex, 11.0, if b.sex == sim::colony::Sex::Female { ACCENT } else { WATER }).style(|n| n.width = Val::Px(34.0));
                    r.text(format!("{:.1}y", b.age_years()), 12.0, INK).style(|n| n.width = Val::Px(46.0));
                    r.node(cell(112.0), |x| {
                        x.text(if pid.dam().is_some() { sim::ponds::pond_name(s, pid) } else { "—".into() }, 11.0, if pid.dam().is_some() { WATER } else { MUTED });
                    });
                    r.node(cell(162.0), |x| {
                        if !super::life::genetic_icons(x, b, 14.0) { x.text("—", 11.0, MUTED); }
                    });
                    r.node(cell(104.0), |x| {
                        if let Some((j, v)) = sk {
                            x.icon(job_icon(j), 13.0, MUTED);
                            x.text(format!("{:.0}%", v * 100.0), 11.0, INK);
                        } else {
                            x.text("—", 11.0, MUTED);
                        }
                    });
                    r.bold(format!("{match_n}"), 12.0, if match_n > 0 { GOOD } else { MUTED }).style(|n| n.width = Val::Px(56.0));
                    r.spacer();
                    r.small_button(Some(Icon::Pairing), Some("Match"), (match_n > 0).then_some(HudAction::PickPair(Some(b.id))), Tip::name(if match_n > 0 { "Compare compatible partners" } else { "No unrelated opposite-sex adult" }), Small::Idle);
                });
                row.style(|n| { n.padding = UiRect::axes(Val::Px(6.0), Val::Px(4.0)); n.border_radius = BorderRadius::all(Val::Px(4.0)); });
                if idx % 2 == 1 { row.bg(Color::srgba(1.0, 1.0, 1.0, 0.03)); }
            }
        });
    }
}
