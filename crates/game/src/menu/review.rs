use super::*;

#[derive(Resource)]
struct Capture { path:std::path::PathBuf, image:Handle<Image>, map:usize, age:f32, waiting:bool }

pub fn capture(path:std::path::PathBuf)->AppExit {
    std::fs::create_dir_all(&path).expect("capture directory");
    let map=MapChoice::first();
    let sim=map.build().expect("menu preview valley");
    App::new().add_plugins(DefaultPlugins.set(WindowPlugin {primary_window:None,exit_condition:bevy::window::ExitCondition::DontExit,..default()}).disable::<bevy::winit::WinitPlugin>())
        .add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(std::time::Duration::from_secs_f64(1.0/60.0)))
        .add_plugins(crate::icons::IconsPlugin)
        .insert_resource(Sim(sim))
        .insert_resource(ClearColor(Color::srgb(0.15,0.20,0.18)))
        .insert_resource(Menu {screen:Some(Screen::Start),back_to:Screen::Start,was_paused:true,map,ui_scale:1.0,fullscreen:false,fps:false,vsync:false,fog_of_war:true,edge_pan:true,pan_speed:1.0,confirm:None,loading:false,load_error:None,saves:Vec::new(),saved:None})
        .insert_resource(Capture {path,image:default(),map:0,age:0.0,waiting:false})
        .add_systems(Startup,(hud::load_ui_font,spawn_root,target).chain())
        .add_systems(Update,(rebuild_menu,frame).chain()).run()
}

fn target(mut commands:Commands,mut images:ResMut<Assets<Image>>,mut capture:ResMut<Capture>,root:Query<Entity,With<MenuRoot>>) {
    use bevy::render::render_resource::TextureFormat;
    capture.image=images.add(Image::new_target_texture(1280,720,TextureFormat::Rgba8Unorm,Some(TextureFormat::Rgba8UnormSrgb)));
    let camera=commands.spawn((Camera2d,bevy::camera::RenderTarget::Image(capture.image.clone().into()))).id();
    for entity in &root {commands.entity(entity).insert(UiTargetCamera(camera));}
}

fn frame(mut commands:Commands,time:Res<Time>,mut capture:ResMut<Capture>,menu:Res<Menu>) {
    use bevy::render::view::screenshot::{Screenshot,ScreenshotCaptured};
    capture.age+=time.delta_secs();
    if capture.waiting || capture.age<1.0 {return;}
    capture.waiting=true;
    let path=capture.path.join(format!("{}-menu.png",menu.map.0));
    commands.spawn(Screenshot::image(capture.image.clone())).observe(move |event:On<ScreenshotCaptured>,mut capture:ResMut<Capture>,mut menu:ResMut<Menu>,mut exit:MessageWriter<AppExit>| {
        event.image.clone().try_into_dynamic().expect("capture pixels").save(&path).expect("save capture");
        capture.map+=1;
        let maps=MapChoice::menu();
        if let Some(map)=maps.get(capture.map) {menu.map=map.clone();capture.age=0.0;capture.waiting=false;} else {exit.write(AppExit::Success);}
    });
}
