#![allow(deprecated)]
pub mod review;
use crate::audio::{AudioVolumes, Channel};
use crate::camera::OrbitCamera;
use crate::cli::Cli;
use crate::flow::{Flow, Selection};
use crate::hud::{self, MenuOpen, ACCENT, BAD, BARK, FAINT, GOOD, INK, MUTED, PANEL, WARN};
use crate::icons::{icon_node, Icon, Icons};
use crate::sim_driver::SimClock;
use crate::state::{CurrentMap, MapChoice, Sim};
use bevy::app::AppExit;
use bevy::prelude::*;
use bevy::ui::{FocusPolicy, RelativeCursorPosition};
use bevy::window::{MonitorSelection, PresentMode, PrimaryWindow, WindowMode};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen { Start, Pause, Settings(Tab), Load }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab { Gameplay, Display, Audio, Camera, Shortcuts, Credits }

#[derive(Resource)]
pub struct Menu {
    pub screen: Option<Screen>,
    back_to: Screen,
    was_paused: bool,
    pub map: MapChoice,
    pub ui_scale: f32,
    pub fullscreen: bool,
    pub fps: bool,
    pub vsync: bool,
    pub fog_of_war: bool,
    pub edge_pan: bool,
    pub pan_speed: f32,
    confirm: Option<MenuAction>,
    loading: bool,
    load_error: Option<String>,
    saves: Vec<std::path::PathBuf>,
    pub saved: Option<SaveNote>,
}

impl Menu {
    pub fn in_game(&self) -> bool {
        in_game(self.screen, self.back_to)
    }
}

fn in_game(screen: Option<Screen>, back_to: Screen) -> bool {
    match screen {
        Some(Screen::Start) => false,
        Some(Screen::Settings(_) | Screen::Load) => back_to == Screen::Pause,
        _ => true,
    }
}

#[cfg(test)]
mod session_tests {
    use super::*;

