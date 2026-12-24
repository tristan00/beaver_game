use super::colony::{doing, token_px};
use super::panels::{good_tip, pond_good_tip, stage_icon, status_line, Ctx};
use super::ui::*;
use super::words::*;
use super::{BeaverCol, BeaverFilter, BeaverStatusFilter, Detail, HudAction, LedgerTab, LedgerView, NoticeAt, Overlay, Span, WorksTab};
use crate::icons::Icon;
use bevy::prelude::*;
use sim::buildings::{BuildingKind, Good};
use sim::colony::{Beaver, Stage};

const BARS: usize = 60;
const CHART_W: f32 = 272.0;
const CHART_H: f32 = 52.0;

fn tabs() -> [(LedgerTab, Icon, &'static str); 7] {
    [
        (LedgerTab::Beavers, Icon::Beaver, "Beavers"),
        (LedgerTab::Lodges, Icon::Home, "Lodges"),
        (LedgerTab::Ponds, Icon::Pond, "Ponds"),
        (LedgerTab::Works, Icon::Building, "Works"),
        (LedgerTab::Stores, building_icon(BuildingKind::store_for(sim::dams::material()).unwrap_or(BuildingKind::home())), "Stores"),
        (LedgerTab::Charts, Icon::Ledger, "Charts"),
        (LedgerTab::Run, Icon::Hourglass, "Run"),
    ]
}

fn tab_label(t: LedgerTab) -> &'static str {
    tabs().into_iter().find(|x| x.0 == t).map_or("", |x| x.2)
}

fn back_label(s: &sim::SimState, v: LedgerView) -> String {
    match v.detail {
        Some(d) => super::life::detail_name(s, d),
        None => tab_label(v.tab).into(),
    }
}

pub fn screen(c: &Ctx, view: LedgerView) -> Vec<VNode> {
    let show_span = view.detail.is_none()
        && (matches!(view.tab, LedgerTab::Charts | LedgerTab::Run)
            || (view.tab == LedgerTab::Works && matches!(c.hud.works_tab, WorksTab::Dams | WorksTab::Canals)));
    Ui::full_page_shell(
        |r| {
            for (t, icon, name) in tabs() {
                let on = t == view.tab;
                r.small_button(Some(icon), Some(name), Some(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::tab(t))))), Tip::name(name), if on { Small::On } else { Small::Idle });
            }
            r.spacer();
            if show_span {
                span_chips(c, r);
            }
            if let Some(&prev) = c.hud.back.last() {
                r.back_button(&back_label(c.s, prev));
            } else if view.detail.is_some() {
                r.back_button(tab_label(view.tab));
            }
            r.close_button(HudAction::Overlay(None), c.hud.back.is_empty());
        },
        |u| match view.detail {
            Some(Detail::Beaver(id)) => super::life::body(c, u, id),
            Some(Detail::Candidate(id)) => super::life::candidate_body(c, u, id),
            Some(Detail::Lodge(id)) => super::family::body(c, u, id),
            Some(Detail::Works(id)) => super::costs::body(c, u, id),
            None => {
                u.node(Node { width: Val::Percent(100.0), flex_grow: 1.0, min_height: Val::Px(0.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(10.0), ..default() }, |body| match view.tab {
                    LedgerTab::Beavers => beavers_tab(c, body),
                    LedgerTab::Lodges => lodges_tab(c, body),
                    LedgerTab::Ponds => ponds_tab(c, body),
                    LedgerTab::Works => works_tab(c, body),
                    LedgerTab::Stores => stores_tab(c, body),
                    LedgerTab::Charts => charts(c, body),
                    LedgerTab::Run => run_tab(c, body),
                }).scroll_y();
            }
        },
    )
}

pub(super) fn chip<'a>(r: &'a mut Ui, label: &str, on: bool, a: HudAction) -> &'a mut VNode {
    let v = r.node(Node { padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() }, |x| {
        x.bold(label, 11.0, if on { INK } else { MUTED });
    });
    v.skin(if on { Skin::PebbleOn } else { Skin::Pebble }).action(a)
}

#[derive(Clone, Copy, Default)]
pub(super) struct Bar { pub(super) a: f32, pub(super) b: f32, pub(super) down: f32, pub(super) day0: u64, pub(super) day1: u64 }

fn bars(c: &Ctx, f: impl Fn(&sim::ledger::ColonyDay) -> (f32, f32, f32)) -> Vec<Bar> {
    let days = &c.s.ledger.colony;
    let span = match c.hud.span { Span::Season => sim::calendar::SEASON_DAYS as usize, Span::Year => sim::calendar::YEAR_DAYS as usize, Span::All => days.len() };
    let take = span.min(days.len());
    let (mut i, each, mut out) = (days.len() - take, take.div_ceil(BARS).max(1), Vec::new());
    while i < days.len() {
        let end = (i + each).min(days.len());
        let n = (end - i) as f32;
        let mut bar = Bar { day0: days[i].day, day1: days[end - 1].day, ..default() };
        for d in days.range(i..end) {
            let (a, b, down) = f(d);
            (bar.a, bar.b, bar.down) = (bar.a + a / n, bar.b + b / n, bar.down + down / n);
        }
        out.push(bar);
        i = end;
    }
    out
}

