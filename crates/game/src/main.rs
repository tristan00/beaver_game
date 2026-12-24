#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app_icon;
mod audio;
mod build_logic;
mod camera;
mod capture;
mod recording;
mod player;
mod cli;
mod entities_render;
mod flow;
mod fog_render;
mod hud;
mod icons;
mod input;
mod menu;
mod palette;
mod picking;
mod savegame;
mod seasonal;
mod sim_driver;
mod skins;
mod startflow;
mod state;
mod terrain_render;
mod water_render;
mod rapids;
mod weather_render;

use bevy::prelude::*;

fn primary_window() -> Window {
    Window {
        title: "Beaver Colony".into(),
        resolution: (1280, 720).into(),
        mode: bevy::window::WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Primary),
        ..default()
    }
}

fn main() -> AppExit {
    let cli = match cli::Cli::parse(std::env::args().skip(1)) {
        Ok(cli) => cli,
        Err(msg) => {
            eprintln!("error: {msg}\n\n{}", cli::USAGE);
            std::process::exit(2);
        }
    };
    if let Some(path)=cli.art_capture {return entities_render::review::capture(path);}
    if let Some(path)=cli.work_capture {return entities_render::work_review::capture(path);}
    if let Some(path)=cli.menu_capture {return menu::review::capture(path);}
    if cli.art_review { return entities_render::review::run(); }
    if cli.vegetation_review { return entities_render::vegetation_review::run(); }
    let movie = cli.showcase.clone();
    let capture = cli.scene_capture.clone();
    let headless = capture.is_some();
    if !headless && movie.is_none() { os_timer::high_resolution(); }
    let mut app = App::new();
    let mut plugins = DefaultPlugins.set(AssetPlugin {
        file_path: "assets".to_string(),
        ..default()
    }).set(WindowPlugin {
        primary_window: Some(if headless || movie.is_some() {
            Window {
                title: "Beaver Colony".into(),
                visible: !headless,
                focused: false,
                resizable: false,
                resolution: bevy::window::WindowResolution::new(1280, 720).with_scale_factor_override(1.),
                ..default()
            }
        } else { primary_window() }),
        exit_condition: if headless { bevy::window::ExitCondition::DontExit } else { WindowPlugin::default().exit_condition },
        ..default()
    }).set(bevy::render::RenderPlugin {
        render_creation: bevy::render::settings::WgpuSettings {
            backends: Some(bevy::render::settings::Backends::from_env().unwrap_or(if cfg!(windows) {
                bevy::render::settings::Backends::VULKAN
            } else {
                bevy::render::settings::Backends::PRIMARY
            })),
            ..default()
        }
        .into(),
        ..default()
    });
    if headless { plugins = plugins.disable::<bevy::winit::WinitPlugin>(); }
    if headless || movie.is_some() { plugins = plugins.disable::<bevy::audio::AudioPlugin>(); }
    app.add_plugins(plugins)
    .insert_resource(cli)
    .init_resource::<sim_driver::SimClock>()
    .init_resource::<savegame::SaveRequest>()
    .add_plugins((
        state::StatePlugin,
        flow::FlowPlugin,
        camera::CameraPlugin,
        input::InputPlugin,
        startflow::StartPlugin,
        icons::IconsPlugin,
        hud::HudPlugin,
        menu::MenuPlugin,
    ))
    .add_plugins((
        terrain_render::TerrainRenderPlugin,
        fog_render::FogRenderPlugin,
        water_render::WaterRenderPlugin,
        rapids::RapidsPlugin,
        weather_render::WeatherRenderPlugin,
        entities_render::EntitiesRenderPlugin,
    ));
    if let Some(path) = capture {
        app.add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(std::time::Duration::from_secs_f64(1.0 / 60.0)));
        capture::install(&mut app, path);
    } else if let Some(path) = movie {
        app.insert_resource(bevy::winit::WinitSettings::continuous())
            .add_plugins(sim_driver::SimDriverPlugin);
        recording::install(&mut app, path);
        player::install(&mut app);
    } else {
        app.add_plugins((sim_driver::SimDriverPlugin, app_icon::AppIconPlugin, audio::AudioPlugin, savegame::SaveGamePlugin));
    }
    app.run()
}

mod os_timer {
    #[cfg(windows)]
    pub fn high_resolution() {
        type Handle = *mut core::ffi::c_void;
        const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
        #[link(name = "winmm")]
        unsafe extern "system" {
            fn timeBeginPeriod(period_ms: u32) -> u32;
        }
        #[repr(C)]
        struct PowerThrottlingState {
            version: u32,
            control_mask: u32,
            state_mask: u32,
        }
        const PROCESS_POWER_THROTTLING: i32 = 4;
        const THROTTLE_EXECUTION_SPEED: u32 = 0x1;
        const THROTTLE_IGNORE_TIMER_RESOLUTION: u32 = 0x4;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> Handle;
            fn SetPriorityClass(process: Handle, class: u32) -> i32;
            fn SetProcessInformation(process: Handle, class: i32, info: *const core::ffi::c_void, size: u32) -> i32;
        }
        let no_throttle = PowerThrottlingState {
            version: 1,
            control_mask: THROTTLE_EXECUTION_SPEED | THROTTLE_IGNORE_TIMER_RESOLUTION,
            state_mask: 0,
        };
        unsafe {
            timeBeginPeriod(1);
            SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
            SetProcessInformation(
                GetCurrentProcess(),
                PROCESS_POWER_THROTTLING,
                (&raw const no_throttle).cast(),
                size_of::<PowerThrottlingState>() as u32,
            );
        }
    }

    #[cfg(not(windows))]
    pub fn high_resolution() {}
}
