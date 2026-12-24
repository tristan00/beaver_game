use super::ui::*;
use super::words::*;
use super::{ColonyTab, HudAction, HudState, LedgerTab, LedgerView, MapLens, NoticeAt, Overlay, Tool};
use crate::build_logic;
use crate::flow::{Cell, Selection};
use crate::icons::Icon;
use crate::sim_driver::{SimClock, Speed};
use bevy::prelude::*;
use sim::buildings::{BuildingId, BuildingKind, Good, Status};
use sim::calendar::{self, Date, Season};
use sim::colony::Stage;
use sim::hud::{Breakdown, Fix, Problem, ProblemKind, Severity, Source, Subject};

pub struct Ctx<'a> {
    pub s: &'a sim::SimState,
    pub hud: &'a HudState,
    pub clock: &'a SimClock,
    pub sel: Selection,
    pub lens: MapLens,
    pub active_lens: MapLens,
    pub hover: Option<Cell>,
    pub works_cell: Option<Cell>,
    pub problems: &'a [Problem],
    pub minimap: Option<&'a super::minimap::MinimapImage>,
    pub portrait: Option<&'a crate::entities_render::portrait::PortraitImage>,
    pub view_cell: (f32, f32),
    pub cursor: Option<Vec2>,
    pub journal: &'a [super::Notice],
    pub now: f32,
    pub welcome: bool,
}

pub const RIGHT_W: f32 = 320.0;
const BADGE: f32 = 44.0;

fn abs(left: Option<f32>, right: Option<f32>, top: Option<f32>, bottom: Option<f32>) -> Node {
    let v = |x: Option<f32>| x.map_or(Val::Auto, Val::Px);
    Node { position_type: PositionType::Absolute, left: v(left), right: v(right), top: v(top), bottom: v(bottom), ..default() }
}

fn panel_box(node: Node, f: impl FnOnce(&mut Ui)) -> VNode {
    let mut ui = Ui::default();
    ui.node(node, f);
    let mut v = ui.nodes.pop().unwrap();
    panel(&mut v);
    v
}

fn centred(bottom: f32, child: VNode) -> VNode {
    let mut v = VNode::new(Node { justify_content: JustifyContent::Center, ..abs(Some(0.0), Some(0.0), None, Some(bottom)) });
    v.children.push(child);
    v
}

pub fn breakdown_lines(s: &sim::SimState, b: &Breakdown, signed_values: bool) -> Vec<TipLine> {
    b.rows.iter().map(|r| {
        let v = if signed_values { signed(r.value) } else { num(r.value) };
        let col = if !signed_values { INK } else if r.value > 0.05 { GOOD } else if r.value < -0.05 { BAD } else { MUTED };
        let l = TipLine::new(r.label.clone(), v).color(col);
        match r.source {
            Source::Building(id) => s.buildings.building(id).map_or(l.clone(), |bb| l.icon(building_icon(bb.kind), INK)),
            Source::Beaver(id) => s.colony.beaver(id).map_or(l.clone(), |bv| l.icon(stage_icon(bv.stage), INK)),
            _ => l,
        }
    }).collect()
}

pub(super) fn staple(g: Good) -> bool {
    g.row().edible || BuildingKind::all().any(|k| k.spec().cost.iter().any(|c| c.0 == g))
}

pub(super) fn storage_decay(s: &sim::SimState, kind: BuildingKind, good: Good) -> String {
    let rate = sim::stock::decay_rate(good, kind.row().exposed, s.water.sky.at(s.time_days).ground_frozen());
    format!("{:.1}%/d", rate * 100.0)
}

fn qty_str(have: f32, cap: f32) -> String {
    if cap < 0.5 { format!("{}", have.round() as i64) } else { format!("{}/{}", have.round() as i64, cap.round() as i64) }
}

pub fn pond_good_tip(s: &sim::SimState, pid: sim::ponds::PondId, g: Good) -> Tip {
    let totals = sim::stock::totals(s, Some(pid), g);
    let (total, cap) = (totals.usable, totals.capacity);
    let ground = sim::ponds::pond_piles(s, pid, g);
    let title = if pid.dam().is_some() { format!("{} · {}", sim::ponds::pond_label(s, pid), g.name()) } else { g.name().into() };
    let mut t = Tip::titled(Some((good_icon(g), good_color(g))), title).with_value(format!("{}/{}", total.round() as i64, cap.round() as i64));
    if ground >= 0.5 { t.push(TipLine::new("On the ground", num(ground))); }
    t.push(TipLine::new("Inaccessible", num(totals.inaccessible)));
    t.push(TipLine::new("In transit", num(totals.in_transit)));
    if cap <= 0.0 {
        let hint = "Mark a free ground stockpile (U)";
        t.push(TipLine::new(if pid.dam().is_some() { "No storage in pond" } else { "No storage" }, hint).icon(Icon::Warn, BAD).color(BAD));
    }
    if g.row().edible || g.row().exposed_decay > 0.0 {
        let rate = sim::hud::stored_decay(s, Some(pid), g);
        t.push(TipLine::new("Decay rate", format!("{:.1}%/d", rate * 100.0)));
    }
    if !s.ledger.has_data() {
        t.push(TipLine::new("Per day", "-"));
    } else {
        t.push(TipLine::new("In", format!("{}/d", signed(s.ledger.pond_in_per_day(pid, g)))).color(GOOD));
        t.push(TipLine::new("Out", format!("{}/d", signed(-s.ledger.pond_out_per_day(pid, g)))).color(BAD));
    }
    t
}

fn pond_good_table(s: &sim::SimState, g: Good) -> Option<TipTable> {
    let ponds = sim::ponds::list(s);
    if ponds.is_empty() { return None; }
    let has_net = s.ledger.has_data();
    let headers = if has_net {
        vec![("Pond".into(), 148.0), ("Stock".into(), 82.0), ("Net/d".into(), 60.0)]
    } else {
        vec![("Pond".into(), 168.0), ("Stock".into(), 88.0)]
    };
    let rows = ponds.into_iter().map(|p| {
        let pid = p.id;
        let (have, cap) = sim::ponds::pond_stock(s, pid, g);
        let scol = if g == Good::food() && p.population > 0 && have < 0.5 { BAD } else if have < 0.5 && cap < 0.5 { MUTED } else { INK };
        let mut cells = vec![(p.name, INK), (qty_str(have, cap), scol)];
        if has_net {
            let net = s.ledger.pond_net_per_day(pid, g);
            let ncol = if net > 0.05 { GOOD } else if net < -0.05 { BAD } else { MUTED };
            cells.push((signed(net), ncol));
        }
        TipRow { cells, action: Some(HudAction::GoTo(NoticeAt::Pond(pid))) }
    }).collect();
    Some(TipTable { headers, rows })
}

pub fn good_tip(s: &sim::SimState, g: Good) -> Tip {
    let totals = sim::stock::totals(s, None, g);
    let total = totals.usable;
    let stored: f32 = sim::stock::open_stores(s, g).map(|b| s.buildings.stores.stock_of(b.id, g)).sum();
    let ground = (total - stored).max(0.0);
    let mut t = Tip::titled(Some((good_icon(g), good_color(g))), g.name()).with_value(format!("{}/{}", total.round() as i64, totals.capacity.round() as i64));
    if ground >= 0.5 { t.push(TipLine::new("On the ground", num(ground))); }
    t.push(TipLine::new("Inaccessible", num(totals.inaccessible)));
    t.push(TipLine::new("In transit", num(totals.in_transit)));
    if totals.capacity <= 0.0 {
        let hint = "Mark a free ground stockpile (U)";
        t.push(TipLine::new("No place to store goods", hint).icon(Icon::Warn, BAD).color(BAD));
    }
    if g.row().edible || g.row().exposed_decay > 0.0 {
        let rate = sim::hud::stored_decay(s, None, g);
        t.push(TipLine::new("Decay rate", format!("{:.1}%/d", rate * 100.0)));
    }
    if !s.ledger.has_data() {
        t.push(TipLine::new("Per day", "-"));
    } else {
        let (inn, out) = (sim::hud::good_in_breakdown(s, g), sim::hud::good_out_breakdown(s, g));
        let mut tin = Tip::titled(Some((good_icon(g), good_color(g))), "Gathered").with_value(format!("{}/d", signed(inn.total)));
        for l in breakdown_lines(s, &inn, true) { tin.push(l); }
        let mut tout = Tip::titled(Some((good_icon(g), good_color(g))), "Used").with_value(format!("{}/d", signed(-out.total.abs())));
        for mut l in breakdown_lines(s, &out, true) {
            if !l.value.starts_with('-') && l.value != "0" { l.value = format!("-{}", l.value.trim_start_matches('+')); l.color = Some(BAD); }
            tout.push(l);
        }
        t.push(TipLine::new("Gathered", format!("{}/d", signed(inn.total))).color(GOOD).nested(tin));
        t.push(TipLine::new(if g == Good::food() { "Eaten, used" } else { "Used" }, format!("{}/d", signed(-out.total.abs()))).color(BAD).nested(tout));
    }
    if let Some(tbl) = pond_good_table(s, g) { t = t.table(tbl); }
    t
}