    #[test]
    fn volume_drag_updates_only_the_selected_channel() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.init_resource::<AudioVolumes>();
        world.commands().spawn(Node::default()).with_children(|p| volume_slider(p, Channel::Effects));
        world.flush();
        let (track, slider) = world.query::<(Entity, &VolumeSlider)>().single(&world).unwrap();
        let (fill, label) = (slider.fill, slider.label);
        for (x, percent) in [(-0.7, 0.0), (-0.13, 37.0), (0.8, 100.0)] {
            world.entity_mut(track).insert((Interaction::Pressed, RelativeCursorPosition { normalized: Some(Vec2::new(x, 0.0)), ..default() }));
            world.run_system_once(volume_sliders).unwrap();
            let audio = world.resource::<AudioVolumes>();
            assert_eq!(audio.level(Channel::Effects), percent / 100.0);
            assert_eq!(audio.level(Channel::Master), 0.8);
            assert_eq!(world.get::<Node>(fill).unwrap().width, Val::Percent(percent));
            assert_eq!(world.get::<Text>(label).unwrap().0, format!("{percent}%"));
        }
    }

    #[test]
    fn title_and_title_submenus_cannot_save_preview_colonies() {
        for screen in [Screen::Start, Screen::Settings(Tab::Gameplay), Screen::Load] {
            assert!(!in_game(Some(screen), Screen::Start));
        }
        assert!(!in_game(Some(Screen::Start), Screen::Pause));
    }

    #[test]
    fn playing_and_paused_colonies_remain_saveable() {
        assert!(in_game(None, Screen::Start));
        for screen in [Screen::Pause, Screen::Settings(Tab::Gameplay), Screen::Load] {
            assert!(in_game(Some(screen), Screen::Pause));
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SaveNote { Saving, Saved, Failed(String) }

type LoadedValley = Result<sim::SimState, String>;

#[derive(Resource)]
struct PendingValley {
    map: MapChoice,
    preview: bool,
    result: std::sync::Mutex<std::sync::mpsc::Receiver<LoadedValley>>,
}

#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum MenuAction {
    NewGame, OpenLoad, LoadSave(usize), Save, MapPrev, MapNext, Settings(Tab), Back,
    Resume, Restart, ToTitle, Quit, Scale(f32),
    Fahrenheit(bool), DevSpeed(bool), Fullscreen(bool), Fps(bool), Vsync(bool), FogOfWar(bool), EdgePan(bool), PanSpeed(f32),
    Ask(Ask), Confirm(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask { Restart, ToTitle, Quit }

#[derive(Component)]
struct MenuRoot;

pub struct MenuPlugin;

const SCALES: [f32; 4] = [0.85, 1.0, 1.15, 1.3];
const PAN_SPEEDS: [f32; 3] = [0.6, 1.0, 1.5];

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        let cli = app.world().resource::<Cli>().clone();
        let first = if cli.load.is_some() { None } else { Some(Screen::Start) };
        let mut prefs = load_prefs();
        if cli.showcase.is_some() {
            prefs.fog_of_war = true;
            prefs.fps = true;
            prefs.fullscreen = false;
            prefs.edge_pan = false;
            prefs.ui_scale = 1.;
        }
        crate::fog_render::set_fog_removed(!prefs.fog_of_war);
        let map = app.world().resource::<CurrentMap>().0.clone();
        app.insert_resource(crate::input::CameraSettings { edge_pan: prefs.edge_pan, pan_speed: prefs.pan_speed })
            .insert_resource(Menu {
                screen: first, back_to: Screen::Start, was_paused: true,
                map, ui_scale: prefs.ui_scale,
                fps: prefs.fps, fullscreen: prefs.fullscreen, vsync: prefs.vsync, fog_of_war: prefs.fog_of_war, edge_pan: prefs.edge_pan, pan_speed: prefs.pan_speed,
                confirm: None, loading: false, load_error: None, saves: Vec::new(), saved: None,
            })
            .init_resource::<MenuOpen>()
            .add_systems(Startup, (spawn_root, apply_window_prefs))
            .add_systems(Update, (show_fps, menu_keys, load_keys, menu_actions, finish_loading, hold_still, pause_on_collapse, title_orbit, rebuild_menu, volume_sliders).chain().before(hud::HudSet));
    }
}

fn show_fps(mut commands: Commands, menu: Res<Menu>, time: Res<Time<Real>>, mut counter: Local<(f32, u32, Option<Entity>)>, mut texts: Query<&mut Text>) {
    if !menu.fps {
        if let Some(id) = counter.2.take() { commands.entity(id).despawn(); }
        return;
    }
    counter.0 += time.delta_secs();
    counter.1 += 1;
    if counter.0 < 0.5 { return; }
    let label = Text::new(format!(" {:.0} FPS ", counter.1 as f32 / counter.0));
    if let Some(id) = counter.2 {
        if let Ok(mut text) = texts.get_mut(id) { *text = label; }
    } else {
        counter.2 = Some(commands.spawn((label, hud::font(16., true), BackgroundColor(Color::BLACK.with_alpha(0.75)),
            Node { position_type: PositionType::Absolute, right: px(4), bottom: px(4), ..default() }, GlobalZIndex(9999))).id());
    }
    counter.0 = 0.;
    counter.1 = 0;
}

fn apply_window_prefs(menu: Res<Menu>, mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    let Ok(mut w) = windows.single_mut() else { return };
    if !menu.fullscreen {
        w.mode = WindowMode::Windowed;
    }
    w.present_mode = if menu.vsync { PresentMode::AutoVsync } else { PresentMode::AutoNoVsync };
}

fn spawn_root(mut commands: Commands) {
    commands.spawn((
        MenuRoot,
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
        BackgroundColor(Color::srgba(0.05, 0.04, 0.03, 0.45)), GlobalZIndex(50), Interaction::default(), FocusPolicy::Block, Visibility::Hidden,
    ));
}

fn menu_keys(
    keys: Res<ButtonInput<KeyCode>>, mut menu: ResMut<Menu>, hud: Option<Res<hud::HudState>>,
    lens: Option<Res<hud::MapLens>>, sel: Res<Selection>, flow: Res<Flow>, mut clock: ResMut<SimClock>,
) {
    if menu.loading || !keys.just_pressed(KeyCode::Escape) { return; }
    match menu.screen {
        Some(Screen::Pause) => { menu.screen = None; clock.paused = menu.was_paused; }
        Some(Screen::Settings(_) | Screen::Load) => menu.screen = Some(menu.back_to),
        Some(Screen::Start) => {}
        None => if !hud.as_ref().is_some_and(|h| h.is_busy(*sel, lens.as_deref().copied().unwrap_or(hud::MapLens::World), flow.welcome)) {
            menu.saved = None;
            menu.was_paused = clock.paused;
            clock.paused = true;
            menu.screen = Some(Screen::Pause);
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn menu_actions(
    mut commands: Commands, q: Query<(&Interaction, &MenuAction), Changed<Interaction>>, mut menu: ResMut<Menu>,
    sim: Res<Sim>, current: Res<CurrentMap>, mut flow: ResMut<Flow>,
    mut clock: ResMut<SimClock>, mut orbit: ResMut<OrbitCamera>, mut sel: ResMut<Selection>,
    mut exit: MessageWriter<AppExit>, mut save: ResMut<crate::savegame::SaveRequest>,
    mut cam_cfg: ResMut<crate::input::CameraSettings>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    if menu.loading { return; }
    let pressed: Vec<MenuAction> = q.iter().filter(|(i, _)| **i == Interaction::Pressed).map(|(_, &a)| match a {
        MenuAction::Confirm(yes) => match (yes, menu.confirm.take()) {
            (true, Some(MenuAction::Ask(Ask::Restart))) => MenuAction::Restart,
            (true, Some(MenuAction::Ask(Ask::ToTitle))) => MenuAction::ToTitle,
            (true, Some(MenuAction::Ask(Ask::Quit))) => MenuAction::Quit,
            _ => MenuAction::Confirm(false),
        },
        other => other,
    }).collect();
    for a in pressed {
        match a {
            MenuAction::NewGame | MenuAction::Restart => {
                if current.0 == menu.map && sim.0.time_days == 0.0 && a == MenuAction::NewGame {
                    crate::startflow::begin_play(&sim.0, &mut flow, &mut clock, &mut orbit, &mut sel);
                    (clock.paused, menu.load_error, menu.screen) = (true, None, None);
                } else {
                    let map = if a == MenuAction::Restart { current.0.clone() } else { menu.map.clone() };
                    spawn_valley_build(&mut commands, map, false);
                    (menu.loading, menu.load_error, clock.paused) = (true, None, true);
                    continue;
                }
            }
            MenuAction::OpenLoad => {
                menu.back_to = menu.screen.unwrap_or(Screen::Pause);
                menu.saves = crate::savegame::saves().into_iter().map(|s| s.0).collect();
                (menu.load_error, menu.screen) = (None, Some(Screen::Load));
            }
            MenuAction::LoadSave(i) => { if let Some(path) = menu.saves.get(i).cloned() { start_load(&mut commands, &mut menu, &mut clock, Some(path)); } continue; }
            MenuAction::Save => { save.0 = true; menu.saved = Some(SaveNote::Saving); continue; }
            MenuAction::MapPrev | MenuAction::MapNext => {
                let options = MapChoice::menu();
                let (i, n) = (options.iter().position(|o| *o == menu.map).unwrap_or(0), options.len());
                menu.map = options[if a == MenuAction::MapNext { (i + 1) % n } else { (i + n - 1) % n }].clone();
                if menu.screen == Some(Screen::Start) && menu.map != current.0 { spawn_valley_build(&mut commands, menu.map.clone(), true); }
            }
            MenuAction::Settings(tab) => {
                if let Some(origin @ (Screen::Start | Screen::Pause)) = menu.screen { menu.back_to = origin; }
                menu.screen = Some(Screen::Settings(tab));
            }
            MenuAction::Back => menu.screen = Some(menu.back_to),
            MenuAction::Resume => { menu.screen = None; clock.paused = menu.was_paused; }
            MenuAction::ToTitle => { menu.map = current.0.clone(); menu.screen = Some(Screen::Start); }
            MenuAction::Quit => { exit.write(AppExit::Success); }
            MenuAction::Scale(s) => { menu.ui_scale = s; save_prefs(&menu); }
            MenuAction::Fahrenheit(on) => { set_fahrenheit(on); menu.set_changed(); }
            MenuAction::DevSpeed(on) => { crate::sim_driver::set_dev_speed(on); menu.set_changed(); }
            MenuAction::Fullscreen(on) => {
                menu.fullscreen = on;
                if let Ok(mut w) = windows.single_mut() { w.mode = if on { WindowMode::BorderlessFullscreen(MonitorSelection::Current) } else { WindowMode::Windowed }; }
                save_prefs(&menu);
            }
            MenuAction::Fps(on) => { menu.fps = on; save_prefs(&menu); }
            MenuAction::Vsync(on) => {
                menu.vsync = on;
                if let Ok(mut w) = windows.single_mut() { w.present_mode = if on { PresentMode::AutoVsync } else { PresentMode::AutoNoVsync }; }
                save_prefs(&menu);
            }
            MenuAction::FogOfWar(on) => {
                menu.fog_of_war = on;
                crate::fog_render::set_fog_removed(!on);
                save_prefs(&menu);
            }
            MenuAction::EdgePan(on) => { menu.edge_pan = on; cam_cfg.edge_pan = on; save_prefs(&menu); }
            MenuAction::PanSpeed(s) => { menu.pan_speed = s; cam_cfg.pan_speed = s; save_prefs(&menu); }
            MenuAction::Ask(_) => menu.confirm = Some(a),
            MenuAction::Confirm(_) => {}
        }
        if menu.screen.is_none() {
            commands.queue(|w: &mut World| { if let Some(mut hud) = w.get_resource_mut::<hud::HudState>() { hud.swallow_click(); } });
        }
    }
}

fn spawn_valley_build(commands: &mut Commands, map: MapChoice, preview: bool) {
    let (send, receive) = std::sync::mpsc::channel();
    let build_map = map.clone();
    std::thread::spawn(move || {
        let _ = send.send(build_map.build());
    });
    commands.insert_resource(PendingValley { map, preview, result: std::sync::Mutex::new(receive) });
}

fn start_load(commands: &mut Commands, menu: &mut Menu, clock: &mut SimClock, path: Option<std::path::PathBuf>) {
    let Some(path) = path.or_else(crate::savegame::latest_save) else { menu.load_error = Some("No saved game".into()); return; };
    let map = match sim::save::peek(&path) { Ok(h) => crate::savegame::map_from(&h.map), Err(e) => { menu.load_error = Some(e); return; } };
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(sim::save::load(&path).map(|(_, s)| s));
    });
    commands.insert_resource(PendingValley { map, preview: false, result: std::sync::Mutex::new(receive) });
    (menu.loading, menu.load_error, clock.paused) = (true, None, true);
}

fn load_keys(keys: Res<ButtonInput<KeyCode>>, mut commands: Commands, mut menu: ResMut<Menu>, mut clock: ResMut<SimClock>) {
    if (keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight)) && keys.just_pressed(KeyCode::KeyL) && !menu.loading {
        start_load(&mut commands, &mut menu, &mut clock, None);
    }
}

#[allow(clippy::too_many_arguments)]
fn finish_loading(
    pending: Option<Res<PendingValley>>, mut commands: Commands, mut menu: ResMut<Menu>, mut sim: ResMut<Sim>,
    mut current: ResMut<CurrentMap>, mut flow: ResMut<Flow>,
    mut clock: ResMut<SimClock>, mut orbit: ResMut<OrbitCamera>, mut sel: ResMut<Selection>,
) {
    let Some(pending) = pending else { return };
    let result = match pending.result.lock().unwrap().try_recv() {
        Ok(result) => result,
        Err(std::sync::mpsc::TryRecvError::Empty) => return,
        Err(_) => Err("The valley could not be prepared. Please try again.".into()),
    };
    if pending.preview {
        if pending.map == menu.map && menu.screen == Some(Screen::Start) {
            match result {
                Ok(state) => {
                    crate::startflow::install_valley(state, true, &mut sim, &mut flow, &mut clock, &mut orbit, &mut sel);
                    current.0 = pending.map.clone();
                    commands.queue(hud::reset_for_new_game);
                }
                Err(error) => menu.load_error = Some(error),
            }
        }
    } else {
        menu.loading = false;
        match result {
            Ok(state) => {
                crate::startflow::install_valley(state, false, &mut sim, &mut flow, &mut clock, &mut orbit, &mut sel);
                current.0 = pending.map.clone();
                (menu.screen, clock.paused) = (None, true);
                commands.queue(hud::reset_for_new_game);
            }
            Err(error) => menu.load_error = Some(error),
        }
    }
    commands.remove_resource::<PendingValley>();
}

fn hold_still(menu: Res<Menu>, mut open: ResMut<MenuOpen>, mut clock: ResMut<SimClock>) {
    let up = menu.screen.is_some();
    if open.0 != up { open.0 = up; }
    if up && !clock.paused { clock.paused = true; }
}

fn pause_on_collapse(sim: Res<Sim>, mut menu: ResMut<Menu>) {
    if sim.0.colony.is_collapsed() && menu.screen.is_none() { (menu.was_paused, menu.screen) = (true, Some(Screen::Pause)); }
}

fn title_orbit(time: Res<Time>, menu: Res<Menu>, mut orbit: ResMut<OrbitCamera>) {
    if menu.screen == Some(Screen::Start) {
        orbit.yaw += time.delta_secs() * 0.06;
        if orbit.distance < 60.0 { orbit.distance += (60.0 - orbit.distance) * (time.delta_secs() * 0.8).min(1.0); }
    }
}

fn btn_box(p: &mut ChildSpawnerCommands, action: MenuAction, node: Node, fill: Color, on: bool, body: impl FnOnce(&mut ChildSpawnerCommands)) {
    p.spawn((
        Interaction::default(), FocusPolicy::Block, action,
        Node { border: UiRect::all(Val::Px(if on { 2.0 } else { 1.0 })), border_radius: BorderRadius::all(Val::Px(5.0)), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..node },
        BackgroundColor(fill), BorderColor::all(if on { Color::WHITE } else { Color::srgba(1.0, 1.0, 1.0, 0.14) }),
    )).with_children(body);
}

fn btn_ink(fill: Color) -> Color { if fill == ACCENT { Color::srgb(0.13, 0.09, 0.05) } else { INK } }

fn button(p: &mut ChildSpawnerCommands, label: &str, action: MenuAction, fill: Color, on: bool) {
    let fill = if on { ACCENT } else { fill };
    btn_box(p, action, Node { padding: UiRect::axes(Val::Px(14.0), Val::Px(8.0)), ..default() }, fill, on, |b| hud::bold(b, label, 14.0, btn_ink(fill)));
}

fn icon_button(p: &mut ChildSpawnerCommands, icons: &Icons, icon: Icon, action: MenuAction, fill: Color) {
    btn_box(p, action, Node { padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)), ..default() }, fill, false, |b| { b.spawn(icon_node(icons, icon, 18.0, btn_ink(fill))); });
}

