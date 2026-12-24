use crate::state::Sim;
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
};
use std::{
    io::Write,
    path::PathBuf,
    process::{Child, Command, Stdio},
};

const FPS: u32 = 15;

pub fn end_reason(s: &sim::SimState) -> Option<&'static str> {
    if s.colony.is_collapsed() {
        Some("game_over")
    } else if s.time_days >= 5. * sim::calendar::YEAR_DAYS {
        Some("five_years")
    } else {
        None
    }
}

#[derive(Resource)]
pub(crate) struct Movie {
    path: PathBuf,
    encoder: Option<Encoder>,
    start: Option<f64>,
    frames: u64,
    pending: bool,
}

pub fn started(movie: Res<Movie>) -> bool {
    movie.frames > 0
}

pub fn install(app: &mut App, path: PathBuf) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    app.insert_resource(Movie { path, encoder: None, start: None, frames: 0, pending: false }).add_systems(Last, capture);
}

fn encode(path: &PathBuf, format: bevy::render::render_resource::TextureFormat) -> Child {
    use bevy::render::render_resource::TextureFormat::*;
    let pixels = match format {
        Bgra8UnormSrgb | Bgra8Unorm => "bgra",
        Rgba8UnormSrgb | Rgba8Unorm => "rgba",
        _ => panic!("Unsupported window format {format:?}"),
    };
    let mut ffmpeg = Command::new(std::env::var_os("FFMPEG").unwrap_or_else(|| "ffmpeg".into()));
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut ffmpeg, 0x08000000);
    ffmpeg.args([
        "-nostdin", "-n", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", pixels,
        "-s", "1280x720", "-r", &FPS.to_string(), "-i", "pipe:0", "-an", "-c:v", "libx264",
        "-preset", "veryfast", "-crf", "22", "-maxrate", "4M", "-bufsize", "8M",
        "-pix_fmt", "yuv420p", "-fs", "4000000000",
    ]).arg(path).stdin(Stdio::piped()).spawn().expect("FFmpeg with libx264 required")
}

struct Encoder {
    queue: std::sync::mpsc::SyncSender<(u64, Vec<u8>)>,
    worker: std::thread::JoinHandle<bool>,
}

impl Encoder {
    fn start(mut child: Child) -> Self {
        let (queue, frames) = std::sync::mpsc::sync_channel::<(u64, Vec<u8>)>(2);
        let worker = std::thread::spawn(move || {
            let mut written = 0;
            for (target, bytes) in frames {
                while written < target {
                    if child.stdin.as_mut().unwrap().write_all(&bytes).is_err() {
                        let _ = child.wait();
                        return false;
                    }
                    written += 1;
                }
            }
            child.wait().is_ok_and(|s| s.success())
        });
        Self { queue, worker }
    }

    fn finish(self) -> bool {
        drop(self.queue);
        self.worker.join().unwrap_or(false)
    }
}

fn capture(mut commands: Commands, mut movie: ResMut<Movie>, time: Res<Time<Real>>, sim: Res<Sim>) {
    let now = time.elapsed_secs_f64();
    let days = sim.0.time_days;
    if movie.pending || now < 2. {
        return;
    }
    let elapsed = now - *movie.start.get_or_insert(now);
    let target = (elapsed * FPS as f64) as u64 + 1;
    if target <= movie.frames {
        return;
    }
    movie.pending = true;
    let end = end_reason(&sim.0);
    commands.spawn(Screenshot::primary_window()).observe(move |event: On<ScreenshotCaptured>, mut movie: ResMut<Movie>, mut exit: MessageWriter<AppExit>| {
        movie.pending = false;
        let movie = &mut *movie;
        let encoder = movie.encoder.get_or_insert_with(|| Encoder::start(encode(&movie.path, event.image.texture_descriptor.format)));
        let bytes = event.image.data.as_deref().unwrap_or_default();
        let mut reason = end;
        if bytes.len() != 1280*720*4 {
            reason = Some("encoder_error");
        } else {
            use std::sync::mpsc::TrySendError;
            match encoder.queue.try_send((target, bytes.to_vec())) {
                Ok(()) => movie.frames = target,
                Err(TrySendError::Full(_)) => return,
                Err(TrySendError::Disconnected(_)) => reason = Some("encoder_error"),
            }
        }
        if let Some(reason) = reason {
            movie.pending = true;
            let ok = movie.encoder.take().unwrap().finish() && reason != "encoder_error";
            let year = sim::calendar::Date::at(days).year;
            let reason = if ok { reason } else { "encoder_error" };
            let json = format!(r#"{{"elapsed_seconds":{elapsed:.3},"elapsed_days":{days:.4},"year":{year},"end_reason":"{reason}","frames":{}}}"#, movie.frames);
            let saved = std::fs::write(movie.path.with_extension("json"), json);
            exit.write(if ok && saved.is_ok() { AppExit::Success } else { AppExit::error() });
        }
    });
}