pub(super) fn headcount_tip(s: &sim::SimState) -> Tip {
    let h = sim::jobs::headcount(s);
    let mut t = Tip::titled(Some((Icon::Beaver, INK)), "Beavers").with_value(format!("{}", h.total));
    t.push(TipLine::new("Working", format!("{}", h.working)).icon(Icon::Jobs, INK));
    t.push(TipLine::new("Free", format!("{}", h.free)).icon(Icon::Idle, if h.free > 0 { WARN } else { INK }));
    t.push(TipLine::new("Kits", format!("{}", h.kits)).icon(Icon::Kit, MUTED));
    let empty = s.buildings.buildings.iter().filter(|b| b.is_home_ready())
        .filter(|b| !s.colony.beavers.iter().any(|bv| bv.lodge == Some(b.id))).count();
    t.push(TipLine::new("Empty lodges", format!("{empty}")).icon(building_icon(BuildingKind::home()), INK));
    let mut more = Tip::name("Colony");
    for l in breakdown_lines(s, &sim::hud::headcount_breakdown(s), false) { more.push(l); }
    t.push(TipLine::new("Housing", "").nested(more));
    t.push(match s.society.newcomers(s.time_days, &s.colony, &s.buildings.buildings) {
        Ok(n) => TipLine::new("Newcomers", format!("{n} offers left this year")),
        Err(why) => TipLine::new("Newcomers", why).color(MUTED),
    });
    let infos = sim::ponds::list(s);
    if !infos.is_empty() {
        let rows = infos.into_iter().map(|p| {
            let hc = sim::jobs::headcount_pond(s, Some(p.id));
            let pcol = if p.crowding >= sim::ponds::OVERCROWD_URGENT { BAD } else if p.crowding >= sim::ponds::OVERCROWD_WARN { WARN } else { INK };
            TipRow {
                cells: vec![(p.name, INK), (format!("{}/{:.0}", p.population, p.capacity), pcol), (format!("{}", hc.free), if hc.free > 0 { WARN } else { MUTED })],
                action: Some(HudAction::GoTo(NoticeAt::Pond(p.id))),
            }
        }).collect();
        t = t.table(TipTable { headers: vec![("Pond".into(), 148.0), ("Pop".into(), 68.0), ("Free".into(), 44.0)], rows });
    }
    t.key("Tab")
}

pub fn stage_icon(st: Stage) -> Icon { match st { Stage::Kit => Icon::Kit, Stage::Yearling => Icon::Yearling, Stage::Adult => Icon::Adult } }

pub fn idle_reason_word(r: sim::jobs::IdleReason) -> &'static str {
    use sim::jobs::IdleReason::*;
    match r { NoOpenSlot => "No open job", Unreachable => "Unreachable", Resting => "Resting", Paused => "Job paused", Free => "Free" }
}

fn selected_pond(c: &Ctx) -> Option<sim::ponds::PondId> {
    match c.sel {
        Selection::Beaver(id) if c.s.colony.beaver(id).is_some() => Some(sim::ponds::pond_of_beaver(c.s, id)),
        Selection::Site(id) if c.s.buildings.building(id).is_some() => Some(sim::ponds::pond_of_building(c.s, id)),
        _ => None,
    }.filter(|p| p.dam().is_some())
}

fn rail_top(c: &Ctx) -> f32 {
    if selected_pond(c).is_some() { 114.0 } else { 58.0 }
}

pub fn strip(c: &Ctx) -> Vec<VNode> {
    let s = c.s;
    let stores = &s.buildings.stores;
    let idle = sim::jobs::idle_reasons(s);
    let free: Vec<_> = idle.iter().filter(|(_, r)| *r != sim::jobs::IdleReason::Resting).collect();
    let mut out = vec![panel_box(Node { padding: UiRect::axes(Val::Px(12.0), Val::Px(7.0)), ..abs(Some(12.0), None, Some(10.0), None) }.with_row(10.0), |u| {
        for g in Good::all() {
            let have = sim::hud::available_good(s, g);
            let cap = stores.capacity(g);
            if !staple(g) && have < 0.5 { continue; }
            let short = have < 0.5 && s.ledger.days_left(g, have).is_some();
            u.row(5.0, |r| { r.icon(good_icon(g), 19.0, good_color(g)); r.bold(qty_str(have, cap), 15.0, if short { BAD } else { INK }); }).tip(good_tip(s, g));
        }
        u.add(VNode::new(Node { width: Val::Px(2.0), height: Val::Px(20.0), ..default() })).bg(GROOVE);
        let mut tip = headcount_tip(s);
        if !free.is_empty() {
            tip.push(TipLine::new("Free now", format!("{}", free.len())).icon(Icon::Idle, ACCENT));
            for (id, why) in free.iter().take(6) {
                if let Some(b) = s.colony.beaver(*id) { tip.push(TipLine::new(b.name.clone(), idle_reason_word(*why)).icon(stage_icon(b.stage), MUTED).sub()); }
            }
        }
        u.row(6.0, |r| {
            r.icon(Icon::Beaver, 20.0, FUR);
            r.bold(format!("{}", s.colony.population()), 16.0, INK);
            if !free.is_empty() { r.add(VNode::new(Node { width: Val::Px(8.0), height: Val::Px(8.0), border_radius: BorderRadius::all(Val::Px(4.0)), margin: UiRect::bottom(Val::Px(12.0)), ..default() })).bg(ACCENT); }
        }).tip(tip).action(if free.is_empty() { HudAction::Overlay(Some(Overlay::Ledger(LedgerView::tab(LedgerTab::Beavers)))) } else { HudAction::CycleIdle });
    })];
    if let Some(pid) = selected_pond(c) {
        let label = sim::ponds::pond_label(s, pid);
        let info = sim::ponds::list(s).into_iter().find(|p| p.id == pid);
        let phc = sim::jobs::headcount_pond(s, Some(pid));
        out.push(panel_box(Node { padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)), ..abs(Some(12.0), None, Some(52.0), None) }.with_col(4.0), |u| {
            u.row(5.0, |r| {
                r.icon(Icon::Pond, 14.0, WATER);
                r.bold(label.clone(), 13.0, INK);
            }).action(HudAction::GoTo(NoticeAt::Pond(pid))).tip(Tip::name(format!("Focus {label}")));
            u.row(9.0, |r| {
                for g in Good::all() {
                    let (have, cap) = sim::ponds::pond_stock(s, pid, g);
                    if !staple(g) && have < 0.5 && cap < 0.5 { continue; }
                    let col = if g == Good::food() && phc.total > 0 && have < 0.5 { BAD } else { INK };
                    r.row(4.0, |x| {
                        x.icon(good_icon(g), 14.0, good_color(g));
                        x.bold(qty_str(have, cap), 12.0, col);
                    }).tip(pond_good_tip(s, pid, g));
                }
                r.add(VNode::new(Node { width: Val::Px(2.0), height: Val::Px(14.0), ..default() })).bg(GROOVE);
                let (pop_str, pcol) = match info {
                    Some(p) => {
                        let c = if p.crowding >= sim::ponds::OVERCROWD_URGENT { BAD } else if p.crowding >= sim::ponds::OVERCROWD_WARN { WARN } else { INK };
                        (format!("{}/{:.0}", p.population, p.capacity), c)
                    }
                    None => (format!("{}", phc.total), INK),
                };
                r.row(4.0, |x| {
                    x.icon(Icon::Beaver, 15.0, FUR);
                    x.bold(pop_str, 12.0, pcol);
                }).action(HudAction::ManagePond(pid)).tip(Tip::titled(Some((Icon::Beaver, FUR)), format!("{label} · Beavers"))
                    .line("Working", format!("{}", phc.working))
                    .line("Free", format!("{}", phc.free))
                    .line("Kits", format!("{}", phc.kits)));
            });
        }));
    }
    out
}

trait NodeExt { fn with_row(self, gap: f32) -> Self; fn with_col(self, gap: f32) -> Self; }
impl NodeExt for Node {
    fn with_row(mut self, gap: f32) -> Self { self.flex_direction = FlexDirection::Row; self.align_items = AlignItems::Center; self.column_gap = Val::Px(gap); self }
    fn with_col(mut self, gap: f32) -> Self { self.flex_direction = FlexDirection::Column; self.row_gap = Val::Px(gap); self }
}

fn season_color(se: Season) -> Color {
    match se { Season::Spring => Color::srgb(0.5, 0.74, 0.42), Season::Summer => Color::srgb(0.86, 0.7, 0.36), Season::Autumn => Color::srgb(0.72, 0.5, 0.33), Season::Winter => Color::srgb(0.8, 0.84, 0.9) }
}