fn wide(p: &mut ChildSpawnerCommands, label: &str, action: MenuAction, fill: Color) {
    p.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|c| button(c, label, action, fill, false));
}

fn rebuild_menu(
    mut commands: Commands, menu: Res<Menu>, sim: Res<Sim>, icons: Res<Icons>,
    mut root: Query<(Entity, &mut Visibility, &mut BackgroundColor), With<MenuRoot>>,
) {
    if !menu.is_changed() { return; }
    let Ok((e, mut vis, mut bg)) = root.single_mut() else { return };
    vis.set_if_neq(if menu.screen.is_some() { Visibility::Inherited } else { Visibility::Hidden });
    commands.entity(e).despawn_related::<Children>();
    let Some(screen) = menu.screen else { return };
    bg.0 = Color::srgba(0.05, 0.04, 0.03, if screen == Screen::Start { 0.25 } else { 0.55 });
    let settings = match screen { Screen::Settings(tab) if !menu.loading => Some(tab), _ => None };
    let shell = Node { width: Val::Px(if settings.is_some() { 660.0 } else { 440.0 }), height: if settings.is_some() { Val::Px(420.0) } else { Val::Auto }, max_width: Val::Percent(96.0), max_height: Val::Percent(92.0), overflow: Overflow::clip(), flex_direction: FlexDirection::Column, border: UiRect { top: Val::Px(3.0), ..UiRect::all(Val::Px(1.0)) }, border_radius: BorderRadius::all(Val::Px(9.0)), ..default() };
    let viewport = Node { width: Val::Percent(100.0), flex_grow: 1.0, min_height: Val::Px(0.0), overflow: Overflow::scroll_y(), flex_direction: FlexDirection::Column, row_gap: Val::Px(10.0), padding: UiRect { right: Val::Px(26.0), ..UiRect::all(Val::Px(22.0)) }, ..default() };
    let border = BorderColor { top: BARK, ..BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.08)) };
    commands.entity(e).with_children(|r| {
        r.spawn((shell, Interaction::default(), hud::Blocks, FocusPolicy::Block, BackgroundColor(PANEL), border)).with_children(|card| {
            if let Some(tab) = settings { settings_header(card, tab); }
            let vp = card.spawn((viewport, hud::scrollbar::ScrollViewport::Y, ScrollPosition::default(), RelativeCursorPosition::default())).with_children(|p| {
                if menu.loading { hud::bold(p, "Preparing your valley...", 20.0, INK); hud::text(p, menu.map.label(), 13.0, MUTED); return; }
                if let Some(error) = &menu.load_error { hud::text(p, error, 13.0, BAD); }
                match screen {
                    Screen::Start => start_screen(p, &menu, &icons),
                    Screen::Pause => pause_screen(p, &menu, &icons, &sim.0),
                    Screen::Settings(tab) => settings_screen(p, &menu, tab),
                    Screen::Load => load_screen(p, &menu),
                }
            }).id();
            hud::scrollbar::spawn_scrollbar(card, vp, hud::scrollbar::Axis::Y, if settings.is_some() { 116.0 } else { 12.0 }, 12.0, 6.0);
        });
    });
}

