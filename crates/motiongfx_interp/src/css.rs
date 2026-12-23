//! CSS's easing functions, as [CSS Easing Functions Level 2] defines them:
//! [`CubicBezier`] and its named presets, [`Steps`] and [`linear`].
//!
//! Each gives the progress to show at a progress in time, `0.0` at the
//! start and `1.0` at the end, and works outside that range too.
//!
//! The curves of [`ease`](crate::ease) are plain functions; these have
//! settings. Kept in a constant, one is an
//! [`EaseFn`](crate::ease::EaseFn) as well:
//!
//! ```
//! use motiongfx_interp::css::CubicBezier;
//! use motiongfx_interp::ease::EaseFn;
//!
//! const STANDARD: CubicBezier = CubicBezier::new(0.4, 0.0, 0.2, 1.0);
//! let ease: EaseFn = |t| STANDARD.sample(t.into()) as f32;
//! assert!(ease(0.5) > 0.7);
//! ```
//!
//! [CSS Easing Functions Level 2]: https://drafts.csswg.org/css-easing-2/
use alloc::vec::Vec;

use crate::ops::floor;

/// How close to a time a curve is solved, as a part of its duration: what
/// Chromium and WebKit solve to.
const PRECISION: f64 = 1e-7;

/// CSS's `cubic-bezier()`: a curve from `(0, 0)` to `(1, 1)`, of time
/// across and progress up, pulled toward two control points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubicBezier {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

impl CubicBezier {
    /// CSS's `linear`: progress is time.
    pub const LINEAR: Self = Self::new(0.0, 0.0, 1.0, 1.0);
    /// CSS's `ease`: starts gently, soon speeds up, and settles slowly.
    pub const EASE: Self = Self::new(0.25, 0.1, 0.25, 1.0);
    /// CSS's `ease-in`: starts slowly.
    pub const EASE_IN: Self = Self::new(0.42, 0.0, 1.0, 1.0);
    /// CSS's `ease-out`: ends slowly.
    pub const EASE_OUT: Self = Self::new(0.0, 0.0, 0.58, 1.0);
    /// CSS's `ease-in-out`: starts and ends slowly.
    pub const EASE_IN_OUT: Self = Self::new(0.42, 0.0, 0.58, 1.0);

    /// The curve with control points `(x1, y1)` and `(x2, y2)`.
    ///
    /// # Panics
    ///
    /// If `x1` or `x2` is outside `0.0..=1.0`, where the curve would be
    /// at several progresses at one time, or a coordinate isn't finite.
    #[must_use]
    pub const fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Self {
        assert!(
            0.0 <= x1 && x1 <= 1.0 && 0.0 <= x2 && x2 <= 1.0,
            "a cubic-bezier's x coordinates are from 0 to 1"
        );
        assert!(
            y1.is_finite() && y2.is_finite(),
            "a cubic-bezier's coordinates are finite"
        );
        Self { x1, y1, x2, y2 }
    }

    /// Its control points: `[x1, y1, x2, y2]`.
    #[must_use]
    pub const fn points(self) -> [f64; 4] {
        [self.x1, self.y1, self.x2, self.y2]
    }

    /// The progress at `time`. Outside `0.0..=1.0` it goes on straight,
    /// as the curve leaves its ends.
    #[must_use]
    pub fn sample(self, time: f64) -> f64 {
        let Self { x1, y1, x2, y2 } = self;
        if x1 == y1 && x2 == y2 {
            return time;
        }
        if time <= 0.0 {
            return time * self.start_slope();
        }
        if time >= 1.0 {
            return 1.0 + (time - 1.0) * self.end_slope();
        }
        Axis::new(y1, y2).at(Axis::new(x1, x2).solve(time))
    }

    /// The slope it leaves `(0, 0)` with: toward the first control point
    /// that isn't there, or flat if that is straight up.
    fn start_slope(self) -> f64 {
        let Self { x1, y1, x2, y2 } = self;
        if x1 > 0.0 {
            y1 / x1
        } else if y1 == 0.0 && x2 > 0.0 {
            y2 / x2
        } else if y1 == 0.0 && y2 == 0.0 {
            1.0
        } else {
            0.0
        }
    }

    /// The slope it reaches `(1, 1)` with.
    fn end_slope(self) -> f64 {
        // The same curve from its other end.
        let Self { x1, y1, x2, y2 } = self;
        Self {
            x1: 1.0 - x2,
            y1: 1.0 - y2,
            x2: 1.0 - x1,
            y2: 1.0 - y1,
        }
        .start_slope()
    }
}

/// One coordinate of a curve from 0 to 1, as a polynomial of how far
/// along the curve it is.
#[derive(Clone, Copy)]
struct Axis {
    a: f64,
    b: f64,
    c: f64,
}