fn weather(r: &mut Ui, s: &sim::SimState) {
    use sim::weather::Kind;
    let now = s.water.sky.at(s.time_days);
    let (icon, col) = match now.kind {
        Kind::Clear => (Icon::Summer, Color::srgb(0.95, 0.8, 0.4)),
        Kind::Cloudy => (Icon::Cloud, MUTED),
        Kind::Rain => (Icon::Rain, WATER),
        Kind::Storm => (Icon::Storm, Color::srgb(0.62, 0.7, 0.92)),
        Kind::Snow => (Icon::Winter, season_color(Season::Winter)),
        Kind::Blizzard => (Icon::Blizzard, season_color(Season::Winter)),
    };
    let (bitter, deg) = (s.colony.holed_up, crate::menu::degrees);
    let mut tip = Tip::titled(Some((icon, col)), now.kind.name()).line("Air", deg(now.temp_c));
    if now.temp_c - now.feels_c >= 2.0 { tip = tip.line("Feels", deg(now.feels_c)); }
    let falling = (now.rain + now.snow) * 1000.0;
    if falling >= 0.5 { tip = tip.line(if now.snow > 0.0 { "Snow" } else { "Rain" }, format!("{falling:.0} mm/day")); }
    if now.ground_frozen() { tip = tip.line("Ground frozen", ""); }
    if bitter { tip = tip.line("Beavers keep to their lodges", ""); }
    r.row(4.0, |w| { w.icon(icon, 15.0, col); w.text(deg(now.temp_c), 12.0, if bitter { WARN } else { MUTED }); }).tip(tip);
}

pub fn calendar(c: &Ctx) -> Vec<VNode> {
    let (s, d, clock) = (c.s, Date::at(c.s.time_days), c.clock);
    vec![panel_box(Node { padding: UiRect::axes(Val::Px(12.0), Val::Px(9.0)), ..abs(None, Some(12.0), Some(10.0), None) }.with_row(12.0), |u| {
        let ang = calendar::year_phase(s.time_days) * std::f32::consts::TAU;
        u.node(Node { width: Val::Px(52.0), height: Val::Px(52.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, flex_shrink: 0.0, ..default() }, |ring| {
            ring.bold(format!("{}", d.day), 14.0, INK);
            ring.add(VNode::new(Node { position_type: PositionType::Absolute, left: Val::Px(26.0 + 22.0 * ang.sin() - 5.0), top: Val::Px(26.0 - 22.0 * ang.cos() - 5.0), width: Val::Px(10.0), height: Val::Px(10.0), border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Px(5.0)), ..default() }))
                .bg(INK).border(BorderColor::all(PANEL));
        }).skin(Skin::SeasonRing).tip(Tip::titled(Some((season_icon(d.season), season_color(d.season))), d.season.name()));
        u.col(8.0, |x| {
            x.row(8.0, |r| { r.bold(format!("Year {}", d.year), 13.0, INK); r.spacer(); weather(r, s); });
            x.row(5.0, |r| {
                r.pebble(Icon::Pause, 13.0, HudAction::Pause, if clock.paused { Peb::On } else { Peb::Idle }).tip(Tip::name("Pause").key("Space"));
                for (sp, icon, key, name) in [(Speed::X1, Icon::Play, "1", "Normal speed"), (Speed::X2, Icon::Fast2, "2", "Faster"), (Speed::X3, Icon::Fast3, "3", "Fast"), (Speed::X4, Icon::Fast3, "4", "Dev speed")] {
                    if sp.allowed() {
                        r.pebble(icon, 13.0, HudAction::Speed(sp), if !clock.paused && clock.speed == sp { Peb::On } else { Peb::Idle }).tip(Tip::name(name).key(key));
                    }
                }
            });
        });
    })]
}

fn alert_face(s: &sim::SimState, p: &Problem) -> ((Icon, Color), String, String) {
    let v = p.value;
    let role_icon = || match p.subject { Some(Subject::Role(r)) => job_icon(r), _ => Icon::Jobs };
    let bld_icon = || building_icon(match p.subject { Some(Subject::Building(k)) => k, _ => BuildingKind::home() });
    let good = || match p.subject { Some(Subject::Good(g)) => g, _ => sim::dams::material() };
    let (dam_i, canal_i) = (building_icon(BuildingKind::dam()), building_icon(BuildingKind::canal()));
    let pond_tag = |base: &str| match p.subject {
        Some(Subject::Pond(pid)) if pid.dam().is_some() => format!("{base} · {}", sim::ponds::pond_name(s, pid)),
        _ => base.to_string(),
    };
    match p.kind {
        ProblemKind::Food => ((good_icon(Good::food()), good_color(Good::food())), if v < 0.5 { "0".into() } else { days(v) }, pond_tag("Food runs out")),
        ProblemKind::Idle => ((Icon::Idle, WARN), format!("{}", v as i64), "Free beavers".into()),
        ProblemKind::NoBuilders => ((Icon::Site, INK), format!("{}", v as i64), "Sites without builders".into()),
        ProblemKind::NoStorage => ((Icon::Warn, BAD), String::new(), "No place to store goods".into()),
        ProblemKind::StoreFull => { let g = good(); ((good_icon(g), good_color(g)), format!("{v:.0}%"), "Store full".into()) }
        ProblemKind::WeakDam => ((dam_i, INK), format!("{v:.0}%"), "Dam weakening".into()),
        ProblemKind::Maintenance => ((Icon::Hammer, WARN), format!("{v:.0}%"), "Building needs repair".into()),
        ProblemKind::ForestFalling => ((resource_icon(sim::resources::ResourceKind::tree()), INK), format!("-{v:.0}%"), "Forest falling".into()),
        ProblemKind::CanalDry => ((canal_i, INK), String::new(), "Canal dry".into()),
        ProblemKind::CanalSilting => ((canal_i, INK), format!("{v:.0}%"), "Canal silting".into()),
        ProblemKind::PondDraining => ((dam_i, INK), format!("-{v:.0}cm"), "Pond draining".into()),
        ProblemKind::Wolf => ((Icon::Wolf, BAD), String::new(), "Predator".into()),
        ProblemKind::NoFreeLodge => ((building_icon(BuildingKind::home()), INK), format!("{}", v as i64), "No free lodge".into()),
        ProblemKind::NoWork => ((role_icon(), INK), format!("{}", v as i64), match p.subject { Some(Subject::Role(r)) => phrase("No work for", &r.row().plural).into(), _ => "No work".into() }),
        ProblemKind::Flooded => ((bld_icon(), INK), format!("{}", v as i64), "Flooded".into()),
        ProblemKind::HighAndDry => ((bld_icon(), INK), format!("{}", v as i64), "High and dry".into()),
        ProblemKind::Overcrowded => ((Icon::Beaver, if p.severity == Severity::Urgent { BAD } else { WARN }), format!("+{v:.0}%"), pond_tag("Pond overcrowded")),
        ProblemKind::Stranger => {
            let st = match p.subject { Some(Subject::Stage(st)) => stage_icon(st), _ => Icon::Beaver };
            let name = match p.fix { Fix::InspectCandidate(id) | Fix::Accept(id) => s.society.pending().iter().find(|r| r.id == id).map(|r| sim::deeds::beaver_full_name(&r.candidate)).unwrap_or_default(), _ => String::new() };
            ((st, INK), name, "Asks to join".into())
        }
    }
}

fn fix_face(f: &Fix) -> Option<(Icon, String, String)> {
    Some(match f {
        Fix::Gather { kind, n, .. } if kind.is_food_plant() => (good_icon(Good::food()), format!("+{n}"), format!("Send {n} beavers to gather food")),
        Fix::Gather { kind, n, .. } => (resource_icon(*kind), format!("+{n}"), format!("{n} gather {}", resource_name(*kind).to_lowercase())),
        Fix::Place(k) => (building_icon(*k), "+".into(), format!("Place {}", k.spec().name.to_lowercase())),
        Fix::OpenBuilding { .. } => (Icon::Focus, "Open".into(), "Open building".into()),
        Fix::RepairBuilding { .. } => (Icon::Hammer, "Repair".into(), "Repair with materials and menders".into()),
        Fix::PutToWork { role, n, .. } => (job_icon(*role), format!("+{n}"), format!("{n} to {}", role.name().to_lowercase())),
        Fix::OpenJobs => (Icon::Jobs, String::new(), "Open jobs".into()),
        Fix::InspectCandidate(_) => (Icon::Journal, "Inspect".into(), "Inspect newcomer".into()),
        Fix::Accept(_) => (Icon::Check, String::new(), "Welcome".into()),
        Fix::Decline(_) => (Icon::Cross, String::new(), "Turn away".into()),
        Fix::Focus => return None,
    })
}

