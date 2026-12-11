//! Core spring actions. Finite analytical clips use existing track ordering.
use crate::{action::InterpActionBuilder, track::TrackFragment};
pub use motiongfx_interp::spring::{
    PhysicalSpring, Spring, SpringCurve, SpringError, SpringSample,
    SpringValue, TimedSpring, presets,
};

/// A spring has no `.with_ease` or explicit-duration `.play(duration)` method.
/// Use `try_play` for checked preparation, or `play` for the panicking convenience.
pub struct SpringActionBuilder<'a, T> {
    pub(crate) inner: InterpActionBuilder<'a, T>,
    pub(crate) spring: Spring,
}
impl<T> SpringActionBuilder<'_, T> {
    pub fn try_play(self) -> Result<TrackFragment, SpringError> {
        let curve = self.spring.prepare()?;
        Ok(self.inner.play_spring(curve))
    }
    #[track_caller]
    pub fn play(self) -> TrackFragment {
        self.try_play().expect("invalid spring settings")
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SpringStorage(pub SpringCurve);

impl SpringStorage {
    /// The spring's position `progress` of the way through its settle
    /// duration. Kept out of line so samplers inline only the eased path.
    #[inline(never)]
    pub(crate) fn position_at(&self, progress: f32) -> f32 {
        let duration = self.0.duration().as_secs_f64();
        let time = core::time::Duration::from_secs_f64(
            f64::from(progress) * duration,
        );
        self.0.sample(time).position as f32
    }
}