impl Axis {
    fn new(p1: f64, p2: f64) -> Self {
        let c = 3.0 * p1;
        let b = 3.0 * (p2 - p1) - c;
        Self {
            a: 1.0 - c - b,
            b,
            c,
        }
    }

    fn at(self, s: f64) -> f64 {
        ((self.a * s + self.b) * s + self.c) * s
    }

    fn slope(self, s: f64) -> f64 {
        (3.0 * self.a * s + 2.0 * self.b) * s + self.c
    }

    /// How far along the curve it is at `value`, within `0.0..=1.0`, where
    /// it never goes back.
    fn solve(self, value: f64) -> f64 {
        // Newton's method, which most curves need two or three steps of.
        let mut s = value;
        for _ in 0..8 {
            let error = self.at(s) - value;
            if error.abs() < PRECISION {
                return s;
            }
            let slope = self.slope(s);
            if slope.abs() < 1e-6 {
                break;
            }
            s -= error / slope;
            if !(0.0..=1.0).contains(&s) {
                break;
            }
        }
        // Where the curve is nearly flat that can step far away; halving
        // can't.
        let (mut low, mut high) = (0.0, 1.0);
        loop {
            let s = (low + high) / 2.0;
            let error = self.at(s) - value;
            if error.abs() < PRECISION || s <= low || s >= high {
                return s;
            }
            if error < 0.0 {
                low = s;
            } else {
                high = s;
            }
        }
    }
}

/// Where [`Steps`] jump: CSS's step position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Jump {
    /// At the start of each step, the first at once: `jump-start`.
    Start,
    /// At the end of each step, the last at the end: `jump-end`.
    #[default]
    End,
    /// Between steps only, holding both `0.0` and `1.0`: `jump-none`.
    None,
    /// At the start, between steps and at the end: `jump-both`.
    Both,
}

/// CSS's `steps()`: progress in equal jumps rather than smoothly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Steps {
    count: u32,
    jump: Jump,
}

impl Steps {
    /// CSS's `step-start`: at the end at once.
    pub const START: Self = Self::new(1, Jump::Start);
    /// CSS's `step-end`: at the start until the end.
    pub const END: Self = Self::new(1, Jump::End);

    /// `count` steps, jumping where `jump` says.
    ///
    /// # Panics
    ///
    /// If `count` is zero, or one with [`Jump::None`], which would have
    /// nowhere to jump.
    #[must_use]
    pub const fn new(count: u32, jump: Jump) -> Self {
        let least = if matches!(jump, Jump::None) { 2 } else { 1 };
        assert!(count >= least, "too few steps to jump between");
        Self { count, jump }
    }

    /// How many steps there are.
    #[must_use]
    pub const fn count(self) -> u32 {
        self.count
    }

    /// Where they jump.
    #[must_use]
    pub const fn jump(self) -> Jump {
        self.jump
    }

    /// The progress at `time`. At a jump, it has been made.
    #[must_use]
    pub fn sample(self, time: f64) -> f64 {
        let count = f64::from(self.count);
        let mut step = floor(time * count);
        if let Jump::Start | Jump::Both = self.jump {
            step += 1.0;
        }
        let jumps = match self.jump {
            Jump::Start | Jump::End => count,
            Jump::None => count - 1.0,
            Jump::Both => count + 1.0,
        };
        if time >= 0.0 {
            step = step.max(0.0);
        }
        if time <= 1.0 {
            step = step.min(jumps);
        }
        step / jumps
    }
}

/// A point of CSS's `linear()`: the progress at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    /// The time, as a part of the whole.
    pub time: f64,
    /// The progress then.
    pub progress: f64,
}

/// The stops of a `linear()` written with `points`: each a progress, and
/// the time it is at if one is given.
///
/// As CSS places them, the first and last are at `0.0` and `1.0` unless
/// given, those between two others with none are spread evenly, and none is
/// before an earlier one.
///
/// ```
/// use motiongfx_interp::css::{linear, stops};
///
/// // linear(0, 0.25 75%, 1)
/// let slow = stops([(0.0, None), (0.25, Some(0.75)), (1.0, None)]);
/// assert_eq!(linear(&slow, 0.375), 0.125);
/// ```
#[must_use]
pub fn stops(
    points: impl IntoIterator<Item = (f64, Option<f64>)>,
) -> Vec<Stop> {
    let points: Vec<_> = points.into_iter().collect();
    let last = points.len().saturating_sub(1);
    let mut stops: Vec<Stop> = Vec::with_capacity(points.len());
    let mut latest = f64::NEG_INFINITY;
    // How many before this one have been given no time.
    let mut waiting = 0;
    for (index, &(progress, time)) in points.iter().enumerate() {
        let time = match time {
            Some(time) => time,
            None if index == 0 => 0.0,
            None if index == last => 1.0,
            None => {
                waiting += 1;
                stops.push(Stop {
                    time: latest,
                    progress,
                });
                continue;
            }
        };
        let time = time.max(latest);
        let step = (time - latest) / f64::from(waiting + 1);
        let spread = stops.iter_mut().rev().take(waiting as usize);
        for (from_end, stop) in (1..).zip(spread) {
            stop.time = time - step * f64::from(from_end);
        }
        waiting = 0;
        latest = time;
        stops.push(Stop { time, progress });
    }
    stops
}