pub fn shows_world_pin(p: &Problem) -> bool {
    !matches!(p.kind, ProblemKind::NoStorage | ProblemKind::StoreFull | ProblemKind::Food | ProblemKind::Overcrowded)
}

pub fn alert_token(s: &sim::SimState, p: &Problem) -> (Icon, Color, String, String, Skin) {
    let ((icon, col), value, name) = alert_face(s, p);
    let skin = if p.kind == ProblemKind::Stranger { Skin::TokenGood } else if p.severity == Severity::Urgent { Skin::TokenBad } else { Skin::TokenWarn };
    (icon, col, value.split_whitespace().next().unwrap_or("").to_string(), name, skin)
}

pub fn alert_tip(c: &Ctx, p: &Problem) -> Tip { alert_tip_in(c.s, p) }

pub fn alert_tip_in(s: &sim::SimState, p: &Problem) -> Tip {
    let (icon, value, name) = alert_face(s, p);
    let mut cause = Tip::titled(Some(icon), name).with_value(value);
    for l in breakdown_lines(s, &p.cause, p.kind == ProblemKind::Food) { cause.push(l); }
    if p.kind == ProblemKind::Wolf && cause.lines.is_empty() { cause.push(TipLine::new("Predator sighted", "Click to locate")); }
    for f in std::iter::once(&p.fix).chain(p.alt_fix.iter()) {
        if let Some((icon, _, words)) = fix_face(f) { cause.push(TipLine::new(words, "").icon(icon, INK).act(HudAction::Fix(*f, p.focus))); }
    }
    cause
}

fn item_goto(p: &Problem) -> Option<(HudAction, &'static str)> {
    match (p.kind, p.subject, p.focus) {
        (ProblemKind::Wolf, _, _) => Some((HudAction::GoTo(NoticeAt::Wolf(None)), "Locate predator")),
        (_, Some(Subject::Pond(pid)), _) if pid.dam().is_some() => Some((HudAction::GoTo(NoticeAt::Pond(pid)), "Go to pond")),
        (_, _, Some(f)) => Some((HudAction::Fix(Fix::Focus, Some(f)), "Go there")),
        _ => None,
    }
}

fn problem_action(p: &Problem, key: String) -> HudAction {
    match (p.kind, p.subject, p.fix) {
        (ProblemKind::Wolf, _, _) => HudAction::GoTo(NoticeAt::Wolf(None)),
        (ProblemKind::Overcrowded, Some(Subject::Pond(pid)), _) => HudAction::GoTo(NoticeAt::Pond(pid)),
        (ProblemKind::Stranger, _, Fix::InspectCandidate(id)) => HudAction::Overlay(Some(Overlay::Ledger(LedgerView::candidate(id)))),
        _ => HudAction::Badge(key),
    }
}

fn group_tip(s: &sim::SimState, list: &[&Problem], urgent: bool) -> Tip {
    if list.len() == 1 {
        let mut tip = alert_tip_in(s, list[0]);
        if !urgent {
            tip.push(TipLine::new("Right-click to snooze", "1 season").color(MUTED));
        }
        return tip;
    }
    let first = list[0];
    let ((icon, col), _, name) = alert_face(s, first);
    let mut tip = Tip::titled(Some((icon, col)), format!("{name} ({})", list.len()));
    for p in list {
        let ((pi, pc), val, pname) = alert_face(s, p);
        let act = match (p.kind, p.subject, p.fix) {
            (ProblemKind::Wolf, _, _) => HudAction::GoTo(NoticeAt::Wolf(None)),
            (ProblemKind::Overcrowded, Some(Subject::Pond(pid)), _) => HudAction::GoTo(NoticeAt::Pond(pid)),
            (ProblemKind::Stranger, _, Fix::InspectCandidate(id)) => HudAction::Overlay(Some(Overlay::Ledger(LedgerView::candidate(id)))),
            (_, _, f) => HudAction::Fix(f, p.focus),
        };
        tip.push(TipLine::new(pname, val).icon(pi, pc).color(if p.severity == Severity::Urgent { BAD } else { INK }).act(act));
    }
    if !urgent {
        tip.push(TipLine::new("Right-click to snooze", "1 season").color(MUTED));
    }
    tip
}

fn group_card(s: &sim::SimState, kind: ProblemKind, list: &[&Problem], urgent: bool) -> VNode {
    let first = list[0];
    let (icon, col, value, name, _) = alert_token(s, first);
    let title = if list.len() > 1 { format!("{name} ({})", list.len()) } else { name };
    let mut body = panel_box(Node { padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)), min_width: Val::Px(260.0), max_width: Val::Px(380.0), max_height: Val::Px(340.0), ..default() }.with_col(6.0), |k| {
        k.row(8.0, |row| {
            row.icon(icon, 20.0, col);
            row.bold(title, 16.0, INK);
            if list.len() == 1 && !value.is_empty() { row.bold(value.clone(), 16.0, MUTED); }
            row.spacer();
            if !urgent {
                row.small_button(Some(Icon::Hourglass), Some("Snooze"), Some(HudAction::SnoozeAlert(kind)), Tip::name("Snooze for 1 season (90 days)"), Small::Idle);
            }
        });
        for (idx, p) in list.iter().enumerate() {
            if idx > 0 { k.rule(); }
            if list.len() > 1 {
                let ((pi, pc), val, pname) = alert_face(s, p);
                k.row(6.0, |row| {
                    row.icon(pi, 14.0, pc);
                    row.bold(pname, 13.0, if p.severity == Severity::Urgent { BAD } else { INK });
                    if !val.is_empty() { row.bold(val, 13.0, MUTED); }
                });
            }
            for l in breakdown_lines(s, &p.cause, p.kind == ProblemKind::Food) {
                k.row(8.0, |row| {
                    if let Some((i, c)) = l.icon { row.icon(i, 14.0, c); }
                    row.text(l.label, 13.0, l.color.unwrap_or(INK));
                    row.spacer();
                    if !l.value.is_empty() { row.bold(l.value, 13.0, l.color.unwrap_or(INK)); }
                });
            }
            let fixes: Vec<_> = std::iter::once(&p.fix).chain(p.alt_fix.iter()).filter_map(|f| fix_face(f).map(|face| (*f, face))).collect();
            let goto = item_goto(p);
            if goto.is_some() || !fixes.is_empty() {
                k.row(6.0, |row| {
                    if let Some((act, label)) = goto {
                        row.pebble(Icon::Focus, 12.0, act, Peb::Idle).tip(Tip::name(label));
                    }
                    for (f, (fi, _, words)) in fixes {
                        row.pebble(fi, 12.0, HudAction::Fix(f, p.focus), Peb::Good).tip(Tip::name(words));
                    }
                });
            }
        }
    });
    body.scroll_y();
    body
}

