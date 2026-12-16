use crate::hud::{BAD, GOOD};
use crate::icons::Icon;
use crate::sim_driver::SimClock;
use crate::state::{CurrentMap, MapChoice, Sim};
use bevy::app::AppExit;
use bevy::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;

pub const SAVE_DIR: &str = "saves";
const QUICK: &str = "quicksave.sav";
const AUTO: &str = "autosave.sav";
const AUTOSAVE_SECONDS: f32 = 300.0;

pub fn save_dir() -> PathBuf {
    let local = PathBuf::from(SAVE_DIR);
    if local.is_dir() || Path::new("crates/sim/content").is_dir() {
        return local;
    }
    #[cfg(windows)]
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(base).join("Beaver Colony").join(SAVE_DIR);
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join("Library/Application Support/Beaver Colony").join(SAVE_DIR);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(base) = std::env::var_os("XDG_DATA_HOME") {
            return PathBuf::from(base).join("beaver-colony").join(SAVE_DIR);
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".local/share/beaver-colony").join(SAVE_DIR);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join(SAVE_DIR);
        }
    }
    local
}

pub fn quick_path() -> PathBuf {
    save_dir().join(QUICK)
}

fn auto_path() -> PathBuf {
    save_dir().join(AUTO)
}

pub fn latest_save() -> Option<PathBuf> {
    [quick_path(), auto_path()]
        .into_iter()
        .filter_map(|p| std::fs::metadata(&p).and_then(|m| m.modified()).ok().map(|t| (t, p)))
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

pub fn saves() -> Vec<(PathBuf, Result<sim::save::Header, String>)> {
    let Ok(dir) = std::fs::read_dir(save_dir()) else { return Vec::new() };
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = dir
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "sav"))
        .filter_map(|p| std::fs::metadata(&p).and_then(|m| m.modified()).ok().map(|t| (t, p)))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, p)| {
        let h = sim::save::peek(&p);
        (p, h)
    }).collect()
}

pub fn map_name(m: &MapChoice) -> String {
    m.0.clone()
}

pub fn map_from(name: &str) -> MapChoice {
    MapChoice(name.to_string())
}

#[derive(Resource, Default)]
pub struct SaveRequest(pub bool);

#[derive(Resource, Default)]
struct SaveJob {
    running: Option<Mutex<Receiver<Result<(PathBuf, sim::save::Header), String>>>>,
    played: f32,
    year: Option<u32>,
}

pub struct SaveGamePlugin;

impl Plugin for SaveGamePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SaveRequest>()
            .init_resource::<SaveJob>()
            .add_systems(Update, (save_keys, autosave, start_saves, finish_saves).chain())
            .add_systems(Last, save_on_exit);
    }
}

fn playing(sim: &Sim, menu: &crate::menu::Menu) -> bool {
    menu.in_game() && !sim.0.colony.is_collapsed()
}

fn save_keys(keys: Res<ButtonInput<KeyCode>>, mut req: ResMut<SaveRequest>) {
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if ctrl && keys.just_pressed(KeyCode::KeyS) {
        req.0 = true;
    }
}

fn autosave(time: Res<Time<Real>>, clock: Res<SimClock>, sim: Res<Sim>, current: Res<CurrentMap>, mut job: ResMut<SaveJob>, menu: Res<crate::menu::Menu>) {
    if clock.paused || !playing(&sim, &menu) {
        return;
    }
    job.played += time.delta_secs();
    let year = sim::calendar::Date::at(sim.0.time_days).year;
    let last = *job.year.get_or_insert(year);
    if year != last && job.played >= AUTOSAVE_SECONDS && job.running.is_none() {
        job.played = 0.0;
        job.year = Some(year);
        begin(&mut job, &sim, &current.0, auto_path());
    }
}

fn start_saves(mut req: ResMut<SaveRequest>, mut job: ResMut<SaveJob>, sim: Res<Sim>, current: Res<CurrentMap>, mut notices: ResMut<crate::hud::Notices>, time: Res<Time>, mut menu: ResMut<crate::menu::Menu>) {
    if !std::mem::take(&mut req.0) {
        return;
    }
    if !playing(&sim, &menu) {
        notices.push(vec![(Icon::Cross, BAD)], "Nothing to save yet", time.elapsed_secs());
        if menu.saved.is_some() {
            menu.saved = Some(crate::menu::SaveNote::Failed("Nothing to save yet".into()));
        }
        return;
    }
    if job.running.is_some() {
        return;
    }
    begin(&mut job, &sim, &current.0, quick_path());
}

