use super::{Mixer, Score, frames};
use scenery_audio::Controller;
use std::time::Duration;

const LATENCY: Duration = Duration::from_millis(30);

/// Starts score events as a host's play clock advances, independently of sampling.
/// Pause or seek with [`stop_all`](Self::stop_all). Backward playback starts
/// each sound at its event's end; the sound itself still plays forward.
#[derive(Debug)]
pub struct Player {
    score: Score,
    controller: Controller,
    anchor: Option<Anchor>,
    speed: f64,
}

#[derive(Clone, Copy, Debug)]
struct Anchor {
    frame: u64,
    elapsed: Duration,
}

impl Player {
    /// Creates a score driver and its audio-thread mixer.
    ///
    /// # Panics
    ///
    /// Panics at the caller's line if the sample rate is zero.
    #[track_caller]
    pub fn new(score: Score, sample_rate: u32) -> (Self, Mixer) {
        let (controller, mixer) = Controller::new(sample_rate);
        (Self::with_controller(score, controller), mixer)
    }

    pub(super) fn with_controller(
        score: Score,
        controller: Controller,
    ) -> Self {
        Self {
            score,
            controller,
            anchor: None,
            speed: 1.0,
        }
    }

    /// Starts events reached while the clock moves from `from` to `to`.
    /// Forward playback reaches starts in `from..to`; backward playback
    /// reaches ends in `to..=from`. Sounds start at exact output frames,
    /// anchored 30 ms ahead of the mixer after a stop or first advance.
    /// Report loop wraps as two advances, to the end then from the loop start.
    pub fn advance(&mut self, from: Duration, to: Duration) {
        self.controller.collect_finished();
        let rate = self.controller.sample_rate();
        let anchor = *self.anchor.get_or_insert_with(|| Anchor {
            frame: self.controller.frame() + frames(LATENCY, rate),
            elapsed: Duration::ZERO,
        });
        let speed = self.speed;
        let at = |time: Duration| {
            anchor.frame
                + frames(
                    anchor.elapsed
                        + time.abs_diff(from).div_f64(speed),
                    rate,
                )
        };
        let controller = &mut self.controller;
        let mut start = |event: &scenery_audio::SoundEvent,
                         reached: Duration| {
            // The bounded queue may fill if the audio thread stalls. As
            // before, skip rather than blocking the host or audio callback.
            let _ = controller.schedule_at(
                &event.sound,
                at(reached),
                frames(event.length.div_f64(speed), rate),
            );
        };
        if to >= from {
            for event in self.score.0.starting_in(from, to) {
                start(event, event.start);
            }
        } else {
            for event in self.score.0.ending_in(to, from) {
                start(event, event.end());
            }
        }
        self.anchor = Some(Anchor {
            elapsed: anchor.elapsed
                + from.abs_diff(to).div_f64(speed),
            ..anchor
        });
    }

    /// Changes tempo without changing the pitch of sounds.
    ///
    /// # Panics
    ///
    /// Panics at the caller's line if speed is not positive and finite.
    #[track_caller]
    pub fn set_speed(&mut self, speed: f64) {
        assert!(
            speed.is_finite() && speed > 0.0,
            "a playing speed must be positive and finite, not {speed}"
        );
        self.speed = speed;
    }

    /// Sets master gain, clamped to 0..1 and ramped over at most 10 ms.
    pub fn set_volume(&mut self, gain: f32) {
        self.controller.set_volume(gain);
    }

    /// Fades out voices and resets the playback anchor after a pause or seek.
    pub fn stop_all(&mut self) {
        self.anchor = None;
        self.controller.stop_all();
    }
}