fn day_range(b: &Bar) -> String {
    if b.day0 == b.day1 { date(b.day0 as f64) } else { format!("{} – {}", date(b.day0 as f64), date(b.day1 as f64)) }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn chart(u: &mut Ui, icon: Icon, col: Color, col_b: Color, name: &str, value: String, value_col: Color, data: &[Bar], mirrored: bool, tip_of: impl Fn(&Bar) -> Tip) {
    u.col(4.0, |card| {
        card.row(6.0, |r| { r.icon(icon, 16.0, col); r.spacer(); r.bold(value, 13.0, value_col); }).tip(Tip::name(name));
        let top = data.iter().map(|b| b.a + b.b).fold(0.0f32, f32::max).max(1e-3);
        let bottom = data.iter().map(|b| b.down).fold(0.0f32, f32::max).max(1e-3);
        let (up_h, down_h) = if mirrored { (CHART_H / 2.0, CHART_H / 2.0) } else { (CHART_H, 0.0) };
        let n = data.len().max(1) as f32;
        let gap = if n > 40.0 { 1.0 } else { 2.0 };
        let w = ((CHART_W - gap * (n - 1.0)) / n).max(1.0);
        card.node(Node { width: Val::Px(CHART_W), height: Val::Px(CHART_H), align_items: AlignItems::FlexStart, ..row_node(gap) }, |plot| {
            if data.is_empty() { plot.add(VNode::new(Node { width: Val::Px(CHART_W), height: Val::Px(1.0), margin: UiRect::top(Val::Px(up_h)), ..default() })).bg(LINE); }
            for b in data {
                let (ha, hb, hd) = ((b.a / top * up_h).max((b.a > 0.0) as u8 as f32), (b.b / top * up_h).max((b.b > 0.0) as u8 as f32), (b.down / bottom * down_h).max((b.down > 0.0) as u8 as f32));
                plot.node(Node { width: Val::Px(w), height: Val::Px(CHART_H), flex_direction: FlexDirection::Column, flex_shrink: 0.0, ..default() }, |bar| {
                    bar.add(VNode::new(Node { width: Val::Px(w), height: Val::Px((up_h - ha - hb).max(0.0)), ..default() }));
                    bar.add(VNode::new(Node { width: Val::Px(w), height: Val::Px(hb), ..default() })).bg(col_b);
                    bar.add(VNode::new(Node { width: Val::Px(w), height: Val::Px(ha), ..default() })).bg(col.with_alpha(0.85));
                    if mirrored {
                        bar.add(VNode::new(Node { width: Val::Px(w), height: Val::Px(1.0), ..default() })).bg(LINE);
                        bar.add(VNode::new(Node { width: Val::Px(w), height: Val::Px(hd), ..default() })).bg(BAD.with_alpha(0.75));
                    }
                }).tip(tip_of(b));
            }
        }).bg(Color::srgba(0.0, 0.0, 0.0, 0.18));
    });
}

fn vol(m3: f32) -> String {
    let m3 = m3.max(0.0);
    if m3 >= 10_000.0 { format!("{:.0}k", m3 / 1000.0) } else if m3 >= 1000.0 { format!("{:.1}k", m3 / 1000.0) } else { format!("{m3:.0}") }
}

fn wrap_grid(u: &mut Ui, col_gap: f32, row_gap: f32, f: impl FnOnce(&mut Ui)) {
    u.node(Node { flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(col_gap), row_gap: Val::Px(row_gap), ..default() }, f);
}

fn pond_filter_bar(c: &Ctx, u: &mut Ui) {
    let active: Vec<_> = sim::ponds::list(c.s).into_iter().map(|p| p.id).collect();
    if active.is_empty() { return; }
    let fp = c.hud.ledger_pond.filter(|p| active.contains(p));
    let idx = fp.and_then(|p| active.iter().position(|x| *x == p));
    let prev = active[idx.map_or(active.len() - 1, |i| (i + active.len() - 1) % active.len())];
    let next = active[idx.map_or(0, |i| (i + 1) % active.len())];
    u.row(5.0, |r| {
        chip(r, "All ponds", fp.is_none(), HudAction::LedgerPond(None));
        chip(r, "<", false, HudAction::LedgerPond(Some(prev))).tip(Tip::name("Previous pond"));
        let lbl = fp.map_or_else(|| format!("{} ponds", active.len()), |p| sim::ponds::pond_name(c.s, p));
        chip(r, &lbl, fp.is_some(), HudAction::LedgerPond(Some(fp.unwrap_or(active[0]))));
        chip(r, ">", false, HudAction::LedgerPond(Some(next))).tip(Tip::name("Next pond"));
    });
}

fn ponds_tab(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let infos = sim::ponds::list(s);
    if infos.is_empty() {
        empty_badge(u, Icon::Pond, Some(Tip::name("No ponds yet").line("Build a dam to form a pond", "")));
        return;
    }
    u.row(6.0, |r| {
        r.small_button(Some(Icon::Pond), Some("Found a pond"), Some(HudAction::PlanFounding(Some(super::Founding { food: 4, ..default() }))),
            Tip::name("Choose a household and a shore"), Small::Idle);
        r.text("Select a pond to manage it or Pop / Cap to inspect housing", 11.0, MUTED);
    });
    let goods: Vec<Good> = Good::all().filter(|&g| {
        super::panels::staple(g) || infos.iter().any(|p| {
            let (h, cap) = sim::ponds::pond_stock(s, p.id, g);
            h >= 0.5 || cap >= 0.5
        })
    }).collect();
    u.row(8.0, |r| {
        for (lbl, w) in [("Pond", 160.0), ("Water", 64.0), ("Pop / Cap", 104.0), ("Leader", 136.0)] {
            r.text(lbl, 11.0, MUTED).style(move |n| n.width = Val::Px(w));
        }
        for &g in &goods {
            r.node(Node { width: Val::Px(84.0), flex_shrink: 0.0, ..row_node(4.0) }, |h| {
                h.icon(good_icon(g), 13.0, good_color(g));
                h.text(g.name(), 11.0, MUTED);
            });
        }
    });
    u.rule();
    u.col(3.0, |rows| {
        for p in &infos {
            let pid = p.id;
            let ccol = if p.crowding >= sim::ponds::OVERCROWD_URGENT { BAD } else if p.crowding >= sim::ponds::OVERCROWD_WARN { WARN } else { GOOD };
            let crowd_lbl = if p.crowding >= sim::ponds::OVERCROWD_WARN {
                format!("{}/{:.0} (+{:.0}%)", p.population, p.capacity, p.crowding * 100.0)
            } else {
                format!("{}/{:.0}", p.population, p.capacity)
            };
            let row = rows.row(8.0, |r| {
                let name = r.node(Node { width: Val::Px(160.0), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(6.0) }, |x| {
                    x.icon(Icon::Pond, 14.0, if p.settled { WATER } else { MUTED });
                    x.bold(p.name.clone(), 12.0, if p.settled { INK } else { MUTED });
                });
                let tip = if let Some(f) = &p.founder {
                    Tip::name(p.name.clone()).line("Founded by", format!("{} clan", f.name))
                } else if !p.settled {
                    Tip::name(p.name.clone()).line("Status", "Unsettled")
                } else {
                    Tip::name("Manage pond")
                };
                name.action(HudAction::ManagePond(pid)).tip(tip);
                r.text(format!("{}", p.water_cells), 12.0, MUTED).style(|n| n.width = Val::Px(64.0));
                r.bold(crowd_lbl, 12.0, ccol).action(HudAction::Capacity(pid, p.water_cells)).tip(Tip::name("Water capacity and household vacancies")).style(|n| n.width = Val::Px(104.0));
                r.node(Node { width: Val::Px(136.0), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(4.0) }, |x| {
                    match p.leader.and_then(|id| s.colony.beaver(id)) {
                        Some(lb) => {
                            x.bold(full_name(s, lb.id, &lb.name), 12.0, INK).action(HudAction::ManagePond(pid)).tip(Tip::name("Change pond leader"));
                        }
                        None => { x.text("—", 12.0, MUTED).action(HudAction::ManagePond(pid)).tip(Tip::name("Appoint pond leader")); }
                    }
                });
                for &g in &goods {
                    let (have, cap) = sim::ponds::pond_stock(s, pid, g);
                    let qty = if cap < 0.5 { format!("{}", have.round() as i64) } else { format!("{}/{}", have.round() as i64, cap.round() as i64) };
                    let gcol = if g == Good::food() && p.population > 0 && have < 0.5 { BAD } else if have > 0.5 || cap > 0.5 { INK } else { MUTED };
                    r.text(qty, 12.0, gcol).style(|n| n.width = Val::Px(84.0)).tip(pond_good_tip(s, pid, g));
                }
                r.spacer();
                r.pebble(Icon::Focus, 10.0, HudAction::GoTo(NoticeAt::Pond(pid)), Peb::Idle).tip(Tip::name("Locate pond"));
            });
            row.node.height = Val::Px(26.0);
            if let Some((_, wet)) = c.hud.capacity_detail.filter(|&(id, _)| id == pid) {
                use sim::ponds::{BASE_POND_CAP, CELLS_PER_BEAVER};
                let empty = super::colony::empty_lodges(s);
                let local = empty.iter().filter(|e| e.1 == pid).count();
                let unfinished = s.buildings.buildings.iter().filter(|b| b.kind.is_home() && !b.is_complete() && sim::ponds::pond_of_building(s, b.id) == pid).count();
                rows.bold(format!("Habitat {:.2} = {BASE_POND_CAP} base + {} wet cells / {CELLS_PER_BEAVER} · shown rounded", p.capacity, p.water_cells), 13.0, INK);
                if wet != p.water_cells {
                    rows.text(format!("Since opening · {wet} → {} wet cells · {:+.2} habitat capacity", p.water_cells, (p.water_cells as f32 - wet as f32) / CELLS_PER_BEAVER), 12.0, WATER);
                }
                rows.text("Crowding hurts mood, work, rest and conception. Expand the pond or settle another shore.", 12.0, MUTED);
                rows.bold(format!("Empty completed lodges · {local} here · {} colony-wide · {unfinished} unfinished here", empty.len()), 13.0, INK);
                rows.text("Age / move-out age below. Single adults leaving parents need an empty lodge anywhere in the colony or they leave.", 12.0, MUTED);
                for lodge in &p.lodges {
                    let residents: Vec<_> = s.colony.beavers.iter().filter(|b| b.lodge == Some(*lodge)).map(|b| {
                        if b.mate.is_none() && s.colony.lives_with_parent(b) {
                            format!("{} (age {:.1} / {})", b.name, b.age_years(), sim::colony::LEAVE_HOME_AGE_YEARS)
                        } else { b.name.clone() }
                    }).collect();
                    let label = if residents.is_empty() { "Vacant".into() } else { format!("Occupied · {}", residents.join(", ")) };
                    rows.text(format!("Lodge #{} · {label}", lodge.0), 12.0, INK).action(HudAction::GoTo(NoticeAt::Building(*lodge)));
                }
            }
        }
    });
}

fn charts(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let Some(last) = s.ledger.colony.back() else {
        u.row(6.0, |r| { r.icon(Icon::Hourglass, 16.0, MUTED); r.text("The first day is not over yet", 12.0, MUTED); });
        return;
    };
    pond_filter_bar(c, u);
    let fp = c.hud.ledger_pond;
    wrap_grid(u, 16.0, 12.0, |g| {
        for g_ in Good::all().filter(|&g| super::panels::staple(g)) {
            let net = match fp {
                Some(pid) => s.ledger.pond_net_per_day(pid, g_),
                None => s.ledger.in_per_day(g_) - s.ledger.out_per_day(g_),
            };
            let data = bars(c, |d| match fp {
                Some(pid) => d.ponds.get(&pid).map_or((0.0, 0.0, 0.0), |p| (p.produced[g_], 0.0, p.consumed[g_])),
                None => (d.produced[g_], 0.0, d.consumed[g_]),
            });
            chart(g, good_icon(g_), good_color(g_), good_color(g_), g_.name(), format!("{}/d", signed(net)), if net < -0.05 { BAD } else if net > 0.05 { GOOD } else { INK }, &data, true, |b| {
                Tip::titled(Some((good_icon(g_), good_color(g_))), day_range(b)).line("In per day", num(b.a)).line("Out per day", num(b.down))
            });
        }
        if fp.is_none() {
            let cell_area = s.water.cell_m * s.water.cell_m;
            let now: f32 = s.buildings.buildings.iter().filter_map(|b| b.dam.as_deref()?.pond.as_ref()).map(|p| p.volume * cell_area).sum();
            chart(g, Icon::Drop, WATER, WATER, "Water held behind dams (m³)", format!("{} m³", vol(now)), INK, &bars(c, |d| (d.census.water, 0.0, 0.0)), false, |b| {
                Tip::titled(Some((Icon::Drop, WATER)), day_range(b)).line("Held", format!("{} m³", vol(b.a)))
            });
            let ti = resource_icon(sim::resources::ResourceKind::tree());
            chart(g, ti, GOOD, GOOD, "Trees standing", format!("{}", last.census.trees), INK, &bars(c, |d| (d.census.trees as f32, 0.0, 0.0)), false, |b| {
                Tip::titled(Some((ti, GOOD)), day_range(b)).line("Standing", num(b.a))
            });
        }
    });
    u.rule();
    wrap_grid(u, 16.0, 12.0, |g| {
        for g_ in Good::all() {
            let (have, cap) = match fp {
                Some(pid) => sim::ponds::pond_stored(s, pid, g_),
                None => (s.buildings.stores.amount(g_), s.buildings.stores.capacity(g_)),
            };
            let data = bars(c, |d| match fp {
                Some(pid) => (d.ponds.get(&pid).map_or(0.0, |p| p.stock[g_]), 0.0, 0.0),
                None => (d.stock[g_], 0.0, 0.0),
            });
            chart(g, good_icon(g_), good_color(g_), good_color(g_), &format!("{} in stores", g_.name()), format!("{}/{}", vol(have), vol(cap)), INK, &data, false, |b| {
                Tip::titled(Some((good_icon(g_), good_color(g_))), day_range(b)).line("Stored", num(b.a))
            });
        }
    });
}

fn tile(u: &mut Ui, icon: Icon, col: Color, value: String, name: &str) {
    u.col(3.0, |t| { t.icon(icon, 20.0, col); t.bold(value, 14.0, INK); })
        .style(|n| { n.width = Val::Px(74.0); n.align_items = AlignItems::Center; })
        .tip(Tip::titled(Some((icon, col)), name));
}

fn run_tab(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    if !s.ledger.colony.is_empty() {
        wrap_grid(u, 16.0, 12.0, |g| {
            chart(g, Icon::Beaver, FUR, Color::srgb(0.9, 0.72, 0.5), "Beavers", format!("{}", s.colony.population()), INK, &bars(c, |d| ((d.census.beavers - d.census.young) as f32, d.census.young as f32, 0.0)), false, |b| {
                Tip::titled(Some((Icon::Beaver, FUR)), day_range(b)).line("Adults", num(b.a)).line("Young", num(b.b))
            });
        });
        u.rule();
    }
    let (st, run) = (&s.colony.stats, &s.run);
    wrap_grid(u, 10.0, 10.0, |r| {
        for (i, col, v, name) in [(Icon::Hourglass, MUTED, span(s.time_days), "Time"), (Icon::Kit, FUR, format!("{}", st.births), "Born in the colony"), (Icon::Walk, FUR, format!("{}", st.immigrants), "Came to join"), (Icon::Beaver, FUR, format!("{}", st.peak_population), "Most beavers at once"), (Icon::MoodBad, BAD, format!("{}", st.deaths), "Died"), (Icon::Back, MUTED, format!("{}", st.departures), "Left")] {
            tile(r, i, col, v, name);
        }
    });
    u.rule();
    wrap_grid(u, 10.0, 10.0, |r| {
        for g in Good::all() { tile(r, good_icon(g), good_color(g), vol(s.buildings.stores.produced_total[g]), &format!("{} gathered", g.name())); }
    });
    u.rule();
    wrap_grid(u, 10.0, 10.0, |r| {
        tile(r, Icon::Raft, WATER, format!("{}", run.raft_trips), "Raft loads delivered");
        for g in Good::all().filter(|&g| run.raftd[g] > 0.0) { tile(r, good_icon(g), good_color(g), vol(run.raftd[g]), &format!("{} moved by raft", g.name())); }
    });
    u.rule();
    wrap_grid(u, 10.0, 10.0, |r| {
        for k in BuildingKind::all() { tile(r, building_icon(k), INK, format!("{}", run.built_of(k)), &format!("{} built", k.spec().name.as_str())); }
        tile(r, Icon::Lock, INK, format!("{}", run.locks), "Locks built");
        tile(r, Icon::Drop, WATER, vol(run.peak_water), "Most water held behind dams (m³)");
    });
}

fn span_chips(c: &Ctx, r: &mut Ui) {
    for (sp, label, name) in [(Span::Season, "90d", "Last season"), (Span::Year, "1y", "Last year"), (Span::All, "All", "Everything")] {
        chip(r, label, c.hud.span == sp, HudAction::Span(sp)).tip(Tip::name(name));
    }
    r.add(VNode::new(Node { width: Val::Px(8.0), ..default() }));
}

fn factor_col(x: f32) -> Color { if x < 0.8 { BAD } else if x < 0.95 { WARN } else if x > 1.05 { GOOD } else { INK } }
fn times(x: f32) -> String { format!("×{x:.2}") }

fn paced_job(s: &sim::SimState, b: &Beaver) -> Option<sim::colony::Job> {
    sim::jobs::role_of(s, b.id).filter(|j| !matches!(j.duty(), sim::content::Duty::Haul | sim::content::Duty::Watch)).filter(|_| b.can_work())
}

pub(super) fn pace(s: &sim::SimState, b: &Beaver) -> Option<(f32, Tip)> {
    let wf = sim::agents::work_factors(b, paced_job(s, b)?);
    let mut tip = Tip::name("Pace").with_value(times(wf.total()));
    for (name, f) in [("Skill", wf.skill_x), ("Traits", wf.trait_x), ("Mood", wf.mood_x), ("Health", wf.health_x), ("Rest", wf.rest_x), ("Age", wf.age_x)] {
        if (f - 1.0).abs() > 0.005 { tip = tip.line(name, times(f)); }
    }
    Some((wf.total(), tip))
}

fn matches_filter(s: &sim::SimState, b: &Beaver, f: BeaverFilter) -> bool {
    let pid = sim::ponds::pond_of_beaver(s, b.id);
    if f.pond.is_some_and(|p| p != pid) { return false; }
    match f.status {
        BeaverStatusFilter::All => true,
        BeaverStatusFilter::Free => b.can_work() && !b.resting && !sim::jobs::is_busy(s, b.id),
        BeaverStatusFilter::Unmated => b.stage == Stage::Adult && b.mate.is_none(),
        BeaverStatusFilter::Leaders => pid.dam().is_some() && s.ponds.leaders.get(&pid) == Some(&b.id),
        BeaverStatusFilter::Traited => !b.epithets.is_empty(),
        BeaverStatusFilter::Distress => b.health < 0.65 || b.mood < 0.45 || b.needs.food < 0.25 || b.needs.warmth < 0.25,
    }
}

fn beavers_tab(c: &Ctx, u: &mut Ui) {
    let (s, (col, desc), f) = (c.s, c.hud.sort, c.hud.beaver_filter);
    let ponds = sim::ponds::list(s);
    let show_pond = !ponds.is_empty();

    let pending = s.society.pending();
    if !pending.is_empty() {
        u.row(8.0, |r| {
            r.icon(Icon::Beaver, 15.0, ACCENT);
            r.bold("Asking to join:", 12.0, ACCENT);
            for req in pending {
                let lbl = sim::deeds::beaver_full_name(&req.candidate);
                r.small_button(Some(Icon::Journal), Some(&lbl), Some(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::candidate(req.id))))), Tip::name("Inspect candidate"), Small::On);
            }
        }).style(|n| { n.flex_wrap = FlexWrap::Wrap; n.row_gap = Val::Px(4.0); });
        u.rule();
    }

    u.row(5.0, |r| {
        for (sf, lbl) in [
            (BeaverStatusFilter::All, "All"),
            (BeaverStatusFilter::Free, "Free"),
            (BeaverStatusFilter::Unmated, "Unmated"),
            (BeaverStatusFilter::Leaders, "Leaders"),
            (BeaverStatusFilter::Traited, "Traited"),
            (BeaverStatusFilter::Distress, "Distress"),
        ] {
            if sf == BeaverStatusFilter::Leaders && !show_pond { continue; }
            chip(r, lbl, f.status == sf, HudAction::BeaverFilter(BeaverFilter { status: sf, ..f }));
        }
        if ponds.len() > 1 {
            r.add(VNode::new(Node { width: Val::Px(10.0), ..default() }));
            chip(r, "All ponds", f.pond.is_none(), HudAction::BeaverFilter(BeaverFilter { pond: None, ..f }));
            for p in &ponds {
                chip(r, &p.name, f.pond == Some(p.id), HudAction::BeaverFilter(BeaverFilter { pond: Some(p.id), ..f }));
            }
        }
        if f.active() {
            r.spacer();
            chip(r, "Clear", false, HudAction::BeaverFilter(BeaverFilter::default()));
        }
    }).style(|n| { n.flex_wrap = FlexWrap::Wrap; n.row_gap = Val::Px(4.0); });
    u.rule();

    let family = |b: &Beaver| s.colony.family(b.family).map(|f| f.name.clone()).unwrap_or_default();
    let pond_name = |b: &Beaver| sim::ponds::pond_name(s, sim::ponds::pond_of_beaver(s, b.id));
    let role_word = |b: &Beaver| super::inspect::job(s, b).2;
    let key_f = |b: &Beaver| match col {
        BeaverCol::Age => b.age_days,
        BeaverCol::Pace => paced_job(s, b).map_or(-1.0, |j| sim::agents::work_factors(b, j).total()),
        _ => 0.0,
    };
    let mut list: Vec<&Beaver> = s.colony.beavers.iter().filter(|b| matches_filter(s, b, f)).collect();
    list.sort_by(|a, b| {
        let o = match col {
            BeaverCol::Pond => pond_name(a).cmp(&pond_name(b)).then(family(a).cmp(&family(b))).then(b.age_days.total_cmp(&a.age_days)),
            BeaverCol::Name => a.name.cmp(&b.name),
            BeaverCol::Family => family(a).cmp(&family(b)).then(b.age_days.total_cmp(&a.age_days)),
            BeaverCol::Job => role_word(a).cmp(role_word(b)),
            BeaverCol::Doing => super::inspect::activity(s, a).2.cmp(super::inspect::activity(s, b).2),
            _ => key_f(a).total_cmp(&key_f(b)),
        };
        (if desc { o.reverse() } else { o }).then(a.id.0.cmp(&b.id.0))
    });

    let mut cols: Vec<(Option<BeaverCol>, Icon, &str, f32)> = vec![
        (None, Icon::Beaver, "", 24.0),
        (Some(BeaverCol::Name), Icon::Beaver, "Name", 160.0),
    ];
    if show_pond {
        cols.push((Some(BeaverCol::Pond), Icon::Pond, "Pond", 130.0));
    }
    cols.extend([
        (Some(BeaverCol::Age), Icon::Hourglass, "Age", 46.0),
        (Some(BeaverCol::Family), Icon::Home, "Family", 120.0),
        (Some(BeaverCol::Job), Icon::Jobs, "Job", 96.0),
        (Some(BeaverCol::Doing), Icon::Walk, "Doing", 32.0),
        (None, Icon::Check, "Traits", 160.0),
        (Some(BeaverCol::Pace), Icon::Fast2, "Pace", 56.0),
    ]);

    u.row(6.0, |r| {
        for &(sort, icon, name, w) in &cols {
            let v = r.node(Node { width: Val::Px(w), flex_shrink: 0.0, ..row_node(3.0) }, |h| {
                if !name.is_empty() {
                    h.icon(icon, 13.0, if sort == Some(col) { INK } else { MUTED });
                    if w >= 46.0 { h.text(name, 11.0, if sort == Some(col) { INK } else { MUTED }); }
                }
                if sort == Some(col) { h.icon(if desc { Icon::Down } else { Icon::Up }, 9.0, ACCENT); }
            });
            if !name.is_empty() { v.tip(Tip::name(name)); }
            if let Some(k) = sort { v.action(HudAction::Sort(k)); }
        }
    });
    u.rule();
    u.col(2.0, |rows| {
        for b in &list { beaver_row(c, rows, b, &family(b), show_pond); }
    });
    if list.is_empty() {
        u.text("No beavers match.", 12.0, MUTED);
    }
    u.rule();
    u.row(8.0, |r| {
        r.icon(Icon::Beaver, 14.0, MUTED);
        r.bold(format!("{} / {} beavers", list.len(), s.colony.population()), 12.0, MUTED);
    });
}