pub fn badges(c: &Ctx) -> Vec<VNode> {
    if c.hud.overlay.is_some() { return Vec::new(); }
    let mut groups: Vec<(ProblemKind, Vec<&Problem>)> = Vec::new();
    for p in c.problems {
        if c.hud.snoozed.contains_key(&p.kind) { continue; }
        if let Some((_, list)) = groups.iter_mut().find(|(k, _)| *k == p.kind) {
            list.push(p);
        } else {
            groups.push((p.kind, vec![p]));
        }
    }
    let snoozed_count = c.hud.snoozed.len();
    if groups.is_empty() && snoozed_count == 0 { return Vec::new(); }
    let open = c.hud.open_badge.as_deref();
    let (shown, rest) = if groups.len() > sim::hud::MAX_PROBLEMS {
        groups.split_at(sim::hud::MAX_PROBLEMS)
    } else {
        (groups.as_slice(), &[][..])
    };
    let mut col = VNode::new(Node { align_items: AlignItems::Center, ..abs(Some(76.0), Some(256.0), Some(56.0), None) }.with_col(8.0));
    let mut ui = Ui::default();
    let mut card = None;
    ui.row(6.0, |r| {
        for (kind, list) in shown {
            let key = format!("alert:{kind:?}");
            let first = list[0];
            let urgent = list.iter().any(|p| p.severity == Severity::Urgent);
            let (icon, col, value, _, mut skin) = alert_token(c.s, first);
            if urgent && *kind != ProblemKind::Stranger { skin = Skin::TokenBad; }
            let count = list.len();
            let t = r.node(Node { width: Val::Px(BADGE), height: Val::Px(BADGE), flex_direction: FlexDirection::Column, justify_content: JustifyContent::Center, align_items: AlignItems::Center, flex_shrink: 0.0, ..default() }, |k| {
                k.icon(icon, if value.is_empty() { 22.0 } else { 18.0 }, col);
                if !value.is_empty() { k.bold(value.clone(), 11.0, INK); }
                if count > 1 {
                    let pill = k.node(Node { position_type: PositionType::Absolute, right: Val::Px(-4.0), top: Val::Px(-4.0), min_width: Val::Px(17.0), height: Val::Px(17.0), padding: UiRect::axes(Val::Px(4.0), Val::Px(0.0)), justify_content: JustifyContent::Center, align_items: AlignItems::Center, border_radius: BorderRadius::all(Val::Px(9.0)), border: UiRect::all(Val::Px(1.0)), ..default() }, |p| {
                        p.bold(format!("{count}"), 10.0, INK);
                    });
                    pill.bg(if urgent { BAD } else { PANEL }).border(BorderColor::all(if urgent { INK } else { WARN })).click_through();
                }
            });
            let act = if count == 1 { problem_action(first, key.clone()) } else { HudAction::Badge(key.clone()) };
            t.skin(skin).tip(group_tip(c.s, list, urgent)).action(act);
            if !urgent {
                t.right_action(HudAction::SnoozeAlert(*kind));
            }
            if open == Some(key.as_str()) {
                card = Some(group_card(c.s, *kind, list, urgent));
            }
        }
        if !rest.is_empty() {
            let rest_items: Vec<&Problem> = rest.iter().flat_map(|(_, l)| l.iter().copied()).collect();
            let urgent = rest_items.iter().any(|p| p.severity == Severity::Urgent);
            let ocol = if urgent { BAD } else { WARN };
            let oskin = if urgent { Skin::TokenBad } else { Skin::TokenWarn };
            let mut tip = Tip::titled(Some((Icon::Warn, ocol)), format!("Other alerts ({})", rest.len()));
            for p in &rest_items {
                let ((icon, col), val, name) = alert_face(c.s, p);
                let act = match (p.kind, p.subject, p.fix) {
                    (ProblemKind::Wolf, _, _) => HudAction::GoTo(NoticeAt::Wolf(None)),
                    (ProblemKind::Overcrowded, Some(Subject::Pond(pid)), _) => HudAction::GoTo(NoticeAt::Pond(pid)),
                    (ProblemKind::Stranger, _, Fix::InspectCandidate(id)) => HudAction::Overlay(Some(Overlay::Ledger(LedgerView::candidate(id)))),
                    (_, _, f) => HudAction::Fix(f, p.focus),
                };
                tip.push(TipLine::new(name, val).icon(icon, col).color(if p.severity == Severity::Urgent { BAD } else { INK }).act(act));
            }
            let b = r.node(Node { height: Val::Px(BADGE), padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)), flex_direction: FlexDirection::Column, justify_content: JustifyContent::Center, align_items: AlignItems::Center, flex_shrink: 0.0, ..default() }, |k| {
                k.bold(format!("+{} other", rest.len()), 12.0, INK);
            });
            b.skin(oskin).tip(tip).action(HudAction::Badge("alert:other".into()));
            if open == Some("alert:other") {
                let mut other = panel_box(Node { padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)), max_height: Val::Px(340.0), ..default() }.with_col(6.0), |k| {
                    k.row(8.0, |row| {
                        row.icon(Icon::Warn, 18.0, ocol);
                        row.bold(format!("Other alerts ({})", rest.len()), 15.0, INK);
                    });
                    for p in &rest_items {
                        let ((icon, col), val, name) = alert_face(c.s, p);
                        k.row(8.0, |row| {
                            row.icon(icon, 15.0, col);
                            row.text(name, 13.0, if p.severity == Severity::Urgent { BAD } else { INK });
                            if !val.is_empty() { row.bold(val, 13.0, MUTED); }
                            row.spacer();
                            if let Some((act, label)) = item_goto(p) {
                                row.pebble(Icon::Focus, 11.0, act, Peb::Idle).tip(Tip::name(label));
                            }
                            if let Some((fi, _, words)) = fix_face(&p.fix) {
                                row.pebble(fi, 11.0, HudAction::Fix(p.fix, p.focus), Peb::Good).tip(Tip::name(words));
                            }
                        });
                    }
                });
                other.scroll_y();
                card = Some(other);
            }
        }
        if snoozed_count > 0 {
            let pill = r.node(Node { height: Val::Px(32.0), padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)), flex_direction: FlexDirection::Row, column_gap: Val::Px(4.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, flex_shrink: 0.0, ..default() }, |k| {
                k.icon(Icon::Hourglass, 12.0, MUTED);
                k.bold(format!("{snoozed_count}"), 11.0, MUTED);
            });
            pill.skin(Skin::Pebble).faded().action(HudAction::RestoreSnoozed)
                .tip(Tip::name("Snoozed alerts").line("Click to restore", format!("{snoozed_count} hidden")));
        }
    });
    col.children = ui.nodes;
    if let Some(card) = card { col.children.push(card); }
    vec![col]
}

pub fn right(c: &Ctx) -> Vec<VNode> {
    let mut ui = Ui::default();
    if let Some(id) = c.hud.peek.filter(|id| c.s.colony.beaver(*id).is_some()) {
        if let Some(v) = super::inspect::inspector(c, Selection::Beaver(id)) { ui.add(v); }
    } else if matches!(c.hud.tool, Tool::None | Tool::Opening(_, _)) {
        for &p in c.hud.pinned.iter().filter(|p| **p != c.sel).chain(std::iter::once(&c.sel)) {
            if let Some(v) = super::inspect::inspector(c, p) { ui.add(v); }
        }
    }
    if ui.nodes.is_empty() { return Vec::new(); }
    let mut col = VNode::new(Node { width: Val::Px(RIGHT_W + 14.0), align_items: AlignItems::FlexEnd, ..abs(None, Some(12.0), Some(84.0), Some(super::journal::height(c) + 20.0)) }.with_col(8.0));
    col.children = ui.nodes;
    col.scroll_y();
    col.solid = false;
    vec![col]
}

const LENSES: [(MapLens, Icon, &str, &str); 10] = [
    (MapLens::World, Icon::ViewWorld, "Default", "Esc"),
    (MapLens::Water, Icon::ViewWater, "Water", "F1"),
    (MapLens::Ecology, Icon::Plant, "Ecology", "F2"),
    (MapLens::Elevation, Icon::ViewElevation, "Elevation", "F3"),
    (MapLens::Deposits, Icon::ViewDeposits, "Deposits", "F4"),
    (MapLens::Paths, Icon::Walk, "Paths", "F5"),
    (MapLens::Rafts, Icon::Raft, "Rafts", "F6"),
    (MapLens::Groundwater, Icon::Irrigated, "Groundwater", "F7"),
    (MapLens::Soil, Icon::Loam, "Soil", "F9"),
    (MapLens::Erosion, Icon::Push, "Erosion", "F10"),
];

pub fn rail(c: &Ctx) -> Vec<VNode> {
    let (_, cur_icon, cur_name, _) = LENSES.into_iter().find(|x| x.0 == c.lens).unwrap_or(LENSES[0]);
    let lens_on = c.hud.lenses_open || c.lens != MapLens::World;
    let top = rail_top(c);
    let mut out = vec![panel_box(Node { padding: UiRect::all(Val::Px(8.0)), align_items: AlignItems::Center, ..abs(Some(12.0), None, Some(top), None) }.with_col(6.0), |u| {
        u.pebble(cur_icon, 17.0, HudAction::ToggleLenses, if lens_on { Peb::On } else { Peb::Idle })
            .tip(Tip::name("Map views").line("Active", cur_name));
        u.rule().style(|n| n.width = Val::Px(28.0));
        let (co, lo) = (c.hud.colony().is_some(), c.hud.ledger().is_some());
        u.pebble(Icon::Colony, 17.0, HudAction::Overlay(if co { None } else { Some(Overlay::Colony(ColonyTab::Work)) }), if co { Peb::On } else { Peb::Idle }).tip(Tip::name("Colony").key("Tab"));
        u.pebble(Icon::Ledger, 17.0, HudAction::Overlay(if lo { None } else { Some(Overlay::Ledger(LedgerView::tab(LedgerTab::Beavers))) }), if lo { Peb::On } else { Peb::Idle }).tip(Tip::name("Ledger").key("L"));
    })];
    if c.hud.lenses_open {
        out.push(panel_box(Node { padding: UiRect::axes(Val::Px(8.0), Val::Px(7.0)), ..abs(Some(66.0), None, Some(top), None) }.with_col(4.0), |u| {
            u.bold("Map views", 11.0, MUTED);
            for (l, icon, name, key) in LENSES {
                let on = c.lens == l;
                let row = u.node(Node { padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)), min_width: Val::Px(134.0), ..row_node(7.0) }, |r| {
                    r.icon(icon, 15.0, if on { ACCENT } else { INK });
                    r.bold(name, 12.0, if on { INK } else { MUTED });
                    r.spacer();
                    r.keycap(key);
                });
                row.skin(if on { Skin::PebbleOn } else { Skin::Pebble })
                    .action(HudAction::SetLens(if l == MapLens::World || on { MapLens::World } else { l }));
            }
        }));
    }
    out
}

