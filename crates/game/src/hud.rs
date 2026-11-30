#![allow(deprecated)]
mod actions;
mod basin_panel;
mod canal_panel;
mod colony;
mod costs;
mod dam_panel;
mod elevation;
mod family;
mod field_picker;
mod input;
mod inspect;
mod journal;
mod kin;
mod ledger;
mod life;
mod minimap;
mod panels;
mod paths;
pub(crate) mod scrollbar;
mod ui;
mod water_legend;
mod welcome;
pub(crate) mod words;
mod works;
mod world;

pub(crate) use ui::{font, ACCENT, BAD, BARK, FAINT, GOOD, INK, MUTED, PANEL, WARN, WATER};
pub(crate) use world::Hover;
pub use crate::build_logic::LinePlan;

use actions::{button_actions, commit_line, undo_last};
use input::{box_select, follow_beaver, frame_camera, hotkeys, next_idle, pointer_over_ui, track_cursor, world_input};
use minimap::{minimap_click, setup_minimap, update_minimap, MinimapImage};
use crate::build_logic;
use crate::camera::MainCamera;
use crate::flow::{cell_world, Cell, Flow, Selection};
use crate::icons::{Icon, Icons};
use crate::sim_driver::{SimClock, Speed};
use crate::state::Sim;
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use sim::buildings::{BuildingId, BuildingKind};
use sim::colony::BeaverId;
use sim::dam_preview::DamPreview;
use sim::hud::Fix;
use sim::jobs::Job;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use ui::{Mounted, Tag, Tip, TipLine, Tips};
use words::*;

pub(crate) fn text(p: &mut ChildSpawnerCommands, s: impl Into<String>, size: f32, color: Color) { p.spawn((Text::new(s.into()), font(size, false), TextColor(color))); }
pub(crate) fn bold(p: &mut ChildSpawnerCommands, s: impl Into<String>, size: f32, color: Color) { p.spawn((Text::new(s.into()), font(size, true), TextColor(color))); }
pub(crate) fn row(gap: f32) -> Node { ui::row_node(gap) }
pub(crate) fn hover_tip(label: impl Into<String>) -> (Interaction, ui::TipComp) { (Interaction::default(), ui::TipComp { tip: Tip::name(label), depth: 0 }) }