fn beaver_row(c: &Ctx, u: &mut Ui, b: &Beaver, family: &str, show_pond: bool) {
    let s = c.s;
    let cell = |w: f32| Node { width: Val::Px(w), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(4.0) };
    let pid = sim::ponds::pond_of_beaver(s, b.id);
    let is_leader = pid.dam().is_some() && s.ponds.leaders.get(&pid) == Some(&b.id);
    let (role, (job_i, job_col, job_name, _), (icon, icon_col, word), paced) = (
        sim::jobs::role_of(s, b.id),
        super::inspect::job(s, b),
        super::inspect::activity(s, b),
        pace(s, b),
    );
    let mut skills = Tip::name(job_name);
    for j in sim::colony::Job::all() {
        skills.push(TipLine::new(j.row().skill.as_str(), format!("{:.0}%", b.skills[j] * 100.0)).color(if Some(j) == role { ACCENT } else { INK }));
    }
    let row = u.row(6.0, |r| {
        r.node(Node { justify_content: JustifyContent::Center, ..cell(24.0) }, |t| { t.token(Icon::Beaver, token_px(b.stage) * 0.75, Some(doing(s, b))); });
        r.node(cell(160.0), |x| {
            x.bold(full_name(s, b.id, &b.name), 12.0, INK);
            if is_leader { x.icon(Icon::Adult, 12.0, ACCENT).tip(Tip::name("Pond leader")); }
        });
        if show_pond {
            r.node(cell(130.0), |x| {
                x.text(sim::ponds::pond_name(s, pid), 11.0, if is_leader { ACCENT } else if pid.dam().is_some() { WATER } else { MUTED });
            });
        }
        r.node(cell(46.0), |x| { x.text(format!("{:.1}", b.age_years()), 12.0, INK); });
        r.node(cell(120.0), |x| { x.text(family, 11.0, MUTED); });
        r.node(cell(96.0), |x| { x.icon(job_i, 14.0, job_col); x.text(job_name, 11.0, INK); }).tip(skills);
        r.node(cell(32.0), |x| { x.icon(icon, 14.0, icon_col); }).tip(Tip::name(word));
        r.node(cell(160.0), |x| {
            let g = super::life::genetic_icons(x, b, 13.0);
            let e = super::life::epithet_icons(x, b, 13.0);
            if !g && !e { x.text("—", 11.0, MUTED); }
        });
        let v = r.node(cell(56.0), |x| match &paced { Some((p, _)) => { x.bold(times(*p), 12.0, factor_col(*p)); } None => { x.text("—", 12.0, MUTED); } });
        if let Some((_, tip)) = paced { v.tip(tip); }
        r.spacer();
        r.pebble(Icon::Focus, 10.0, HudAction::GoTo(NoticeAt::Beaver(b.id)), Peb::Idle).tip(Tip::name("Locate"));
    });
    row.node.height = Val::Px(24.0);
    row.action(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::beaver(b.id)))));
}

