use bevy::{
    app::AppExit,
    prelude::*,
    render::{render_resource::TextureFormat, view::screenshot::{Screenshot, ScreenshotCaptured}},
};
use std::{
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, AtomicU32, Ordering}, mpsc, Arc},
    thread::JoinHandle,
    time::Duration,
};

const FPS: u32 = 30;
const BACKLOG: usize = 8;
const AUDIO_BACKLOG: usize = 256;
const AUDIO_CHANNELS: u32 = 2;
const AUDIO_BITRATE: u32 = 192_000;
const BADGE_SECONDS: f32 = 0.5;
const START_DELAY: f32 = 0.6;

pub struct RecordingPlugin;
impl Plugin for RecordingPlugin {
    fn build(&self, app: &mut App) {
        let cli = app.world().resource::<crate::cli::Cli>();
        if cli.is_scripted() {
            return;
        }
        app.init_resource::<Recorder>().add_systems(Update, (toggle, capture, finish).chain()).add_systems(Last, stop_on_exit);
    }
}

struct Frame {
    at: f64,
    image: Image,
}

struct Clip {
    frames: u32,
    seconds: f64,
}

struct Live {
    tx: mpsc::SyncSender<Frame>,
    audio: Option<(crate::audio::AudioTap, Option<mpsc::SyncSender<Vec<i16>>>)>,
    stop: Arc<AtomicBool>,
    dropped: Arc<AtomicU32>,
    worker: JoinHandle<Result<Clip, String>>,
    path: PathBuf,
    started: f32,
    next: f32,
}

struct Finishing {
    stop: Arc<AtomicBool>,
    dropped: Arc<AtomicU32>,
    worker: JoinHandle<Result<Clip, String>>,
    path: PathBuf,
}

#[derive(Resource, Default)]
struct Recorder {
    live: Option<Live>,
    finishing: Vec<Finishing>,
    badge: Option<(Entity, f32)>,
}

impl Recorder {
    fn stop(&mut self) {
        if let Some(live) = self.live.take() {
            if let Some((tap, _)) = live.audio {
                tap.set(None);
            }
            live.stop.store(true, Ordering::Release);
            sim::trace::event(format!("RECORD_STOP {}", live.path.display()));
            self.finishing.push(Finishing { stop: live.stop, dropped: live.dropped, worker: live.worker, path: live.path });
        }
    }
    fn finish_all(&mut self) {
        self.stop();
        for f in self.finishing.drain(..) {
            f.stop.store(true, Ordering::Release);
            match f.worker.join() {
                Ok(Ok(clip)) => info!("video saved to {} ({} frames, {:.1} s)", f.path.display(), clip.frames, clip.seconds),
                Ok(Err(e)) => error!("video {} was not saved: {e}", f.path.display()),
                Err(_) => error!("video {} was not saved: the encoder crashed", f.path.display()),
            }
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.finish_all();
    }
}

fn badge(commands: &mut Commands, rec: &mut Recorder, color: Color, now: f32) {
    if let Some((e, _)) = rec.badge.take() {
        commands.entity(e).despawn();
    }
    let e = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(14.0),
                right: Val::Px(14.0),
                width: Val::Px(16.0),
                height: Val::Px(16.0),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(color),
            GlobalZIndex(i32::MAX),
        ))
        .id();
    rec.badge = Some((e, now + BADGE_SECONDS));
}