fn start_screen(p: &mut ChildSpawnerCommands, menu: &Menu, icons: &Icons) {
    hud::bold(p, "Beaver Colony", 30.0, INK);
    p.spawn(Node { height: Val::Px(6.0), ..default() });
    wide(p, "Play", MenuAction::NewGame, ACCENT);
    p.spawn(Node { justify_content: JustifyContent::SpaceBetween, ..hud::row(8.0) }).with_children(|r| {
        button(r, "<", MenuAction::MapPrev, FAINT, false);
        r.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, flex_grow: 1.0, ..default() }).with_children(|c| {
            hud::bold(c, menu.map.label().split(',').next().unwrap_or(""), 14.0, INK);
            if let Some(m) = sim::maps::all().into_iter().find(|m| m.id == menu.map.0) { hud::text(c, m.place, 11.0, MUTED); }
        });
        button(r, ">", MenuAction::MapNext, FAINT, false);
    });
    p.spawn(Node {max_width:Val::Px(380.0), ..default()}).with_children(|c| {hud::text(c, format!("Animals: {}",sim::fauna::description(&menu.map.0)),11.0,MUTED);});
    if let Some(d) = menu.map.difficulty() {
        let col = match d { crate::state::Difficulty::Easy => GOOD, crate::state::Difficulty::Medium => WARN, crate::state::Difficulty::Hard => BAD };
        p.spawn((Node { justify_content: JustifyContent::Center, ..hud::row(6.0) }, hud::hover_tip("Difficulty"))).with_children(|r| {
            for i in 0..3 { r.spawn((Node { width: Val::Px(16.0), height: Val::Px(7.0), border_radius: BorderRadius::all(Val::Px(2.0)), ..default() }, BackgroundColor(if i < d.level() { col } else { Color::srgba(1.0, 1.0, 1.0, 0.12) }))); }
            hud::bold(r, d.label(), 13.0, col);
        });
    }
    if let Some(s) = sim::maps::stats(&menu.map.0) {
        let share = |v: f32| if v > 0.0 && v < 0.01 { "<1%".into() } else { format!("{:.0}%", v * 100.0) };
        let mut stats = vec![(Icon::Upstream, s.streams.to_string(), "Streams flowing in"), (Icon::ViewForest, share(s.forest), "Forest"), (Icon::ViewWater, share(s.water), "Open water at the start"), (Icon::ViewElevation, format!("{:.0} m", s.relief_m), "Lowest to highest ground")];
        if let Some(c) = &s.climate { stats.extend([(Icon::Winter, format!("{:.0} mo", c.ice_months()), "Months under ice"), (Icon::Gauge, format!("{:.0} mm", c.runoff_year_mm()), "Water the streams carry in a year")]); }
        p.spawn(Node { flex_wrap: FlexWrap::Wrap, justify_content: JustifyContent::Center, column_gap: Val::Px(12.0), row_gap: Val::Px(4.0), ..default() }).with_children(|r| {
            for (icon, value, name) in stats { r.spawn((hud::row(3.0), hud::hover_tip(name))).with_children(|c| { c.spawn(icon_node(icons, icon, 14.0, MUTED)); hud::text(c, value, 11.0, MUTED); }); }
        });
    }
    if crate::savegame::latest_save().is_some() { wide(p, "Load", MenuAction::OpenLoad, FAINT); }
    wide(p, "Settings", MenuAction::Settings(Tab::Gameplay), FAINT);
    wide(p, "Quit", MenuAction::Quit, FAINT);
}