fn item_tip(kind: BuildingKind) -> Tip {
    let spec = kind.spec();
    let mut t = Tip::titled(Some((building_icon(kind), INK)), spec.name.as_str());
    if !spec.summary.is_empty() { t.push(TipLine::new(spec.summary.as_str(), "")); }
    if kind.is_dam() { t.push(TipLine::new("Per load", "raises one cell")); }
    let cost = if kind.is_dam() { build_logic::path_cost(kind, 1) } else { spec.cost.to_vec() };
    for (g, a) in cost { t.push(TipLine::new(g.name(), num(a)).icon(good_icon(g), good_color(g)).sub()); }
    if kind.is_canal() {
        if let Some(g) = sim::canals::spoil_good() {
            if kind.excavation().is_some_and(|e| e.raise) {
                t.push(TipLine::new(g.name(), format!("{} / step", num(sim::canals::FILL_MUD_PER_STEP))).icon(good_icon(g), good_color(g)).sub());
            } else {
                t.push(TipLine::new("Recovered from soil", "Mud and pebbles").color(GOOD).sub());
            }
        }
    }
    t
}

fn category_icon(cat: sim::content::BuildCategory) -> Icon {
    use sim::content::BuildCategory::*;
    match cat {
        Waterworks => Icon::Dam,
        Colony => Icon::ColonyBuild,
        Stores => Icon::StickPile,
        Logistics => Icon::Raft,
    }
}

pub fn bottom(c: &Ctx) -> Vec<VNode> {
    fn bar(y: f32, f: impl FnOnce(&mut Ui)) -> VNode {
        centred(y, panel_box(Node { padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)), ..default() }.with_row(7.0), f))
    }
    let active_cat = c.hud.build_cat.or_else(|| c.hud.tool.kind().and_then(|k| k.category()));
    let mut out = Vec::new();
    if let Tool::Opening(_, o) = c.hud.tool {
        let (icon, label) = match o {
            super::Opening::Gate => (Icon::Lock, "Place gate"),
            super::Opening::Lock => (Icon::LockGates, "Place lock"),
            super::Opening::Switch => (Icon::Push, "Place switch"),
        };
        out.push(bar(76.0, |u| {
            u.icon(icon, 18.0, ACCENT);
            u.bold(label, 13.0, INK);
            u.text("Click a lit cell · Shift for more", 11.0, MUTED);
            u.pebble(Icon::Cross, 12.0, HudAction::CancelTool, Peb::Idle).tip(Tip::name("Cancel").key("Esc"));
        }));
    } else if let Tool::Found(a, b, food, restore) = c.hud.tool {
        out.push(bar(76.0, |u| {
            u.icon(Icon::Pond, 18.0, WATER);
            let names = [a, b].map(|id| c.s.colony.beaver(id).map_or("—", |v| v.name.as_str()));
            u.bold(format!("{} & {} · {food} food", names[0], names[1]), 13.0, INK);
            u.text(if restore.is_some() { "Choose an old lodge or a nearby shore" } else { "Choose a shore for the founding lodge" }, 11.0, MUTED);
            u.pebble(Icon::Cross, 12.0, HudAction::CancelTool, Peb::Idle).tip(Tip::name("Cancel").key("Esc"));
        }));
    } else if let Tool::Field(sp) = c.hud.tool {
        out.push(bar(76.0, |u| {
            u.icon(species_icon(sp), 18.0, species_color(sp));
            u.bold(format!("{} field", sp.name()), 13.0, INK);
            u.text("Drag a box", 11.0, MUTED);
            u.small_button(Some(Icon::Field), Some("Species"), Some(HudAction::Overlay(Some(Overlay::FieldPicker))), Tip::name("Pick another species"), Small::Idle);
            u.pebble(Icon::Cross, 12.0, HudAction::CancelTool, Peb::Idle).tip(Tip::name("Cancel").key("Esc"));
        }));
    } else if let Some(cat) = active_cat {
        let mut items: Vec<BuildingKind> = BuildingKind::all().filter(|k| k.category() == Some(cat) && k.row().menu.is_some()).collect();
        items.sort_by_key(|k| k.row().menu);
        if !items.is_empty() {
            out.push(bar(76.0, |u| {
                for kind in items {
                    let locked = c.s.unlocked(kind).err();
                    let active = if kind.is_field() {
                        c.hud.overlay == Some(Overlay::FieldPicker) || matches!(c.hud.tool, Tool::Field(_))
                    } else {
                        c.hud.tool == Tool::of(kind)
                    };
                    let look = if active { Peb::On } else if locked.is_some() { Peb::Faded } else { Peb::Idle };
                    let mut tip = item_tip(kind).key(kind.row().hotkey.as_deref().unwrap_or(""));
                    if let Some(e) = locked { tip = tip.line(e.to_string(), ""); }
                    u.pebble(building_icon(kind), 21.0, HudAction::Pick(kind), look).tip(tip);
                }
            }));
        }
    }
    out.push(bar(12.0, |u| {
        for cat in sim::content::BuildCategory::ALL {
            let any_unlocked = BuildingKind::all().any(|k| k.category() == Some(cat) && c.s.unlocked(k).is_ok());
            let look = if active_cat == Some(cat) { Peb::On } else if !any_unlocked { Peb::Faded } else { Peb::Idle };
            let mut tip = Tip::name(cat.name());
            if !any_unlocked { tip = tip.line("Locked", ""); }
            u.pebble(category_icon(cat), 21.0, HudAction::BuildCategory(cat), look).tip(tip);
        }
    }));
    out
}