fn lodges_tab(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let show_pond = !sim::ponds::list(s).is_empty();
    u.row(6.0, |r| {
        pond_filter_bar(c, r);
        chip(r, "Empty only", c.hud.only_empty_lodges, HudAction::ToggleEmptyLodges);
    }).style(|n| { n.flex_wrap = FlexWrap::Wrap; n.row_gap = Val::Px(4.0); });
    u.rule();
    let mut lodges: Vec<_> = s.buildings.buildings.iter()
        .filter(|b| b.is_home_ready())
        .filter(|b| c.hud.ledger_pond.is_none_or(|p| sim::ponds::pond_of_building(s, b.id) == p))
        .filter(|b| !c.hud.only_empty_lodges || !s.colony.beavers.iter().any(|x| x.lodge == Some(b.id)))
        .collect();
    lodges.sort_by_key(|b| (sim::ponds::pond_of_building(s, b.id), b.id));
    if lodges.is_empty() {
        empty_badge(u, Icon::Home, Some(Tip::name("No lodges yet")));
        return;
    }
    u.row(8.0, |r| {
        r.text("Family / Lodge", 11.0, MUTED).style(|n| n.width = Val::Px(190.0));
        if show_pond { r.text("Pond", 11.0, MUTED).style(|n| n.width = Val::Px(140.0)); }
        r.text("Residents", 11.0, MUTED).style(|n| n.width = Val::Px(100.0));
        r.text("Status", 11.0, MUTED).style(|n| n.width = Val::Px(140.0));
        r.text("Condition", 11.0, MUTED).style(|n| n.width = Val::Px(90.0));
    });
    u.rule();
    u.col(3.0, |rows| {
        for b in &lodges {
            let pid = sim::ponds::pond_of_building(s, b.id);
            let mems: Vec<_> = s.colony.beavers.iter().filter(|x| x.lodge == Some(b.id)).collect();
            let title = s.colony.lodge_family(b.id).and_then(|f| s.colony.family(f))
                .map_or_else(|| format!("Empty lodge #{}", b.id.0), |f| format!("{} family", f.name));
            let adults = mems.iter().filter(|x| x.stage == Stage::Adult).count();
            let young = mems.len() - adults;
            let preg = mems.iter().any(|x| x.pregnancy.is_some());
            let cond = b.home_condition(&s.water.depth);
            let row = rows.row(8.0, |r| {
                r.node(Node { width: Val::Px(190.0), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(6.0) }, |x| {
                    x.icon(Icon::Home, 15.0, if mems.is_empty() { MUTED } else { MUD });
                    x.bold(title, 12.0, if mems.is_empty() { MUTED } else { INK });
                });
                if show_pond {
                    r.text(sim::ponds::pond_name(s, pid), 12.0, if pid.dam().is_some() { WATER } else { MUTED }).style(|n| n.width = Val::Px(140.0));
                }
                r.bold(format!("{} / {}", mems.len(), sim::colony::LODGE_CAPACITY), 12.0, if mems.is_empty() { MUTED } else { INK }).style(|n| n.width = Val::Px(100.0));
                let comp = if mems.is_empty() { "Available".into() } else if preg { format!("{adults}A · {young}Y · expecting") } else { format!("{adults}A · {young}Y") };
                r.text(comp, 11.0, if preg { GOOD } else { MUTED }).style(|n| n.width = Val::Px(140.0));
                r.node(Node { width: Val::Px(90.0), flex_shrink: 0.0, ..row_node(2.0) }, |x| { x.pips(cond, level_color(cond)); });
                r.spacer();
                r.pebble(Icon::Focus, 10.0, HudAction::GoTo(NoticeAt::Building(b.id)), Peb::Idle).tip(Tip::name("Locate"));
            });
            row.node.height = Val::Px(26.0);
            row.action(HudAction::Overlay(Some(Overlay::Ledger(LedgerView::lodge(b.id)))));
        }
    });
}

