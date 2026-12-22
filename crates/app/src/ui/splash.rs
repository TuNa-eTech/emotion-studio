//! One-shot launch animation. The editor keeps loading under the overlay.
use crate::studio::Studio;
use rune::{Color, El, Live, LottieAnimation, LottieControl, el, lottie};

const ANIMATION: &[u8] = include_bytes!("../../assets/brand/emotion-splash.lottie");

pub struct Splash {
    player: LottieControl,
    backdrop: Live<f32>,
    fade_from: f64,
}

impl Splash {
    pub fn load() -> Option<Self> {
        let animation = LottieAnimation::from_bytes(ANIMATION)
            .map_err(|error| tracing::warn!(%error, "Skipping the launch animation"))
            .ok()?;
        let fade_from = animation.marker("exit")?.frame;
        let fps = animation.frame_rate();
        let player = LottieControl::new(animation);
        player.set_fps(fps as f32);
        Some(Self {
            player,
            backdrop: Live::new(1.),
            fade_from,
        })
    }

    /// Only wake for the next Lottie sample. Neither live element needs a view rebuild.
    pub fn advance(&self, now: f64) -> Option<f64> {
        let step = self.player.step(now, false, true);
        if step.frame >= self.fade_from {
            let end = self.player.animation().out_frame();
            let t = ((end - step.frame) / (end - self.fade_from)).clamp(0., 1.) as f32;
            self.backdrop.set(t * t * (3. - 2. * t));
        }
        step.next_wake_at
    }

    pub fn view(
        &self,
        window: (f32, f32),
        reduced_motion: bool,
        reduced_transparency: bool,
        background: Color,
    ) -> Option<El> {
        if reduced_motion {
            self.player.stop();
            return None;
        }
        let side = (window.0.min(window.1) * 0.38).clamp(208., 336.);
        // Rune disables backdrop blur under Reduce Transparency. Keep the editor
        // from showing through unblurred in that case.
        let tint = if reduced_transparency {
            background
        } else {
            background.alpha(0.42)
        };
        Some(
            el().key("launch-splash")
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .center()
                .child(
                    el().key("launch-backdrop")
                        .absolute(0., 0.)
                        .w_full()
                        .h_full()
                        .motion(rune::Spring::NONE)
                        .backdrop_blur(12.)
                        .fill(tint)
                        .live_opacity(&self.backdrop),
                )
                .child(lottie(&self.player).size(side, side).a11y_hidden())
                .on_press(|s: &mut Studio| s.splash = None)
                .focusable(false)
                .a11y_hidden(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_animation_matches_the_editable_json() {
        let archive = rune::DotLottieArchive::open(ANIMATION).unwrap();
        let id = archive.default_animation_id().unwrap();
        assert_eq!(
            archive.animation_json(id).unwrap(),
            include_bytes!("../../assets/brand/emotion-splash.json").as_slice()
        );
    }

    #[test]
    fn splash_plays_once_and_releases_the_window() {
        let splash = Splash::load().unwrap();
        let animation = splash.player.animation();
        assert!(
            animation.warnings().is_empty(),
            "{:?}",
            animation.warnings()
        );
        assert!(animation.image_assets().is_empty());
        assert_eq!(animation.duration_secs(), 3.);
        let title = animation.marker("Emotion Studio").unwrap();
        assert!(title.end_frame() < splash.fade_from);
        assert!(!animation.sample_frame(title.end_frame()).is_empty());
        let fade_at = animation.frame_to_secs(splash.fade_from);
        assert!(splash.advance(10.).is_some());
        assert!(
            splash
                .advance(10. + animation.frame_to_secs(title.end_frame()))
                .is_some()
        );
        assert_eq!(splash.backdrop.get(), 1.);
        assert!(
            splash
                .advance(10. + (fade_at + animation.duration_secs()) / 2.)
                .is_some()
        );
        assert!((0.01..0.99).contains(&splash.backdrop.get()));
        assert_eq!(splash.advance(13.), None);
        assert_eq!(splash.backdrop.get(), 0.);
    }

    #[test]
    fn only_the_backdrop_blurs_and_respects_reduce_transparency() {
        let size = (960., 600.);
        let mut rt = rune::Runtime::new(
            Splash::load().unwrap(),
            |s, cx| {
                el().w_full().h_full().children(s.view(
                    cx.window_size(),
                    false,
                    cx.system_reduced_transparency(),
                    Color::WHITE,
                ))
            },
            size,
            rune::Env::new(false, 1.),
        );
        for reduced in [false, true] {
            rt.set_system_reduced_transparency(reduced);
            rt.frame(0.);
            let elements = rt.elements();
            let backdrop = elements
                .iter()
                .find(|e| e.key.as_deref() == Some("launch-backdrop"))
                .unwrap();
            assert_eq!(backdrop.rect, [0., 0., size.0, size.1]);
            if reduced {
                assert_eq!(backdrop.backdrop_blur, 0.);
                assert_eq!(backdrop.fill.a, 1.);
            } else {
                assert!(backdrop.backdrop_blur > 0.);
                assert!(backdrop.fill.a > 0. && backdrop.fill.a < 1.);
            }
            let logo = elements.iter().find(|e| e.role == "image").unwrap();
            assert_eq!((logo.blur, logo.backdrop_blur), (0., 0.));
        }
    }

    #[test]
    fn reduced_motion_skips_the_overlay_and_frame_wakes() {
        let splash = Splash::load().unwrap();
        assert!(
            splash
                .view((960., 600.), true, false, Color::WHITE)
                .is_none()
        );
        assert_eq!(splash.advance(0.), None);
    }
}
