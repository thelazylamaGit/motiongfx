use super::{OutputError, Player, Score};
use std::time::Duration;

/// A scene's clock-driven audio through the default device.
#[derive(Debug)]
pub struct AudioOutput {
    player: Player,
    _stream: scenery_audio::AudioOutput,
}

impl AudioOutput {
    /// Opens a device and creates the score driver at its actual sample rate.
    ///
    /// # Errors
    ///
    /// Returns an error if the default output cannot be opened or configured.
    pub fn open(score: Score) -> Result<Self, OutputError> {
        let (stream, controller) =
            scenery_audio::AudioOutput::open()?;
        Ok(Self {
            player: Player::with_controller(score, controller),
            _stream: stream,
        })
    }

    /// Starts score events reached by this movement of the play clock.
    pub fn advance(&mut self, from: Duration, to: Duration) {
        self.player.advance(from, to);
    }

    /// Stops voices after a pause, seek or change of playback direction.
    pub fn stop_all(&mut self) {
        self.player.stop_all();
    }

    /// Changes playback tempo without changing pitch.
    ///
    /// # Panics
    ///
    /// Panics at the caller's line if speed is not positive and finite.
    #[track_caller]
    pub fn set_speed(&mut self, speed: f64) {
        self.player.set_speed(speed);
    }

    /// Sets the mix's master gain, with the mixer's click-free ramp.
    pub fn set_volume(&mut self, gain: f32) {
        self.player.set_volume(gain);
    }
}