fn works_tab(c: &Ctx, u: &mut Ui) {
    u.row(5.0, |r| {
        for (wt, lbl) in [(WorksTab::Dams, "Dams"), (WorksTab::Canals, "Canals"), (WorksTab::Rafts, "Rafts"), (WorksTab::Buildings, "Buildings"), (WorksTab::Upkeep, "Upkeep")] {
            chip(r, lbl, c.hud.works_tab == wt, HudAction::WorksTab(wt));
        }
    });
    u.rule();
    match c.hud.works_tab {
        WorksTab::Dams => dams_view(c, u),
        WorksTab::Canals => canals_view(c, u),
        WorksTab::Rafts => rafts_view(c, u),
        WorksTab::Buildings => buildings_view(c, u),
        WorksTab::Upkeep => super::costs::upkeep_tab(c, u),
    }
}

fn trade_book(s: &sim::SimState, u: &mut Ui) {
    use sim::economy::{self, Mode};
    let shipments = economy::shipments(s);
    u.rule();
    u.bold("Supply policies", 14.0, INK);
    u.text("Click a pond to set reserves, share surplus or request imports. A rafter at either landing can carry a load.", 11.0, MUTED);
    for p in sim::ponds::list(s).into_iter().filter(|p| p.settled) {
        let orders = s.ponds.orders.get(&p.id);
        u.row(8.0, |r| {
            r.small_button(Some(Icon::Pond), Some(&p.name), Some(HudAction::OpenSupply(p.id)), Tip::name("Edit supply policies"), Small::Idle);
            if let Some(id) = economy::project(s, p.id) && let Some(b) = s.buildings.building(id) {
                r.text(format!("{} #{}", b.kind.name(), id.0), 11.0, ACCENT).action(HudAction::GoTo(NoticeAt::Building(id)));
            }
            for duty in [sim::content::Duty::Gather, sim::content::Duty::Haul, sim::content::Duty::Raft, sim::content::Duty::Build] {
                let names = s.colony.beavers.iter().filter(|b| s.ponds.beaver_pond_of(b.id) == p.id
                    && sim::jobs::role_of(s, b.id).is_some_and(|j| j.duty() == duty)).map(|b| b.name.as_str()).collect::<Vec<_>>();
                let label = match duty { sim::content::Duty::Gather => "Gather", sim::content::Duty::Haul => "Haul", sim::content::Duty::Raft => "Raft", _ => "Build" };
                r.text(format!("{label} {}", names.len()), 11.0, MUTED).tip(Tip::name(label).line("Assigned", names.join(", ")));
            }
        }).style(|n| n.flex_wrap = FlexWrap::Wrap);
        for g in Good::all() {
            let rule = economy::policy(s, p.id, g);
            let sent = orders.and_then(|o| o.delivered.get(&g)).copied().unwrap_or_default();
            let received = orders.and_then(|o| o.received.get(&g)).copied().unwrap_or_default();
            let aboard = economy::incoming(s, p.id, g);
            if rule == economy::Policy::default() && sent + received + aboard == 0.0 { continue; }
            let stock = sim::ponds::pond_stock(s, p.id, g).0;
            let target = economy::target(s, p.id, g);
            let mode = match rule.mode { Mode::Share => "Share", Mode::Import => "Import", Mode::Retain => "Retain" };
            let wait = economy::import_wait(s, &shipments, p.id, g);
            u.row(8.0, |r| {
                r.icon(good_icon(g), 14.0, good_color(g));
                r.bold(format!("{mode} {}", g.name()), 11.0, INK).style(|n| n.width = Val::Px(98.0));
                r.text(format!("Here {stock:.1}  ·  Target {target:.1}  ·  Aboard {aboard:.1}  ·  Sent {sent:.1}  ·  Received {received:.1}"), 11.0, INK);
                if let Some(why) = wait { r.text(why, 11.0, WARN); }
            }).style(|n| n.flex_wrap = FlexWrap::Wrap);
        }
    }
    for a in shipments {
        let from = s.ponds.building_pond_of(a.from);
        let to = s.ponds.building_pond_of(a.to);
        let status = if a.loading(s) { "Collecting" } else if a.ready <= 0.0 { "Needs hauling" }
            else if a.staffed(s) { "Ready" } else { "Needs rafter" };
        u.row(6.0, |r| {
            r.icon(good_icon(a.good), 14.0, good_color(a.good));
            r.bold(format!("{} → {}", sim::ponds::pond_name(s, from), sim::ponds::pond_name(s, to)), 12.0, WATER);
            r.text(format!("{:.1} of {:.1} {} staged", a.ready, a.amount, a.good.name()), 11.0, INK);
            r.text(status, 11.0, if status.starts_with("Needs") { WARN } else { GOOD });
            if a.priority { r.text("Priority", 11.0, ACCENT); }
        }).action(HudAction::TraceRaft(a.from, Some(a.to))).tip(Tip::name("Trace this waterway"));
    }
}

