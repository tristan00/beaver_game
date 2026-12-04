use std::{sync::{Arc, Mutex, mpsc, atomic::{AtomicBool, Ordering}}, thread, time::{Duration, Instant}};
use crate::{Command, SimError, SimState, STEP_DAYS};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CommandResult { pub sequence: u64, pub result: Result<(), SimError> }

enum Input {
    Command(u64, Command),
    Clock { paused: bool, days_per_second: f64 },
    Fog { disabled: bool },
    Stop,
}

const PUBLISH_EVERY: Duration = Duration::from_millis(33);
const COPY_SHARE: u32 = 4;

pub struct Snapshot {
    pub state: SimState,
    pub acknowledged: u64,
    pub results: Vec<CommandResult>,
    pub diagnostic_error: Option<String>,
}

pub struct SimThread {
    input: mpsc::Sender<Input>,
    spares: mpsc::Sender<SimState>,
    output: Mutex<mpsc::Receiver<Snapshot>>,
    slot_full: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl SimThread {
    pub fn spawn(state: SimState) -> Self { Self::spawn_with_log(state, None) }

    pub fn spawn_logged(state: SimState, directory: &std::path::Path) -> std::io::Result<Self> {
        let log = crate::diagnostics::DiagnosticLog::open(directory, &state)?;
        Ok(Self::spawn_with_log(state, Some(log)))
    }

    fn spawn_with_log(mut state: SimState, mut log: Option<crate::diagnostics::DiagnosticLog>) -> Self {
        state.client_commands = None;
        state.colony.events.clear();
        state.water.note_on_request();
        let (input, receive) = mpsc::channel();
        let (publish, output) = mpsc::sync_channel(1);
        let (spares, recycled) = mpsc::channel::<SimState>();
        let slot_full = Arc::new(AtomicBool::new(false));
        let worker_full = Arc::clone(&slot_full);
        let thread = thread::Builder::new().name("colony-simulation".into()).spawn(move || {
            let mut diagnostic_error = None;
            let mut paused = true;
            let mut rate = 0.0;
            let mut acc = 0.0;
            let mut acknowledged = 0;
            let mut results = Vec::new();
            let mut last = Instant::now();
            let mut published = last;
            let mut changed = false;
            let mut spare: Option<SimState> = None;
            let mut gap = PUBLISH_EVERY;
            loop {
                if state.colony.is_collapsed() { paused = true; }
                let idle = paused;
                let mut apply = |input| match input {
                    Input::Stop => false,
                    Input::Clock { paused: p, days_per_second } => {
                        if paused != p || rate != days_per_second {
                            acc = 0.0;
                            crate::diagnostics::write(&mut log, &mut diagnostic_error, |l| l.event(&state, "clock_changed", serde_json::json!({"paused": p, "days_per_second": days_per_second})));
                        }
                        paused = p; rate = days_per_second.max(0.0); true
                    }
                    Input::Fog { disabled } => {
                        state.fog.set_disabled(disabled);
                        changed = true; true
                    }
                    Input::Command(sequence, command) => {
                        let description = serde_json::to_value(&command).unwrap_or_default();
                        let result = state.apply(command);
                        crate::diagnostics::write(&mut log, &mut diagnostic_error, |l| {
                            l.event(&state, "command", serde_json::json!({"sequence": sequence, "command": description, "result": result}))?;
                            l.capture(&state)?;
                            l.flush()
                        });
                        acknowledged = sequence;
                        results.push(CommandResult { sequence, result });
                        changed = true; true
                    }
                };
                if idle {
                    match receive.recv_timeout(Duration::from_millis(10)) {
                        Ok(input) => if !apply(input) { break; },
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => (),
                    }
                }
                let mut stop = false;
                while let Ok(input) = receive.try_recv() { if !apply(input) { stop = true; break; } }
                if stop { break; }
                let now = Instant::now();
                let elapsed = (now - last).as_secs_f64().min(0.25);
                last = now;
                if !paused && !state.colony.is_collapsed() {
                    acc = (acc + elapsed * rate).min(STEP_DAYS as f64 * 64.0);
                    let mut ran = 0u32;
                    while acc >= STEP_DAYS as f64 && ran < 32 {
                        if let Err(error) = crate::step(&mut state, STEP_DAYS) {
                            results.push(CommandResult { sequence: acknowledged, result: Err(error.clone()) });
                            crate::diagnostics::write(&mut log, &mut diagnostic_error, |l| l.event(&state, "simulation_error", serde_json::json!({"error": format!("{error}")})));
                            paused = true;
                            break;
                        }
                        crate::diagnostics::write(&mut log, &mut diagnostic_error, |l| l.capture(&state));
                        acc -= STEP_DAYS as f64;
                        changed = true;
                        ran += 1;
                        if published.elapsed() >= gap && !worker_full.load(Ordering::Acquire) {
                            break;
                        }
                    }
                    if ran == 0 && !paused {
                        thread::sleep(Duration::from_millis(1));
                    }
                }
                crate::diagnostics::write(&mut log, &mut diagnostic_error, |l| l.flush_due());
                changed |= diagnostic_error.is_some();
                if changed && published.elapsed() >= gap && !worker_full.load(Ordering::Acquire) {
                    while let Ok(old) = recycled.try_recv() { spare = Some(old); }
                    state.water.note_changes();
                    let copying = Instant::now();
                    let copy = {
                        match spare.take() {
                            Some(mut old) => { old.clone_from(&state); old }
                            None => state.clone()
                        }
                    };
                    gap = PUBLISH_EVERY.max(copying.elapsed() * COPY_SHARE);
                    let snapshot = Snapshot { state: copy, acknowledged, results: results.clone(), diagnostic_error: diagnostic_error.clone() };
                    worker_full.store(true, Ordering::Release);
                    match publish.try_send(snapshot) {
                        Ok(()) => {
                            state.colony.events.clear(); results.clear(); diagnostic_error = None; changed = false;
                            published = Instant::now();
                        }
                        Err(mpsc::TrySendError::Full(snapshot)) => { spare = Some(snapshot.state); published = Instant::now(); }
                        Err(mpsc::TrySendError::Disconnected(_)) => break,
                    }
                }
            }
            crate::diagnostics::write(&mut log, &mut diagnostic_error, |l| l.finish(&state));
            if let Some(error) = diagnostic_error { eprintln!("{error}"); }
        }).expect("start simulation sim_thread");
        Self { input, spares, output: Mutex::new(output), slot_full, thread: Some(thread) }
    }
    pub fn command(&self, sequence: u64, command: Command) -> Result<(), String> {
        self.input.send(Input::Command(sequence, command)).map_err(|_| "simulation sim_thread stopped".into())
    }
    pub fn clock(&self, paused: bool, days_per_second: f64) -> Result<(), String> {
        self.input.send(Input::Clock { paused, days_per_second }).map_err(|_| "simulation sim_thread stopped".into())
    }
    pub fn fog(&self, disabled: bool) -> Result<(), String> {
        self.input.send(Input::Fog { disabled }).map_err(|_| "simulation sim_thread stopped".into())
    }
    pub fn poll(&self) -> Option<Snapshot> {
        let snap = self.output.lock().unwrap().try_recv().ok();
        if snap.is_some() {
            self.slot_full.store(false, Ordering::Release);
        }
        snap
    }
    pub fn recycle(&self, old: SimState) { let _ = self.spares.send(old); }
}

impl Drop for SimThread {
    fn drop(&mut self) {
        let _ = self.input.send(Input::Stop);
        if let Some(thread) = self.thread.take() { let _ = thread.join(); }
    }
}
