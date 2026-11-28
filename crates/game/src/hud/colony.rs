use super::panels::{stage_icon, Ctx};
use super::ui::*;
use super::words::*;
use super::{ColonyTab, HudAction, LedgerView, NoticeAt, Overlay};
use crate::icons::Icon;
use bevy::prelude::*;
use sim::buildings::{BuildingId, Good};
use sim::colony::Stage;
use sim::ponds::PondId;

pub const DRAWER_W: f32 = 400.0;

const TABS: [(ColonyTab, Icon, &str); 4] = [
    (ColonyTab::Work, Icon::Hammer, "Work"),
    (ColonyTab::Ponds, Icon::Drop, "Ponds"),
    (ColonyTab::Families, Icon::Home, "Families"),
    (ColonyTab::Pairing, Icon::MoodGood, "Pairing"),
];

pub fn screen(c: &Ctx, tab: ColonyTab) -> Vec<VNode> {
    let w = if tab == ColonyTab::Ponds { 560.0 } else { DRAWER_W };
    Ui::book_shell(
        w,
        |r| {
            for (t, icon, name) in TABS {
                let on = t == tab;
                r.pebble(icon, 16.0, HudAction::Overlay(Some(Overlay::Colony(t))), if on { Peb::On } else { Peb::Idle }).tip(Tip::name(name));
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
            let label = if pid.dam().is_some() { sim::ponds::pond_name(s, pid) } else { format!("Lodge #{}", b.id.0) };
            (b.id, pid, label)
        }).collect()
}

pub(super) fn aura_summary(m: sim::traits::Modifier) -> String {
    let mut parts = Vec::new();
    for (lbl, v) in [
        ("work", m.work), ("load", m.load), ("load ease", m.load_ease), ("steady", m.steady),
        ("swim", m.move_swim), ("walk", m.move_land), ("hunger", m.hunger), ("cold", m.cold),
        ("sight", m.sight), ("heal", m.heal), ("rest", m.rest), ("mood", m.mood),
        ("learn", m.learn), ("calm", m.crowd_ease), ("growth", m.plant_growth),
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
        + m.rest.abs() + m.mood.abs() + m.learn.abs() + m.crowd_ease.abs() + m.plant_growth.abs()
}

const SHORE_STEPS: [u16; 4] = [40, 20, 10, 5];

fn work_tab(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let ponds = sim::ponds::list(s);
    let has_home = s.colony.beavers.iter().any(|b| sim::ponds::pond_of_beaver(s, b.id) == PondId::HOME);
    let pid = c.hud.selected_pond;

    if !ponds.is_empty() {
        u.row(4.0, |r| {
            if has_home {
                super::ledger::chip(r, "No pond", pid == PondId::HOME, HudAction::SelectPond(PondId::HOME));
            }
            for p in &ponds {
                super::ledger::chip(r, &p.name, pid == p.id, HudAction::SelectPond(p.id));
            }
        }).style(|n| { n.flex_wrap = FlexWrap::Wrap; n.row_gap = Val::Px(4.0); });
        u.rule();
    }

    let hc = sim::jobs::headcount_pond(s, Some(pid));
    u.row(6.0, |r| {
        r.icon(Icon::Beaver, 14.0, FUR);
        r.text(format!("{} working · {} free", hc.working, hc.free), 11.0, MUTED);
        if hc.kits > 0 {
            r.text(format!("· {} young", hc.kits), 11.0, MUTED);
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
                            t.token(Icon::Beaver, 17.0, None).action(HudAction::GoTo(NoticeAt::Beaver(b.id))).peek(b.id).tip(Tip::titled(Some((stage_icon(b.stage), INK)), full_name(s, b.id, &b.name)));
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
            if role.row().shore_limit {
                let now = sim::ponds::shore_limit(s, pid, role);
                let next = match now {
                    None => Some(SHORE_STEPS[0]),
                    Some(n) => SHORE_STEPS.iter().copied().find(|&k| k < n),
                };
                r.pebble(Icon::Drop, 10.0, HudAction::Cmd(sim::Command::SetShoreLimit { pond: pid, role, cells: next }), if now.is_some() { Peb::On } else { Peb::Idle })
                    .tip(Tip::name("Distance from water").with_value(now.map_or("Any".into(), |n| format!("{n}"))));
                if let Some(n) = now {
                    r.bold(format!("{n}"), 11.0, INK);
                }
            }
            let (add_look, add_tip) = match sim::jobs::role_add_check_pond(s, Some(pid), role) {
                Ok(p) => (Peb::Idle, Tip::name("Add one").line(s.colony.beaver(p.who).map(|b| b.name.clone()).unwrap_or_default(), "free")),
                Err(why) => (Peb::Faded, Tip::name("Can't add").line(why, "")),
            };
            r.pebble(Icon::Minus, 10.0, HudAction::Cmd(sim::Command::AdjustRole { pond: pid, role, delta: -1 }), if row.filled > 0 { Peb::Idle } else { Peb::Faded }).tip(Tip::name("Free one"));
            r.pebble(Icon::Plus, 10.0, HudAction::Cmd(sim::Command::AdjustRole { pond: pid, role, delta: 1 }), add_look).tip(add_tip);
        });
    }
}

fn ponds_tab(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let ponds = sim::ponds::list(s);
    if ponds.is_empty() {
        u.row(8.0, |r| {
            r.icon(Icon::Drop, 16.0, MUTED);
            r.text("No ponds yet. Build a dam to hold water.", 12.0, MUTED);
        });
        return;
    }

    for p in &ponds {
        let on = p.id == c.hud.selected_pond;
        let ccol = if p.crowding >= sim::ponds::OVERCROWD_URGENT { BAD } else if p.crowding >= sim::ponds::OVERCROWD_WARN { WARN } else { GOOD };
        let pop_str = if p.crowding >= sim::ponds::OVERCROWD_WARN {
            format!("{}/{:.0} (+{:.0}%)", p.population, p.capacity, p.crowding * 100.0)
        } else {
            format!("{}/{:.0}", p.population, p.capacity)
        };
        let row = u.row(8.0, |r| {
            r.icon(Icon::Drop, 14.0, if on { ACCENT } else { WATER });
            r.bold(p.name.clone(), 12.0, if on { ACCENT } else { INK });
            r.spacer();
            r.bold(pop_str, 11.0, ccol);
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
        r.bold(pond.name.clone(), 14.0, INK);
        r.spacer();
        r.text(format!("{} water cells", pond.water_cells), 11.0, MUTED);
    });

    u.row(12.0, |r| {
        for g in Good::all() {
            let (have, cap) = sim::ponds::pond_stock(s, pid, g);
            if !super::panels::staple(g) && have < 0.5 && cap < 0.5 { continue; }
            r.row(4.0, |x| {
                x.icon(good_icon(g), 14.0, good_color(g));
                x.bold(format!("{}/{}", have.round() as i64, cap.round() as i64), 12.0, INK);
            }).tip(Tip::name(g.name()).with_value(format!("{}/{}", have.round() as i64, cap.round() as i64)));
        }
    }).style(|n| { n.flex_wrap = FlexWrap::Wrap; n.row_gap = Val::Px(4.0); });

    u.rule();
    let leader = pond.leader.and_then(|id| s.colony.beaver(id));
    u.row(6.0, |r| {
        r.icon(Icon::Adult, 14.0, ACCENT);
        r.text("Leader:", 12.0, MUTED);
        match leader {
            Some(lb) => {
                r.bold(full_name(s, lb.id, &lb.name), 12.0, INK).action(HudAction::GoTo(NoticeAt::Beaver(lb.id))).tip(Tip::name("Select leader"));
                r.text(aura_summary(sim::traits::leader_aura(lb)), 11.0, GOOD);
            }
            None => { r.text("None", 12.0, MUTED); }
        }
    }).style(|n| { n.flex_wrap = FlexWrap::Wrap; n.row_gap = Val::Px(2.0); });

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
            r.text("Beaver", 11.0, MUTED).style(|n| n.width = Val::Px(150.0));
            r.text("Traits", 11.0, MUTED).style(|n| n.width = Val::Px(120.0));
            r.text("Pond aura", 11.0, MUTED).style(|n| n.flex_grow = 1.0);
            r.text(format!("{} adults", adults.len()), 11.0, MUTED);
        });
        u.rule();
        u.col(3.0, |rows| {
            for a in adults {
                let is_l = pond.leader == Some(a.id);
                let aura = sim::traits::leader_aura(a);
                let aura_txt = aura_summary(aura);
                let has_aura = aura_score(aura) > 0.001;
                let mut traits_list: Vec<String> = a.epithets.iter().map(|e| format!("T{} {}", e.tier(), e.word)).collect();
                traits_list.extend(a.genetic_traits.iter().map(|t| t.name().to_string()));
                let traits_txt = if traits_list.is_empty() { "—".into() } else { traits_list.join(", ") };
                let row = rows.row(6.0, |r| {
                    r.node(Node { width: Val::Px(150.0), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(4.0) }, |x| {
                        x.bold(full_name(s, a.id, &a.name), 11.0, if is_l { ACCENT } else { INK });
                    }).action(HudAction::GoTo(NoticeAt::Beaver(a.id))).tip(Tip::name(full_name(s, a.id, &a.name)).line("Age", span(a.age_days as f64)).line("Click", "Select and locate"));
                    r.node(Node { width: Val::Px(120.0), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(3.0) }, |x| {
                        x.text(traits_txt.clone(), 10.0, if a.epithets.is_empty() { MUTED } else { GOOD });
                    }).tip(Tip::name("Traits").line(traits_txt, ""));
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
            }
        });
    }
}

fn families_tab(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let pending = s.society.pending();
    if !pending.is_empty() {
        for req in pending {
            let b = &req.candidate;
            let left = sim::society::Society::days_to_answer(req, s.time_days);
            u.row(8.0, |r| {
                r.icon(stage_icon(b.stage), 15.0, ACCENT);
                r.bold(sim::deeds::beaver_full_name(b), 12.0, INK);
                r.text(format!("asks to join · {:.0}d", left), 11.0, MUTED);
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
            !mems.is_empty() && mems.iter().find_map(|b| b.lodge).map_or(PondId::HOME, |l| sim::ponds::pond_of_building(s, l)) == p.id
        }).collect();
        if fams.is_empty() { continue; }
        if ponds.len() > 1 {
            u.row(6.0, |r| {
                r.icon(Icon::Drop, 12.0, WATER);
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

pub(super) fn migrate_chips(u: &mut Ui, fid: sim::colony::FamilyId, empty: &[(BuildingId, PondId, String)]) {
    u.row(4.0, |r| {
        r.text("Move to:", 11.0, MUTED);
        for (lid, _, label) in empty {
            r.small_button(Some(Icon::Home), Some(label), Some(HudAction::Cmd(sim::Command::MigrateFamily { family: fid, lodge: *lid })), Tip::name("Migrate family here"), Small::On);
        }
    }).style(|n| { n.flex_wrap = FlexWrap::Wrap; n.row_gap = Val::Px(4.0); });
}

fn family_block(c: &Ctx, u: &mut Ui, f: &sim::colony::Family, empty: &[(BuildingId, PondId, String)]) {
    let s = c.s;
    let members: Vec<&sim::colony::Beaver> = s.colony.beavers.iter().filter(|b| b.family == f.id).collect();
    let cur_lodge = members.iter().find_map(|b| b.lodge);
    let picking = c.hud.migrate_pick == Some(f.id);
    u.row(8.0, |r| {
        r.icon(Icon::Home, 14.0, MUD);
        let name_node = r.bold(f.name.clone(), 13.0, INK);
        if let Some(l) = cur_lodge {
            name_node.action(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::lodge(l))))).tip(Tip::name("Open family page"));
        }
        r.spacer();
        if !empty.is_empty() {
            r.small_button(Some(Icon::Walk), Some(if picking { "Cancel" } else { "Move" }), Some(HudAction::PickMigrate(Some(f.id))), Tip::name("Migrate family to an empty lodge"), if picking { Small::On } else { Small::Idle });
        }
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

fn pairing_tab(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let empty = empty_lodges(s);
    let singles: Vec<&sim::colony::Beaver> = s.colony.beavers.iter()
        .filter(|b| b.stage == Stage::Adult && b.mate.is_none()).collect();
    if singles.len() < 2 {
        u.text("Need at least two unmated adults.", 12.0, MUTED);
        return;
    }
    if empty.is_empty() {
        u.text("Build an empty lodge to house a new pair.", 12.0, WARN);
    }
    let picked = c.hud.pair_pick.and_then(|id| s.colony.beaver(id)).filter(|b| b.stage == Stage::Adult && b.mate.is_none());
    if let Some(a) = picked {
        let sex = if a.sex == sim::colony::Sex::Male { "M" } else { "F" };
        u.row(6.0, |r| {
            r.bold(format!("{} ({sex})", a.name), 13.0, ACCENT);
            r.spacer();
            r.small_button(Some(Icon::Cross), Some("Change"), Some(HudAction::PickPair(None)), Tip::name("Pick someone else"), Small::Idle);
        });
        u.rule();
        let matches: Vec<&sim::colony::Beaver> = singles.iter().copied()
            .filter(|b| s.colony.can_pair(a.id, b.id)).collect();
        if matches.is_empty() {
            u.text("No unrelated opposite-sex adult available.", 12.0, MUTED);
            return;
        }
        for b in matches {
            let pid = sim::ponds::pond_of_beaver(s, b.id);
            u.row(6.0, |r| {
                r.token(Icon::Beaver, 16.0, None).action(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::beaver(b.id))))).tip(Tip::name("Inspect beaver"));
                r.bold(b.name.clone(), 12.0, INK).action(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::beaver(b.id)))));
                if pid.dam().is_some() { r.text(sim::ponds::pond_name(s, pid), 11.0, WATER); }
                r.spacer();
                for (lid, _, label) in empty.iter().take(3) {
                    r.small_button(Some(Icon::Home), Some(label), Some(HudAction::Cmd(sim::Command::PairBeavers { a: a.id, b: b.id, lodge: *lid })), Tip::name("Pair into this lodge"), Small::On);
                }
            }).style(|n| { n.flex_wrap = FlexWrap::Wrap; n.row_gap = Val::Px(4.0); });
        }
    } else {
        for b in singles {
            let sex = if b.sex == sim::colony::Sex::Male { "M" } else { "F" };
            let pid = sim::ponds::pond_of_beaver(s, b.id);
            u.row(6.0, |r| {
                r.token(Icon::Beaver, 16.0, None).action(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::beaver(b.id))))).tip(Tip::name("Inspect beaver"));
                r.bold(format!("{} ({sex})", b.name), 12.0, INK).action(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::beaver(b.id)))));
                if pid.dam().is_some() { r.text(sim::ponds::pond_name(s, pid), 11.0, WATER); }
                r.spacer();
                r.small_button(Some(Icon::MoodGood), Some("Select"), Some(HudAction::PickPair(Some(b.id))), Tip::name("Choose a partner"), Small::Idle);
            });
        }
    }
}
