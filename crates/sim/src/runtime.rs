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
}

pub struct SimThread {
    input: mpsc::Sender<Input>,
    spares: mpsc::Sender<SimState>,
    output: Mutex<mpsc::Receiver<Snapshot>>,
    slot_full: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl SimThread {
    pub fn spawn(mut state: SimState) -> Self {
        state.client_commands = None;
        state.colony.events.clear();
        state.water.note_on_request();
        let (input, receive) = mpsc::channel();
        let (publish, output) = mpsc::sync_channel(1);
        let (spares, recycled) = mpsc::channel::<SimState>();
        let slot_full = Arc::new(AtomicBool::new(false));
        let worker_full = Arc::clone(&slot_full);
        let thread = thread::Builder::new().name("colony-simulation".into()).spawn(move || {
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
                        if paused != p || rate != days_per_second { acc = 0.0; }
                        paused = p; rate = days_per_second.max(0.0); true
                    }
                    Input::Fog { disabled } => {
                        state.fog.set_disabled(disabled);
                        changed = true; true
                    }
                    Input::Command(sequence, command) => {
                        let result = state.apply(command);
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
                            results.push(CommandResult { sequence: acknowledged, result: Err(error) });
                            paused = true;
                            break;
                        }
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
                    let snapshot = Snapshot { state: copy, acknowledged, results: results.clone() };
                    worker_full.store(true, Ordering::Release);
                    match publish.try_send(snapshot) {
                        Ok(()) => {
                            state.colony.events.clear(); results.clear(); changed = false;
                            published = Instant::now();
                        }
                        Err(mpsc::TrySendError::Full(snapshot)) => { spare = Some(snapshot.state); published = Instant::now(); }
                        Err(mpsc::TrySendError::Disconnected(_)) => break,
                    }
                }
            }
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
        self.thread.take();
    }
}