fn toggle(mut commands: Commands, keys: Res<ButtonInput<KeyCode>>, time: Res<Time<Real>>, mut rec: ResMut<Recorder>, tap: Option<Res<crate::audio::AudioTap>>) {
    if !keys.just_pressed(KeyCode::F11) {
        return;
    }
    let now = time.elapsed_secs();
    if rec.live.is_some() {
        rec.stop();
        return;
    }
    let dir = crate::input_trace::captures();
    let path = dir.join(format!("clip-{}.mp4", crate::input_trace::stamp()));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        error!("video not started: {e}");
        badge(&mut commands, &mut rec, crate::hud::BAD, now);
        return;
    }
    let (tx, rx) = mpsc::sync_channel(BACKLOG);
    let (audio, audio_rx) = match tap {
        Some(tap) => {
            let (atx, arx) = mpsc::sync_channel(AUDIO_BACKLOG);
            (Some((tap.clone(), Some(atx))), Some((arx, crate::audio::SAMPLE_RATE)))
        }
        None => (None, None),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let worker = {
        let (stop, path) = (stop.clone(), path.clone());
        std::thread::Builder::new().name("video".into()).spawn(move || encode(rx, audio_rx, &stop, &path))
    };
    let worker = match worker {
        Ok(w) => w,
        Err(e) => {
            error!("video not started: {e}");
            badge(&mut commands, &mut rec, crate::hud::BAD, now);
            return;
        }
    };
    sim::trace::event(format!("RECORD_START {}", path.display()));
    info!("recording video to {}", path.display());
    let started = now + START_DELAY;
    rec.live = Some(Live { tx, audio, stop, dropped: Arc::default(), worker, path, started, next: started });
    badge(&mut commands, &mut rec, crate::hud::BAD, now);
}