pub fn cursor_tag(c: &Ctx) -> Vec<VNode> {
    let Some(cur) = c.cursor else { return Vec::new() };
    let tag_node = Node { padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)), column_gap: Val::Px(6.0), align_items: AlignItems::Center, ..abs(Some(cur.x + 20.0), None, Some(cur.y + 16.0), None) };
    let mut v = VNode::new(tag_node);
    let mut ui = Ui::default();
    match (c.hud.tool, c.hover) {
        (Tool::Place(kind), Some(cell)) if kind.placement() == sim::content::Placement::Site => {
            let pv = build_logic::site_preview(c.s, kind, cell);
            v.skin(if pv.verdict.is_ok() { Skin::Plate } else { Skin::PlateBad });
            match &pv.verdict {
                Ok(()) => {
                    ui.row(6.0, |r| for &(g, a) in &kind.spec().cost { r.row(2.0, |x| { x.icon(good_icon(g), 13.0, good_color(g)); x.bold(num(a), 12.0, INK); }); });
                    ui.icon(Icon::Check, 14.0, GOOD);
                }
                Err(e) => {
                    ui.icon(Icon::Cross, 14.0, BAD);
                    let w = place_error(e);
                    if !w.is_empty() { ui.bold(w, 12.0, INK); }
                }
            }
        }
        (Tool::Place(kind), Some(cell)) if kind.placement() == sim::content::Placement::Rect => {
            if let Some(a) = c.hud.drag_from {
                let area = sim::work::Area { min: (a.0.min(cell.0), a.1.min(cell.1)), max: (a.0.max(cell.0), a.1.max(cell.1)) };
                match sim::canals::plan_area(c.s, kind, area).and_then(|p| sim::canals::check(&p).map(|()| p)) {
                    Ok(p) => {
                        v.skin(Skin::Plate);
                        ui.icon(building_icon(kind), 14.0, GOOD);
                        ui.bold(format!("{} cells · {}d", p.cells.len(), p.labour_days().ceil().max(1.0) as i64), 12.0, INK);
                        ui.text(material_quote(c.s, &p), 11.0, INK);
                    }
                    Err(why) => {
                        v.skin(Skin::PlateBad);
                        ui.icon(Icon::Cross, 14.0, BAD);
                        ui.bold(why, 12.0, INK);
                    }
                }
            } else {
                v.skin(Skin::Plate);
                ui.icon(building_icon(kind), 14.0, WATER);
                ui.bold(format!("Drag {}", kind.name().to_lowercase()), 12.0, INK);
            }
        }
        (Tool::Found(_, _, _, restore), Some(cell)) => {
            let pos = crate::build_logic::anchor(BuildingKind::home(), cell);
            v.skin(Skin::Plate);
            match sim::expedition::site(c.s, pos, restore) {
                Ok(home) => {
                    let owner = sim::ponds::pond_of_cell(c.s, cell);
                    let land = if owner == sim::ponds::PondId::NONE { "Wilderness".into() } else { sim::ponds::pond_name(c.s, owner) };
                    ui.bold(land, 12.0, WATER);
                    if home.is_some() {
                        ui.text("Resettle vacant lodge", 12.0, INK);
                    } else {
                        let r = sim::colony::LODGE_RADIUS;
                        let min = (cell.0.saturating_sub(r), cell.1.saturating_sub(r));
                        let max = (cell.0 + r, cell.1 + r);
                        let mut wood = 0;
                        let mut food = 0;
                        for res in c.s.resources.in_area(min, max).filter(|v| c.s.fog.explored(v.cell)
                            && sim::expedition::in_reach(c.s, cell, v.cell) && sim::agents::gatherable(v)) {
                            if res.kind.is_food_plant() { food += 1; } else { wood += 1; }
                        }
                        let depth = sim::expedition::depth(c.s, pos);
                        ui.text(format!("{depth:.1} m deep"), 11.0, WATER);
                        ui.text(format!("{wood} timber sources · {food} food plants"), 11.0, if wood == 0 || food == 0 { WARN } else { INK });
                        ui.text("Needs sticks and mud", 11.0, MUTED);
                    }
                }
                Err(why) => { v.skin(Skin::PlateBad); ui.bold(why, 12.0, INK); }
            }
        }
        (Tool::Field(sp), Some(cell)) => {
            use sim::fields::CellFit;
            if let Some(a) = c.hud.drag_from {
                let (w, hh, _) = sim::fields::box_cells(a, cell);
                match sim::fields::check_box(c.s, sp, a, cell) {
                    Ok((_, cells)) => {
                        let habitat = sim::ecology::HabitatMap::of(c.s);
                        let suitable = cells.iter().filter(|&&cell| habitat.suits(sp, cell)).count();
                        v.skin(Skin::Plate);
                        ui.icon(species_icon(sp), 14.0, if suitable == cells.len() { GOOD } else { WARN });
                        ui.bold(format!("{w}×{hh} · {suitable}/{} suitable", cells.len()), 12.0, INK);
                    }
                    Err(why) => {
                        v.skin(Skin::PlateBad);
                        ui.icon(Icon::Cross, 14.0, BAD);
                        ui.bold(format!("{w}×{hh} · {why}"), 12.0, INK);
                    }
                }
            } else {
                match sim::fields::cell_fit_any(c.s, sp, cell) {
                    CellFit::Ideal => {
                        v.skin(Skin::Plate);
                        ui.icon(species_icon(sp), 14.0, GOOD);
                        ui.bold("Suitable habitat", 12.0, INK);
                    }
                    CellFit::Workable => {
                        v.skin(Skin::Plate);
                        ui.icon(species_icon(sp), 14.0, WARN);
                        let label = if sp.is_tree() { "Dry ground" } else { "Needs suitable habitat" };
                        ui.bold(label, 12.0, INK);
                    }
                    CellFit::Invalid => {
                        v.skin(Skin::PlateBad);
                        ui.icon(Icon::Cross, 14.0, BAD);
                        ui.bold("Blocked", 12.0, INK);
                    }
                }
            }
        }
        (Tool::Opening(id, o), _) => {
            let Some(cell) = c.works_cell.or(c.hover).and_then(|x| super::works::opening_cell(c.s, id, x)) else { return Vec::new() };
            match super::works::opening_fits(c.s, id, cell, o) {
                Ok(()) => {
                    v.skin(Skin::Plate);
                    ui.icon(Icon::Check, 14.0, GOOD);
                    ui.bold(match o { super::Opening::Gate => "Place gate", super::Opening::Lock => "Place lock", super::Opening::Switch => "Place switch" }, 12.0, INK);
                }
                Err(why) => {
                    v.skin(Skin::PlateBad);
                    ui.icon(Icon::Cross, 14.0, BAD);
                    ui.bold(why, 12.0, INK);
                }
            }
        }
        _ => return Vec::new(),
    }
    v.children = ui.nodes;
    vec![v]
}

fn bad_icon_badge(r: &mut Ui, icon: Icon, icon_col: Color, title_icon: Icon, why: &str) {
    r.node(Node { width: Val::Px(22.0), height: Val::Px(22.0), ..default() }, |x| {
        x.icon(icon, 20.0, icon_col);
        x.icon(Icon::Cross, 12.0, BAD).style(|n| { n.position_type = PositionType::Absolute; n.right = Val::Px(-3.0); n.bottom = Val::Px(-3.0); });
    }).tip(Tip::titled(Some((title_icon, INK)), why));
}

#[allow(clippy::too_many_arguments)]
fn line_tag_shell(at: Vec2, pinned: bool, win: Vec2, width: (f32, f32), confirm_word: &str, refusal: Option<&str>, body: impl FnOnce(&mut Ui)) -> Vec<VNode> {
    let bad = refusal.is_some();
    let mut ui = Ui::default();
    let row = ui.row(9.0, |r| {
        body(r);
        if pinned {
            r.add(VNode::new(Node { width: Val::Px(1.0), height: Val::Px(24.0), ..default() })).bg(GROOVE);
            if let Some(why) = refusal {
                r.pebble_opt(Icon::Check, 15.0, None, Peb::Faded).tip(Tip::name(confirm_word).line(why, ""));
            } else {
                r.pebble(Icon::Check, 16.0, HudAction::ConfirmLine, Peb::Primary).tip(Tip::name(confirm_word).key("Enter"));
            }
            r.pebble(Icon::Cross, 12.0, HudAction::CancelTool, Peb::Idle).tip(Tip::name("Drop the line").key("Esc"));
        }
    });
    panel(row);
    row.node.padding = UiRect::axes(Val::Px(12.0), Val::Px(8.0));
    if bad { row.skin(Skin::PlateBad); }
    let w = if pinned { width.0 } else { width.1 };
    let (left, top) = if pinned {
        ((at.x - 26.0).clamp(8.0, (win.x - w - 8.0).max(8.0)), if at.y + 86.0 < win.y { at.y + 26.0 } else { at.y - 70.0 })
    } else {
        ((at.x + 20.0).min((win.x - w - 8.0).max(8.0)), at.y + 18.0)
    };
    let mut v = ui.nodes.pop().unwrap();
    v.node.position_type = PositionType::Absolute;
    (v.node.left, v.node.top) = (Val::Px(left), Val::Px(top));
    if !pinned { v.solid = false; }
    vec![v]
}

fn material_quote(s: &sim::SimState, p: &sim::canals::Plan) -> String {
    let m = p.materials(s);
    if m.fill > 0.0 { format!("Needs {:.1} mud", m.fill) }
    else { format!("~{:.1} mud · {:.1} pebbles", m.mud, m.pebbles) }
}

pub fn canal_tag(c: &Ctx, at: Vec2, pinned: bool, win: Vec2) -> Vec<VNode> {
    let plan = c.hud.canal_plan.as_ref().filter(|p| p.0 == c.hud.line).map(|p| &p.1);
    if plan.is_none() && c.hud.extending.is_none() { return Vec::new(); }
    let refusal = match plan { Some(Err(e)) => Some(e.clone()), Some(Ok(p)) => sim::canals::check(p).err(), None => None };
    line_tag_shell(at, pinned, win, (250.0, 170.0), "Dig", refusal.as_deref(), |r| match (&refusal, plan) {
        (Some(why), _) => {
            let ci = building_icon(BuildingKind::canal());
            bad_icon_badge(r, ci, BAD, ci, why);
            r.bold(why.clone(), 14.0, BAD);
        }
        (None, Some(Ok(p))) => {
            r.row(4.0, |x| { x.icon(Icon::Beaver, 17.0, FUR); x.bold(format!("{}d", p.labour_days().ceil().max(1.0) as i64), 14.0, INK); })
                .tip(Tip::titled(Some((Icon::Beaver, INK)), "Digging").line("Beaver-days", num(p.labour_days())));
            r.text(material_quote(c.s, p), 11.0, INK);
            r.row(4.0, |x| { x.icon(Icon::Logs, 17.0, WATER); x.bold(format!("{:.0}%", p.floatable_share() * 100.0), 14.0, INK); })
                .tip(Tip::titled(Some((Icon::Logs, WATER)), "Floats a load").line(if p.through { "Runs into other water" } else { "Ends on land" }, ""));
        }
        _ => { r.icon(Icon::Extend, 18.0, INK).tip(Tip::name("Extend")); }
    })
}

