//! Analytical spring responses that settle on a target, from rest or let
//! go moving.
//!
//! A spring is described by two independent settings: how fast it moves and
//! how much it bounces. [`Spring::physical`] sets the speed with a stiffness
//! and ends when the spring settles; [`Spring::timed`] sets the total time
//! and solves for the speed. `prepare` validates the settings once and
//! returns a copyable [`SpringCurve`] that samples any time, backward
//! included; [`SpringCurve::moving`] lets one go away from its target and
//! moving, as a value interrupted mid-motion. All times are seconds
//! internally. A prepared curve's rest tolerances use normalized
//! displacement and normalized displacement per second, so when it
//! settles doesn't depend on how far it travels; a moving spring's are in
//! its own units. This is not a live simulator.
use core::{fmt, time::Duration};

const MAX_SECONDS: f64 = 3600.0;

/// The largest displacement a timed spring may still be off by when it
/// ends, whatever its `rest_delta`: a timed spring always lands within 5%
/// of its target before snapping onto it.
const TIMED_MAX_REST_DELTA: f64 = 0.05;

/// The default bounce of both kinds of spring: a slight overshoot.
const DEFAULT_BOUNCE: f64 = 0.25;

/// How a spring is configured: by stiffness, or by total time.
///
/// Usually built with [`Spring::physical`] or [`Spring::timed`] and
/// converted where a `Spring` is expected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spring {
    /// Speed from stiffness; the spring ends when it settles.
    Physical(PhysicalSpring),
    /// Speed solved so the spring settles in exactly its duration.
    Timed(TimedSpring),
}

/// A spring whose speed comes from its stiffness, with unit mass. It ends
/// when it settles, which [`SpringCurve::duration`] reports once prepared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicalSpring {
    stiffness: f64,
    bounce: f64,
    rest: Rest,
}

/// A spring that settles in exactly its duration, at whatever speed that
/// takes for its bounce.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedSpring {
    duration: Duration,
    bounce: f64,
    rest: Rest,
}

/// When a spring counts as settled.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rest {
    delta: f64,
    speed: f64,
}

impl Rest {
    const DEFAULT: Self = Self {
        delta: 0.001,
        speed: 0.01,
    };
}

impl Spring {
    /// A spring moving at the pace `stiffness` gives it, with unit mass:
    /// one swing takes about `2π / √stiffness` seconds, so stiffness 158
    /// swings in 0.5 s, Apple's default pace (see [`presets`]). Bounce
    /// defaults to 0.25.
    ///
    /// Stiffness, damping and mass together describe only two things, the
    /// speed and the damping ratio, so damping is set as
    /// [`bounce`](PhysicalSpring::bounce) instead, independent of the
    /// speed. To convert from stiffness `k`, damping `c` and mass `m`, use
    /// stiffness `k / m` and bounce `1 - c / (2 √(k m))` (for damping
    /// ratios above 1, bounce `1 / ratio - 1`).
    #[must_use]
    pub const fn physical(stiffness: f64) -> PhysicalSpring {
        PhysicalSpring {
            stiffness,
            bounce: DEFAULT_BOUNCE,
            rest: Rest::DEFAULT,
        }
    }

    /// A spring that settles in exactly `duration`, including its settling
    /// tail. More bounce takes a faster spring to settle in the same time.
    /// Bounce defaults to 0.25.
    #[must_use]
    pub const fn timed(duration: Duration) -> TimedSpring {
        TimedSpring {
            duration,
            bounce: DEFAULT_BOUNCE,
            rest: Rest::DEFAULT,
        }
    }