const REFRESH_SECS: f32 = 0.1;
pub(crate) const REMOVE_ARM_SECS: f32 = 3.0;
pub const POP_SECS: f32 = 2.4;
pub const NOTICE_SECS: f32 = 7.0;
pub const JOURNAL_KEPT: usize = 200;
const UI_DESIGN_WIDTH: f32 = 1600.0;
const UI_DESIGN_HEIGHT: f32 = 900.0;
const UI_FONT_REGULAR: &[u8] = include_bytes!("../assets/fonts/FiraSans-Regular.ttf");
const UI_FONT_BOLD: &[u8] = include_bytes!("../assets/fonts/FiraSans-Bold.ttf");
const SETTLE_AFTER_S: f32 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool { #[default] None, Building(BuildingKind), Dam, Canal, Basin, Opening(BuildingId, Opening), Field(sim::fields::Species) }

impl Tool {
    pub fn of(kind: BuildingKind) -> Tool {
        if kind.is_dam() { Tool::Dam } else if kind.is_canal() { Tool::Canal } else if kind.is_basin() { Tool::Basin } else { Tool::Building(kind) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opening { Gate, Lock }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DamTab { #[default] Status, History }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColonyTab { Work, Ponds, Families, Pairing }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WorksTab { #[default] Dams, Canals, Rafts, Buildings, Upkeep }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LodgeTab { #[default] Residents, FamilyTree }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LedgerTab { Beavers, Lodges, Ponds, Works, Stores, Charts, Run }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Span { Season, Year, #[default] All }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BeaverCol { #[default] Family, Pond, Name, Age, Job, Doing, Pace }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BeaverStatusFilter { #[default] All, Free, Unmated, Leaders, Traited, Distress }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct BeaverFilter {
    pub pond: Option<sim::ponds::PondId>,
    pub status: BeaverStatusFilter,
}
impl BeaverFilter {
    pub fn active(self) -> bool { self.pond.is_some() || self.status != BeaverStatusFilter::All }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail { Beaver(BeaverId), Candidate(sim::society::RequestId), Lodge(BuildingId), Works(BuildingId) }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LedgerView { pub tab: LedgerTab, pub detail: Option<Detail> }
impl LedgerView {
    pub const fn tab(tab: LedgerTab) -> Self { Self { tab, detail: None } }
    pub const fn beaver(id: BeaverId) -> Self { Self { tab: LedgerTab::Beavers, detail: Some(Detail::Beaver(id)) } }
    pub const fn candidate(id: sim::society::RequestId) -> Self { Self { tab: LedgerTab::Beavers, detail: Some(Detail::Candidate(id)) } }
    pub const fn lodge(id: BuildingId) -> Self { Self { tab: LedgerTab::Lodges, detail: Some(Detail::Lodge(id)) } }
    pub const fn works(id: BuildingId) -> Self { Self { tab: LedgerTab::Works, detail: Some(Detail::Works(id)) } }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay { Colony(ColonyTab), Ledger(LedgerView), FieldPicker }
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Msg { pub icon: Option<(Icon, Color)>, pub icon2: Option<(Icon, Color)>, pub text: String }

#[derive(Resource, Default)]
pub struct HudState {
    pub open_badge: Option<String>,
    pub build_cat: Option<sim::content::BuildCategory>,
    pub tool: Tool,
    pub drag_from: Option<Cell>,
    pub grab: Option<(BuildingId, Cell)>,
    pub corners: Vec<Cell>,
    pub line: Vec<Cell>,
    pub plan: Option<LinePlan>,
    pub settled: Option<(Vec<Cell>, DamLook)>,
    pub canal_plan: Option<(Vec<Cell>, Result<sim::canals::Plan, String>)>,
    pub extending: Option<BuildingId>,
    pub dam_cells: Vec<Cell>,
    pub dam_tab: DamTab,
    pub gate_sel: Option<(BuildingId, Cell)>,
    pub remove_armed: Option<(BuildingId, f32)>,
    pub exile_armed: Option<(BeaverId, f32)>,
    pub selected_pond: sim::ponds::PondId,
    pub pair_pick: Option<BeaverId>,
    pub migrate_pick: Option<sim::colony::FamilyId>,
    pub dam_ghost: Option<(BuildingId, f64, Vec<Cell>)>,
    pub msg: Option<Msg>,
    idle_cursor: usize,
    pub overlay: Option<Overlay>,
    pub kin: kin::KinFilter,
    pub back: Vec<LedgerView>,
    pub span: Span,
    pub works_tab: WorksTab,
    pub lodge_tab: LodgeTab,
    pub sort: (BeaverCol, bool),
    pub beaver_filter: BeaverFilter,
    pub ledger_pond: Option<sim::ponds::PondId>,
    pub only_empty_lodges: bool,
    pub peek: Option<BeaverId>,
    pub journal_open: bool,
    pub lenses_open: bool,
    pub paths_only: Option<Option<Job>>,
    pub ecology_only: Option<sim::fields::Species>,
    undo: Vec<BuildingId>,
    pub selected: Vec<BeaverId>,
    pub follow: Option<BeaverId>,
    consume_left_release: bool,
    pub pinned: Vec<Selection>,
    box_from: Option<Vec2>,
    box_done: Option<(Vec2, Vec2)>,
    frame_req: Option<Vec3>,
}

#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MapLens { #[default] World, Water, Ecology, Elevation, Deposits, Paths, Rafts }

impl MapLens {
    pub fn code(self) -> u8 {
        match self {
            MapLens::World | MapLens::Paths => 0,
            MapLens::Water => crate::terrain_render::WATER_LENS,
            MapLens::Ecology => crate::terrain_render::ECOLOGY_LENS,
            MapLens::Elevation => crate::terrain_render::ELEVATION_LENS,
            MapLens::Deposits => crate::terrain_render::DEPOSIT_LENS,
            MapLens::Rafts => crate::terrain_render::RAFT_LENS,
        }
    }
}

#[derive(Resource, Default)]
pub struct MenuOpen(pub bool);
#[derive(Clone, Debug)]
pub struct Pop { pub at: PopAt, pub icons: Vec<(Icon, Color)>, pub text: String, pub born: f32 }
#[derive(Clone, Copy, Debug)]
pub enum PopAt { Screen(Vec2), Cell((f32, f32)) }
#[derive(Resource, Default)]
pub struct Pops(pub Vec<Pop>);
#[derive(Clone, Debug)]
pub struct Notice { pub icons: Vec<(Icon, Color)>, pub text: String, pub born: f32, pub day: f64, pub focus: Option<NoticeAt> }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoticeAt { Beaver(BeaverId), Building(BuildingId), Spot((f32, f32)), Wolf(Option<(f32, f32)>), Pond(sim::ponds::PondId) }
#[derive(Resource, Default)]
pub struct Notices(pub Vec<Notice>, pub f64);
#[derive(Resource, Default)]
pub struct Floods(pub u32);
#[derive(Resource, Default)]
pub struct WolfCues { pub sighted: u32, pub kills: u32 }
#[derive(Resource, Default)]
pub struct LastProblems(pub Vec<sim::hud::Problem>);
#[derive(Resource, Default)]
pub struct PointerOverUi(pub bool);
#[derive(Resource, Default)]
pub struct PointerOverPin(pub bool);
#[derive(Resource, Default)]
struct CursorUi(Option<Vec2>);
#[derive(Resource)]
struct RefreshTimer(Timer);
#[derive(Component)]
pub struct Blocks;

#[derive(Component, Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Panel { Strip, Calendar, Right, Rail, Bottom, Minimap, Colony, Journal, Cursor, Markers, Welcome }

const SLOW_PANELS: [Panel; 10] = [Panel::Markers, Panel::Strip, Panel::Calendar, Panel::Rail, Panel::Minimap, Panel::Bottom, Panel::Colony, Panel::Journal, Panel::Right, Panel::Welcome];

#[derive(Component, Clone, Debug, PartialEq)]
pub enum HudAction {
    Cmd(sim::Command),
    Fix(Fix, Option<Cell>),
    Overlay(Option<Overlay>),
    PageBack,
    CloseWelcome,
    Kin(kin::KinFilter),
    CycleIdle,
    Pause,
    Speed(Speed),
    Pick(BuildingKind),
    BuildCategory(sim::content::BuildCategory),
    CancelTool,
    GrowDam(BuildingId, sim::DamGrowth),
    Opening(BuildingId, Opening),
    GateChip(BuildingId, Cell),
    GrowCanal(BuildingId, sim::CanalGrowth),
    DamCell(Cell),
    DamTab(DamTab),
    ConfirmLine,
    ToggleLenses,
    SetLens(MapLens),
    PathsOnly(Option<Job>),
    EcologyOnly(sim::fields::Species),
    Span(Span),
    Sort(BeaverCol),
    Journal(bool),
    GoTo(NoticeAt),
    Follow(BeaverId),
    Badge(String),
    ClearPicks,
    Pin(Selection),
    ClosePanel(Selection, bool),
    RemoveSite(BuildingId, bool),
    SelectPond(sim::ponds::PondId),
    PickPair(Option<BeaverId>),
    PickMigrate(Option<sim::colony::FamilyId>),
    ExileBeaver(BeaverId),
    BeaverFilter(BeaverFilter),
    LedgerPond(Option<sim::ponds::PondId>),
    ToggleEmptyLodges,
    WorksTab(WorksTab),
    LodgeTab(LodgeTab),
    OpenLodge(BuildingId, LodgeTab),
    ManagePond(sim::ponds::PondId),
    OpenWorks(BuildingId),
    OpenRafts,
    StartField(sim::fields::Species),
    RemoveField(sim::fields::FieldId),
}

pub fn reset_for_new_game(world: &mut World) {
    world.insert_resource(HudState::default());
    world.insert_resource(MapLens::default());
    if let Some(mut n) = world.get_resource_mut::<Notices>() { n.0.clear(); }
    if let Some(mut s) = world.get_resource_mut::<Selection>() { *s = Selection::None; }
}

impl HudState {
    pub(crate) fn swallow_click(&mut self) { self.consume_left_release = true; }
    fn set_tool(&mut self, t: Tool) {
        self.tool = t;
        (self.drag_from, self.plan, self.canal_plan, self.extending) = (None, None, None, None);
        self.line.clear();
        self.corners.clear();
    }
    pub(crate) fn pick_building(&mut self, kind: BuildingKind, sel: &mut Selection) {
        if kind.is_field() {
            if self.overlay == Some(Overlay::FieldPicker) {
                self.set_overlay(None);
            } else {
                self.set_tool(Tool::None);
                self.build_cat = kind.category();
                self.select(sel, Selection::None);
                self.set_overlay(Some(Overlay::FieldPicker));
            }
            return;
        }
        if self.overlay == Some(Overlay::FieldPicker) {
            self.set_overlay(None);
        }
        let t = Tool::of(kind);
        let next = if self.tool == t { Tool::None } else { t };
        self.set_tool(next);
        if next != Tool::None { self.build_cat = kind.category(); }
        self.select(sel, Selection::None);
    }
    fn finish_placement(&mut self) { self.set_tool(Tool::None); }
    pub fn colony(&self) -> Option<ColonyTab> { match self.overlay { Some(Overlay::Colony(t)) => Some(t), _ => None } }
    pub fn ledger(&self) -> Option<LedgerView> { match self.overlay { Some(Overlay::Ledger(v)) => Some(v), _ => None } }
    pub fn detail(&self) -> Option<Detail> { self.ledger().and_then(|v| v.detail) }
    pub fn opening(&self) -> Option<(BuildingId, Opening)> { match self.tool { Tool::Opening(id, o) => Some((id, o)), _ => None } }
    pub fn is_busy(&self, sel: Selection, lens: MapLens, welcome: bool) -> bool {
        welcome || self.tool != Tool::None || self.build_cat.is_some() || self.overlay.is_some()
            || self.open_badge.is_some() || self.journal_open || self.lenses_open || self.follow.is_some()
            || sel != Selection::None || !self.selected.is_empty() || lens != MapLens::World
    }
    pub fn dismiss_top(&mut self, sel: &mut Selection, lens: &mut MapLens, welcome: &mut bool) {
        if *welcome { *welcome = false; }
        else if self.tool != Tool::None { self.set_tool(Tool::None); }
        else if !self.back.is_empty() { self.page_back(); }
        else if self.overlay.is_some() { self.overlay = None; }
        else if self.lenses_open { self.lenses_open = false; }
        else if self.build_cat.is_some() { self.build_cat = None; }
        else if self.open_badge.is_some() { self.open_badge = None; }
        else if self.journal_open { self.journal_open = false; }
        else if self.follow.is_some() { self.follow = None; }
        else if *sel != Selection::None || !self.selected.is_empty() { self.clear_selection(sel); }
        else if *lens != MapLens::World { *lens = MapLens::World; }
    }
    pub(crate) fn select(&mut self, sel: &mut Selection, next: Selection) {
        if *sel != next { self.dam_cells.clear(); }
        *sel = next;
        match next {
            Selection::Beaver(id) => self.selected = vec![id],
            _ => self.selected.clear(),
        }
        if self.follow.is_some_and(|f| !self.selected.contains(&f)) { self.follow = None; }
    }
    pub(crate) fn selected_beavers(&self, sel: Selection) -> Vec<BeaverId> {
        if !self.selected.is_empty() { self.selected.clone() }
        else if let Selection::Beaver(id) = sel { vec![id] }
        else { Vec::new() }
    }
    pub(crate) fn clear_selection(&mut self, sel: &mut Selection) {
        self.select(sel, Selection::None);
    }
    pub(crate) fn select_beaver(&mut self, s: &sim::SimState, sel: &mut Selection, flow: &mut Flow, id: BeaverId) {
        let Some(b) = s.colony.beaver(id) else { return };
        self.select(sel, Selection::Beaver(id));
        flow.focus = Some(cell_world(&s.height, b.pos));
    }
    pub(crate) fn select_building(&mut self, s: &sim::SimState, sel: &mut Selection, flow: &mut Flow, id: BuildingId) {
        let Some(b) = s.buildings.building(id) else { return };
        self.select(sel, Selection::Site(id));
        flow.focus = Some(cell_world(&s.height, b.centre()));
    }
    pub(crate) fn set_overlay(&mut self, o: Option<Overlay>) {
        match o {
            Some(Overlay::Ledger(next)) => {
                if next.detail.is_none() {
                    self.back.clear();
                } else if let Some(prev) = self.ledger().filter(|p| *p != next) {
                    self.back.push(prev);
                    if self.back.len() > 16 { self.back.remove(0); }
                }
                if matches!(next.detail, Some(Detail::Beaver(_))) && self.detail() != next.detail {
                    self.kin = kin::KinFilter::All;
                }
                self.overlay = Some(Overlay::Ledger(next));
            }
            other => {
                self.back.clear();
                self.overlay = other;
            }
        }
    }
    pub(crate) fn page_back(&mut self) {
        if let Some(next) = self.back.pop() {
            if matches!(next.detail, Some(Detail::Beaver(_))) && self.detail() != next.detail {
                self.kin = kin::KinFilter::All;
            }
            self.overlay = Some(Overlay::Ledger(next));
        } else if let Some(lv) = self.ledger().filter(|v| v.detail.is_some()) {
            self.overlay = Some(Overlay::Ledger(LedgerView::tab(lv.tab)));
        } else {
            self.overlay = None;
        }
    }
    fn say(&mut self, icon: Option<(Icon, Color)>, icon2: Option<(Icon, Color)>, text: impl Into<String>) {
        self.msg = Some(Msg { icon, icon2, text: text.into() });
    }
    fn refuse(&mut self, why: impl Into<String>) { self.say(Some((Icon::Cross, BAD)), None, why); }
    pub fn dam_preview(&self) -> Option<&DamPreview> { self.plan.as_ref().and_then(|p| p.preview.as_ref()) }
    pub fn dam_settled(&self) -> Option<&DamLook> { let plan = self.plan.as_ref()?; self.settled.as_ref().filter(|(line, _)| *line == plan.line).map(|(_, s)| s) }
    pub fn set_tool_for_report(&mut self, t: Tool) { if self.tool != t { self.set_tool(t); } }
    pub fn draw_for_report(&mut self, corners: Vec<Cell>, dragging: bool) {
        self.set_tool(Tool::Dam);
        self.line = sim::sandbox::line(&corners);
        self.drag_from = dragging.then(|| corners[0]);
        self.corners = if dragging { corners[..1].to_vec() } else { corners };
    }
}

impl Notices {
    pub fn push(&mut self, icons: Vec<(Icon, Color)>, text: impl Into<String>, now: f32) { self.push_at(icons, text, now, None); }
    pub fn push_at(&mut self, icons: Vec<(Icon, Color)>, text: impl Into<String>, now: f32, focus: Option<NoticeAt>) {
        let text = text.into();
        sim::trace::event(format!("NOTICE icons={:?} text={text:?}", icons.iter().map(|(i, _)| format!("{i:?}")).collect::<Vec<_>>()));
        self.0.push(Notice { icons, text, born: now, day: self.1, focus });
        if self.0.len() > JOURNAL_KEPT { self.0.remove(0); }
    }
}

fn notice_wolf(time: Res<Time>, sim: Res<Sim>, mut notices: ResMut<Notices>, mut cues: ResMut<WolfCues>, mut told: Local<(u64, Vec<(u32, f64)>)>) {
    let s = &sim.0;
    if notices.1 != s.time_days { notices.1 = s.time_days; }
    if told.0 != s.instance { told.1.clear(); told.0 = s.instance; }
    told.1.retain(|(id, at)| s.predators.wolf(*id).is_some() && s.time_days >= *at);
    for w in sim::predators::seen(s) {
        if !told.1.iter().any(|(id, _)| *id == w.id) {
            told.1.push((w.id, s.time_days));
            notices.push_at(vec![(Icon::Wolf, BAD)], "Wolf sighted", time.elapsed_secs(), Some(NoticeAt::Wolf(Some(w.pos))));
            cues.sighted += 1;
        }
    }
}

type BuildingsSeen = BTreeMap<BuildingId, (BuildingKind, bool, (f32, f32))>;

fn notice_buildings(time: Res<Time>, sim: Res<Sim>, mut notices: ResMut<Notices>, mut was: Local<Option<(u64, BuildingsSeen)>>) {
    let s = &sim.0;
    if !s.is_running() { *was = None; return; }
    if !was.as_ref().is_none_or(|(i, b)| *i != s.instance || b.len() != s.buildings.buildings.len() || s.buildings.buildings.iter().any(|x| b.get(&x.id).is_none_or(|v| v.1 != x.is_complete()))) { return; }
    let now: BuildingsSeen = s.buildings.buildings.iter().map(|b| (b.id, (b.kind, b.is_complete(), b.centre()))).collect();
    if let Some((_, before)) = was.as_ref().filter(|(i, _)| *i == s.instance) {
        let t = time.elapsed_secs();
        for (&id, &(kind, done, _)) in &now {
            if done && before.get(&id).is_some_and(|b| !b.1) {
                notices.push_at(vec![(building_icon(kind), INK), (Icon::Check, GOOD)], format!("{} built", kind.spec().name.as_str()), t, Some(NoticeAt::Building(id)));
            }
        }
        for (&id, &(kind, done, pos)) in before {
            if done && !now.contains_key(&id) {
                let how = if s.buildings.wrecked.contains(&id) { "fell apart" } else { "lost" };
                notices.push_at(vec![(building_icon(kind), INK), (Icon::Cross, BAD)], format!("{} {how}", kind.spec().name.as_str()), t, Some(NoticeAt::Spot(pos)));
            }
        }
    }
    *was = Some((s.instance, now));
}

fn notice_floods(time: Res<Time>, sim: Res<Sim>, mut notices: ResMut<Notices>, mut floods: ResMut<Floods>, mut was: Local<(u64, f64, BTreeMap<BuildingId, (bool, f64)>)>) {
    let s = &sim.0;
    if !s.is_running() || (was.0 == s.instance && was.1 == s.time_days) { return; }
    let fresh = was.0 != s.instance;
    *was = (s.instance, s.time_days, if fresh { Default::default() } else { std::mem::take(&mut was.2) });
    for b in &s.buildings.buildings {
        let flooded = sim::buildings::flooded(b, &s.water.depth);
        let (before, mut told_at) = was.2.get(&b.id).copied().unwrap_or((flooded || fresh, f64::NEG_INFINITY));
        if flooded && !before && s.time_days - told_at >= 3.0 {
            notices.push_at(vec![(building_icon(b.kind), INK), (Icon::Flood, BAD)], format!("{} flooded", b.kind.spec().name.as_str()), time.elapsed_secs(), Some(NoticeAt::Building(b.id)));
            told_at = s.time_days;
            floods.0 = floods.0.wrapping_add(1);
        }
        was.2.insert(b.id, (flooded, told_at));
    }
    let standing: BTreeSet<BuildingId> = s.buildings.buildings.iter().map(|b| b.id).collect();
    was.2.retain(|id, _| standing.contains(id));
}

fn peek_hover(q: Query<(&Interaction, &ui::Peek)>, mut hud: ResMut<HudState>) {
    let on = q.iter().find(|(i, _)| **i != Interaction::None).map(|(_, p)| p.0);
    if hud.peek != on { hud.peek = on; }
}

#[derive(Default)]
pub struct PopWatch { ready: bool, beavers: HashSet<u64>, worn: HashSet<Cell> }

fn collect_pops(time: Res<Time>, cursor: Res<CursorUi>, mut hud: ResMut<HudState>, sim: Res<Sim>, mut pops: ResMut<Pops>, mut w: Local<PopWatch>) {
    let _p = ::sim::prof::scope("game/collect pops");
    let now = time.elapsed_secs();
    pops.0.retain(|p| now - p.born < POP_SECS);
    let before = pops.0.len();
    if let Some(m) = hud.msg.take() {
        let at = cursor.0.map_or(Vec2::new(640.0, 300.0), |c| c + Vec2::new(0.0, -28.0));
        pops.0.push(Pop { at: PopAt::Screen(at), icons: [m.icon, m.icon2].into_iter().flatten().collect(), text: m.text, born: now });
    }
    let s = &sim.0;
    if !s.is_running() { w.ready = false; } else {
        let ids: HashSet<u64> = s.colony.beavers.iter().map(|b| b.id.0).collect();
        let worn: HashSet<Cell> = s.buildings.buildings.iter().filter_map(|b| b.dam.as_deref()).flat_map(|d| d.cells.iter().map(|c| c.cell))
            .filter(|&c| sim::dams::built(s, c) > 0.0 && sim::dams::integrity(s, c) < sim::dams::REPAIR_BELOW).collect();
        if w.ready {
            for b in s.colony.beavers.iter().filter(|b| !w.beavers.contains(&b.id.0)) {
                let at = b.lodge.and_then(|id| s.buildings.building(id)).map_or(b.pos, |l| l.centre());
                pops.0.push(Pop { at: PopAt::Cell(at), icons: vec![(if b.stage == sim::colony::Stage::Kit { Icon::Kit } else { Icon::Adult }, GOOD)], text: "+1".into(), born: now });
            }
            for &c in worn.difference(&w.worn) {
                pops.0.push(Pop { at: PopAt::Cell((c.0 as f32 + 0.5, c.1 as f32 + 0.5)), icons: vec![(Icon::Drop, WATER), (Icon::Warn, BAD)], text: String::new(), born: now });
            }
        }
        (w.beavers, w.worn, w.ready) = (ids, worn, true);
    }
    for p in &pops.0[before.min(pops.0.len())..] {
        let icons: Vec<_> = p.icons.iter().map(|(i, _)| format!("{i:?}")).collect();
        sim::trace::event(format!("POP day={:.4} icons={icons:?} text={:?} at={:?}", sim.0.time_days, p.text, match p.at { PopAt::Screen(v) => format!("screen({:.0},{:.0})", v.x, v.y), PopAt::Cell(c) => format!("cell({:.1},{:.1})", c.0, c.1) }));
    }
}

pub struct HudPlugin;
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq)]
pub struct ActiveLens(pub MapLens);

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct HudSet;

fn load_ui_font(mut fonts: ResMut<Assets<Font>>) {
    let _ = fonts.insert(Handle::<Font>::default().id(), Font::from_bytes(UI_FONT_REGULAR.to_vec()));
    let _ = fonts.insert(ui::BOLD_FONT.id(), Font::from_bytes(UI_FONT_BOLD.to_vec()));
}

fn env_lens() -> Option<MapLens> {
    match std::env::var("BC_LENS").as_deref() {
        Ok("water") => Some(MapLens::Water),
        Ok("ecology") => Some(MapLens::Ecology),
        Ok("elevation" | "height") => Some(MapLens::Elevation),
        Ok("deposits") => Some(MapLens::Deposits),
        Ok("paths") => Some(MapLens::Paths),
        Ok("rafts") => Some(MapLens::Rafts),
        _ => None,
    }
}

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load_ui_font).init_resource::<Notices>().init_resource::<WolfCues>()
            .insert_resource(ActiveLens(env_lens().unwrap_or_default()));
        let shot = app.world().resource::<crate::cli::Cli>().screenshot.is_some();
        if shot && std::env::var_os("BC_HUD").is_none() { return; }
        paths::setup(app);
        app.init_resource::<HudState>().init_resource::<Hover>().init_resource::<PointerOverUi>()
            .init_resource::<PointerOverPin>().init_resource::<CursorUi>().init_resource::<MapLens>()
            .init_resource::<MenuOpen>().init_resource::<Tips>()
            .init_resource::<Pops>().init_resource::<Floods>().init_resource::<LastProblems>()
            .init_resource::<elevation::Contours>().init_resource::<DamSettle>().init_resource::<scrollbar::ScrollDrag>()
            .insert_resource(RefreshTimer(Timer::from_seconds(REFRESH_SECS, TimerMode::Repeating)))
            .add_systems(Startup, (spawn_hosts, ui::spawn_tip_hosts, setup_minimap))
            .add_systems(Update, (notice_wolf, notice_buildings, notice_floods))
            .add_systems(
                Update,
                (
                    (pointer_over_ui, track_cursor, world::world_hover, hotkeys, world_input, box_select, frame_camera, follow_beaver, peek_hover, scrollbar::scroll_wheel, scrollbar::scroll_drag),
                    (button_actions, collect_pops, minimap_click, sync_lens, update_minimap, refresh_panels, refresh_fast, scrollbar::sync_scrollbars, ui::tip_logic, ui::tip_draw, ui::lift_hover, world::draw_world_overlay, world::lookout_range, paths::draw_paths),
                ).chain().in_set(HudSet),
            )
            .add_systems(Update, elevation::update_contours.after(sync_lens).in_set(HudSet))
            .add_systems(Update, settle_dam_line.after(refresh_panels).in_set(HudSet))
            .add_systems(PreUpdate, fit_ui_scale);
        if shot {
            app.add_systems(Update, screenshot_hud_preset.before(ui::tip_draw).in_set(HudSet));
        }
    }
}

fn top_accomplished(s: &sim::SimState) -> Vec<BeaverId> {
    let mut ranked: Vec<(u32, u32, i64, BeaverId)> = s.colony.beavers.iter().map(|b| {
        let ep_sum: u32 = b.epithets.iter().map(|e| u32::from(e.tier())).sum();
        let ep_max: u32 = b.epithets.iter().map(|e| u32::from(e.tier())).max().unwrap_or(0);
        let rec = s.deeds.get(b.id);
        let work = rec.map_or(0, |r| {
            let g: f32 = sim::buildings::Good::all().map(|k| r.gathered[k] + r.rafted[k] * 2.0).sum();
            (g + r.hauled + r.dam_loads as f32 * 5.0 + r.canal_cells as f32 * 4.0 + r.days_leading).round() as i64
        });
        (ep_max, ep_sum, work, b.id)
    }).collect();
    ranked.sort_by(|a, b| b.cmp(a));
    ranked.into_iter().map(|x| x.3).collect()
}

fn screenshot_hud_preset(sim: Res<Sim>, mut hud: ResMut<HudState>, mut sel: ResMut<Selection>, mut lens: ResMut<MapLens>, mut tips: ResMut<Tips>, mut done: Local<bool>) {
    let Ok(mode) = std::env::var("BC_HUD") else { return };
    if !*done && sim.0.is_running() {
        *done = true;
        match mode.as_str() {
            "lenses" => hud.lenses_open = true,
            "rafts_map" => *lens = MapLens::Rafts,
            "ledger_stores" => hud.set_overlay(Some(Overlay::Ledger(LedgerView::tab(LedgerTab::Stores)))),
            "ledger_ponds" => hud.set_overlay(Some(Overlay::Ledger(LedgerView::tab(LedgerTab::Ponds)))),
            "ledger_rafts" => {
                hud.works_tab = WorksTab::Rafts;
                hud.set_overlay(Some(Overlay::Ledger(LedgerView::tab(LedgerTab::Works))));
            }
            "colony_ponds" => hud.set_overlay(Some(Overlay::Colony(ColonyTab::Ponds))),
            "colony_work" => hud.set_overlay(Some(Overlay::Colony(ColonyTab::Work))),
            "dam" => {
                if let Some(id) = sim::ponds::list(&sim.0).first().and_then(|p| p.id.dam()) {
                    hud.select(&mut sel, Selection::Site(id));
                }
            }
            "raft_landing" => {
                let flows = sim::raft_landing::flow_edges(&sim.0);
                let id = flows.first().map(|f| f.from).or_else(|| {
                    sim.0.buildings.buildings.iter().find(|b| b.is_complete() && b.kind.docks_rafts()).map(|b| b.id)
                });
                if let Some(id) = id {
                    hud.select(&mut sel, Selection::Site(id));
                }
            }
            "lodge_residents" | "lodge_tree" => {
                if let Some(id) = sim.0.buildings.buildings.iter()
                    .filter(|b| b.kind.is_home() && b.is_complete())
                    .max_by_key(|b| sim.0.colony.lodge_family(b.id).map_or(0, |f| sim.0.colony.beavers.iter().filter(|bv| bv.family == f).count()))
                    .map(|b| b.id)
                {
                    hud.lodge_tab = if mode == "lodge_tree" { LodgeTab::FamilyTree } else { LodgeTab::Residents };
                    hud.set_overlay(Some(Overlay::Ledger(LedgerView::lodge(id))));
                }
            }
            "selected_beaver" => {
                if let Some(&id) = top_accomplished(&sim.0).first() {
                    hud.select(&mut sel, Selection::Beaver(id));
                }
            }
            other if let Some(idx) = other.strip_prefix("top_beaver:").and_then(|x| x.parse::<usize>().ok()) => {
                if let Some(&id) = top_accomplished(&sim.0).get(idx) {
                    hud.set_overlay(Some(Overlay::Ledger(LedgerView::beaver(id))));
                }
            }
            _ => {}
        }
    }
    let tip = match mode.as_str() {
        "food_tip" => Some((panels::good_tip(&sim.0, sim::buildings::Good::food()), Vec2::new(20.0, 46.0))),
        "beaver_tip" => Some((panels::headcount_tip(&sim.0), Vec2::new(140.0, 46.0))),
        _ => None,
    };
    if let Some((t, pos)) = tip {
        tips.layers.clear();
        tips.layers.push(ui::Layer { src: ui::TipSrc::World(0), tip: t, pos, frozen: true, opened: 0.0, last_held: 9999.0 });
    }
}

fn fit_ui_scale(windows: Query<&Window, With<bevy::window::PrimaryWindow>>, menu: Option<Res<crate::menu::Menu>>, mut scale: ResMut<UiScale>) {
    let Ok(w) = windows.single() else { return };
    let fit = (w.width() / UI_DESIGN_WIDTH).min(w.height() / UI_DESIGN_HEIGHT).clamp(0.72, 2.5);
    let want = fit * menu.map_or(1.0, |m| m.ui_scale);
    if (scale.0 - want).abs() > 0.005 { scale.0 = want; }
}

#[derive(Clone, Debug, Default)]
pub struct DamLook { pub water: sim::dam_preview::Settled, pub new_wet: usize, pub trees: Vec<Cell>, pub drowned: Vec<BuildingId> }

impl DamLook {
    fn new(s: &sim::SimState, water: sim::dam_preview::Settled) -> Self {
        let dry: HashSet<Cell> = water.flooded.iter().copied().filter(|&(x, y)| !build_logic::is_wet(s, x, y)).collect();
        let trees = s.resources.items().iter().filter(|r| r.kind.is_tree() && r.amount > 0.0 && dry.contains(&r.cell)).map(|r| r.cell).collect();
        let depth: HashMap<Cell, f32> = water.flooded.iter().copied().zip(water.depths.iter().copied()).collect();
        let drowned = sim::dam_preview::drowned_by(s, |x, y| depth.get(&(x, y)).copied().unwrap_or(0.0));
        DamLook { water, new_wet: dry.len(), trees, drowned }
    }
}

#[derive(Resource, Default)]
struct DamSettle(Option<(Vec<Cell>, bevy::tasks::Task<Option<sim::dam_preview::Settled>>)>, Option<(Vec<Cell>, f32)>);

fn settle_dam_line(time: Res<Time>, sim: Res<Sim>, mut hud: ResMut<HudState>, mut job: ResMut<DamSettle>) {
    let Some(plan) = (hud.tool == Tool::Dam).then(|| hud.plan.as_ref()).flatten().filter(|p| p.refusal.is_none() && !p.settle_cells.is_empty()) else {
        job.0 = None;
        return;
    };
    if let Some((line, task)) = job.0.as_mut() {
        if *line != plan.line { job.0 = None; }
        else if let Some(result) = bevy::tasks::block_on(bevy::tasks::futures_lite::future::poll_once(task)) {
            let line = std::mem::take(line);
            job.0 = None;
            hud.settled = Some((line, result.map(|r| DamLook::new(&sim.0, r)).unwrap_or_default()));
            return;
        } else { return; }
    }
    if hud.settled.as_ref().is_some_and(|(line, _)| *line == plan.line) { return; }
    let now = time.elapsed_secs();
    match &job.1 {
        Some((line, since)) if *line == plan.line => if now - since < SETTLE_AFTER_S { return; },
        _ => { job.1 = Some((plan.line.clone(), now)); return; }
    }
    let ((water, height), (cells, heights)) = ((sim.0.water.clone(), sim.0.height.clone()), (plan.settle_cells.clone(), plan.settle_heights.clone()));
    job.0 = Some((plan.line.clone(), bevy::tasks::AsyncComputeTaskPool::get().spawn(async move { sim::dam_preview::settle(water, &height, &cells, &heights) })));
}

fn spawn_hosts(mut commands: Commands) {
    for (i, p) in [Panel::Markers, Panel::Strip, Panel::Calendar, Panel::Rail, Panel::Minimap, Panel::Bottom, Panel::Journal, Panel::Colony, Panel::Right, Panel::Cursor, Panel::Welcome].into_iter().enumerate() {
        commands.spawn((Node { position_type: PositionType::Absolute, left: Val::Px(0.0), right: Val::Px(0.0), top: Val::Px(0.0), bottom: Val::Px(0.0), ..default() }, GlobalZIndex(10 + i as i32), FocusPolicy::Pass, p, Mounted::default()));
    }
}

pub(crate) fn settle_error(e: crate::flow::SettleError) -> &'static str {
    use crate::flow::SettleError::*;
    match e { OutOfBounds => "Off map", Unexplored => "Unexplored", Water => "Water", NoRoom => "No room" }
}

