use crate::playback::ffmpeg;
use crate::platform;
use rodio::{OutputStream, Sink, Source};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type SharedChild = Arc<Mutex<Option<Child>>>;

struct FfmpegAudioSource {
    reader: BufReader<std::process::ChildStdout>,
    buf: Vec<f32>,
    pos: usize,
    len: usize,
    carry: [u8; 4],
    carry_len: usize,
    child: SharedChild,
}

impl FfmpegAudioSource {
    fn new(video_path: &Path) -> Result<(Self, SharedChild), String> {
        let paths = ffmpeg::find_ffmpeg().ok_or_else(|| "FFmpeg not found".to_string())?;
        let mut cmd = Command::new(&paths.ffmpeg);
        cmd.args(["-v", "error", "-nostdin", "-stream_loop", "-1", "-i"])
            .arg(video_path)
            .args([
                "-vn",
                "-sn",
                "-dn",
                "-f",
                "f32le",
                "-ar",
                "48000",
                "-ac",
                "2",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        platform::configure_background_command(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn audio ffmpeg: {e}"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Failed to capture audio stdout".to_string())?;
        let child_arc = Arc::new(Mutex::new(Some(child)));
        let source = Self {
            reader: BufReader::with_capacity(64 * 1024, stdout),
            buf: vec![0.0; 2048],
            pos: 0,
            len: 0,
            carry: [0u8; 4],
            carry_len: 0,
            child: Arc::clone(&child_arc),
        };
        Ok((source, child_arc))
    }
}

impl Drop for FfmpegAudioSource {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut c) = guard.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}

impl Iterator for FfmpegAudioSource {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        while self.pos >= self.len {
            let mut raw = [0u8; 2048 * 4 + 4];
            if self.carry_len > 0 {
                raw[..self.carry_len].copy_from_slice(&self.carry[..self.carry_len]);
            }
            let n = self.reader.read(&mut raw[self.carry_len..2048 * 4]).ok()?;
            if n == 0 {
                return None;
            }
            let total = self.carry_len + n;
            let sample_count = total / 4;
            let rem = total % 4;
            if rem > 0 {
                self.carry[..rem].copy_from_slice(&raw[sample_count * 4..total]);
            }
            self.carry_len = rem;
            for i in 0..sample_count {
                let b = [raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2], raw[i * 4 + 3]];
                self.buf[i] = f32::from_le_bytes(b);
            }
            self.pos = 0;
            self.len = sample_count;
        }
        let sample = self.buf[self.pos];
        self.pos += 1;
        Some(sample)
    }
}

impl Source for FfmpegAudioSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> u16 {
        2
    }

    fn sample_rate(&self) -> u32 {
        48_000
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// Lightweight audio controller. Keeps **zero** audio devices or FFmpeg processes open
/// when muted (default) or paused.
pub struct VideoAudioController {
    video_path: Option<PathBuf>,
    has_audio: bool,
    muted: bool,
    paused: bool,
    volume: f32,
    active: Option<ActiveAudio>,
}

struct ActiveAudio {
    _stream: OutputStream,
    sink: Sink,
    child: Arc<Mutex<Option<Child>>>,
}

impl Drop for ActiveAudio {
    fn drop(&mut self) {
        self.sink.stop();
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut c) = guard.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}

impl VideoAudioController {
    pub fn new(muted: bool, volume: f32) -> Self {
        Self {
            video_path: None,
            has_audio: false,
            muted,
            paused: false,
            volume: volume.clamp(0.0, 1.0),
            active: None,
        }
    }

    pub fn set_media(&mut self, video_path: Option<PathBuf>, has_audio: bool) {
        if self.video_path == video_path && self.has_audio == has_audio {
            return;
        }
        self.active = None;
        self.video_path = video_path;
        self.has_audio = has_audio;
        self.reconcile();
    }

    pub fn set_muted(&mut self, muted: bool) {
        if self.muted == muted {
            return;
        }
        self.muted = muted;
        self.reconcile();
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.paused == paused {
            return;
        }
        self.paused = paused;
        self.reconcile();
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        if let Some(active) = &self.active {
            active.sink.set_volume(self.volume);
        }
    }

    fn reconcile(&mut self) {
        let should_play =
            !self.muted && !self.paused && self.has_audio && self.video_path.is_some();

        if !should_play {
            self.active = None;
            return;
        }

        if let Some(active) = &self.active {
            active.sink.set_volume(self.volume);
            return;
        }

        let Some(path) = &self.video_path else {
            return;
        };

        let Ok((stream, handle)) = OutputStream::try_default() else {
            log::warn!("No default audio output device available");
            return;
        };
        let Ok(sink) = Sink::try_new(&handle) else {
            return;
        };
        match FfmpegAudioSource::new(path) {
            Ok((source, child)) => {
                sink.set_volume(self.volume);
                sink.append(source);
                self.active = Some(ActiveAudio {
                    _stream: stream,
                    sink,
                    child,
                });
            }
            Err(e) => {
                log::warn!("Audio start failed: {e}");
            }
        }
    }
}