fn rafts_view(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let landings: Vec<_> = s.buildings.buildings.iter().filter(|b| b.kind.docks_rafts()).collect();
    let active_rafts = s.fleet.rafts.iter().filter(|r| r.hauler.is_some()).count();
    let routes = super::world::channels(s);
    u.row(10.0, |r| {
        r.icon(Icon::Raft, 16.0, WATER);
        r.bold(format!("{} landings · {}/{} rafts sailing · {} trips", landings.len(), active_rafts, s.fleet.rafts.len(), s.run.raft_trips), 14.0, INK);
        r.spacer();
        if let Some(pin) = &c.hud.probe { pin.revisit(s, r, None); }
        r.small_button(Some(Icon::Raft), Some("Rafts map (F6)"), Some(HudAction::SetLens(super::MapLens::Rafts)), Tip::name("Show raft routes and water depth on the map").key("F6"), Small::On);
    });
    trade_book(s, u);
    for route in sim::raft_landing::connected_routes(s) {
        let works = sim::raft_landing::waterworks_on(s, &route.cells);
        if works.is_empty() { continue; }
        u.row(6.0, |r| {
            let a = sim::ponds::pond_name(s, route.from_pond);
            let b = sim::ponds::pond_name(s, route.to_pond);
            r.text(format!("{a} ↔ {b} via"), 11.0, MUTED).action(HudAction::TraceRaft(route.from, Some(route.to)));
            for id in works {
                let owner = sim::ponds::pond_name(s, sim::ponds::pond_of_building(s, id));
                let b = s.buildings.building(id).unwrap();
                r.small_button(Some(building_icon(b.kind)), Some(&format!("{owner} · {} #{}", b.kind.name(), id.0)),
                    Some(HudAction::GoTo(NoticeAt::Building(id))), Tip::name("Inspect this part of the route"), Small::Idle);
            }
        }).style(|n| n.flex_wrap = FlexWrap::Wrap);
    }
    if landings.is_empty() {
        empty_badge(u, Icon::Raft, Some(Tip::name("No raft landings yet").key("P")));
        return;
    }
    let moved: Vec<_> = Good::all().filter(|&g| s.run.raftd[g] > 0.5).collect();
    if !moved.is_empty() {
        u.row(10.0, |r| {
            r.text("Moved:", 11.0, MUTED);
            for g in moved {
                r.row(4.0, |x| { x.icon(good_icon(g), 14.0, good_color(g)); x.bold(vol(s.run.raftd[g]), 12.0, INK); }).tip(Tip::name(format!("{} moved by raft", g.name())));
            }
        });
    }
    let flows = sim::raft_landing::flow_edges(s);
    if !flows.is_empty() {
        u.rule();
        u.row(8.0, |r| {
            for (lbl, w) in [("Route (from → to)", 260.0), ("Good", 110.0), ("Moved", 74.0), ("Trips", 56.0), ("Status", 90.0)] {
                r.text(lbl, 11.0, MUTED).style(move |n| n.width = Val::Px(w));
            }
        });
        u.rule();
        for f in &flows {
            let from_lbl = sim::ponds::pond_label(s, f.from_pond);
            let to_lbl = sim::ponds::pond_label(s, f.to_pond);
            u.row(8.0, |r| {
                r.node(Node { width: Val::Px(260.0), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(5.0) }, |x| {
                    x.icon(Icon::Raft, 13.0, if f.active > 0 { GOOD } else { WATER });
                    x.bold(format!("{from_lbl} → {to_lbl}"), 12.0, INK);
                }).action(HudAction::GoTo(NoticeAt::Pond(f.to_pond))).tip(Tip::name(format!("Focus {to_lbl}")));
                r.node(Node { width: Val::Px(110.0), flex_shrink: 0.0, ..row_node(5.0) }, |x| {
                    x.icon(good_icon(f.good), 14.0, good_color(f.good));
                    x.text(f.good.name(), 12.0, INK);
                });
                r.bold(format!("{}", f.amount.round() as i64), 12.0, good_color(f.good)).style(|n| n.width = Val::Px(74.0));
                r.text(format!("{}", f.trips), 12.0, MUTED).style(|n| n.width = Val::Px(56.0));
                let (st_lbl, st_col) = if f.active > 0 && !sim::raft_landing::route_operational(s, f.from, f.to) { ("Blocked".into(), WARN) } else if f.active > 0 { (format!("{} sailing", f.active), GOOD) } else { ("Recent".into(), MUTED) };
                r.text(st_lbl, 12.0, st_col).style(|n| n.width = Val::Px(90.0));
            }).style(|n| n.padding = UiRect::vertical(Val::Px(2.0)));
        }
    }
    u.col(8.0, |cards| {
        for (i, b) in landings.iter().enumerate() {
            let pid = sim::ponds::pond_of_building(s, b.id);
            let docks = if b.is_complete() { sim::raft_landing::docks(s, b) } else { Vec::new() };
            let rafts: Vec<_> = s.fleet.rafts.iter().filter(|r| r.raft_landing == b.id).collect();
            let linked_ponds: Vec<sim::ponds::PondId> = {
                let mut v: Vec<_> = landings.iter()
                    .filter(|o| sim::raft_landing::route_operational(s, b.id, o.id) && (sim::raft_landing::route_staffed(s, b.id) || sim::raft_landing::route_staffed(s, o.id)))
                    .map(|o| sim::ponds::pond_of_building(s, o.id))
                    .filter(|&p| p != pid)
                    .collect();
                v.sort();
                v.dedup();
                v
            };
            let blocked: Vec<_> = routes.iter().filter(|rt| rt.from == b.id || rt.to == b.id).collect();
            let fill = s.work.fills.contains(&b.id);
            cards.col(6.0, |k| {
                k.row(8.0, |r| {
                    r.icon(building_icon(b.kind), 18.0, WATER);
                    r.bold(format!("Landing {} · {}", i + 1, sim::ponds::pond_label(s, pid)), 14.0, INK)
                        .action(HudAction::GoTo(NoticeAt::Building(b.id))).tip(Tip::name("Inspect landing"));
                    if !b.is_complete() {
                        r.text("Under construction", 11.0, WARN);
                    } else if !docks.is_empty() && linked_ponds.is_empty() {
                        r.bold("No operating route ↗", 13.0, WARN).action(HudAction::TraceRaft(b.id, None));
                    } else if !linked_ponds.is_empty() {
                        let names: Vec<_> = linked_ponds.iter().map(|&p| sim::ponds::pond_label(s, p)).collect();
                        r.text(format!("Operating routes · {}", names.join(", ")), 11.0, GOOD);
                    }
                    r.spacer();
                    if b.is_complete() {
                        r.pebble(Icon::Raft, 11.0, HudAction::OpenSupply(pid), Peb::Idle).tip(Tip::name("Supply policies"));
                        r.pebble(Icon::Up, 11.0, HudAction::Cmd(sim::Command::FillStore { store: b.id, on: !fill }), if fill { Peb::Good } else { Peb::Idle })
                            .tip(Tip::name(if fill { "Filling from pond stores" } else { "Not filling" }).line(if fill { "Stop" } else { "Fill" }, ""));
                    }
                    r.pebble(Icon::Focus, 11.0, HudAction::GoTo(NoticeAt::Building(b.id)), Peb::Idle).tip(Tip::name("Locate"));
                });
                if b.is_complete() {
                    super::world::approach_row(s, k, b);
                    if let Some(pl) = s.work.place(b.id).filter(|p| !p.slots.is_empty() && p.site.is_none()) {
                        k.row(6.0, |r| {
                            r.text("Rafter", 11.0, MUTED);
                            for sl in &pl.slots {
                                match sl.beaver.and_then(|w| s.colony.beaver(w)) {
                                    Some(bv) => { r.token(Icon::Beaver, 18.0, Some(GOOD)).action(HudAction::GoTo(NoticeAt::Beaver(bv.id))).tip(Tip::titled(Some((stage_icon(bv.stage), INK)), bv.name.clone()).line(sl.role.name(), "")); }
                                    None => { r.empty_token(18.0).tip(Tip::name("Nobody yet")); }
                                }
                            }
                            r.pebble(Icon::Minus, 10.0, HudAction::Cmd(sim::Command::StaffBuilding { building: b.id, delta: -1 }), if pl.filled() > 0 { Peb::Idle } else { Peb::Faded }).tip(Tip::name("Free a beaver"));
                            r.pebble(Icon::Plus, 10.0, HudAction::Cmd(sim::Command::StaffBuilding { building: b.id, delta: 1 }), if sim::jobs::add_beaver_check(s, b.id).is_ok() { Peb::Idle } else { Peb::Faded }).tip(super::add_beaver_tip(s, b.id));
                            r.spacer();
                            for g in Good::all().filter(|&g| sim::agents::accepts(b.kind, g)) {
                                let amt = s.buildings.stores.stock_of(b.id, g);
                                if amt >= 0.5 {
                                    r.row(3.0, |x| { x.icon(good_icon(g), 13.0, good_color(g)); x.text(format!("{}", amt.round() as i64), 11.0, INK); }).tip(Tip::name(g.name()));
                                }
                            }
                        });
                    }
                    for rf in &rafts {
                        k.row(6.0, |r| {
                            r.icon(Icon::Raft, 13.0, if rf.hauler.is_some() { GOOD } else { MUTED });
                            match rf.hauler {
                                Some(who) => {
                                    let name = s.colony.beaver(who).map_or_else(|| "Rafter".into(), |x| x.name.clone());
                                    r.bold(name, 11.0, INK).action(HudAction::GoTo(NoticeAt::Beaver(who)));
                                    if let Some(sim::agents::Task::Raft { from, to, good, leg, .. }) = s.agents.get(who).map(|a| &a.task) {
                                        let phase = match leg {
                                            0..=2 => "Fetching",
                                            3..=4 if !sim::raft_landing::route_operational(s, *from, *to) => "Waiting for water",
                                            3..=4 => "Delivering",
                                            _ => "Returning",
                                        };
                                        if let Some(l) = s.agents.get(who).and_then(|a| a.load) { r.bold(vol(l.amount), 11.0, INK); }
                                        r.icon(good_icon(*good), 13.0, good_color(*good));
                                        r.text(format!("{phase} {} → {}", sim::ponds::pond_name(s, sim::ponds::pond_of_building(s, *from)), sim::ponds::pond_name(s, sim::ponds::pond_of_building(s, *to))), 11.0, MUTED);
                                    }
                                }
                                None => { r.text(format!("Raft #{} · Docked", rf.id + 1), 11.0, MUTED); }
                            }
                        });
                    }
                    for rt in blocked {
                        let other = if rt.from == b.id { rt.to } else { rt.from };
                        k.row(6.0, |r| {
                            r.icon(Icon::Blocked, 12.0, WARN);
                            r.text(format!("Channel to {}", sim::ponds::pond_name(s, sim::ponds::pond_of_building(s, other))), 12.0, MUTED);
                            r.bold(rt.summary(s), 12.0, WARN).action(HudAction::TraceRaft(b.id, Some(other)));
                        });
                    }
                }
            }).style(|n| n.padding = UiRect::all(Val::Px(10.0))).bg(Color::srgba(0.0, 0.0, 0.0, 0.16));
        }
    });
}

fn stat(r: &mut Ui, icon: Icon, col: Color, value: String, value_col: Color, tip: Tip) {
    r.row(4.0, |x| { x.icon(icon, 15.0, col); x.bold(value, 12.0, value_col); }).style(|n| n.min_width = Val::Px(76.0)).tip(tip);
}

fn empty_badge(u: &mut Ui, icon: Icon, tip: Option<Tip>) {
    let r = u.row(6.0, |r| { r.icon(icon, 20.0, MUTED); r.bold("0", 14.0, MUTED); });
    if let Some(t) = tip { r.tip(t); }
}