fn begin(job: &mut SaveJob, sim: &Sim, map: &MapChoice, path: PathBuf) {
    let world = sim.0.clone();
    let name = map_name(map);
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let _ = send.send(sim::save::save(&world, &name, &path).map(|h| (path, h)));
    });
    job.running = Some(Mutex::new(receive));
}

fn finish_saves(mut job: ResMut<SaveJob>, mut notices: ResMut<crate::hud::Notices>, time: Res<Time>, mut menu: Option<ResMut<crate::menu::Menu>>) {
    let Some(rx) = &job.running else { return };
    let result = match rx.lock().unwrap().try_recv() {
        Ok(r) => r,
        Err(std::sync::mpsc::TryRecvError::Empty) => return,
        Err(_) => Err("the save was interrupted".into()),
    };
    job.running = None;
    match result {
        Ok((path, _)) => {
            if path == quick_path() {
                notices.push(vec![(Icon::Check, GOOD)], "Saved", time.elapsed_secs());
                if let Some(m) = menu.as_mut().filter(|m| m.saved.is_some()) {
                    m.saved = Some(crate::menu::SaveNote::Saved);
                }
            }
        }
        Err(e) => {
            notices.push(vec![(Icon::Cross, BAD)], format!("Not saved: {e}"), time.elapsed_secs());
            if let Some(m) = menu.as_mut().filter(|m| m.saved.is_some()) {
                m.saved = Some(crate::menu::SaveNote::Failed(format!("Not saved: {e}")));
            }
        }
    }
}

fn save_on_exit(mut exits: MessageReader<AppExit>, sim: Res<Sim>, current: Res<CurrentMap>, menu: Res<crate::menu::Menu>, mut job: ResMut<SaveJob>) {
    if exits.read().next().is_none() {
        return;
    }
    if let Some(rx) = job.running.take() {
        if let Ok(Err(e)) = rx.into_inner().unwrap().recv() { error!("Not saved: {e}"); }
    }
    if playing(&sim, &menu) {
        if let Err(e) = sim::save::save(&sim.0, &map_name(&current.0), &auto_path()) { error!("Not saved on exit: {e}"); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quitting_title_preserves_autosave_and_quitting_play_saves_the_colony() {
        struct WorkingDirectory(PathBuf);
        impl Drop for WorkingDirectory {
            fn drop(&mut self) { std::env::set_current_dir(&self.0).unwrap(); }
        }
        let original = WorkingDirectory(std::env::current_dir().unwrap());
        let root = std::env::temp_dir().join(format!("beaver-save-exit-{}", std::process::id()));
        std::fs::create_dir_all(root.join(SAVE_DIR)).unwrap();
        std::env::set_current_dir(&root).unwrap();
        let sentinel = b"existing player autosave";
        std::fs::write(auto_path(), sentinel).unwrap();
        let current = CurrentMap(MapChoice::first());
        let mut setup = App::new();
        setup.insert_resource(current.clone()).insert_resource(crate::cli::Cli::parse(Vec::<String>::new()).unwrap())
            .add_plugins(crate::menu::MenuPlugin);
        let menu = setup.world_mut().remove_resource::<crate::menu::Menu>().unwrap();
        let (_, state) = sim::save::decode(include_bytes!("../../sim/tests/fixtures/format-28.sav")).unwrap();
        let mut app = App::new();
        app.add_message::<AppExit>().insert_resource(Sim(state)).insert_resource(current).insert_resource(menu)
            .init_resource::<SaveJob>().add_systems(Update, save_on_exit);
        app.world_mut().write_message(AppExit::Success);
        app.update();
        assert_eq!(std::fs::read(auto_path()).unwrap(), sentinel);
        app.world_mut().resource_mut::<crate::menu::Menu>().screen = None;
        app.world_mut().write_message(AppExit::Success);
        app.update();
        let (header, restored) = sim::save::load(&auto_path()).unwrap();
        assert_eq!(header.format, sim::save::FORMAT);
        assert_eq!(restored.colony.population(), app.world().resource::<Sim>().0.colony.population());
        std::fs::remove_file(auto_path()).unwrap();
        drop(app);
        drop(original);
        std::fs::remove_dir(root.join(SAVE_DIR)).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
