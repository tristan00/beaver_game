use crate::state::Sim;
use bevy::prelude::*;

pub const FIXED_DT_DAYS: f32 = sim::STEP_DAYS;
pub const BASE_DAYS_PER_SECOND: f32 = 1.0 / 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    X1,
    X2,
    X3,
    X4,
}

impl Speed {
    pub fn multiplier(self) -> f32 {
        match self {
            Speed::X1 => 1.0,
            Speed::X2 => 4.0,
            Speed::X3 => 20.0,
            Speed::X4 => 30.0,
        }
    }

    pub fn smoothing(self) -> f32 {
        match self {
            Speed::X1 => 1.0,
            Speed::X2 => 0.2,
            Speed::X3 | Speed::X4 => 0.0,
        }
    }
}

pub fn ease_k(dt: f32, rate: f32, smoothing: f32) -> f32 {
    if smoothing <= 0.0 { 1.0 } else { 1.0 - (-dt * rate / smoothing).exp() }
}

#[derive(Resource, Debug)]
pub struct SimClock {
    pub paused: bool,
    pub speed: Speed,
    acc_days: f64,
    last_latest: Option<f64>,
    presentation_days: Option<f64>,
}

impl Default for SimClock {
    fn default() -> Self {
        SimClock { paused: false, speed: Speed::X1, acc_days: 0.0, last_latest: None, presentation_days: None }
    }
}

static DEV_SPEED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);
const DEV_SPEED_FILE: &str = "dev_speed.txt";

fn dev_speed_path() -> std::path::PathBuf {
    crate::savegame::save_dir().join(DEV_SPEED_FILE)
}

pub fn dev_speed() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    match DEV_SPEED.load(Relaxed) {
        2 => {
            let on = std::fs::read_to_string(dev_speed_path()).is_ok_and(|t| t.trim() == "on");
            DEV_SPEED.store(on as u8, Relaxed);
            on
        }
        v => v == 1,
    }
}

pub fn set_dev_speed(on: bool) {
    DEV_SPEED.store(on as u8, std::sync::atomic::Ordering::Relaxed);
    let _ = std::fs::create_dir_all(crate::savegame::save_dir());
    let _ = std::fs::write(dev_speed_path(), if on { "on
" } else { "off
" });
}

impl Speed {
    pub fn allowed(self) -> bool {
        self != Speed::X4 || dev_speed()
    }
}

impl SimClock {
    pub fn pick_speed(&mut self, s: Speed) {
        if s.allowed() {
            self.set_speed(s);
        }
    }
    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        self.acc_days = 0.0;
    }
    pub fn set_speed(&mut self, s: Speed) {
        if self.speed != s || self.paused {
            self.acc_days = 0.0;
        }
        self.speed = s;
        self.paused = false;
    }
    pub fn pending_days(&self) -> f32 {
        self.acc_days.clamp(0.0, FIXED_DT_DAYS as f64) as f32
    }
    pub fn render_days(&self, latest: f64) -> f64 {
        self.presentation_days.unwrap_or(latest + self.pending_days() as f64 - FIXED_DT_DAYS as f64)
    }
    fn advance_presentation(&mut self, real_dt: f64, latest: f64) {
        let shown = self.presentation_days.get_or_insert(latest);
        if self.last_latest != Some(latest) {
            self.last_latest = Some(latest);
            self.acc_days = 0.0;
        }
        if !self.paused && real_dt.is_finite() && real_dt > 0.0 {
            let dt = real_dt.min(0.25);
            let rate = BASE_DAYS_PER_SECOND as f64 * self.speed.multiplier() as f64;
            self.acc_days = (self.acc_days + dt * rate).min(FIXED_DT_DAYS as f64);
            let lag = (FIXED_DT_DAYS as f64 + rate * 0.075).min(latest);
            let error = latest - *shown - lag;
            let step = if error >= 0.0 {
                dt * rate + error * (dt * 4.0).min(1.0)
            } else {
                dt * rate * (1.0 + (error / lag.max(1e-9)).max(-0.25))
            };
            *shown = (*shown + step).min(latest);
        }
    }
}

pub struct SimDriverPlugin;

impl Plugin for SimDriverPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SimClock>().init_resource::<SimulationThread>()
            .add_systems(First, receive_sim)
            .add_systems(Update, (time_keys, step_sim).chain())
            .add_systems(Last, send_commands);
    }
}

fn time_keys(
    keys: Res<ButtonInput<KeyCode>>,
    menu: Option<Res<crate::hud::MenuOpen>>,
    mut clock: ResMut<SimClock>,
) {
    if menu.is_some_and(|m| m.0) {
        return;
    }
    if keys.just_pressed(KeyCode::Space) {
        clock.toggle_pause();
    }
    for (k, s) in [
        (KeyCode::Digit1, Speed::X1),
        (KeyCode::Digit2, Speed::X2),
        (KeyCode::Digit3, Speed::X3),
        (KeyCode::Digit4, Speed::X4),
    ] {
        if keys.just_pressed(k) {
            clock.pick_speed(s);
        }
    }
    if !clock.speed.allowed() {
        clock.set_speed(Speed::X3);
    }
}

