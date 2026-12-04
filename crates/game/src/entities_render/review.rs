use super::*;

#[derive(Component)]
struct Caption;

#[derive(Component)]
struct Showcase { species: usize, clip: &'static str, phase: f32 }

#[derive(Resource)]
struct Capture { path: std::path::PathBuf, image: Handle<Image>, species: usize, pose: usize, age: f32, waiting: bool }

pub fn capture(path: std::path::PathBuf) -> AppExit {
    std::fs::create_dir_all(&path).expect("capture directory");
    App::new().add_plugins(DefaultPlugins.set(WindowPlugin { primary_window: None, exit_condition: bevy::window::ExitCondition::DontExit, ..default() }).disable::<bevy::winit::WinitPlugin>())
        .add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(std::time::Duration::from_secs_f64(1.0 / 60.0)))
        .insert_resource(ClearColor(Color::srgb(0.15, 0.20, 0.24)))
        .insert_resource(GlobalAmbientLight { brightness: 300.0, ..default() })
        .insert_resource(Capture { path, image: default(), species: 0, pose: 0, age: 0.0, waiting: false })
        .init_resource::<RenderClock>().init_resource::<portrait::PortraitFocus>()
        .add_systems(Startup, (init_models, authored::setup, wolf::init_wolf_meshes, wildlife::init_meshes, scene, capture_target).chain())
        .add_systems(Update, (update_clock, capture_frame, authored::attach, authored::animate, pose_wolves, pose_wildlife).chain()).run()
}

fn capture_target(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut capture: ResMut<Capture>, camera: Query<Entity, With<MainCamera>>) {
    use bevy::render::render_resource::TextureFormat;
    capture.image = images.add(Image::new_target_texture(1400, 1000, TextureFormat::Rgba8Unorm, Some(TextureFormat::Rgba8UnormSrgb)));
    for entity in &camera { commands.entity(entity).insert(bevy::camera::RenderTarget::Image(capture.image.clone().into())); }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn capture_frame(
    mut commands: Commands, time: Res<Time>, mut capture: ResMut<Capture>, mut clock: ResMut<RenderClock>,
    mut cameras: Query<&mut Transform, With<MainCamera>>,
    mut items: Query<(&mut Showcase, Option<&mut authored::Motion>, Option<&mut authored::Preview>, &mut Visibility)>,
    mut text: Query<&mut Text, With<Caption>>,
) {
    use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
    clock.1 = 0.0;
    if capture.species >= 18 { return; }
    let names = sim::fauna::Species::ALL.map(|s| s.asset());
    let poses = capture_poses(capture.species);
    let (clip, phase) = poses[capture.pose];
    let target = Vec3::new((capture.species as f32 - 2.0) * 2.7, if sim::fauna::Species::ALL[capture.species].bird() { 0.32 } else if (2..=5).contains(&capture.species) { 0.9 } else { 0.55 }, 1.0);
    let offset = if sim::fauna::Species::ALL[capture.species].bird() { Vec3::new(0.85, 0.5, 1.35) } else { Vec3::new(1.8, 1.05, if (2..=5).contains(&capture.species) { 3.2 } else { 2.6 }) };
    for mut tr in &mut cameras { *tr = Transform::from_translation(target + offset).looking_at(target, Vec3::Y); }
    for (mut show, motion, preview, mut visible) in &mut items {
        show.clip = clip;
        show.phase = phase;
        if let Some(mut m) = motion { m.clip = clip; m.altitude = if clip == "Fly" { 0.25 } else { 0.0 }; }
        if let Some(mut p) = preview { p.0 = Some(phase); }
        *visible = if show.species == capture.species { Visibility::Inherited } else { Visibility::Hidden };
    }
    for mut label in &mut text { label.0 = format!("GAME RENDER — {}", names[capture.species]); }
    capture.age += time.delta_secs();
    if capture.waiting || capture.age < if capture.species == 0 { 2.0 } else { 0.35 } { return; }
    capture.waiting = true;
    let path = capture.path.join(if capture.pose == 0 { format!("{}-game.png", names[capture.species]) } else { format!("{}-{}-{}.png", names[capture.species], clip.to_lowercase(), capture.pose) });
    commands.spawn(Screenshot::image(capture.image.clone())).observe(move |event: On<ScreenshotCaptured>, mut capture: ResMut<Capture>, mut exit: MessageWriter<AppExit>| {
        event.image.clone().try_into_dynamic().expect("capture pixels").save(&path).expect("save capture");
        capture.pose += 1;
        if capture.pose == capture_poses(capture.species).len() { capture.species += 1; capture.pose = 0; }
        capture.age = 0.0;
        capture.waiting = false;
        if capture.species == 18 { exit.write(AppExit::Success); }
    });
}

fn capture_poses(species: usize) -> &'static [(&'static str, f32)] {
    match species {
        0 | 1 => &[("Idle", 0.0), ("Walk", 0.25), ("Gnaw", 0.25)],
        15..=17 => &[("Idle", 0.0), ("Walk", 0.25), ("Run", 0.25), ("Rest", 0.0), ("Howl", 0.25), ("Attack", 0.25)],
        9..=14 => &[("Idle", 0.0), ("Walk", 0.25), ("Forage", 0.125), ("Rest", 0.0), ("Fly", 0.25)],
        _ => &[("Idle", 0.0), ("Walk", 0.25), ("Run", 0.25), ("Forage", 0.5), ("Rest", 0.0)],
    }
}