pub(crate) fn add_beaver_tip(s: &sim::SimState, b: BuildingId) -> Tip {
    let mut t = Tip::name("Add a beaver");
    match sim::jobs::add_beaver_check(s, b) {
        Ok(p) => { t.push(TipLine::new(s.colony.beaver(p.who).map(|x| x.name.clone()).unwrap_or_default(), "Free").icon(Icon::Idle, INK)); }
        Err(why) => { t.push(TipLine::new(why, "").color(WARN)); }
    }
    t
}

fn opening_alive(s: &sim::SimState, sel: Selection, id: BuildingId) -> bool {
    sel == Selection::Site(id) && (sim::dams::dam(s, id).is_some() || sim::canals::canal(s, id).is_some())
}

#[allow(clippy::too_many_arguments)]
fn refresh_panels(
    mut commands: Commands, icons: Res<Icons>, time: Res<Time>, mut timer: ResMut<RefreshTimer>, sim: Res<Sim>,
    mut hud: ResMut<HudState>, clock: Res<SimClock>, sel: Res<Selection>, hover: Res<Hover>, (lens, active_lens): (Res<MapLens>, Res<ActiveLens>),
    orbit: Res<crate::camera::OrbitCamera>, (minimap, portrait): (Option<Res<MinimapImage>>, Option<Res<crate::entities_render::portrait::PortraitImage>>),
    menu: Res<MenuOpen>, flow: Res<Flow>, (cursor, mut last, notices, mut last_hover): (Res<CursorUi>, ResMut<LastProblems>, Res<Notices>, Local<(Option<Cell>, Option<Cell>)>),
    mut hosts: Query<(Entity, &Panel, &mut Mounted)>,
) {
    let _p = ::sim::prof::scope("game/refresh panels");
    let due = timer.0.tick(time.delta()).just_finished();
    let cur_hover = (hover.cell(), hover.works_cell);
    let hover_changed = hud.tool != Tool::None && *last_hover != cur_hover;
    *last_hover = cur_hover;
    let changed = hud.is_changed() || sel.is_changed() || lens.is_changed() || active_lens.is_changed() || menu.is_changed() || clock.is_changed() || flow.is_changed() || hover_changed || notices.is_changed();
    if !due && !changed { return; }
    let (now, s) = (time.elapsed_secs(), &sim.0);
    if hud.tool == Tool::Dam && !hud.line.is_empty() && hud.plan.as_ref().is_none_or(|p| p.line != hud.line) {
        hud.plan = Some(build_logic::line_plan(s, &hud.line, hud.extending));
    }
    if hud.tool == Tool::Canal && hud.line.len() > 1 && hud.canal_plan.as_ref().is_none_or(|p| p.0 != hud.line) {
        let line = hud.line.clone();
        let drawn = match hud.extending.and_then(|id| sim::canals::canal(s, id)) {
            Some(k) if line.first() == Some(&k.end()) => &line[1..],
            _ => &line[..],
        };
        let plan = sim::canals::plan_from(s, drawn, hud.extending);
        hud.canal_plan = Some((line, plan));
    }
    if hud.opening().is_some_and(|(id, _)| !opening_alive(s, *sel, id)) { hud.set_tool(Tool::None); }
    if let Selection::Site(id) = *sel {
        if let Some(d) = sim::dams::dam(s, id) {
            let day = s.time_days.floor();
            if hud.dam_ghost.as_ref().is_none_or(|g| g.0 != id || g.1 != day) {
                let cells = if d.pond.as_ref().is_some_and(|p| matches!(p.spill, sim::dams::Spill::Around(_))) { sim::dams::plan_extend(s, id).map(|p| p.added(d)).unwrap_or_default() } else { Vec::new() };
                hud.dam_ghost = Some((id, day, cells));
            }
        }
    }
    if sel.is_changed() {
        match *sel {
            Selection::Beaver(id) if s.colony.beaver(id).is_some() => {
                hud.selected_pond = sim::ponds::pond_of_beaver(s, id);
            }
            Selection::Site(id) if s.buildings.building(id).is_some() => {
                hud.selected_pond = sim::ponds::pond_of_building(s, id);
            }
            _ => {}
        }
    }
    let active = sim::ponds::active_ponds(s);
    if !active.contains(&hud.selected_pond) {
        hud.selected_pond = active.first().copied().unwrap_or(sim::ponds::PondId::HOME);
    }
    let problems = sim::hud::problems(s);
    last.0 = problems.clone();
    let ctx = panels::Ctx {
        s, hud: &hud, clock: &clock, sel: *sel, lens: *lens, active_lens: active_lens.0, hover: hover.cell(), works_cell: hover.works_cell, problems: &problems,
        minimap: minimap.as_deref(), portrait: portrait.as_deref(), view_cell: crate::flow::world_cell(&s.height, orbit.target),
        cursor: cursor.0, journal: &notices.0, now, welcome: flow.welcome,
    };
    let founded = s.is_running();
    for (e, p, mut m) in &mut hosts {
        if !SLOW_PANELS.contains(p) { continue; }
        if menu.0 { ui::clear(&mut commands, e, &mut m); continue; }
        let tree = match p {
            Panel::Bottom if !founded => panels::settle_chip(&ctx),
            _ if !founded => Vec::new(),
            Panel::Strip => panels::strip(&ctx),
            Panel::Calendar => panels::calendar(&ctx),
            Panel::Right if ctx.hud.ledger().is_some() => Vec::new(),
            Panel::Right => panels::right(&ctx),
            Panel::Rail if matches!(ctx.hud.tool, Tool::None | Tool::Opening(_, _)) => panels::rail(&ctx),
            Panel::Rail => Vec::new(),
            Panel::Bottom => panels::bottom(&ctx),
            Panel::Minimap => panels::minimap(&ctx),
            Panel::Colony => match ctx.hud.overlay {
                Some(Overlay::Colony(tab)) => colony::screen(&ctx, tab),
                Some(Overlay::Ledger(view)) => ledger::screen(&ctx, view),
                Some(Overlay::FieldPicker) => field_picker::screen(&ctx),
                None => Vec::new(),
            },
            Panel::Journal => journal::screen(&ctx),
            Panel::Welcome => welcome::screen(&ctx),
            _ => continue,
        };
        ui::reconcile(&mut commands, &icons, e, &mut m, tree, 0);
    }
}