fn load_screen(p: &mut ChildSpawnerCommands, menu: &Menu) {
    hud::bold(p, "Load", 20.0, INK);
    if menu.saves.is_empty() { hud::text(p, "No saved games", 13.0, MUTED); }
    for (i, path) in menu.saves.iter().enumerate() {
        let (title, detail) = match sim::save::peek(path) {
            Ok(h) => (crate::savegame::map_from(&h.map).label().split(',').next().unwrap_or("").to_string(), format!("Day {:.0} · {} beavers", h.day, h.population)),
            Err(e) => (path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), e),
        };
        btn_box(p, MenuAction::LoadSave(i), Node { flex_direction: FlexDirection::Column, align_items: AlignItems::FlexStart, padding: UiRect::axes(Val::Px(14.0), Val::Px(8.0)), ..default() }, FAINT, false, |b| {
            hud::bold(b, title, 14.0, INK);
            hud::text(b, detail, 11.0, MUTED);
        });
    }
    wide(p, "Back", MenuAction::Back, FAINT);
}

fn pause_screen(p: &mut ChildSpawnerCommands, menu: &Menu, icons: &Icons, s: &sim::SimState) {
    if menu.confirm.is_some() {
        p.spawn(Node { justify_content: JustifyContent::SpaceBetween, ..hud::row(8.0) }).with_children(|r| {
            hud::bold(r, "Lose colony?", 14.0, INK);
            r.spawn(hud::row(8.0)).with_children(|b| { icon_button(b, icons, Icon::Cross, MenuAction::Confirm(false), FAINT); icon_button(b, icons, Icon::Check, MenuAction::Confirm(true), ACCENT); });
        });
        return;
    }
    if s.colony.is_collapsed() {
        hud::bold(p, "The colony has been lost", 20.0, INK);
        hud::text(p, format!("Survived {:.0} days. {} beavers died.", s.time_days, s.colony.stats.deaths), 13.0, MUTED);
    } else {
        wide(p, "Resume", MenuAction::Resume, ACCENT);
        let label = match &menu.saved { Some(SaveNote::Saving) => "Saving…", Some(SaveNote::Saved) => "Saved", _ => "Save" };
        wide(p, label, MenuAction::Save, if menu.saved == Some(SaveNote::Saved) { GOOD.with_alpha(0.35) } else { FAINT });
        if let Some(SaveNote::Failed(e)) = &menu.saved { hud::text(p, e.clone(), 12.0, BAD); }
    }
    if crate::savegame::latest_save().is_some() { wide(p, "Load", MenuAction::OpenLoad, FAINT); }
    wide(p, "Settings", MenuAction::Settings(Tab::Gameplay), FAINT);
    wide(p, "Restart", MenuAction::Ask(Ask::Restart), FAINT);
    wide(p, "Menu", MenuAction::Ask(Ask::ToTitle), FAINT);
    wide(p, "Quit", MenuAction::Ask(Ask::Quit), FAINT);
}