pub fn run() -> AppExit {
    App::new().add_plugins(DefaultPlugins.set(WindowPlugin { primary_window: Some(Window { title: "Beaver Colony — Art Review".into(), resolution: (1600, 900).into(), ..default() }), ..default() }))
        .insert_resource(ClearColor(Color::srgb(0.15, 0.20, 0.24)))
        .insert_resource(GlobalAmbientLight { brightness: 300.0, ..default() })
        .init_resource::<RenderClock>().init_resource::<portrait::PortraitFocus>()
        .add_systems(Startup, (init_models, authored::setup, wolf::init_wolf_meshes, wildlife::init_meshes, scene).chain())
        .add_systems(Update, (update_clock, cycle, authored::attach, authored::animate, pose_wolves, pose_wildlife).chain())
        .run()
}

#[allow(clippy::too_many_arguments)]
fn scene(mut commands: Commands, models: Res<Models>, wm: Res<wolf::WolfMeshes>, wild: Res<wildlife::WildMeshes>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, mut fonts: ResMut<Assets<Font>>) {
    let target = Vec3::new(-5.4, 0.7, 1.0);
    commands.spawn((MainCamera, Camera3d::default(), Transform::from_translation(target + Vec3::new(2.2, 1.3, 3.4)).looking_at(target, Vec3::Y), bevy::core_pipeline::tonemapping::Tonemapping::SomewhatBoringDisplayTransform));
    commands.spawn((DirectionalLight { illuminance: 4500.0, shadow_maps_enabled: true, ..default() }, Transform::from_xyz(-3.0, 8.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y)));
    commands.spawn((Mesh3d(meshes.add(Plane3d::default().mesh().size(120.0, 50.0))), MeshMaterial3d(materials.add(StandardMaterial { base_color: Color::srgb(0.26, 0.31, 0.30), perceptual_roughness: 1.0, ..default() })), Transform::from_xyz(16.0, 0.0, 0.0)));
    for (species, kind) in sim::fauna::Species::ALL.into_iter().enumerate() {
        let at = Transform::from_xyz((species as f32 - 2.0) * 2.7, 0.0, 1.0);
        if kind.beaver() {
            commands.spawn((at, Visibility::Inherited, Showcase { species, clip: "Idle", phase: 0.0 }, authored::Preview::default(), authored::Motion { species, clip: "Idle", altitude: 0.0 }));
        } else if kind.predator() {
            let e = wolf::spawn_rig(&mut commands, &wm, &models, kind, at);
            commands.entity(e).insert(Showcase { species, clip: "Idle", phase: 0.0 });
        } else {
            let e = wildlife::spawn(&mut commands, &wild, &models, kind, species as u32 * 2, at, false);
            commands.entity(e).insert(Showcase { species, clip: "Idle", phase: 0.0 });
        }
    }
    let font = fonts.add(Font::from_bytes(include_bytes!("../../assets/fonts/FiraSans-Regular.ttf").to_vec()));
    commands.spawn((Caption, Text::new(""), TextFont { font: font.into(), font_size: 21.0.into(), ..default() }, TextColor(Color::srgb(0.95, 0.95, 0.86)), Node { position_type: PositionType::Absolute, left: Val::Px(20.0), top: Val::Px(18.0), padding: UiRect::all(Val::Px(12.0)), ..default() }, BackgroundColor(Color::srgba(0.05, 0.07, 0.05, 0.9))));
}