fn capture(mut commands: Commands, time: Res<Time<Real>>, mut rec: ResMut<Recorder>, in_flight: Query<(), With<Screenshot>>) {
    let now = time.elapsed_secs();
    if rec.badge.is_some_and(|(_, until)| now >= until) {
        let (e, _) = rec.badge.take().unwrap();
        commands.entity(e).despawn();
    }
    let Some(live) = rec.live.as_mut() else { return };
    if now < live.next {
        return;
    }
    if let Some((tap, slot)) = &mut live.audio
        && let Some(atx) = slot.take()
    {
        tap.set(Some(atx));
    }
    let step = 1.0 / FPS as f32;
    live.next = if now - live.next > step { now + step } else { live.next + step };
    if in_flight.iter().count() >= 2 {
        live.dropped.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let at = f64::from(now - live.started);
    let (tx, dropped) = (live.tx.clone(), live.dropped.clone());
    commands.spawn(Screenshot::primary_window()).observe(move |shot: On<ScreenshotCaptured>| {
        if tx.try_send(Frame { at, image: shot.image.clone() }).is_err() {
            dropped.fetch_add(1, Ordering::Relaxed);
        }
    });
}

fn finish(mut commands: Commands, time: Res<Time<Real>>, mut rec: ResMut<Recorder>, mut hud: Option<ResMut<crate::hud::HudState>>) {
    let now = time.elapsed_secs();
    let mut i = 0;
    while i < rec.finishing.len() {
        if !rec.finishing[i].worker.is_finished() {
            i += 1;
            continue;
        }
        let f = rec.finishing.remove(i);
        let dropped = f.dropped.load(Ordering::Relaxed);
        let (color, msg) = match f.worker.join() {
            Ok(Ok(clip)) => {
                info!("video saved to {} ({} frames, {:.1} s, {dropped} frames skipped)", f.path.display(), clip.frames, clip.seconds);
                sim::trace::event(format!("RECORD_SAVED {} frames={} seconds={:.1} skipped={dropped}", f.path.display(), clip.frames, clip.seconds));
                (crate::hud::GOOD, crate::hud::Msg { icon: Some((crate::icons::Icon::Check, crate::hud::GOOD)), icon2: None, text: String::new() })
            }
            failed => {
                let why = match failed { Ok(Err(e)) => e, _ => "the encoder crashed".into() };
                error!("video {} was not saved: {why}", f.path.display());
                sim::trace::event(format!("RECORD_FAILED {} {why}", f.path.display()));
                (crate::hud::BAD, crate::hud::Msg { icon: Some((crate::icons::Icon::Cross, crate::hud::BAD)), icon2: None, text: format!("Video not saved: {why}") })
            }
        };
        badge(&mut commands, &mut rec, color, now);
        if let Some(hud) = hud.as_mut() {
            hud.msg = Some(msg);
        }
    }
}

fn stop_on_exit(mut exits: MessageReader<AppExit>, mut rec: ResMut<Recorder>) {
    if exits.read().next().is_some() {
        rec.finish_all();
    }
}

fn drain_audio(w: &mut mf::Writer, audio: Option<&(mpsc::Receiver<Vec<i16>>, u32)>, written: &mut u64) -> Result<(), String> {
    let Some((arx, rate)) = audio else { return Ok(()) };
    while let Ok(pcm) = arx.try_recv() {
        let frames = (pcm.len() / AUDIO_CHANNELS as usize) as u64;
        if frames == 0 {
            continue;
        }
        let t = (*written * 10_000_000 / u64::from(*rate)) as i64;
        let end = ((*written + frames) * 10_000_000 / u64::from(*rate)) as i64;
        w.write_audio(&pcm, t, (end - t).max(1))?;
        *written += frames;
    }
    Ok(())
}

fn encode(rx: mpsc::Receiver<Frame>, audio: Option<(mpsc::Receiver<Vec<i16>>, u32)>, stop: &AtomicBool, path: &Path) -> Result<Clip, String> {
    let mut writer: Option<mf::Writer> = None;
    let mut pixels = Vec::new();
    let (mut frames, mut last, mut audio_frames) = (0u32, -1i64, 0u64);
    let audio_rate = audio.as_ref().map(|a| a.1);
    loop {
        let frame = match rx.recv_timeout(Duration::from_millis(25)) {
            Ok(f) => f,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some(w) = writer.as_mut() {
                    drain_audio(w, audio.as_ref(), &mut audio_frames)?;
                }
                if stop.load(Ordering::Acquire) {
                    break;
                }
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let (w, h) = (frame.image.width(), frame.image.height());
        if !bgra(frame.image, &mut pixels) {
            continue;
        }
        let w_out = writer.get_or_insert_with_result(|| mf::Writer::create(path, w & !1, h & !1, FPS, audio_rate))?;
        if w_out.width() > w || w_out.height() > h {
            continue;
        }
        let t = ((frame.at * 1e7) as i64).max(last + 1);
        w_out.write(&pixels, w, t, 10_000_000 / i64::from(FPS))?;
        drain_audio(w_out, audio.as_ref(), &mut audio_frames)?;
        last = t;
        frames += 1;
    }
    let Some(mut w) = writer else { return Err("no frames were captured".into()) };
    drain_audio(&mut w, audio.as_ref(), &mut audio_frames)?;
    w.finish()?;
    Ok(Clip { frames, seconds: last.max(0) as f64 / 1e7 + 1.0 / f64::from(FPS) })
}

trait GetOrInsertResult<T> {
    fn get_or_insert_with_result<E>(&mut self, f: impl FnOnce() -> Result<T, E>) -> Result<&mut T, E>;
}
impl<T> GetOrInsertResult<T> for Option<T> {
    fn get_or_insert_with_result<E>(&mut self, f: impl FnOnce() -> Result<T, E>) -> Result<&mut T, E> {
        if self.is_none() {
            *self = Some(f()?);
        }
        Ok(self.as_mut().unwrap())
    }
}

fn bgra(image: Image, out: &mut Vec<u8>) -> bool {
    let format = image.texture_descriptor.format;
    let n = image.width() as usize * image.height() as usize * 4;
    match format {
        TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb | TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => {
            let Some(data) = image.data else { return false };
            if data.len() < n {
                return false;
            }
            *out = data;
            out.truncate(n);
            if matches!(format, TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb) {
                swap_red_blue(out);
            }
        }
        _ => {
            let Ok(img) = image.try_into_dynamic() else { return false };
            *out = img.to_rgba8().into_raw();
            swap_red_blue(out);
        }
    }
    true
}

fn swap_red_blue(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
}

#[cfg(windows)]
mod mf {
    use super::{AUDIO_BITRATE, AUDIO_CHANNELS};
    use std::path::Path;
    use windows::{
        core::{Result, HSTRING},
        Win32::{Media::MediaFoundation::*, System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED}},
    };

    pub struct Writer {
        sink: IMFSinkWriter,
        stream: u32,
        audio: Option<u32>,
        w: u32,
        h: u32,
    }

    fn pair(a: u32, b: u32) -> u64 {
        (u64::from(a) << 32) | u64::from(b)
    }

    impl Writer {
        pub fn create(path: &Path, w: u32, h: u32, fps: u32, audio_rate: Option<u32>) -> std::result::Result<Writer, String> {
            if w < 2 || h < 2 {
                return Err(format!("the window is too small to record ({w}x{h})"));
            }
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("Media Foundation is unavailable: {e}"))?;
            }
            let made = Self::open(path, w, h, fps, audio_rate, true).or_else(|_| Self::open(path, w, h, fps, audio_rate, false));
            made.map_err(|e| {
                unsafe {
                    let _ = MFShutdown();
                    CoUninitialize();
                }
                format!("the video encoder would not start: {e}")
            })
        }

        fn open(path: &Path, w: u32, h: u32, fps: u32, audio_rate: Option<u32>, hardware: bool) -> Result<Writer> {
            unsafe {
                let mut attrs = None;
                MFCreateAttributes(&mut attrs, 2)?;
                let attrs = attrs.expect("MFCreateAttributes returned no attributes");
                attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, u32::from(hardware))?;
                attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
                let sink = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None::<&IMFByteStream>, &attrs)?;

                let bitrate = (f64::from(w) * f64::from(h) * f64::from(fps) * 0.15).min(60e6) as u32;
                let out = MFCreateMediaType()?;
                out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
                out.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
                out.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                out.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
                out.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
                out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                let stream = sink.AddStream(&out)?;

                let input = MFCreateMediaType()?;
                input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
                input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                input.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
                input.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
                input.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                sink.SetInputMediaType(stream, &input, None::<&IMFAttributes>)?;

                let audio = if let Some(rate) = audio_rate {
                    let aout = MFCreateMediaType()?;
                    aout.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                    aout.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
                    aout.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                    aout.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
                    aout.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS)?;
                    aout.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AUDIO_BITRATE / 8)?;
                    aout.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
                    let astream = sink.AddStream(&aout)?;

                    let align = AUDIO_CHANNELS * 2;
                    let ain = MFCreateMediaType()?;
                    ain.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                    ain.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
                    ain.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                    ain.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
                    ain.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS)?;
                    ain.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, align)?;
                    ain.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * align)?;
                    ain.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
                    sink.SetInputMediaType(astream, &ain, None::<&IMFAttributes>)?;
                    Some(astream)
                } else {
                    None
                };

                sink.BeginWriting()?;
                Ok(Writer { sink, stream, audio, w, h })
            }
        }

        pub fn width(&self) -> u32 { self.w }
        pub fn height(&self) -> u32 { self.h }

        pub fn write(&mut self, bgra: &[u8], src_w: u32, time: i64, duration: i64) -> std::result::Result<(), String> {
            let (row, src_row, h) = (self.w as usize * 4, src_w as usize * 4, self.h as usize);
            self.write_sample(self.stream, row * h, time, duration, |dst| {
                for (y, out) in dst.chunks_exact_mut(row).enumerate() {
                    let src = (h - 1 - y) * src_row;
                    out.copy_from_slice(&bgra[src..src + row]);
                }
            })
            .map_err(|e| format!("a frame could not be encoded: {e}"))
        }

        pub fn write_audio(&mut self, pcm: &[i16], time: i64, duration: i64) -> std::result::Result<(), String> {
            let Some(stream) = self.audio else { return Ok(()) };
            let len = std::mem::size_of_val(pcm);
            self.write_sample(stream, len, time, duration, |dst| unsafe {
                std::ptr::copy_nonoverlapping(pcm.as_ptr().cast::<u8>(), dst.as_mut_ptr(), len);
            })
            .map_err(|e| format!("audio could not be encoded: {e}"))
        }

        fn write_sample(&mut self, stream: u32, len: usize, time: i64, duration: i64, fill: impl FnOnce(&mut [u8])) -> Result<()> {
            unsafe {
                let buf = MFCreateMemoryBuffer(len as u32)?;
                let mut p = std::ptr::null_mut();
                buf.Lock(&mut p, None, None)?;
                fill(std::slice::from_raw_parts_mut(p, len));
                buf.Unlock()?;
                buf.SetCurrentLength(len as u32)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buf)?;
                sample.SetSampleTime(time)?;
                sample.SetSampleDuration(duration)?;
                self.sink.WriteSample(stream, &sample)
            }
        }

        pub fn finish(self) -> std::result::Result<(), String> {
            let done = unsafe { self.sink.Finalize() };
            drop(self.sink);
            unsafe {
                let _ = MFShutdown();
                CoUninitialize();
            }
            done.map_err(|e| format!("the file could not be finished: {e}"))
        }
    }
}