#[allow(clippy::too_many_arguments)]
fn refresh_fast(
    mut commands: Commands, icons: Res<Icons>, sim: Res<Sim>, hud: Res<HudState>, clock: Res<SimClock>,
    hover: Res<Hover>, cursor: Res<CursorUi>, cams: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    scale: Res<UiScale>, menu: Res<MenuOpen>, (lens, active_lens): (Res<MapLens>, Res<ActiveLens>), sel: Res<Selection>,
    (windows, pops, problems, time, wolf_drawn, orbit, beaver_drawn): (Query<&Window, With<bevy::window::PrimaryWindow>>, Res<Pops>, Res<LastProblems>, Res<Time>, Option<Res<crate::entities_render::WolfDrawn>>, Res<crate::camera::OrbitCamera>, Option<Res<crate::entities_render::BeaverDrawn>>),
    mut hosts: Query<(Entity, &Panel, &mut Mounted)>,
) {
    let _p = ::sim::prof::scope("game/refresh fast");
    let s = &sim.0;
    for (e, p, mut m) in &mut hosts {
        if !matches!(p, Panel::Cursor | Panel::Markers) { continue; }
        if menu.0 { ui::clear(&mut commands, e, &mut m); continue; }
        let tree = match p {
            Panel::Cursor if !s.is_running() => match (hover.cell(), cursor.0) {
                (Some(cell), Some(cur)) => panels::settle_tag(s, cell, cur),
                _ => Vec::new(),
            },
            _ if !s.is_running() => Vec::new(),
            Panel::Cursor => {
                let ctx = panels::Ctx { s, hud: &hud, clock: &clock, sel: Selection::None, lens: *lens, active_lens: active_lens.0, hover: hover.cell(), works_cell: None, problems: &[], minimap: None, portrait: None, view_cell: (0.0, 0.0), cursor: cursor.0, journal: &[], now: time.elapsed_secs(), welcome: false };
                let mut tree = if matches!(hud.tool, Tool::Dam | Tool::Canal) {
                    let win = windows.single().map(|w| Vec2::new(w.width(), w.height()) / scale.0.max(0.01)).unwrap_or(Vec2::new(1280.0, 720.0));
                    let corner = hud.corners.last().and_then(|c| {
                        let (cam, gt) = cams.single().ok()?;
                        cam.world_to_viewport(gt, cell_world(&s.height, (c.0 as f32 + 0.5, c.1 as f32 + 0.5)) + Vec3::Y * 0.6).ok().map(|v| v / scale.0.max(0.01))
                    });
                    let tag = |at, pinned| if hud.tool == Tool::Canal { panels::canal_tag(&ctx, at, pinned, win) } else { panels::dam_tag(&ctx, at, pinned, win) };
                    match (hud.drag_from.is_some(), cursor.0, corner) {
                        (true, Some(at), _) => tag(at, false),
                        (false, _, Some(at)) => tag(at, true),
                        _ => Vec::new(),
                    }
                } else { panels::cursor_tag(&ctx) };
                if let (Tool::None, None, Some(a), Some(b)) = (hud.tool, hud.grab, hud.box_from, cursor.0) {
                    if a.distance(b) > 8.0 {
                        let (lo, hi) = (a.min(b), a.max(b));
                        let mut v = ui::VNode::new(Node { position_type: PositionType::Absolute, left: Val::Px(lo.x), top: Val::Px(lo.y), width: Val::Px(hi.x - lo.x), height: Val::Px(hi.y - lo.y), border: UiRect::all(Val::Px(1.5)), ..default() });
                        v.bg(ui::SELECT.with_alpha(0.08)).border(BorderColor::all(ui::SELECT.with_alpha(0.8)));
                        tree.push(v);
                    }
                }
                tree.extend(world::screen_pops(&pops.0, time.elapsed_secs()));
                tree.extend(panels::badges(&panels::Ctx { problems: &problems.0, ..ctx }));
                tree
            }
            _ => match cams.single() {
                Ok((cam, gt)) => {
                    let mut tree = world::water_labels(s, cam, gt, scale.0, hover.cell(), &orbit, active_lens.0);
                    let pins = world::markers(s, beaver_drawn.as_deref(), cam, gt, scale.0, &hud, *sel, &problems.0, &pops.0, time.elapsed_secs(), wolf_drawn.as_ref().and_then(|w| w.at(sim::predators::nearest_seen(s)?.id)));
                    let pin_xy: Vec<(f32, f32)> = pins.iter().filter_map(|p| match (p.node.left, p.node.top) { (Val::Px(x), Val::Px(y)) => Some((x + 17.0, y + 17.0)), _ => None }).collect();
                    for lbl in &mut tree {
                        if let (Val::Px(lx), Val::Px(ly)) = (lbl.node.left, lbl.node.top) {
                            if pin_xy.iter().any(|&(px, py)| (px - (lx + 110.0)).abs() < 64.0 && (py - (ly + 14.0)).abs() < 28.0) {
                                lbl.node.top = Val::Px(ly + 32.0);
                            }
                        }
                    }
                    tree.extend(pins);
                    tree
                }
                Err(_) => Vec::new(),
            },
        };
        ui::reconcile(&mut commands, &icons, e, &mut m, tree, 0);
    }
}