    /// Validates the settings and works out the response and when it
    /// settles.
    ///
    /// # Errors
    ///
    /// [`SpringError::InvalidParameter`] for a stiffness, duration or rest
    /// tolerance that isn't finite and positive, or a bounce outside
    /// `-1..=1`; [`SpringError::UnrepresentableTiming`] if the spring would
    /// take longer than an hour to settle or less than a nanosecond.
    pub fn prepare(self) -> Result<SpringCurve, SpringError> {
        let s = match self {
            Self::Physical(s) => s,
            Self::Timed(s) => return timed_curve(s),
        };
        positive(s.stiffness, "stiffness")?;
        let frequency = sqrt(s.stiffness);
        let ratio = bounce_ratio(s.bounce)?;
        let rest = s.rest;
        positive(rest.delta, "rest delta")?;
        positive(rest.speed, "rest speed")?;
        let response = Response::new(frequency, ratio)?;
        // Energy decreases monotonically, so this bound guarantees BOTH
        // rest tolerances stay satisfied, rather than stopping at a
        // transient target crossing or an overshoot's turning point.
        let limit = (rest.delta * rest.delta)
            .min((rest.speed / frequency) * (rest.speed / frequency));
        positive(limit, "rest tolerances at this frequency")?;
        let settled = first_time(
            |t| {
                let sample = response.sample(t);
                let error = 1.0 - sample.position;
                error * error
                    + (sample.velocity / frequency)
                        * (sample.velocity / frequency)
                    <= limit
            },
            1.0 / frequency,
        )?;
        let duration = Duration::try_from_secs_f64(settled)
            .map_err(|_| SpringError::UnrepresentableTiming)?;
        if duration.is_zero() {
            return Err(SpringError::UnrepresentableTiming);
        }
        Ok(SpringCurve { response, duration })
    }
}

/// Springs modelled on Apple's (SwiftUI's `.smooth`, `.snappy` and
/// `.bouncy`): stiffness 158, one swing in 0.5 s, with more bounce in each.
/// Adjust one like any spring: `presets::SNAPPY.bounce(0.2)`.
///
/// They end when they settle; with the default rest tolerances that is
/// about 0.78 s, 0.75 s and 0.87 s. For an exact end, use a timed spring
/// with the same bounce, such as `Spring::timed(ms(750)).bounce(0.15)`.
pub mod presets {
    use super::{PhysicalSpring, Spring};

    /// Stiffness for one swing in 0.5 s: `(2π / 0.5)²`.
    const STIFFNESS: f64 =
        16.0 * core::f64::consts::PI * core::f64::consts::PI;

    /// Moves to the target without overshooting (bounce 0).
    pub const SMOOTH: PhysicalSpring =
        Spring::physical(STIFFNESS).bounce(0.0);
    /// Quick, with a slight overshoot (bounce 0.15).
    pub const SNAPPY: PhysicalSpring =
        Spring::physical(STIFFNESS).bounce(0.15);
    /// Overshoots visibly, for playful entrances (bounce 0.3).
    pub const BOUNCY: PhysicalSpring =
        Spring::physical(STIFFNESS).bounce(0.3);
}

macro_rules! settings {
    ($ty:ty) => {
        impl $ty {
            /// How much the spring overshoots: 0 settles without
            /// overshooting (critically damped), up to 1 for the most
            /// bounce; negative values are overdamped, approaching more
            /// slowly. Accepts `-1..=1`; the damping ratio, `1 - bounce`
            /// (or `1 / (1 + bounce)` below 0), is kept within
            /// `0.05..=20`.
            #[must_use]
            pub const fn bounce(mut self, value: f64) -> Self {
                self.bounce = value;
                self
            }
            /// How far from the target, as a fraction of the distance
            /// travelled, still counts as settled. Default 0.001 (0.1%).
            #[must_use]
            pub const fn rest_delta(mut self, value: f64) -> Self {
                self.rest.delta = value;
                self
            }
            /// How fast, in distances travelled per second, still counts
            /// as settled. Default 0.01.
            #[must_use]
            pub const fn rest_speed(mut self, value: f64) -> Self {
                self.rest.speed = value;
                self
            }
            /// See [`Spring::prepare`].
            ///
            /// # Errors
            ///
            /// As [`Spring::prepare`].
            pub fn prepare(self) -> Result<SpringCurve, SpringError> {
                Spring::from(self).prepare()
            }
        }
    };
}
settings!(PhysicalSpring);
settings!(TimedSpring);

impl PhysicalSpring {
    /// The configured stiffness.
    #[must_use]
    pub const fn stiffness(self) -> f64 {
        self.stiffness
    }
}
impl TimedSpring {
    /// Exact total time the spring takes, including its settling tail.
    /// Infallible, so it can time sibling tweens: `.over(spring.duration())`.
    #[must_use]
    pub const fn duration(self) -> Duration {
        self.duration
    }
}
impl From<PhysicalSpring> for Spring {
    fn from(s: PhysicalSpring) -> Self {
        Self::Physical(s)
    }
}
impl From<TimedSpring> for Spring {
    fn from(s: TimedSpring) -> Self {
        Self::Timed(s)
    }
}