#[cfg(not(windows))]
mod mf {
    use std::path::Path;

    pub struct Writer;
    impl Writer {
        pub fn create(_: &Path, _: u32, _: u32, _: u32, _: Option<u32>) -> Result<Writer, String> {
            Err("video recording needs Windows".into())
        }
        pub fn width(&self) -> u32 { 0 }
        pub fn height(&self) -> u32 { 0 }
        pub fn write(&mut self, _: &[u8], _: u32, _: i64, _: i64) -> Result<(), String> { Ok(()) }
        pub fn write_audio(&mut self, _: &[i16], _: i64, _: i64) -> Result<(), String> { Ok(()) }
        pub fn finish(self) -> Result<(), String> { Ok(()) }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn has_atom(bytes: &[u8], atom: &[u8; 4]) -> bool {
        bytes.windows(4).any(|w| w == atom)
    }

    fn test_frame(at: f64) -> Frame {
        Frame {
            at,
            image: Image::new(
                bevy::render::render_resource::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
                bevy::render::render_resource::TextureDimension::D2,
                vec![120u8; 64 * 64 * 4],
                TextureFormat::Bgra8UnormSrgb,
                bevy::asset::RenderAssetUsages::MAIN_WORLD,
            ),
        }
    }

    #[test]
    fn encodes_video_and_audio_tracks() {
        let dir = std::env::temp_dir().join("beaver_rec_test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("av.mp4");
        let _ = std::fs::remove_file(&path);
        let rate = crate::audio::SAMPLE_RATE;
        let (tx, rx) = mpsc::sync_channel(BACKLOG);
        let (atx, arx) = mpsc::sync_channel(AUDIO_BACKLOG);
        let stop = Arc::new(AtomicBool::new(false));
        let tap = crate::audio::AudioTap::default();
        tap.set(Some(atx));
        let (p, s) = (path.clone(), stop.clone());
        let worker = std::thread::spawn(move || encode(rx, Some((arx, rate)), &s, &p));
        let mut phase = 0.0f32;
        for f in 0..15u32 {
            tx.send(test_frame(f64::from(f) / f64::from(FPS))).unwrap();
            let mut chunk = vec![0.0f32; 2940];
            for sample in chunk.chunks_exact_mut(2) {
                let v = (phase * std::f32::consts::TAU * 440.0 / rate as f32).sin() * 0.4;
                sample[0] = v;
                sample[1] = v;
                phase += 1.0;
            }
            tap.push(&chunk);
        }
        tap.set(None);
        stop.store(true, Ordering::Release);
        drop(tx);
        let clip = worker.join().unwrap().unwrap();
        assert_eq!(clip.frames, 15);
        let bytes = std::fs::read(&path).unwrap();
        assert!(has_atom(&bytes, b"vide") && has_atom(&bytes, b"avc1"));
        assert!(has_atom(&bytes, b"soun") && has_atom(&bytes, b"mp4a"));
        assert!(bytes.len() > 8000);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn finalizes_when_no_audio_arrives() {
        let dir = std::env::temp_dir().join("beaver_rec_test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("silent.mp4");
        let _ = std::fs::remove_file(&path);
        let (tx, rx) = mpsc::sync_channel(BACKLOG);
        let (_atx, arx) = mpsc::sync_channel(AUDIO_BACKLOG);
        let stop = Arc::new(AtomicBool::new(false));
        let (p, s) = (path.clone(), stop.clone());
        let worker = std::thread::spawn(move || encode(rx, Some((arx, crate::audio::SAMPLE_RATE)), &s, &p));
        for f in 0..5u32 {
            tx.send(test_frame(f64::from(f) / f64::from(FPS))).unwrap();
        }
        stop.store(true, Ordering::Release);
        drop(tx);
        assert_eq!(worker.join().unwrap().unwrap().frames, 5);
        let _ = std::fs::remove_file(&path);
    }
}