fn sync_lens(keys: Res<ButtonInput<KeyCode>>, lens: Res<MapLens>, hud: Res<HudState>, mut active: ResMut<ActiveLens>) {
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    let shown = env_lens().unwrap_or_else(|| {
        if alt || matches!(hud.tool, Tool::Dam | Tool::Canal | Tool::Basin) { MapLens::Water } else { *lens }
    });
    if active.0 != shown { active.0 = shown; }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_category_dismiss_order() {
        let mut h = HudState::default();
        let (mut sel, mut lens, mut welcome) = (Selection::None, MapLens::World, false);
        h.build_cat = Some(sim::content::BuildCategory::Waterworks);
        h.set_tool(Tool::Basin);
        assert!(h.is_busy(sel, lens, welcome));
        h.dismiss_top(&mut sel, &mut lens, &mut welcome);
        assert_eq!(h.tool, Tool::None);
        assert_eq!(h.build_cat, Some(sim::content::BuildCategory::Waterworks));
        h.dismiss_top(&mut sel, &mut lens, &mut welcome);
        assert_eq!(h.build_cat, None);
        assert!(!h.is_busy(sel, lens, welcome));
    }

    #[test]
    fn ledger_navigation_and_back_stack() {
        let mut h = HudState::default();
        let (mut sel, mut lens, mut welcome) = (Selection::None, MapLens::World, false);
        let list = LedgerView::tab(LedgerTab::Beavers);
        let b1 = LedgerView::beaver(BeaverId(1));
        let l1 = LedgerView::lodge(BuildingId(2));

        h.set_overlay(Some(Overlay::Ledger(list)));
        h.set_overlay(Some(Overlay::Ledger(b1)));
        h.set_overlay(Some(Overlay::Ledger(l1)));
        assert_eq!(h.detail(), Some(Detail::Lodge(BuildingId(2))));
        assert_eq!(h.back, vec![list, b1]);

        h.dismiss_top(&mut sel, &mut lens, &mut welcome);
        assert_eq!(h.ledger(), Some(b1));
        h.dismiss_top(&mut sel, &mut lens, &mut welcome);
        assert_eq!(h.ledger(), Some(list));
        h.dismiss_top(&mut sel, &mut lens, &mut welcome);
        assert_eq!(h.overlay, None);

        h.set_overlay(Some(Overlay::Ledger(b1)));
        assert!(h.back.is_empty());
        h.dismiss_top(&mut sel, &mut lens, &mut welcome);
        assert_eq!(h.overlay, None);
    }

    #[test]
    fn canal_opening_tool_stays_active_and_places_gate_and_lock() {
        let (mut sim, camp) = sim::starts::new_game(1).expect("start");
        sim.apply(sim::Command::Settle { cell: camp }).expect("settle");
        sim.sandbox = true;
        sim.resources.boulders.clear();
        sim.work.supplies = None;
        let (ox, oy) = (16usize, 16usize);
        for y in oy..oy + 14 {
            for x in ox..ox + 20 {
                *sim.height.get_mut(x, y).unwrap() = 20.0;
                *sim.water.depth.get_mut(x, y).unwrap() = 0.0;
                *sim.world.river.get_mut(x, y).unwrap() = false;
                *sim.world.lake.get_mut(x, y).unwrap() = false;
            }
        }
        for y in oy + 3..oy + 9 {
            for x in ox + 3..ox + 9 {
                *sim.height.get_mut(x, y).unwrap() = 18.0;
                *sim.water.depth.get_mut(x, y).unwrap() = 1.2;
                *sim.world.lake.get_mut(x, y).unwrap() = true;
            }
        }
        let drawn: Vec<_> = (8..=18).map(|dx| (ox + dx, oy + 6)).collect();
        let cid = sim::canals::place(&mut sim, &drawn).expect("canal");
        sim.sandbox = false;
        sim.fog.reveal((ox as f32 + 10.0, oy as f32 + 6.0), 30.0);
        let works = sim::content::content();
        if let Some(need) = works.works.gate_needs {
            sim.buildings.buildings.push(sim::buildings::Building::new(BuildingId(901), need, camp, sim::buildings::Status::Complete));
        }
        if let Some(need) = works.works.lock_needs {
            sim.buildings.buildings.push(sim::buildings::Building::new(BuildingId(902), need, (camp.0 + 1, camp.1), sim::buildings::Status::Complete));
        }
        let sel = Selection::Site(cid);
        assert!(opening_alive(&sim, sel, cid));
        let mut h = HudState::default();
        h.set_tool(Tool::Opening(cid, Opening::Gate));
        works::opening_fits(&sim, cid, (ox + 10, oy + 6), Opening::Gate).expect("gate fits");
        works::place_opening(&mut sim, &mut h, cid, (ox + 10, oy + 6), Opening::Gate, false);
        assert_eq!(h.tool, Tool::None);
        assert_eq!(h.gate_sel, Some((cid, (ox + 10, oy + 6))));
        assert_eq!(sim::canals::canal(&sim, cid).unwrap().gates.len(), 1);
        h.set_tool(Tool::Opening(cid, Opening::Lock));
        works::place_opening(&mut sim, &mut h, cid, (ox + 15, oy + 6), Opening::Lock, false);
        assert_eq!(sim::canals::canal(&sim, cid).unwrap().gates.len(), 2);
        assert!(sim::locks::has(&sim, (ox + 15, oy + 6)));
    }
}
