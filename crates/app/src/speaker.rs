//! The computer's speaker, for the preview's sound.

use std::sync::Arc;
use std::time::Duration;

use emotion_render::{RATE, Speaker};
use rune::{AudioOutput, AudioOutputSpec, AudioOutputState, SampleFormat};

/// Sound given ahead of time. An edit is heard this much later.
const AHEAD: Duration = Duration::from_millis(200);

#[derive(Clone)]
pub struct Monitor(Arc<std::sync::atomic::AtomicU32>);
impl Default for Monitor {
    fn default() -> Self {
        Self(Arc::new(std::sync::atomic::AtomicU32::new(100)))
    }
}
impl Monitor {
    pub fn level(&self) -> u32 {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn set(&self, n: u32) {
        self.0
            .store(n.min(100), std::sync::atomic::Ordering::Relaxed);
    }
}
struct Output(AudioOutput, Monitor);

/// Opens the speaker, or nothing on a computer without one.
pub fn open() -> Option<Arc<dyn Speaker>> {
    monitored(Monitor::default())
}
pub fn monitored(monitor: Monitor) -> Option<Arc<dyn Speaker>> {
    let spec = AudioOutputSpec::new(SampleFormat::F32, RATE, 2)
        .buffer_duration(AHEAD)
        .app_name("Emotion Studio")
        .stream_name("Preview");
    match AudioOutput::open(spec) {
        Ok(output) => Some(Arc::new(Output(output, monitor))),
        Err(error) => {
            tracing::warn!(%error, "no sound");
            None
        }
    }
}

impl Speaker for Output {
    fn push(&self, samples: &[f32]) -> usize {
        let pairs = self.0.free_frames().min(samples.len() / 2);
        // A full or lost output takes nothing; whether it is lost is asked separately.
        let gain = self.1.level();
        if gain == 100 {
            return self.0.push_f32(&samples[..pairs * 2]).unwrap_or(0);
        }
        let mut buf = [0f32; 4096];
        let count = (pairs * 2).min(buf.len());
        for (dst, src) in buf.iter_mut().zip(&samples[..count]) {
            *dst = *src * gain as f32 / 100.;
        }
        self.0.push_f32(&buf[..count]).unwrap_or(0)
    }

    fn play(&self) {
        self.0.play();
    }

    fn stop(&self) {
        self.0.pause();
        self.0.flush();
    }

    fn heard(&self) -> u64 {
        self.0.heard_frames()
    }

    fn is_lost(&self) -> bool {
        matches!(self.0.state(), AudioOutputState::DeviceLost(_))
    }
}
