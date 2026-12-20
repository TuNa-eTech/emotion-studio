//! The computer's speaker, for the preview's sound.

use std::sync::Arc;
use std::time::Duration;

use emotion_render::{RATE, Speaker};
use rune::{AudioOutput, AudioOutputSpec, AudioOutputState, SampleFormat};

/// Sound given ahead of time. An edit is heard this much later.
const AHEAD: Duration = Duration::from_millis(200);

struct Output(AudioOutput);

/// Opens the speaker, or nothing on a computer without one.
pub fn open() -> Option<Arc<dyn Speaker>> {
    let spec = AudioOutputSpec::new(SampleFormat::F32, RATE, 2)
        .buffer_duration(AHEAD)
        .app_name("Emotion Studio")
        .stream_name("Xem trước");
    match AudioOutput::open(spec) {
        Ok(output) => Some(Arc::new(Output(output))),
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
        self.0.push_f32(&samples[..pairs * 2]).unwrap_or(0)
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