fn dams_view(c: &Ctx, u: &mut Ui) {
    let (s, cell_area) = (c.s, c.s.water.cell_m * c.s.water.cell_m);
    let list: Vec<_> = s.buildings.buildings.iter().filter(|b| b.kind.is_dam() && b.dam.is_some()).collect();
    if list.is_empty() { empty_badge(u, building_icon(BuildingKind::dam()), Some(Tip::name("No dams yet").key("Z"))); return; }
    let total: f32 = list.iter().filter_map(|b| b.dam.as_deref()?.pond.as_ref()).map(|p| p.volume * cell_area).sum();
    u.row(10.0, |r| { r.icon(Icon::Drop, 16.0, WATER); r.bold(format!("{} m³ held across {} dams", vol(total), list.len()), 14.0, INK); }).tip(Tip::name("Water held behind every dam"));
    u.col(8.0, |cards| {
        for (i, b) in list.iter().enumerate() {
            let d = b.dam.as_deref().expect("dam");
            let (health, built) = (sim::dams::health(s, d), d.cells.iter().filter(|c| sim::dams::built(s, c.cell) > 0.0).collect::<Vec<_>>());
            let weak = built.iter().filter(|c| sim::dams::integrity(s, c.cell) < sim::dams::REPAIR_BELOW).count();
            let lowest = built.iter().map(|c| sim::dams::integrity(s, c.cell)).fold(1.0f32, f32::min);
            let height = if built.is_empty() { 0.0 } else { built.iter().map(|c| sim::dams::built(s, c.cell)).sum::<f32>() / built.len() as f32 };
            let target = if d.cells.is_empty() { 0.0 } else { d.cells.iter().map(|c| c.target).sum::<f32>() / d.cells.len() as f32 };
            cards.col(6.0, |k| {
                k.row(10.0, |r| {
                    r.icon(building_icon(BuildingKind::dam()), 18.0, MUD);
                    r.bold(sim::names::pond_name(s, b.id).map_or_else(|| format!("Dam {}", i + 1), |n| n.to_string()), 14.0, INK)
                        .action(HudAction::OpenWorks(b.id)).tip(Tip::name("Open dam details"));
                    r.pips(health, level_color(health)).tip(Tip::name("Condition").with_value(format!("{:.0}%", health * 100.0)).line("Weakest cell", format!("{:.0}%", lowest * 100.0)).line("Cells to repair", format!("{weak}")));
                    r.spacer();
                    let left = sim::dams::loads_left(s, b.id);
                    if left > 0 { stat(r, good_icon(sim::dams::material()), good_color(sim::dams::material()), format!("{left}"), INK, Tip::name("Loads still to carry")); }
                    r.pebble(Icon::Hammer, 11.0, HudAction::Cmd(sim::Command::SetUpkeep { building: b.id, on: !d.upkeep }), if d.upkeep { Peb::Good } else { Peb::Idle }).tip(Tip::name(if d.upkeep { "Kept in repair" } else { "Not kept in repair" }).line(if d.upkeep { "Stop" } else { "Keep in repair" }, ""));
                    super::costs::page_button(c, r, b.id);
                    r.pebble(Icon::Focus, 11.0, HudAction::GoTo(NoticeAt::Building(b.id)), Peb::Idle).tip(Tip::name("Locate"));
                });
                super::costs::upkeep_over(c, k, b.id, c.hud.span);
                k.row(8.0, |r| {
                    match d.pond.as_ref() {
                        Some(p) => {
                            stat(r, Icon::Drop, WATER, vol(p.volume * cell_area), INK, Tip::name("Water held (m³)").line("Pond cells", format!("{}", p.area)));
                            stat(r, Icon::Rise, WATER, sim::dams::drop(s, d).map_or("-".into(), |r| format!("+{r:.1} m")), INK, Tip::name("Level rise").line("Above the water below the dam", ""));
                            let fill = ((p.level - p.bottom) / (p.full_level - p.bottom).max(0.01)).clamp(0.0, 1.0);
                            r.row(4.0, |x| { x.icon(Icon::Gauge, 15.0, WATER); x.ticks(fill, 6, 48.0, 10.0, WATER); })
                                .tip(Tip::name(sim::names::pond_name(s, b.id).unwrap_or("Pond")).with_value(format!("{:.0}%", fill * 100.0)).line("Deepest", format!("{:.1} m", p.max_depth)).line("Full in", if p.days_to_full <= 0.0 { "Full".into() } else if p.days_to_full.is_finite() { days(p.days_to_full) } else { "Never".into() }));
                            let week = d.history.len().min(7);
                            if week >= 2 {
                                let dl = d.history[d.history.len() - 1].level - d.history[d.history.len() - week].level;
                                let col = if dl < -0.02 { BAD } else if dl > 0.02 { GOOD } else { INK };
                                stat(r, if dl < 0.0 { Icon::Down } else { Icon::Up }, col, format!("{dl:+.2}"), col, Tip::name(format!("Level over {week} days (m)")));
                            }
                            let (icon, word) = match p.spill {
                                sim::dams::Spill::None => (Icon::Check, "Holding"),
                                sim::dams::Spill::Over(_) => (Icon::Crest, "Pouring over the crest"),
                                sim::dams::Spill::Around(_) => (Icon::Flood, "Running round an end"),
                                sim::dams::Spill::Gate(_) => (Icon::Lock, "Let out by a gate"),
                            };
                            let badge = r.icon(icon, 15.0, if matches!(p.spill, sim::dams::Spill::Around(_)) { WARN } else { MUTED });
                            badge.tip(Tip::name(word));
                            if matches!(p.spill, sim::dams::Spill::Around(_) | sim::dams::Spill::Over(_)) {
                                badge.action(HudAction::TraceSpill(b.id));
                            }
                        }
                        None => { r.icon(Icon::Drop, 15.0, MUTED).tip(Tip::name("No pond yet")); }
                    }
                    r.spacer();
                    stat(r, Icon::Crest, MUD, format!("{height:.1}/{target:.1}"), INK, Tip::name("Wall height (m)").line("Built / planned", "").line("Cells", format!("{}", d.cells.len())).line("Gates", format!("{}", d.gates.len())));
                });
                if d.history.len() >= 2 {
                    let lo = d.history.iter().map(|x| x.level).fold(f32::INFINITY, f32::min);
                    let hi = d.history.iter().map(|x| x.level).fold(f32::NEG_INFINITY, f32::max);
                    let span = (hi - lo).max(0.05);
                    k.sparkline(d.history.iter().map(|x| (x.level - lo) / span), (720.0 / d.history.len() as f32 - 1.0).max(1.0), 18.0, WATER.with_alpha(0.6))
                        .tip(Tip::name("Pond level").line("Days", format!("{}", d.history.len())).line("Range", format!("{:.2} m", hi - lo)));
                }
            }).style(|n| n.padding = UiRect::all(Val::Px(10.0))).bg(Color::srgba(0.0, 0.0, 0.0, 0.16));
        }
    });
}

fn canals_view(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let list: Vec<_> = s.buildings.buildings.iter().filter(|b| b.canal.is_some()).collect();
    if list.is_empty() { empty_badge(u, building_icon(BuildingKind::canal()), Some(Tip::name("No canals yet"))); return; }
    u.col(8.0, |cards| {
        for (i, b) in list.iter().enumerate() {
            let k = b.canal.as_ref().expect("canal");
            let (health, st) = (sim::canals::health(s, k), k.status.as_ref());
            let pid = sim::ponds::pond_of_building(s, b.id);
            cards.col(6.0, |card| {
                card.row(10.0, |r| {
                    r.icon(building_icon(b.kind), 18.0, MUD);
                    let title = if b.kind.is_pond_excavation() {
                        sim::names::pond_name(s, b.id).map_or_else(|| format!("{} {}", b.kind.name(), i + 1), str::to_string)
                    } else {
                        format!("{} {}", b.kind.name(), i + 1)
                    };
                    r.bold(title, 14.0, INK).action(HudAction::OpenWorks(b.id)).tip(Tip::name("Open details"));
                    if pid.dam().is_some() && pid != sim::ponds::PondId::of_dam(b.id) { r.text(sim::ponds::pond_name(s, pid), 11.0, WATER); }
                    r.pips(health, level_color(health)).tip(Tip::name("Condition").with_value(format!("{:.0}%", health * 100.0)).line("Silted cells", format!("{}", st.map_or(0, |x| x.silted))));
                    r.spacer();
                    r.pebble(Icon::Hammer, 11.0, HudAction::Cmd(sim::Command::SetUpkeep { building: b.id, on: !k.upkeep }), if k.upkeep { Peb::Good } else { Peb::Idle }).tip(Tip::name(if k.upkeep { "Kept in repair" } else { "Not kept in repair" }).line(if k.upkeep { "Stop" } else { "Keep in repair" }, ""));
                    super::costs::page_button(c, r, b.id);
                    r.pebble(Icon::Focus, 11.0, HudAction::GoTo(NoticeAt::Building(b.id)), Peb::Idle).tip(Tip::name("Locate"));
                });
                super::costs::upkeep_over(c, card, b.id, c.hud.span);
                if let Some(st) = st {
                    let rect = b.kind.excavation().is_some_and(|e| e.shape == sim::content::DigShape::Rect);
                    card.row(8.0, |r| {
                        if rect {
                            stat(r, Icon::Drop, WATER, format!("{}/{}", st.wet, st.cells), INK, Tip::name("Wet cells"));
                            stat(r, Icon::Gauge, WATER, format!("{:.1} m", st.mean_depth), INK, Tip::name("Mean depth"));
                            stat(r, Icon::Down, if st.silted > 0 { WARN } else { MUTED }, format!("{}", st.silted), INK, Tip::name("Silted cells"));
                        } else {
                            stat(r, Icon::Raft, WATER, format!("{}/{}", st.floatable, st.cells), INK, Tip::name("Cells that float a raft"));
                            stat(r, Icon::Down, if st.silted > 0 { WARN } else { MUTED }, format!("{}", st.silted), INK, Tip::name("Silted cells"));
                            stat(r, Icon::Upstream, WATER, format!("{}/d", num(st.inflow)), INK, Tip::name("Water in (m³ a day)"));
                            stat(r, Icon::Push, WARN, format!("{}/d", num(st.outflow)), INK, Tip::name("Water out (m³ a day)"));
                        }
                    });
                }
            }).style(|n| n.padding = UiRect::all(Val::Px(10.0))).bg(Color::srgba(0.0, 0.0, 0.0, 0.16));
        }
    });
}