#[derive(Resource, Default)]
pub(crate) struct SimulationThread {
    sim_thread: Option<sim::runtime::SimThread>,
    instance: u64,
    next_sequence: u64,
    pending: Vec<(u64, sim::Command)>,
    clock: Option<(bool, Speed)>,
    fog_disabled: Option<bool>,
}

fn receive_sim(mut sim_thread: ResMut<SimulationThread>, mut sim: ResMut<Sim>, mut notices: ResMut<crate::hud::Notices>, time: Res<Time>) {
    if sim_thread.instance != sim.0.instance { return; }
    let Some(snapshot) = sim_thread.sim_thread.as_ref().and_then(|w| w.poll()) else { return; };
    sim_thread.pending.retain(|(sequence, _)| *sequence > snapshot.acknowledged);
    if let Some(error) = snapshot.diagnostic_error {
        error!("{error}");
        notices.push(vec![(crate::icons::Icon::Cross, crate::hud::BAD)], error, time.elapsed_secs());
    }
    for result in snapshot.results {
        if let Err(error) = result.result {
            error!("command {} failed on simulation owner: {}", result.sequence, error);
        }
    }
    let events = std::mem::take(&mut sim.0.colony.events);
    let old = std::mem::replace(&mut sim.0, snapshot.state);
    if let Some(owner) = &sim_thread.sim_thread { owner.recycle(old); }
    for event in events.into_iter().rev() { sim.0.colony.events.push_front(event); }
    sim.0.fog.set_disabled(crate::fog_render::fog_removed());
    if !sim_thread.pending.is_empty() {
        sim.0.guess_ahead();
    }
    for (_, command) in &sim_thread.pending {
        let events = sim.0.colony.events.clone();
        let _ = sim.0.apply(command.clone());
        sim.0.colony.events = events;
    }
    sim.0.client_commands = Some(Vec::new());
}

fn send_commands(mut sim_thread: ResMut<SimulationThread>, mut sim: ResMut<Sim>, mut clock: ResMut<SimClock>) {
    if sim_thread.instance != sim.0.instance { return; }
    if sim.0.client_commands.as_ref().is_none_or(|c| c.is_empty()) { return; }
    let commands = sim.0.client_commands.as_mut().map(std::mem::take).unwrap_or_default();
    for command in commands {
        sim_thread.next_sequence += 1;
        let sequence = sim_thread.next_sequence;
        if let Some(owner) = &sim_thread.sim_thread {
            if let Err(error) = owner.command(sequence, command.clone()) { error!("{error}"); clock.paused = true; }
        }
        sim_thread.pending.push((sequence, command));
    }
}

pub(crate) fn step_sim(cli: Res<crate::cli::Cli>, time: Res<Time<Real>>, mut clock: ResMut<SimClock>, mut sim: ResMut<Sim>, mut sim_thread: ResMut<SimulationThread>, mut notices: ResMut<crate::hud::Notices>) {
    let finished = if cli.showcase.is_some() { crate::recording::end_reason(&sim.0).is_some() } else { sim.0.colony.is_collapsed() };
    if finished {
        clock.paused = true;
    }
    let no_fog = crate::fog_render::fog_removed();
    if sim.0.fog.disabled != no_fog {
        sim.0.fog.set_disabled(no_fog);
    }
    if sim_thread.instance != sim.0.instance || sim_thread.sim_thread.is_none() {
        let saves = crate::savegame::save_dir();
        let logs = saves.parent().unwrap_or(std::path::Path::new(".")).join("logs");
        let owner = if cli.showcase.is_some() {
            sim::runtime::SimThread::spawn(sim.0.clone())
        } else {
            sim::runtime::SimThread::spawn_logged(sim.0.clone(), &logs).unwrap_or_else(|error| {
                let message = format!("Diagnostic logging unavailable: {error}");
                error!("{message}");
                notices.push(vec![(crate::icons::Icon::Cross, crate::hud::BAD)], message, time.elapsed_secs());
                sim::runtime::SimThread::spawn(sim.0.clone())
            })
        };
        sim_thread.sim_thread = Some(owner);
        sim_thread.instance = sim.0.instance;
        sim_thread.next_sequence = 0;
        sim_thread.pending.clear();
        sim_thread.clock = None;
        sim_thread.fog_disabled = Some(no_fog);
        clock.presentation_days = Some(sim.0.time_days);
        clock.last_latest = Some(sim.0.time_days);
        clock.acc_days = 0.0;
        sim.0.client_commands = Some(Vec::new());
    }
    if sim_thread.fog_disabled != Some(no_fog) {
        if let Err(error) = sim_thread.sim_thread.as_ref().unwrap().fog(no_fog) { error!("{error}"); clock.paused = true; }
        sim_thread.fog_disabled = Some(no_fog);
    }
    let setting = (clock.paused, clock.speed);
    if sim_thread.clock != Some(setting) {
        let rate = BASE_DAYS_PER_SECOND as f64 * clock.speed.multiplier() as f64;
        if let Err(error) = sim_thread.sim_thread.as_ref().unwrap().clock(clock.paused, rate) { error!("{error}"); clock.paused = true; }
        sim_thread.clock = Some(setting);
    }
    clock.advance_presentation(time.delta_secs_f64(), sim.0.time_days);
}