fn settings_header(p: &mut ChildSpawnerCommands, active: Tab) {
    p.spawn(Node { flex_direction: FlexDirection::Column, flex_shrink: 0.0, row_gap: Val::Px(12.0), padding: UiRect::all(Val::Px(16.0)), ..default() })
        .insert(BackgroundColor(FAINT)).with_children(|h| {
            h.spawn(Node { justify_content: JustifyContent::SpaceBetween, ..hud::row(10.0) }).with_children(|r| {
                hud::bold(r, "Settings", 22.0, INK);
                hud::text(r, "Changes apply automatically", 13.0, MUTED);
                button(r, "Done", MenuAction::Back, FAINT, false);
            });
            h.spawn(Node { flex_wrap: FlexWrap::Wrap, row_gap: Val::Px(4.0), ..hud::row(5.0) }).with_children(|r| {
                for (tab, label) in [
                    (Tab::Gameplay, "Gameplay"), (Tab::Display, "Display"), (Tab::Audio, "Audio"),
                    (Tab::Camera, "Camera"), (Tab::Shortcuts, "Shortcuts"), (Tab::Credits, "Map credits"),
                ] {
                    button(r, label, MenuAction::Settings(tab), FAINT, tab == active);
                }
            });
        });
}

fn setting_row(p: &mut ChildSpawnerCommands, label: &str, body: impl FnOnce(&mut ChildSpawnerCommands)) {
    p.spawn(Node { justify_content: JustifyContent::SpaceBetween, flex_wrap: FlexWrap::Wrap, flex_shrink: 0.0, row_gap: Val::Px(4.0), ..hud::row(8.0) }).with_children(|r| {
        hud::text(r, label, 15.0, INK);
        r.spawn(hud::row(5.0)).with_children(body);
    });
}

