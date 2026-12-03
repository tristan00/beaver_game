use super::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};

#[derive(Component)]
struct ReviewItem(usize);

#[derive(Resource)]
struct Capture { path: std::path::PathBuf, image: Handle<Image>, shot: usize, age: f32, waiting: bool }

const NAMES: [&str; 13] = ["resources", "stockpile", "carry-food", "carry-sticks", "carry-mud", "carry-pebbles", "dig", "build", "forage", "mend", "pile-full", "pile-half", "pile-low"];

pub fn capture(path: std::path::PathBuf) -> AppExit {
    std::fs::create_dir_all(&path).expect("capture directory");
    App::new().add_plugins(DefaultPlugins.set(WindowPlugin { primary_window: None, exit_condition: bevy::window::ExitCondition::DontExit, ..default() }).disable::<bevy::winit::WinitPlugin>())
        .add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(std::time::Duration::from_secs_f64(1.0 / 60.0)))
        .insert_resource(ClearColor(Color::srgb(0.15, 0.20, 0.24)))
        .insert_resource(GlobalAmbientLight { brightness: 300.0, ..default() })
        .insert_resource(Capture { path, image: default(), shot: 0, age: 0.0, waiting: false })
        .init_resource::<RenderClock>().init_resource::<portrait::PortraitFocus>()
        .add_systems(Startup, (init_models, authored::setup, scene).chain())
        .add_systems(Update, (update_clock, frame, authored::attach, authored::animate).chain()).run()
}

fn scene(mut commands: Commands, models: Res<Models>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>, mut capture: ResMut<Capture>, mut fonts: ResMut<Assets<Font>>) {
    use bevy::render::render_resource::TextureFormat;
    capture.image = images.add(Image::new_target_texture(1400, 1000, TextureFormat::Rgba8Unorm, Some(TextureFormat::Rgba8UnormSrgb)));
    commands.spawn((MainCamera, Camera3d::default(), bevy::camera::RenderTarget::Image(capture.image.clone().into()), Transform::from_xyz(3.3, 2.0, 4.5).looking_at(Vec3::Y * 0.5, Vec3::Y), bevy::core_pipeline::tonemapping::Tonemapping::SomewhatBoringDisplayTransform));
    commands.spawn((DirectionalLight { illuminance: 4500.0, shadow_maps_enabled: true, ..default() }, Transform::from_xyz(-3.0, 8.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y)));
    commands.spawn((Mesh3d(meshes.add(Plane3d::default().mesh().size(40.0, 40.0))), MeshMaterial3d(materials.add(StandardMaterial { base_color: Color::srgb(0.26, 0.29, 0.24), perceptual_roughness: 1.0, ..default() })), Transform::from_xyz(0.0, -0.025, 0.0)));
    let goods: Vec<_> = sim::buildings::Good::all().collect();
    for (i, &good) in goods.iter().enumerate() {
        commands.spawn((ReviewItem(0), Mesh3d(models.heaps[good.index()][11].clone()), MeshMaterial3d(models.white.clone()), Transform::from_xyz(i as f32 * 1.7 - 2.55, 0.0, 0.0), Visibility::Inherited));
    }
    for (shot, count) in [(10, 16), (11, 8), (12, 2)] {
        for (i, &good) in goods.iter().enumerate() {
            commands.spawn((ReviewItem(shot), Mesh3d(models.heaps[good.index()][count - 1].clone()), MeshMaterial3d(models.white.clone()), Transform::from_xyz(i as f32 * 1.7 - 2.55, 0.0, 0.0), Visibility::Hidden));
        }
    }
    let kind = sim::buildings::BuildingKind::all().find(|k| k.row().exposed).unwrap();
    commands.spawn((ReviewItem(1), Mesh3d(meshes.add(models::struct_mesh(kind, models::STAGES, sim::buildings::Good::all().fold(0, |bits, g| bits | (12 << (2 + g.index() * 5))), false))), MeshMaterial3d(models.white.clone()), Transform::IDENTITY, Visibility::Hidden));
    for shot in 2..10 {
        let pose = match shot { 2..=5 => Pose::Carry, 6 => Pose::Dig, 7 => Pose::Work, 8 => Pose::Forage, _ => Pose::Mend };
        let load = (shot < 6).then(|| (goods[shot - 2], sim::agents::load_size(goods[shot - 2])));
        commands.spawn((ReviewItem(shot), BeaverSprite { id: shot as u64, pose, load, yaw: 0.0, slope: Vec2::ZERO, wet: false, kit: 0.0, look: Look::default(), features: default() }, authored::Preview::default(), authored::Motion { species: 0, clip: "Idle", altitude: 0.0 }, Transform::IDENTITY, Visibility::Hidden));
    }
    let font = fonts.add(Font::from_bytes(include_bytes!("../../assets/fonts/FiraSans-Regular.ttf").to_vec()));
    commands.spawn((Text::new(""), TextFont { font: font.into(), font_size: 24.0.into(), ..default() }, TextColor(Color::srgb(0.95, 0.95, 0.86)), Node { position_type: PositionType::Absolute, left: Val::Px(24.0), top: Val::Px(20.0), ..default() }));
}

fn frame(mut commands: Commands, time: Res<Time>, mut capture: ResMut<Capture>, mut items: Query<(&ReviewItem, &mut Visibility)>, mut cameras: Query<&mut Transform, With<MainCamera>>, mut labels: Query<&mut Text>) {
    if capture.shot >= NAMES.len() { return; }
    for (item, mut visible) in &mut items { *visible = if item.0 == capture.shot { Visibility::Inherited } else { Visibility::Hidden }; }
    let (target, offset) = if capture.shot == 1 { (Vec3::Y * 0.1, Vec3::new(2.0, 7.0, 8.0)) } else if capture.shot == 0 || capture.shot >= 10 { (Vec3::Y * 0.1, Vec3::new(1.8, 4.3, 5.8)) } else { (Vec3::new(0.0, 0.48, 0.0), Vec3::new(2.8, 1.5, 3.6)) };
    for mut camera in &mut cameras { *camera = Transform::from_translation(target + offset).looking_at(target, Vec3::Y); }
    for mut label in &mut labels { label.0 = format!("RESOURCE & WORK STUDY — {}", NAMES[capture.shot]); }
    capture.age += time.delta_secs();
    if capture.waiting || capture.age < if capture.shot == 0 || capture.shot >= 10 { 3.0 } else { 1.2 } { return; }
    capture.waiting = true;
    let path = capture.path.join(format!("{}.png", NAMES[capture.shot]));
    commands.spawn(Screenshot::image(capture.image.clone())).observe(move |event: On<ScreenshotCaptured>, mut capture: ResMut<Capture>, mut exit: MessageWriter<AppExit>| {
        event.image.clone().try_into_dynamic().expect("capture pixels").save(&path).expect("save capture");
        capture.shot += 1; capture.age = 0.0; capture.waiting = false;
        if capture.shot == NAMES.len() { exit.write(AppExit::Success); }
    });
}