fn pose_wolves(clock: Res<RenderClock>, mut wolves: Query<(&Showcase, &mut wolf::WolfRig)>, mut parts: Query<&mut Transform, Without<wolf::WolfRig>>) {
    let t = clock.0;
    for (show, mut rig) in &mut wolves {
        let phase = if clock.1 > 0.0 { (t * 0.8).fract() } else { show.phase };
        wolf::preview_pose(&mut rig, show.clip, phase, t, &mut parts);
    }
}

fn pose_wildlife(clock: Res<RenderClock>, mut beasts: Query<(&Showcase, &mut wildlife::Beast)>, mut parts: Query<&mut Transform, Without<wildlife::Beast>>) {
    let t = clock.0;
    for (show, mut b) in &mut beasts {
        let phase = if clock.1 > 0.0 { (t * 0.8).fract() } else { show.phase };
        wildlife::preview_pose(&mut b, show.clip, phase, t, &mut parts);
    }
}

#[allow(clippy::too_many_arguments)]
fn cycle(keys: Res<ButtonInput<KeyCode>>, mut clock: ResMut<RenderClock>, mut q: Query<(&mut Showcase, Option<&mut authored::Motion>)>, mut cam: Query<&mut Transform, With<MainCamera>>, mut shot: Local<usize>, mut paused: Local<bool>, mut elapsed: Local<f32>, mut text: Query<&mut Text, With<Caption>>) {
    if keys.just_pressed(KeyCode::KeyP) { *paused = !*paused; }
    if *paused { clock.1 = 0.0; } else { *elapsed += clock.1; }
    let mut focus = false;
    if keys.just_pressed(KeyCode::Space) { *shot = (*shot + 1) % 18; }
    for (i, key) in [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5].into_iter().enumerate() { if keys.just_pressed(key) { *shot = i; focus = true; } }
    if let Ok(mut tr) = cam.single_mut() {
        if keys.just_pressed(KeyCode::Space) || focus {
            let target = Vec3::new((*shot as f32 - 2.0) * 2.7, 0.7, 1.0);
            *tr = Transform::from_translation(target + Vec3::new(2.2, 1.3, 3.4)).looking_at(target, Vec3::Y);
        }
        if keys.just_pressed(KeyCode::Home) { *tr = Transform::from_xyz(8.0, 5.2, 14.0).looking_at(Vec3::new(0.0, 1.0, -1.0), Vec3::Y); }
    }
    let phase = (*elapsed / 4.0) as usize;
    let mut current = "Idle";
    for (mut show, motion) in &mut q {
        let clips: &[&str] = match show.species { 0 | 1 => &["Idle", "Walk", "Gnaw", "Swim", "Dig", "Groom", "Carry", "Rest"], 15..=17 => &["Idle", "Walk", "Run", "Howl", "Attack", "Rest"], 9..=14 => &["Idle", "Fly", "Forage", "Rest"], _ => &["Idle", "Walk", "Run", "Forage", "Rest"] };
        show.clip = clips[phase % clips.len()];
        if let Some(mut m) = motion { m.clip = show.clip; m.altitude = if m.clip == "Swim" { 0.58 } else { 0.0 }; }
        if show.species == *shot { current = show.clip; }
    }
    for mut t in &mut text { t.0 = format!("PAINTERLY WOODLAND — {} — {current}\n1–5 quick select · Space cycles all 18 species\nSpace next animal   Home lineup   P pause", sim::fauna::Species::ALL[*shot].name()); }
}