fn toggle(p: &mut ChildSpawnerCommands, label: &str, on: bool, action: fn(bool) -> MenuAction) {
    setting_row(p, label, |b| {
        button(b, "Off", action(false), FAINT, !on);
        button(b, "On", action(true), FAINT, on);
    });
}

fn settings_screen(p: &mut ChildSpawnerCommands, menu: &Menu, tab: Tab) {
    match tab {
        Tab::Gameplay => {
            setting_row(p, "Temperature", |b| {
                button(b, "Celsius", MenuAction::Fahrenheit(false), FAINT, !fahrenheit());
                button(b, "Fahrenheit", MenuAction::Fahrenheit(true), FAINT, fahrenheit());
            });
            toggle(p, "Fog of war", menu.fog_of_war, MenuAction::FogOfWar);
            hud::text(p, "Turn off fog to reveal unexplored terrain.", 13.0, MUTED);
            hud::bold(p, "Advanced", 14.0, ACCENT);
            toggle(p, "Developer speed", crate::sim_driver::dev_speed(), MenuAction::DevSpeed);
            hud::text(p, "Unlock a fourth simulation speed (30x) with the 4 key.", 13.0, MUTED);
        }
        Tab::Display => {
            setting_row(p, "Window mode", |b| {
                button(b, "Windowed", MenuAction::Fullscreen(false), FAINT, !menu.fullscreen);
                button(b, "Borderless", MenuAction::Fullscreen(true), FAINT, menu.fullscreen);
            });
            toggle(p, "Show FPS", menu.fps, MenuAction::Fps);
            toggle(p, "Vertical sync", menu.vsync, MenuAction::Vsync);
            setting_row(p, "Interface scale", |b| for s in SCALES {
                button(b, &format!("{:.0}%", s * 100.0), MenuAction::Scale(s), FAINT, (menu.ui_scale - s).abs() < 0.02);
            });
            hud::text(p, "Larger settings increase the size of text, menus and the colony interface.", 13.0, MUTED);
        }
        Tab::Camera => {
            toggle(p, "Edge scrolling", menu.edge_pan, MenuAction::EdgePan);
            hud::text(p, "Move the pointer to the edge of the screen to pan.", 13.0, MUTED);
            setting_row(p, "Pan speed", |b| for (s, label) in PAN_SPEEDS.into_iter().zip(["Slow", "Normal", "Fast"]) {
                button(b, label, MenuAction::PanSpeed(s), FAINT, (menu.pan_speed - s).abs() < 0.05);
            });
            hud::text(p, "Pan speed affects both edge scrolling and keyboard movement.", 13.0, MUTED);
        }
        Tab::Audio => {
            for (ch, name) in [(Channel::Master, "Master volume"), (Channel::Effects, "Sound effects"), (Channel::Ambience, "Ambience")] {
                setting_row(p, name, |b| volume_slider(b, ch));
            }
            hud::text(p, "Drag a slider to adjust volume. Press M during play to mute or unmute.", 13.0, MUTED);
        }
        Tab::Shortcuts => shortcuts(p),
        Tab::Credits => for map in sim::maps::all() {
            hud::bold(p, map.name, 14.0, INK);
            hud::text(p, map.source, 13.0, MUTED);
        },
    }
}

#[derive(Component)]
struct VolumeSlider { channel: Channel, fill: Entity, label: Entity }

fn volume_slider(p: &mut ChildSpawnerCommands, channel: Channel) {
    let fill = p.spawn((Node { height: Val::Px(8.0), align_items: AlignItems::Center, justify_content: JustifyContent::FlexEnd, border_radius: BorderRadius::MAX, ..default() }, BackgroundColor(ACCENT), FocusPolicy::Pass))
        .with_children(|c| {
            c.spawn((Node { width: Val::Px(10.0), height: Val::Px(20.0), flex_shrink: 0.0, margin: UiRect::right(Val::Px(-5.0)), border_radius: BorderRadius::all(Val::Px(3.0)), ..default() }, BackgroundColor(INK), FocusPolicy::Pass));
        }).id();
    let track = p.spawn((Node { width: Val::Px(280.0), height: Val::Px(26.0), align_items: AlignItems::Center, border_radius: BorderRadius::all(Val::Px(5.0)), ..default() },
        BackgroundColor(FAINT), Interaction::default(), RelativeCursorPosition::default(), FocusPolicy::Block)).id();
    let label = p.spawn((Text::default(), hud::font(14.0, true), TextColor(INK), Node { width: Val::Px(48.0), ..default() })).id();
    p.commands().entity(track).add_child(fill).insert(VolumeSlider { channel, fill, label });
}