fn buildings_view(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let show_pond = !sim::ponds::list(s).is_empty();
    pond_filter_bar(c, u);
    let mut list: Vec<_> = s.buildings.buildings.iter()
        .filter(|b| !b.kind.is_waterworks())
        .filter(|b| c.hud.ledger_pond.is_none_or(|p| sim::ponds::pond_of_building(s, b.id) == p))
        .collect();
    list.sort_by(|a, b| sim::ponds::pond_of_building(s, a.id).cmp(&sim::ponds::pond_of_building(s, b.id)).then(a.kind.cmp(&b.kind)).then(a.id.cmp(&b.id)));
    if list.is_empty() { empty_badge(u, Icon::Building, None); return; }
    let max = sim::buildings::MAX_BUILDING_DEPTH;
    u.row(8.0, |r| {
        r.node(Node { width: Val::Px(160.0), flex_shrink: 0.0, ..row_node(3.0) }, |h| { h.icon(Icon::Building, 13.0, MUTED); h.text("Building", 11.0, MUTED); });
        if show_pond {
            r.node(Node { width: Val::Px(130.0), flex_shrink: 0.0, ..row_node(3.0) }, |h| { h.icon(Icon::Pond, 13.0, MUTED); h.text("Pond", 11.0, MUTED); });
        }
        for (icon, name, w) in [(Icon::Check, "State", 120.0), (Icon::Health, "Condition", 86.0), (Icon::Drop, "Water depth", 140.0), (Icon::Beaver, "Beavers", 64.0)] {
            r.node(Node { width: Val::Px(w), flex_shrink: 0.0, ..row_node(3.0) }, |h| { h.icon(icon, 13.0, MUTED); h.text(name, 11.0, MUTED); });
        }
    });
    u.rule();
    u.col(2.0, |rows| {
        for b in &list {
            let (depth, flooded) = (sim::buildings::flood_depth(b, &s.water.depth), sim::buildings::flooded(b, &s.water.depth));
            let dcol = if flooded { BAD } else if depth > 0.75 * max { WARN } else { WATER };
            let pid = sim::ponds::pond_of_building(s, b.id);
            let row = rows.row(8.0, |r| {
                r.node(Node { width: Val::Px(160.0), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(6.0) }, |x| { x.icon(building_icon(b.kind), 16.0, INK); x.bold(b.kind.spec().name.as_str(), 12.0, INK); });
                if show_pond {
                    r.text(sim::ponds::pond_name(s, pid), 11.0, if pid.dam().is_some() { WATER } else { MUTED }).style(|n| n.width = Val::Px(130.0));
                }
                r.node(Node { width: Val::Px(120.0), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(4.0) }, |x| {
                    if let Some((icon, word, goods, col)) = status_line(s, b.id) {
                        if let Some(i) = icon { x.icon(i, 13.0, col); }
                        x.text(word, 11.0, col);
                        for g in goods { x.icon(good_icon(g), 12.0, good_color(g)); }
                    }
                });
                r.node(Node { width: Val::Px(86.0), flex_shrink: 0.0, ..row_node(2.0) }, |x| { if b.is_complete() { x.pips(b.condition, level_color(b.condition)); } })
                    .tip(Tip::name("Condition").with_value(format!("{:.0}%", b.condition * 100.0)));
                r.node(Node { width: Val::Px(140.0), flex_shrink: 0.0, ..row_node(4.0) }, |x| { x.ticks(depth / max, 8, 80.0, 8.0, dcol); x.text(format!("{depth:.2} m"), 11.0, dcol); })
                    .tip(Tip::name(if flooded { "Flooded: out of use, wearing fast" } else { "Water" }).line("Here", format!("{depth:.2} m")).line("At most", format!("{max:.1} m")));
                r.node(Node { width: Val::Px(64.0), flex_shrink: 0.0, ..row_node(3.0) }, |x| {
                    if let Some(pl) = s.work.place(b.id).filter(|p| !p.slots.is_empty() && p.site.is_none()) {
                        x.icon(Icon::Beaver, 13.0, MUTED);
                        x.text(format!("{}/{}", pl.filled(), pl.slots.len()), 11.0, if pl.filled() == 0 { WARN } else { INK });
                    }
                });
                r.spacer();
                r.pebble(Icon::Focus, 10.0, HudAction::GoTo(NoticeAt::Building(b.id)), Peb::Idle).tip(Tip::name("Locate"));
            });
            row.node.height = Val::Px(24.0);
            let open = if b.kind.is_home() && b.is_complete() {
                HudAction::Overlay(Some(Overlay::Ledger(LedgerView::lodge(b.id))))
            } else {
                HudAction::OpenWorks(b.id)
            };
            row.action(open);
        }
    });
}

fn stores_tab(c: &Ctx, u: &mut Ui) {
    let s = c.s;
    let ponds = sim::ponds::list(s);
    pond_filter_bar(c, u);
    let fp = c.hud.ledger_pond.filter(|pid| ponds.iter().any(|p| p.id == *pid));
    u.row(10.0, |r| {
        for (lbl, w) in [("Good", 114.0), ("Stock", 190.0), ("Usable", 104.0), ("Net / day", 84.0), ("60-day trend", 130.0)] {
            r.text(lbl, 11.0, MUTED).style(move |n| n.width = Val::Px(w));
        }
    });
    u.rule();
    for g in Good::all() {
        let totals = sim::stock::totals(s, fp, g);
        let (have, cap) = (totals.usable, totals.capacity);
        let net = match fp {
            Some(pid) => s.ledger.pond_net_per_day(pid, g),
            None => s.ledger.in_per_day(g) - s.ledger.out_per_day(g),
        };
        let ncol = if net > 0.05 { GOOD } else if net < -0.05 { BAD } else { MUTED };
        u.row(10.0, |r| {
            r.node(Node { width: Val::Px(114.0), flex_shrink: 0.0, ..row_node(8.0) }, |x| {
                x.icon(good_icon(g), 18.0, good_color(g));
                x.bold(g.name(), 12.0, INK);
            });
            r.node(Node { width: Val::Px(190.0), flex_shrink: 0.0, ..row_node(0.0) }, |x| {
                x.ticks(if cap > 0.0 { have / cap } else { 0.0 }, 12, 184.0, 11.0, ACCENT);
            });
            let qty = if cap < 0.5 { format!("{}", have.round() as i64) } else { format!("{} / {}", have.round() as i64, cap.round() as i64) };
            r.bold(qty, 12.0, INK).style(|n| n.width = Val::Px(104.0));
            let net_txt = if s.ledger.has_data() { format!("{}/d", signed(net)) } else { "—".into() };
            r.bold(net_txt, 12.0, ncol).style(|n| n.width = Val::Px(84.0));
            let hist: Vec<f32> = s.ledger.colony.iter().rev().take(60).rev().map(|d| match fp {
                Some(pid) => d.ponds.get(&pid).map_or(0.0, |p| p.stock[g]),
                None => d.stock[g],
            }).collect();
            let top = hist.iter().copied().fold(1.0f32, f32::max);
            r.node(Node { width: Val::Px(130.0), height: Val::Px(20.0), align_items: AlignItems::FlexEnd, ..row_node(1.0) }, |sp| {
                for v in &hist {
                    sp.add(VNode::new(Node { width: Val::Px(2.0), height: Val::Px((v / top * 20.0).max(1.0)), ..default() })).bg(good_color(g).with_alpha(0.75));
                }
            });
        })
        .style(|n| { n.padding = UiRect::vertical(Val::Px(3.0)); })
        .tip(match fp { Some(pid) => pond_good_tip(s, pid, g), None => good_tip(s, g) });
    }
    if fp.is_none() && !ponds.is_empty() {
        u.rule();
        u.row(8.0, |r| {
            r.text("By pond", 11.0, MUTED).style(|n| n.width = Val::Px(150.0));
            r.text("Pop", 11.0, MUTED).style(|n| n.width = Val::Px(54.0));
            for g in Good::all() {
                r.node(Node { width: Val::Px(96.0), flex_shrink: 0.0, ..row_node(4.0) }, |h| {
                    h.icon(good_icon(g), 13.0, good_color(g));
                    h.text(g.name(), 11.0, MUTED);
                });
            }
        });
        u.rule();
        for p in &ponds {
            let pid = p.id;
            u.row(8.0, |r| {
                r.node(Node { width: Val::Px(150.0), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(5.0) }, |x| {
                    x.icon(Icon::Pond, 13.0, WATER);
                    x.bold(p.name.clone(), 12.0, INK);
                }).action(HudAction::LedgerPond(Some(pid))).tip(Tip::name("Filter to this pond"));
                r.bold(format!("{}", p.population), 12.0, INK).style(|n| n.width = Val::Px(54.0));
                for g in Good::all() {
                    let (h, cap) = sim::ponds::pond_stock(s, pid, g);
                    let q = if cap < 0.5 { format!("{}", h.round() as i64) } else { format!("{}/{}", h.round() as i64, cap.round() as i64) };
                    let gcol = if g == Good::food() && p.population > 0 && h < 0.5 { BAD } else if h > 0.5 || cap > 0.5 { INK } else { MUTED };
                    r.text(q, 12.0, gcol).style(|n| n.width = Val::Px(96.0)).tip(pond_good_tip(s, pid, g));
                }
            }).style(|n| n.padding = UiRect::vertical(Val::Px(2.0)));
        }
    }
}