/// The main settings, for labels and logs.
impl fmt::Display for Spring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Physical(s) => write!(
                f,
                "STIFFNESS {:.1} / BOUNCE {:.2}",
                s.stiffness, s.bounce
            ),
            Self::Timed(s) => write!(
                f,
                "DURATION {:.2}S / BOUNCE {:.2}",
                s.duration.as_secs_f64(),
                s.bounce
            ),
        }
    }
}

/// Why spring settings couldn't be prepared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpringError {
    /// The named setting is out of range.
    InvalidParameter(&'static str),
    /// Timing must be representable at nanosecond resolution and <= one hour.
    UnrepresentableTiming,
}
impl fmt::Display for SpringError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidParameter(name) => write!(
                f,
                "invalid spring {name}: expected a finite positive value unless otherwise specified"
            ),
            Self::UnrepresentableTiming => write!(
                f,
                "spring timing is outside the supported nanosecond-to-one-hour range"
            ),
        }
    }
}
impl core::error::Error for SpringError {}

/// A validated spring response from 0 to 1: copyable, allocation-free, and
/// sampled at any time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringCurve {
    response: Response,
    duration: Duration,
}
/// A spring's normalized position and velocity at one time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringSample {
    /// From 0 at the start to 1 at the target; above 1 while overshooting.
    pub position: f64,
    /// Normalized displacement per second.
    pub velocity: f64,
}
impl SpringCurve {
    /// When the spring settles: the time it takes on a timeline.
    #[must_use]
    pub fn duration(self) -> Duration {
        self.duration
    }
    /// The response `time` after the start, at any time, backward included.
    /// At the end the tiny residual is snapped onto the target, with zero
    /// velocity.
    #[must_use]
    pub fn sample(self, time: Duration) -> SpringSample {
        if time >= self.duration {
            return SpringSample {
                position: 1.0,
                velocity: 0.0,
            };
        }
        self.response.sample(time.as_secs_f64())
    }
}

/// A spring let go away from its target and moving, as a value that was
/// moving is handed to it: copyable, allocation-free, and sampled at any
/// time, backward included. From [`SpringCurve::moving`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovingSpring {
    response: Response,
    offset: f64,
    velocity: f64,
    duration: Duration,
}

/// A moving spring's distance from its target and its velocity at one
/// time, in the units it was let go in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringState {
    /// How far from the target; 0 on it.
    pub offset: f64,
    /// Units per second.
    pub velocity: f64,
}

impl SpringCurve {
    /// This spring let go `offset` away from its target, moving at
    /// `velocity`, in any one unit (and that unit per second): what a
    /// value moving when it is handed to the spring does, keeping its
    /// speed. It has settled once it is within `rest_delta` of the target
    /// and slower than `rest_speed`, and stays so.
    ///
    /// # Errors
    ///
    /// [`SpringError::InvalidParameter`] for an offset or velocity that
    /// isn't finite, or a rest tolerance that isn't finite and positive;
    /// [`SpringError::UnrepresentableTiming`] if it would take longer
    /// than an hour to settle.
    pub fn moving(
        self,
        offset: f64,
        velocity: f64,
        rest_delta: f64,
        rest_speed: f64,
    ) -> Result<MovingSpring, SpringError> {
        if !offset.is_finite() || !velocity.is_finite() {
            return Err(SpringError::InvalidParameter(
                "offset or velocity (expected finite values)",
            ));
        }
        positive(rest_delta, "rest delta")?;
        positive(rest_speed, "rest speed")?;
        let response = self.response;
        let frequency = response.frequency;
        // As in `prepare`: energy only falls, so within this bound both
        // tolerances hold from then on.
        let limit = (rest_delta * rest_delta)
            .min((rest_speed / frequency) * (rest_speed / frequency));
        let settled = |t: f64| {
            let (offset, velocity) =
                response.moving(t, offset, velocity);
            offset * offset
                + (velocity / frequency) * (velocity / frequency)
                <= limit
        };
        let duration = if settled(0.0) {
            Duration::ZERO
        } else {
            let seconds = first_time(settled, 1.0 / frequency)?;
            Duration::try_from_secs_f64(seconds)
                .map_err(|_| SpringError::UnrepresentableTiming)?
        };
        Ok(MovingSpring {
            response,
            offset,
            velocity,
            duration,
        })
    }
}