/// CSS's `linear()`: the progress at `time`, along straight lines between
/// `stops`, which are in order of time (as [`stops`] places them).
///
/// Before the first and after the last it goes on along the nearest line.
/// Where two are at one time, it jumps. One stop is one progress
/// throughout, and none is `time` itself.
#[must_use]
pub fn linear(stops: &[Stop], time: f64) -> f64 {
    let (a, b) = match stops {
        [] => return time,
        [only] => return only.progress,
        _ => {
            let after = stops.partition_point(|s| s.time <= time);
            let a = after.saturating_sub(1).min(stops.len() - 2);
            (stops[a], stops[a + 1])
        }
    };
    if a.time == b.time {
        return b.progress;
    }
    let part = (time - a.time) / (b.time - a.time);
    a.progress + (b.progress - a.progress) * part
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 2e-6
    }

    /// Against the curves' definition, solved to 40 digits.
    #[test]
    fn curves_are_solved_as_closely_as_browsers_do() {
        let times = [0.01, 0.25, 0.5, 0.75, 0.99];
        let bezier = CubicBezier::new;
        for (curve, expected) in [
            (
                CubicBezier::EASE,
                [
                    0.004487815,
                    0.408510591,
                    0.802403388,
                    0.960458978,
                    0.999946339,
                ],
            ),
            (
                CubicBezier::EASE_IN,
                [
                    0.000186853,
                    0.093464651,
                    0.315356813,
                    0.621861869,
                    0.983090295,
                ],
            ),
            (
                CubicBezier::EASE_OUT,
                [
                    0.016909705,
                    0.378138131,
                    0.684643187,
                    0.906535349,
                    0.999813147,
                ],
            ),
            (
                CubicBezier::EASE_IN_OUT,
                [
                    0.00018982,
                    0.129161931,
                    0.5,
                    0.870838069,
                    0.99981018,
                ],
            ),
            // Past both ends.
            (
                bezier(0.5, -1.0, 0.5, 2.0),
                [
                    -0.019596415,
                    -0.182322371,
                    0.5,
                    1.182322371,
                    1.019596415,
                ],
            ),
        ] {
            for (time, expected) in times.into_iter().zip(expected) {
                let progress = curve.sample(time);
                assert!(
                    near(progress, expected),
                    "{curve:?} at {time}: {progress}, not {expected}"
                );
            }
            assert_eq!(curve.sample(0.0), 0.0);
            assert_eq!(curve.sample(1.0), 1.0);
        }
    }

    /// Flat in time, or in progress, where Newton's method goes astray.
    #[test]
    fn the_steepest_curves_are_solved_too() {
        // Straight up in the middle: only time is solved closely, and
        // progress is as close as that allows.
        let upright = CubicBezier::new(1.0, 0.0, 0.0, 1.0);
        for (time, expected) in
            [(0.01, 0.000033709), (0.25, 0.029724606), (0.5, 0.5)]
        {
            let progress = upright.sample(time);
            assert!(near(progress, expected), "{progress} at {time}");
        }
        let level = CubicBezier::new(0.0, 1.0, 1.0, 0.0);
        assert!(near(level.sample(0.01), 0.156709407));
        assert!(near(level.sample(0.75), 0.520944533));
        let mut before = 0.0;
        for step in 0..=10_000 {
            let progress = upright.sample(f64::from(step) / 10_000.0);
            assert!(progress >= before - 1e-6, "{progress}");
            before = progress;
        }
    }

    #[test]
    fn a_curve_goes_on_straight_past_its_ends() {
        // Along the line to the nearest control point.
        let curve = CubicBezier::new(0.25, 0.5, 0.75, 0.5);
        assert_eq!(curve.sample(-0.5), -1.0);
        assert_eq!(curve.sample(1.5), 2.0);
        // From the further one if the nearest is at the end itself.
        assert_eq!(
            CubicBezier::EASE_OUT.sample(-0.58),
            -1.0,
            "toward (0.58, 1)"
        );
        assert_eq!(CubicBezier::EASE_IN.sample(1.58), 2.0);
        // Straight up, it stays.
        let upright = CubicBezier::new(0.0, 1.0, 1.0, 0.0);
        assert_eq!(upright.sample(-1.0), 0.0);
        assert_eq!(upright.sample(2.0), 1.0);
        assert_eq!(CubicBezier::LINEAR.sample(1.5), 1.5);
    }

    /// The specification's figures of three steps.
    #[test]
    fn steps_jump_where_they_say() {
        let third = 1.0 / 3.0;
        for (jump, [first, second, third, end]) in [
            (Jump::Start, [third, 2.0 * third, 1.0, 1.0]),
            (Jump::End, [0.0, third, 2.0 * third, 1.0]),
            (Jump::None, [0.0, 0.5, 1.0, 1.0]),
            (Jump::Both, [0.25, 0.5, 0.75, 1.0]),
        ] {
            let steps = Steps::new(3, jump);
            for (time, expected) in [
                (0.0, first),
                (0.3, first),
                (0.34, second),
                (0.6, second),
                (0.67, third),
                (0.99, third),
                (1.0, end),
            ] {
                let progress = steps.sample(time);
                assert_eq!(progress, expected, "{jump:?} at {time}");
            }
        }
        assert_eq!(Steps::START.sample(0.0), 1.0);
        assert_eq!(Steps::END.sample(0.999), 0.0);
        assert_eq!(Steps::END.sample(1.0), 1.0);
        // A jump at the time itself has been made.
        assert_eq!(Steps::new(4, Jump::End).sample(0.25), 0.25);
    }

    #[test]
    #[should_panic(expected = "too few steps")]
    fn one_step_must_jump_somewhere() {
        let _ = Steps::new(1, Jump::None);
    }

    fn placed(points: &[(f64, Option<f64>)]) -> Vec<(f64, f64)> {
        let stops = stops(points.iter().copied());
        stops.iter().map(|s| (s.progress, s.time)).collect()
    }

    /// As web-platform-tests has `linear()` computed.
    #[test]
    fn stops_are_placed_as_css_places_them() {
        // linear(0, 0.25, 1)
        assert_eq!(
            placed(&[(0.0, None), (0.25, None), (1.0, None)]),
            [(0.0, 0.0), (0.25, 0.5), (1.0, 1.0)]
        );
        // linear(0 20%, 0.5 10%, 1): never back.
        assert_eq!(
            placed(&[
                (0.0, Some(0.2)),
                (0.5, Some(0.1)),
                (1.0, None)
            ]),
            [(0.0, 0.2), (0.5, 0.2), (1.0, 1.0)]
        );
        // linear(0, 0 40%, 1, 0.5, 1)
        let spread = placed(&[
            (0.0, None),
            (0.0, Some(0.4)),
            (1.0, None),
            (0.5, None),
            (1.0, None),
        ]);
        let expected = [
            (0.0, 0.0),
            (0.0, 0.4),
            (1.0, 0.6),
            (0.5, 0.8),
            (1.0, 1.0),
        ];
        for (stop, expected) in spread.iter().zip(expected) {
            assert_eq!(stop.0, expected.0);
            assert!(near(stop.1, expected.1), "{spread:?}");
        }
        // linear(0 -50%, 1 150%, 0): the last isn't before the others.
        assert_eq!(
            placed(&[
                (0.0, Some(-0.5)),
                (1.0, Some(1.5)),
                (0.0, None)
            ]),
            [(0.0, -0.5), (1.0, 1.5), (0.0, 1.5)]
        );
        assert_eq!(placed(&[]), []);
    }

    #[test]
    fn linear_goes_along_its_lines_and_past_them() {
        // linear(0, 1 50%, 0.5)
        let there_and_back =
            stops([(0.0, None), (1.0, Some(0.5)), (0.5, None)]);
        for (time, progress) in [
            (-0.25, -0.5),
            (0.0, 0.0),
            (0.25, 0.5),
            (0.5, 1.0),
            (0.75, 0.75),
            (1.0, 0.5),
            (1.5, 0.0),
        ] {
            assert_eq!(linear(&there_and_back, time), progress);
        }
        // linear(0, 0.2 50%, 0.8 50%, 1): a jump, made at its time.
        let jump = stops([
            (0.0, None),
            (0.2, Some(0.5)),
            (0.8, Some(0.5)),
            (1.0, None),
        ]);
        assert!(near(linear(&jump, 0.4999999), 0.2));
        assert_eq!(linear(&jump, 0.5), 0.8);
        // linear(0, 1 100%, 0 100%): it is at the last at the end.
        let end = stops([(0.0, None), (1.0, Some(1.0)), (0.0, None)]);
        assert_eq!(linear(&end, 1.0), 0.0);
        assert_eq!(linear(&stops([(0.7, None)]), 0.2), 0.7);
        assert_eq!(linear(&[], 0.2), 0.2);
    }
}
