use crate::CompiledScene;

/// A compiled scene's audio, including its silent intervals and release tails.
#[derive(Clone, Debug)]
pub struct Score(pub(super) scenery_audio::Score);

impl Score {
    /// Collects the scene's sound events without sampling its pictures.
    pub fn new<M: 'static>(scene: &CompiledScene<M>) -> Self {
        Self(scenery_audio::Score::new(
            scene.duration(),
            scene.events::<scenery_audio::Sound>().map(|event| {
                scenery_audio::SoundEvent::new(
                    event.start,
                    event.length,
                    event.payload.clone(),
                )
            }),
        ))
    }

    /// Whether the scene contains no sound events.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The scene's duration, including silent waits.
    #[must_use]
    pub fn duration(&self) -> std::time::Duration {
        self.0.duration()
    }

    /// Renders interleaved stereo using Scenery's offline mixer.
    ///
    /// # Panics
    ///
    /// Panics if the sample rate is zero.
    pub fn render(&self, sample_rate: u32) -> Vec<f32> {
        self.0.render(sample_rate)
    }
}