pub fn dam_tag(c: &Ctx, at: Vec2, pinned: bool, win: Vec2) -> Vec<VNode> {
    let Some(plan) = c.hud.plan.as_ref().filter(|p| p.line == c.hud.line) else { return Vec::new() };
    line_tag_shell(at, pinned, win, (280.0, 220.0), "Build", plan.refusal.as_ref().map(|r| r.1.as_str()), |r| match &plan.refusal {
        Some((icon, why)) => {
            bad_icon_badge(r, *icon, if *icon == Icon::Drop { WATER } else { BAD }, building_icon(BuildingKind::dam()), why);
            r.bold(why.clone(), 14.0, BAD);
        }
        None => {
            let g = sim::dams::material();
            r.row(4.0, |x| { x.icon(good_icon(g), 18.0, good_color(g)); x.bold(format!("{}", plan.sticks.round() as i64), 14.0, INK); })
                .tip(Tip::titled(Some((good_icon(g), good_color(g))), "For the first stage").line("Carried load by load", ""));
            let look = c.hud.dam_settled();
            let rise = look.map(|r| if r.water.rise < 0.05 { "+0".into() } else { format!("+{:.1} m", r.water.rise) });
            let mut tip = Tip::titled(Some((Icon::Drop, WATER)), "Water rises").with_value(rise.clone().unwrap_or_else(|| "…".into()));
            if let Some(r) = look { tip = tip.line("New pond cells", format!("{}", r.new_wet)); }
            if plan.preview.as_ref().is_some_and(|p| p.spill_at.is_some()) { tip = tip.line("Runs around the dam", ""); }
            r.row(4.0, |x| {
                x.icon(Icon::Drop, 17.0, WATER);
                x.bold(rise.as_deref().unwrap_or("…"), 14.0, if rise.is_some() { INK } else { MUTED });
            }).tip(tip);
            let drowned = look.map_or(&[][..], |r| &r.drowned[..]);
            if !drowned.is_empty() {
                let mut tip = Tip::titled(Some((Icon::Flood, BAD)), "Buildings flooded").with_value(format!("{}", drowned.len()));
                for b in drowned.iter().filter_map(|id| c.s.buildings.building(*id)) { tip.push(TipLine::new(b.kind.spec().name.as_str(), "").icon(building_icon(b.kind), INK).sub()); }
                r.row(3.0, |x| { x.icon(Icon::Warn, 15.0, BAD); x.icon(Icon::Building, 15.0, BAD); x.bold(format!("{}", drowned.len()), 14.0, BAD); }).tip(tip);
            }
            let trees = look.map_or(0, |r| r.trees.len());
            if trees > 0 {
                let ti = resource_icon(sim::resources::ResourceKind::tree());
                r.row(4.0, |x| { x.icon(ti, 16.0, WARN); x.bold(format!("{trees}"), 14.0, WARN); }).tip(Tip::titled(Some((ti, WARN)), "Trees drowned"));
            }
        }
    })
}

pub fn minimap(c: &Ctx) -> Vec<VNode> {
    let Some(map) = c.minimap else { return Vec::new() };
    const SIZE: f32 = 150.0;
    let at = |p: (f32, f32)| { let (u, v) = map.to_map(p); (u * SIZE, v * SIZE) };
    let (cx, cy) = at(c.view_cell);
    let markers: Vec<_> = c.problems.iter().filter(|p| shows_world_pin(p) && !c.hud.snoozed.contains_key(&p.kind)).filter_map(|p| {
        let f = match p.kind { ProblemKind::Wolf => sim::predators::in_sight(c.s), _ => p.focus.map(|f| (f.0 as f32 + 0.5, f.1 as f32 + 0.5)) }?;
        let (x, y) = at(f);
        let (icon, col) = alert_face(c.s, p).0;
        let ring = if p.kind == ProblemKind::Stranger { GOOD } else if p.severity == Severity::Urgent { BAD } else { WARN };
        ((0.0..=SIZE).contains(&x) && (0.0..=SIZE).contains(&y)).then_some((x, y, icon, col, ring, p))
    }).collect();
    let mut out = vec![panel_box(Node { padding: UiRect::all(Val::Px(8.0)), ..abs(Some(12.0), None, None, Some(12.0)) }.with_col(0.0), |u| {
        u.image(map.image.clone(), Node { width: Val::Px(SIZE), height: Val::Px(SIZE), ..default() }).tag(Tag::Minimap).solid().children.extend({
            let mut m = Ui::default();
            m.add(VNode::new(Node { position_type: PositionType::Absolute, left: Val::Px((cx - 7.0).clamp(0.0, SIZE - 14.0)), top: Val::Px((cy - 7.0).clamp(0.0, SIZE - 14.0)), width: Val::Px(14.0), height: Val::Px(14.0), border: UiRect::all(Val::Px(2.0)), ..default() })).border(BorderColor::all(SELECT));
            for &(x, y, icon, col, ring, p) in &markers {
                m.node(Node { position_type: PositionType::Absolute, left: Val::Px((x - 9.0).clamp(0.0, SIZE - 18.0)), top: Val::Px((y - 9.0).clamp(0.0, SIZE - 18.0)), width: Val::Px(18.0), height: Val::Px(18.0), border: UiRect::all(Val::Px(1.5)), border_radius: BorderRadius::all(Val::Px(9.0)), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() }, |d| { d.icon(icon, 11.0, col); })
                    .bg(Color::srgba(0.1, 0.09, 0.08, 0.9)).border(BorderColor::all(ring)).tip(alert_tip(c, p)).click_through();
            }
            m.nodes
        });
    })];
    let leg_left = if c.hud.lenses_open { 236.0 } else if matches!(c.hud.tool, Tool::None | Tool::Opening(_, _)) { PAGE_LEFT } else { 12.0 };
    let leg_at = abs(Some(leg_left), None, Some(rail_top(c)), None);
    out.extend(super::paths::legend(c.s, c.active_lens, c.hud.paths_only, leg_at.clone()));
    out.extend(super::water_legend::legend(c.s, c.active_lens, c.hud.ecology_only, leg_at));
    out
}

pub fn status_line(s: &sim::SimState, id: BuildingId) -> Option<(Option<Icon>, String, Vec<Good>, Color)> {
    let b = s.buildings.building(id)?;
    let place = s.work.place(id);
    let (empty, slots) = place.map_or((0, 0), |pl| (pl.slots.iter().filter(|sl| sl.beaver.is_none()).count(), pl.slots.len()));
    if place.is_some_and(|p| p.paused) { return Some((Some(Icon::Pause), "Paused".into(), vec![], MUTED)); }
    if let Some(d) = b.dam.as_deref() {
        let h = sim::dams::health(s, d);
        let work = sim::dams::has_work_for(s, id, false);
        return Some(if work { (Some(Icon::Hammer), "Building".into(), vec![], GOOD) }
            else if h < 0.8 { (Some(Icon::Warn), "Worn".into(), vec![], WARN) }
            else { (Some(Icon::Drop), "Holding".into(), vec![], GOOD) });
    }
    if let Some(k) = b.canal.as_deref() {
        let raise = b.kind.excavation().is_some_and(|e| e.raise);
        let work = sim::canals::has_work_for(s, id, false);
        let wet = k.status.as_ref().is_some_and(|st| st.wet > 0);
        let wet_word = if b.kind.is_pond_excavation() { "Holding" } else { "Flowing" };
        return Some(if work { (Some(Icon::Hammer), if raise { "Raising" } else { "Digging" }.into(), vec![], GOOD) }
            else if raise { (Some(Icon::Rise), "Raised".into(), vec![], GOOD) }
            else if wet { (Some(Icon::Drop), wet_word.into(), vec![], GOOD) }
            else { (Some(Icon::Drop), "Dry".into(), vec![], WARN) });
    }
    if let Some(site) = place.and_then(|p| p.site.as_ref()) {
        let waiting: Vec<Good> = site.needed.iter().filter(|a| site.missing(a.0) > 0.0).map(|a| a.0).collect();
        let stage = match s.maintenance.jobs.get(&id).copied() {
            Some(sim::maintenance::Refit::Repair) => "Repairing",
            Some(sim::maintenance::Refit::Reinforce) => "Reinforcing",
            Some(sim::maintenance::Refit::Facing) => "Facing with pebbles",
            None => "Building",
        };
        return Some(if !waiting.is_empty() && !site.labour_open() { (None, "Waiting".into(), waiting, WARN) }
            else if sim::agents::site_workers(s, id) == 0 { (Some(job_icon(sim::jobs::Job::with_duty(sim::content::Duty::Build))), "No builders".into(), vec![], MUTED) }
            else { (Some(Icon::Hammer), stage.into(), vec![], GOOD) });
    }
    if b.is_complete() && !b.operational() { return Some((Some(Icon::Hammer), "Ruined".into(), vec![], BAD)); }
    Some(match b.status {
        Status::Complete if sim::buildings::flooded(b, &s.water.depth) => (Some(Icon::Flood), "Flooded".into(), vec![], BAD),
        Status::Complete if s.buildings.stranded(b, &s.water.depth) => (Some(Icon::Flood), "Dry".into(), vec![], WARN),
        Status::Complete if slots > 0 && empty == slots => (Some(Icon::Unstaffed), "Idle".into(), vec![], WARN),
        Status::Complete => (None, "Working".into(), vec![], if empty > 0 { WARN } else { GOOD }),
        _ => (None, "Planned".into(), vec![], MUTED),
    })
}
