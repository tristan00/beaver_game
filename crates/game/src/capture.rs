use bevy::{prelude::*, render::view::screenshot::{Screenshot, ScreenshotCaptured}};
use crate::{camera::{MainCamera, OrbitCamera}, flow::{Flow, Selection}, hud::{ColonyTab, HudState, LedgerTab, LedgerView, MapLens, Overlay}, menu::Menu, sim_driver::SimClock, state::Sim};

#[derive(Resource)]
struct Capture { path: std::path::PathBuf, image: Handle<Image>, shot: usize, age: f32, waiting: bool }

const SHOTS: [&str; 5] = ["close", "overview", "water", "colony", "ledger"];

pub fn install(app: &mut App, path: std::path::PathBuf) {
    app.insert_resource(Capture { path, image: default(), shot: 0, age: 0.0, waiting: false })
        .add_systems(PostStartup, setup)
        .add_systems(Update, frame.after(crate::hud::HudSet));
}

#[allow(clippy::too_many_arguments)]
fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut capture: ResMut<Capture>, camera: Query<Entity, With<MainCamera>>, sim: Res<Sim>, mut flow: ResMut<Flow>, mut clock: ResMut<SimClock>, mut orbit: ResMut<OrbitCamera>, mut selection: ResMut<Selection>, mut menu: ResMut<Menu>) {
    use bevy::render::render_resource::TextureFormat;
    capture.image = images.add(Image::new_target_texture(1280, 720, TextureFormat::Rgba8Unorm, Some(TextureFormat::Rgba8UnormSrgb)));
    for entity in &camera {
        commands.entity(entity).insert((bevy::camera::RenderTarget::Image(capture.image.clone().into()), IsDefaultUiCamera, bevy::camera::ShadowLodOrigin));
    }
    crate::startflow::begin_play(&sim.0, &mut flow, &mut clock, &mut orbit, &mut selection);
    flow.welcome = false;
    menu.screen = None;
    clock.paused = true;
}

fn frame(mut commands: Commands, time: Res<Time>, mut capture: ResMut<Capture>) {
    capture.age += time.delta_secs();
    if capture.waiting || capture.age < 3.0 { return; }
    capture.waiting = true;
    let path = capture.path.join(format!("{}.png", SHOTS[capture.shot]));
    commands.spawn(Screenshot::image(capture.image.clone())).observe(move |event: On<ScreenshotCaptured>, mut capture: ResMut<Capture>, mut orbit: ResMut<OrbitCamera>, mut lens: ResMut<MapLens>, mut hud: ResMut<HudState>, mut exit: MessageWriter<AppExit>| {
        let saved = std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())
            .and_then(|_| event.image.clone().try_into_dynamic().map_err(|e| e.to_string()))
            .and_then(|image| image.save(&path).map_err(|e| e.to_string()));
        if let Err(error) = saved { eprintln!("scene capture failed: {error}"); exit.write(AppExit::error()); return; }
        capture.shot += 1;
        capture.age = 0.0;
        capture.waiting = false;
        orbit.distance = 60.0;
        *lens = if capture.shot == 2 { MapLens::Water } else { MapLens::World };
        hud.overlay = match capture.shot {
            3 => Some(Overlay::Colony(ColonyTab::Work)),
            4 => Some(Overlay::Ledger(LedgerView::tab(LedgerTab::Stores))),
            _ => None,
        };
        if capture.shot == SHOTS.len() { exit.write(AppExit::Success); }
    });
}