impl MovingSpring {
    /// When it settles.
    #[must_use]
    pub fn duration(self) -> Duration {
        self.duration
    }

    /// Where it is `time` after it was let go, at any time, backward
    /// included. At the end the residual is snapped onto the target, with
    /// zero velocity.
    #[must_use]
    pub fn sample(self, time: Duration) -> SpringState {
        if time >= self.duration {
            return SpringState {
                offset: 0.0,
                velocity: 0.0,
            };
        }
        let (offset, velocity) = self.response.moving(
            time.as_secs_f64(),
            self.offset,
            self.velocity,
        );
        SpringState { offset, velocity }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Response {
    frequency: f64,
    regime: Regime,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Regime {
    Under { decay: f64, angular: f64 },
    Critical,
    Over { slow: f64, fast: f64 },
}
impl Response {
    fn new(frequency: f64, ratio: f64) -> Result<Self, SpringError> {
        positive(frequency, "derived frequency")?;
        positive(ratio, "derived damping ratio")?;
        let regime = if (ratio - 1.0).abs() < 1e-6 {
            Regime::Critical
        } else if ratio < 1.0 {
            Regime::Under {
                decay: ratio * frequency,
                angular: frequency * sqrt(1.0 - ratio * ratio),
            }
        } else {
            let factor = ratio + sqrt(ratio * ratio - 1.0);
            positive(factor, "derived damping coefficients")?;
            Regime::Over {
                slow: frequency / factor,
                fast: frequency * factor,
            }
        };
        Ok(Self { frequency, regime })
    }
    fn sample(self, t: f64) -> SpringSample {
        if t == 0.0 {
            return SpringSample {
                position: 0.0,
                velocity: 0.0,
            };
        }
        let w = self.frequency;
        let (error, velocity) = match self.regime {
            Regime::Under { decay, angular } => {
                let e = exp(-decay * t);
                let s = sin(angular * t) / angular;
                (e * (cos(angular * t) + decay * s), e * w * w * s)
            }
            Regime::Critical => {
                let e = exp(-w * t);
                (e * (1.0 + w * t), w * w * t * e)
            }
            Regime::Over { slow, fast } => {
                let a = exp(-slow * t);
                let b = exp(-fast * t);
                (
                    (fast * a - slow * b) / (fast - slow),
                    slow * fast * (a - b) / (fast - slow),
                )
            }
        };
        SpringSample {
            position: 1.0 - error,
            velocity,
        }
    }
}

impl Response {
    /// The offset from the target and velocity `t` seconds after being
    /// let go `offset` away, moving at `velocity`: the response from rest
    /// scaled by the offset, plus the response to a unit push scaled by
    /// the velocity.
    fn moving(
        self,
        t: f64,
        offset: f64,
        velocity: f64,
    ) -> (f64, f64) {
        let w = self.frequency;
        // From rest: error `a`, its rate `da`; from a push: `b`, `db`.
        let (a, da, b, db) = match self.regime {
            Regime::Under { decay, angular } => {
                let e = exp(-decay * t);
                let (sin, cos) = (sin(angular * t), cos(angular * t));
                let s = sin / angular;
                (
                    e * (cos + decay * s),
                    -e * w * w * s,
                    e * s,
                    e * (cos - decay * s),
                )
            }
            Regime::Critical => {
                let e = exp(-w * t);
                (
                    e * (1.0 + w * t),
                    -w * w * t * e,
                    t * e,
                    e * (1.0 - w * t),
                )
            }
            Regime::Over { slow, fast } => {
                let (x, y) = (exp(-slow * t), exp(-fast * t));
                let span = fast - slow;
                (
                    (fast * x - slow * y) / span,
                    slow * fast * (y - x) / span,
                    (x - y) / span,
                    (fast * y - slow * x) / span,
                )
            }
        };
        (offset * a + velocity * b, offset * da + velocity * db)
    }
}

fn bounce_ratio(bounce: f64) -> Result<f64, SpringError> {
    if !bounce.is_finite() || !(-1.0..=1.0).contains(&bounce) {
        return Err(SpringError::InvalidParameter(
            "bounce (expected -1 <= bounce <= 1)",
        ));
    }
    Ok(if bounce < 0.0 {
        1.0 / (1.0 + bounce).max(0.05)
    } else {
        (1.0 - bounce).max(0.05)
    })
}

fn timed_curve(s: TimedSpring) -> Result<SpringCurve, SpringError> {
    let seconds = s.duration.as_secs_f64();
    positive(seconds, "timed duration")?;
    if seconds > MAX_SECONDS {
        return Err(SpringError::UnrepresentableTiming);
    }
    positive(s.rest.delta, "rest delta")?;
    positive(s.rest.speed, "rest speed")?;
    let ratio = bounce_ratio(s.bounce)?;
    let unit = Response::new(1.0, ratio)?;

    // Solve in dimensionless phase = frequency * duration. These analytical
    // envelopes bound error and speed for the entire tail, avoiding a false
    // finish at a target crossing. Start where BOTH bounds decrease with phase.
    // Frequency is calibrated once; playback keeps the ordinary response.
    let start = match unit.regime {
        Regime::Under { decay, .. } => 2.0 / decay,
        Regime::Critical => 2.0,
        Regime::Over { slow, .. } => 2.0 / slow,
    };
    let delta = s.rest.delta.min(TIMED_MAX_REST_DELTA);
    let phase = first_match(
        |phase| {
            let (error, speed) = rest_envelope(unit, phase);
            phase >= start
                && error <= delta
                && speed * (phase / seconds) <= s.rest.speed
        },
        start,
        f64::MAX,
    )?;
    let response = Response::new(phase / seconds, ratio)?;
    Ok(SpringCurve {
        response,
        duration: s.duration,
    })
}

/// Tail bounds for a unit-frequency response: displacement error and speed.
/// Polynomial bounds stay continuous near critical damping; amplitude bounds
/// tighten them away from critical. No per-frame use of these envelopes.
fn rest_envelope(unit: Response, phase: f64) -> (f64, f64) {
    let (decay, error, speed) = match unit.regime {
        Regime::Under { decay, angular } => (
            decay,
            (1.0 + decay * phase).min(1.0 / angular),
            phase.min(1.0 / angular),
        ),
        Regime::Critical => (1.0, 1.0 + phase, phase),
        Regime::Over { slow, fast } => (
            slow,
            (1.0 + slow * phase).min(fast / (fast - slow)),
            phase.min(1.0 / (fast - slow)),
        ),
    };
    let envelope = exp(-decay * phase);
    (error * envelope, speed * envelope)
}

fn positive(
    value: f64,
    name: &'static str,
) -> Result<(), SpringError> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(SpringError::InvalidParameter(name))
    }
}
fn first_time(
    test: impl Fn(f64) -> bool,
    upper: f64,
) -> Result<f64, SpringError> {
    first_match(test, upper, MAX_SECONDS)
}

fn first_match(
    test: impl Fn(f64) -> bool,
    upper: f64,
    limit: f64,
) -> Result<f64, SpringError> {
    let mut hi = upper.min(limit);
    if !hi.is_finite() || hi <= 0.0 {
        return Err(SpringError::UnrepresentableTiming);
    }
    while !test(hi) {
        if hi >= limit {
            return Err(SpringError::UnrepresentableTiming);
        }
        hi = (hi * 2.0).min(limit);
    }
    let mut lo = 0.0;
    for _ in 0..64 {
        let mid = (lo + hi) * 0.5;
        if test(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Ok(hi)
}
macro_rules! math {
    ($($name:ident),*) => {
        $(
            fn $name(value: f64) -> f64 {
                #[cfg(feature = "std")]
                { value.$name() }
                #[cfg(not(feature = "std"))]
                { libm::$name(value) }
            }
        )*
    };
}
math!(sqrt, exp, sin, cos);

/// Opt-in for continuous values whose interpolation supports spring overshoot.
/// The marker permits downstream implementations for foreign geometry types.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be animated with a spring",
    label = "`{Self}` does not implement `SpringValue`",
    note = "springs overshoot their target, so only continuous values that stay valid past it (scalars, points, vectors, sizes) opt in",
    note = "use a tween instead, e.g. `.over(duration)` / `.ease(...)`"
)]
pub trait SpringValue<M>:
    crate::interpolation::Interpolation<M>
{
}
impl SpringValue<()> for f32 {}
impl SpringValue<()> for f64 {}