fn volume_sliders(
    sliders: Query<(&VolumeSlider, &Interaction, &RelativeCursorPosition)>, volumes: Option<ResMut<AudioVolumes>>,
    mut fills: Query<&mut Node>, mut labels: Query<&mut Text>,
) {
    let Some(mut volumes) = volumes else { return };
    for (slider, interaction, cursor) in &sliders {
        let ch = slider.channel;
        if *interaction == Interaction::Pressed && let Some(pos) = cursor.normalized {
            let value = ((pos.x + 0.5).clamp(0.0, 1.0) * 100.0).round() / 100.0;
            if volumes.level(ch) != value { volumes.set(ch, value); }
        }
        let percent = (volumes.level(ch) * 100.0).round();
        let mut fill = fills.get_mut(slider.fill).unwrap();
        if fill.width != Val::Percent(percent) {
            fill.width = Val::Percent(percent);
            labels.get_mut(slider.label).unwrap().0 = format!("{percent:.0}%");
        }
    }
}

fn shortcuts(p: &mut ChildSpawnerCommands) {
    let mut key = |k: &str, v: &str| setting_row(p, k, |b| hud::bold(b, v, 14.0, INK));
    for (k, v) in [
        ("Select / multi-select", "LMB / Shift+LMB"), ("Order selected beavers", "RMB (Shift queues)"), ("Step back", "RMB / Esc"), ("Pan", "WASD / arrows"),
        ("Rotate", "Q E / middle drag"), ("Zoom", "Wheel"), ("Confirm line placement", "Enter"),
        ("Undo site", "Ctrl+Z"), ("Quick save / load", "Ctrl+S / Ctrl+L"), ("Map views", "F1–F7, F9–F10"), ("Peek water", "Alt"),
        ("Tree canopies", "F8"), ("Colony / Ledger / Journal", "Tab / L / J"), ("Next free beaver", "I"),
        ("Pause, speed", if crate::sim_driver::dev_speed() { "Space, 1 2 3 4" } else { "Space, 1 2 3" }),
        ("Volume: master, effects, ambience", "- =  ; '  , ."), ("Mute", "M"), ("Menu", "Esc"),
    ] {
        key(k, v);
    }
    for kind in sim::buildings::BuildingKind::all() {
        let building = kind.row();
        if let Some(hotkey) = &building.hotkey { key(&building.name, hotkey); }
    }
}

struct Prefs {
    ui_scale: f32,
    fullscreen: bool,
    fps: bool,
    vsync: bool,
    fog_of_war: bool,
    edge_pan: bool,
    pan_speed: f32,
}

fn prefs_path() -> std::path::PathBuf { crate::savegame::save_dir().join("settings.txt") }

fn load_prefs() -> Prefs {
    let mut p = Prefs { fps: false, ui_scale: 1.0, fullscreen: true, vsync: true, fog_of_war: true, edge_pan: true, pan_speed: 1.0 };
    let Ok(text) = std::fs::read_to_string(prefs_path()) else { return p };
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        match k.trim() {
            "ui_scale" => if let Ok(x) = v.trim().parse::<f32>() && SCALES.iter().any(|&s| (s - x).abs() < 0.02) { p.ui_scale = x; }
            "fullscreen" => p.fullscreen = v.trim() != "off",
            "fps" => p.fps = v.trim() == "on",
            "vsync" => p.vsync = v.trim() != "off",
            "fog_of_war" => p.fog_of_war = v.trim() != "off",
            "edge_pan" => p.edge_pan = v.trim() != "off",
            "pan_speed" => if let Ok(x) = v.trim().parse::<f32>() && (0.3..=2.5).contains(&x) { p.pan_speed = x; }
            _ => {}
        }
    }
    p
}

fn save_prefs(menu: &Menu) {
    let flag = |b: bool| if b { "on" } else { "off" };
    let text = format!(
        "ui_scale={:.2}\nfullscreen={}\nfps={}\nvsync={}\nfog_of_war={}\nedge_pan={}\npan_speed={:.2}\n",
        menu.ui_scale, flag(menu.fullscreen), flag(menu.fps), flag(menu.vsync), flag(menu.fog_of_war), flag(menu.edge_pan), menu.pan_speed
    );
    let _ = std::fs::create_dir_all(crate::savegame::save_dir());
    let _ = std::fs::write(prefs_path(), text);
}

static FAHRENHEIT: AtomicU8 = AtomicU8::new(2);
fn units_path() -> std::path::PathBuf { crate::savegame::save_dir().join("units.txt") }

pub fn fahrenheit() -> bool {
    match FAHRENHEIT.load(Relaxed) {
        2 => { let f = std::fs::read_to_string(units_path()).is_ok_and(|t| t.trim() == "fahrenheit"); FAHRENHEIT.store(f as u8, Relaxed); f }
        v => v == 1,
    }
}

fn set_fahrenheit(on: bool) {
    FAHRENHEIT.store(on as u8, Relaxed);
    let _ = std::fs::create_dir_all(crate::savegame::save_dir());
    let _ = std::fs::write(units_path(), if on { "fahrenheit\n" } else { "celsius\n" });
}

pub fn degrees(celsius: f32) -> String {
    let (v, u) = if fahrenheit() { (celsius * 9.0 / 5.0 + 32.0, "F") } else { (celsius, "C") };
    format!("{:.0}°{u}", v.round() + 0.0)
}
