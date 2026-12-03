//! Sound animations and playback synchronized with a compiled scene.
//!
//! Instruments and samples wrap Scenery's shared audio resources. Each
//! `note` or `play` becomes an ordinary MotionGfx event; sampling pictures
//! never plays sound. [`Player`] follows a host's playback clock instead.
//!
//! # Examples
//!
//! ```
//! use motiongfx::prelude::ms;
//! use scenery_motiongfx::{Scene, chain, wait};
//! use scenery_motiongfx::audio::{Sample, Score};
//! let click = Sample::mono(48_000, vec![0.25; 480]);
//! let scene = Scene::<()>::new().compile([
//!     chain([wait(ms(100)), click.play()]),
//! ]);
//! let audio = Score::new(&scene).render(48_000);
//! assert_eq!(audio[2 * 4800], 0.25);
//! ```

mod instrument;
#[cfg(feature = "cpal")]
mod output;
mod player;
mod sample;
mod score;

#[cfg(feature = "rustysynth")]
pub use instrument::SoundFont;
#[cfg(any(feature = "fundsp", feature = "rustysynth"))]
pub use instrument::{AtVelocity, Instrument};
#[cfg(feature = "cpal")]
pub use output::AudioOutput;
pub use player::Player;
pub use sample::{AtGain, Sample};
#[cfg(any(feature = "rustysynth", feature = "symphonia"))]
pub use scenery_audio::LoadError;
#[cfg(any(feature = "fundsp", feature = "rustysynth"))]
pub use scenery_audio::NOTE_LENGTH;
#[cfg(feature = "cpal")]
pub use scenery_audio::OutputError;
#[cfg(feature = "fundsp")]
pub use scenery_audio::fundsp;
pub use scenery_audio::{Mixer, Pitch};
pub use score::Score;

fn animation<M: 'static>(
    sound: scenery_audio::Sound,
) -> crate::Animation<M> {
    let length = sound.duration();
    crate::event(sound, length)
}

pub(crate) fn frames(time: std::time::Duration, rate: u32) -> u64 {
    let nanos = time.as_nanos() * u128::from(rate);
    u64::try_from((nanos + 500_000_000) / 1_000_000_000)
        .expect("a scene shorter than millions of years")
}
