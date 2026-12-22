use core::time::Duration;
use motiongfx_interp::spring::{
    Spring, SpringCurve, SpringError, presets,
};
fn time(seconds: f64) -> Duration {
    Duration::from_secs_f64(seconds)
}

#[test]
fn all_damping_regimes_satisfy_the_oscillator_equation_and_velocity()
{
    // Under, critically and over damped, and either side of critical.
    for bounce in [0.7, 0.0, -0.375, 5e-7, -5e-7] {
        let ratio = if bounce < 0.0 {
            1.0 / (1.0 + bounce)
        } else {
            1.0 - bounce
        };
        // Unit mass: damping coefficient 2 * ratio * sqrt(stiffness).
        let damping = 20.0 * ratio;
        let curve =
            Spring::physical(100.0).bounce(bounce).prepare().unwrap();
        for t in [0.02, 0.1, 0.3] {
            let h = 0.0001;
            let a = curve.sample(time(t - h));
            let b = curve.sample(time(t));
            let c = curve.sample(time(t + h));
            let derivative = (c.position - a.position) / (2.0 * h);
            let acceleration = (c.position - 2.0 * b.position
                + a.position)
                / (h * h);
            assert!((derivative - b.velocity).abs() < 0.0001);
            assert!(
                (acceleration
                    + damping * b.velocity
                    + 100.0 * (b.position - 1.0))
                    .abs()
                    < 0.001
            );
        }
    }
}

#[test]
fn stiffness_scales_the_response_in_time() {
    for bounce in [-1.0, -0.5, 0.0, 0.25, 0.8] {
        let reference =
            Spring::physical(100.0).bounce(bounce).prepare().unwrap();
        for scale in [0.1, 1.0, 4.0] {
            // Stiffness k * s^2 runs the same motion s times faster.
            let curve = Spring::physical(100.0 * scale * scale)
                .bounce(bounce)
                .prepare()
                .unwrap();
            for seconds in [0.02, 0.1, 0.3] {
                let actual = curve.sample(time(seconds / scale));
                let expected = reference.sample(time(seconds));
                assert!(
                    (actual.position - expected.position).abs()
                        < 1e-9
                );
                assert!(
                    (actual.velocity - expected.velocity * scale)
                        .abs()
                        < 1e-7
                );
            }
            let peak = (0..=1000)
                .map(|i| {
                    curve
                        .sample(
                            curve
                                .duration()
                                .mul_f64(i as f64 / 1000.0),
                        )
                        .position
                })
                .fold(0.0, f64::max);
            assert_eq!(peak > 1.00001, bounce > 0.0);
        }
    }
}

#[test]
fn settlement_is_finite_exact_repeatable_and_sensitive_to_tolerances()
{
    let loose = Spring::physical(100.0).prepare().unwrap();
    let tight = Spring::physical(100.0)
        .rest_delta(0.00001)
        .rest_speed(0.0001)
        .prepare()
        .unwrap();
    assert!(tight.duration() > loose.duration());
    for curve in [loose, tight] {
        let start = curve.sample(Duration::ZERO);
        assert_eq!(start.position, 0.0);
        assert_eq!(start.velocity, 0.0);
        let a = curve.sample(time(0.2));
        // Sampling keeps no state: a sample elsewhere changes nothing.
        let _elsewhere = curve.sample(time(0.7));
        assert_eq!(a, curve.sample(time(0.2)));
        let before =
            curve.sample(curve.duration() - Duration::from_nanos(2));
        assert!((1.0 - before.position).abs() < 0.0011);
        assert!(before.velocity.abs() < 0.0101);
        assert_eq!(curve.sample(curve.duration()).position, 1.0);
        assert_eq!(curve.sample(Duration::MAX).velocity, 0.0);
    }
}

#[test]
fn invalid_and_non_settling_settings_are_errors_not_non_finite_curves()
 {
    for value in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(Spring::physical(value).prepare().is_err());
        assert!(
            Spring::physical(100.0)
                .rest_delta(value)
                .prepare()
                .is_err()
        );
        assert!(
            Spring::physical(100.0)
                .rest_speed(value)
                .prepare()
                .is_err()
        );
    }
    for value in [-1.1, 1.0001, 2.0, f64::NAN] {
        assert!(
            Spring::physical(100.0).bounce(value).prepare().is_err()
        );
    }
    // Settling in under a nanosecond, or in over an hour.
    assert!(Spring::physical(1e300).prepare().is_err());
    assert!(Spring::physical(1e-12).prepare().is_err());
}

// Keep this type annotation: prepared samplers are Copy and renderer-independent.
const _: fn(SpringCurve) -> SpringCurve = |curve| {
    let _copy = curve;
    curve
};

#[test]
fn response_matches_motion_reference_values() {
    // Zero-velocity samples from Motion's visualDuration=0.5 calibration,
    // which for bounce >= 0 is a unit-mass spring of stiffness
    // (2π / (0.5 * 1.2))², including its high-bounce limit.
    // https://github.com/motiondivision/motion/blob/main/packages/motion-dom/src/animation/generators/spring.ts
    // Compare the analytical trajectory, not Motion's different rest cutoff.
    let stiffness = (core::f64::consts::TAU / 0.6).powi(2);
    for (bounce, seconds, position, velocity) in [
        (0.0, 0.1, 0.2815978300779749, 3.848266303730527),
        (0.0, 0.5, 0.9668147828315378, 0.29178747816808576),
        (0.25, 0.5, 1.025755677380834, -0.09862505641110998),
        (0.7, 0.5, 1.0048520999202661, -2.1916134680143857),
        (0.7, 0.75, 0.9385774941442888, 0.9731169681677445),
        (0.98, 0.5, 0.6530354875339733, -7.01511020012497),
    ] {
        let curve = Spring::physical(stiffness)
            .bounce(bounce)
            .prepare()
            .unwrap();
        let sample = curve.sample(time(seconds));
        assert!(
            (sample.position - position).abs() < 1e-9,
            "bounce {bounce} at {seconds}s"
        );
        assert!(
            (sample.velocity - velocity).abs() < 1e-8,
            "bounce {bounce} at {seconds}s"
        );
    }
}

#[test]
fn timed_springs_fit_rest_tolerances_and_end_at_exact_duration() {
    for seconds in [0.05, 0.5, 2.0] {
        for bounce in [-1.0, -0.6, -1e-8, 0.0, 1e-8, 0.4, 0.9, 0.99] {
            let duration = time(seconds);
            let curve = Spring::timed(duration)
                .bounce(bounce)
                .prepare()
                .unwrap();
            assert_eq!(curve.duration(), duration);
            assert_eq!(curve.sample(Duration::ZERO).position, 0.0);
            assert_eq!(curve.sample(Duration::ZERO).velocity, 0.0);
            // Inspect the unsnapped response just before the end.
            let before =
                curve.sample(duration - Duration::from_nanos(1));
            assert!((1.0 - before.position).abs() <= 0.001001);
            assert!(before.velocity.abs() <= 0.01001);
            assert_eq!(curve.sample(duration).position, 1.0);
            assert_eq!(curve.sample(duration).velocity, 0.0);
            assert_eq!(curve.sample(Duration::MAX).position, 1.0);
            let middle = curve.sample(duration / 2);
            let _end = curve.sample(duration);
            assert_eq!(curve.sample(duration / 2), middle);
            let peak = (0..=2000)
                .map(|i| {
                    curve
                        .sample(duration.mul_f64(i as f64 / 2000.0))
                        .position
                })
                .fold(0.0, f64::max);
            // Very small positive bounce can have imperceptibly small overshoot.
            if bounce >= 0.4 {
                assert!(peak > 1.01);
            }
            if bounce <= 0.0 {
                assert!(peak <= 1.0);
            }
        }
    }
}

#[test]
fn timed_rest_overrides_change_the_response_without_changing_duration()
 {
    let duration = time(0.5);
    for bounce in [-0.6, 0.0, 0.7] {
        let loose =
            Spring::timed(duration).bounce(bounce).prepare().unwrap();
        let tight = Spring::timed(duration)
            .bounce(bounce)
            .rest_delta(1e-6)
            .rest_speed(1e-5)
            .prepare()
            .unwrap();
        assert_eq!(tight.duration(), loose.duration());
        let before = tight.sample(duration - Duration::from_nanos(1));
        assert!((1.0 - before.position).abs() <= 1.001e-6);
        assert!(before.velocity.abs() <= 1.001e-5);
        assert_ne!(
            tight.sample(duration / 8),
            loose.sample(duration / 8)
        );
    }
    assert!(Spring::timed(Duration::ZERO).prepare().is_err());
    assert!(Spring::timed(time(3601.0)).prepare().is_err());
    for value in [-1.1, 1.0001, f64::NAN, f64::INFINITY] {
        assert!(
            Spring::timed(duration).bounce(value).prepare().is_err()
        );
    }
    for value in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(
            Spring::timed(duration)
                .rest_delta(value)
                .prepare()
                .is_err()
        );
        assert!(
            Spring::timed(duration)
                .rest_speed(value)
                .prepare()
                .is_err()
        );
    }
}

#[test]
fn maximum_bounce_is_valid_and_uses_the_finite_damping_limit() {
    for (maximum, limited) in [
        (
            Spring::physical(100.0).bounce(1.0).prepare().unwrap(),
            Spring::physical(100.0).bounce(0.99).prepare().unwrap(),
        ),
        (
            Spring::timed(time(0.65)).bounce(1.0).prepare().unwrap(),
            Spring::timed(time(0.65)).bounce(0.99).prepare().unwrap(),
        ),
    ] {
        assert_eq!(maximum, limited);
        assert!(maximum.duration() > Duration::ZERO);
        assert_eq!(maximum.sample(maximum.duration()).position, 1.0);
        assert_eq!(maximum.sample(maximum.duration()).velocity, 0.0);
    }
}

#[test]
fn accessors_return_the_settings() {
    let timed = Spring::timed(time(0.65)).bounce(0.65);
    assert_eq!(timed.duration(), time(0.65));
    assert_eq!(timed.prepare().unwrap().duration(), timed.duration());
    assert_eq!(
        Spring::physical(250.0).bounce(0.1).stiffness(),
        250.0
    );
}

#[test]
fn presets_swing_like_apples_and_settle_as_documented() {
    for (preset, bounce, settles) in [
        (presets::SMOOTH, 0.0, 0.78),
        (presets::SNAPPY, 0.15, 0.75),
        (presets::BOUNCY, 0.3, 0.87),
    ] {
        // One swing in 0.5 s: stiffness (2π / 0.5)².
        let stiffness = (core::f64::consts::TAU / 0.5).powi(2);
        assert!((preset.stiffness() - stiffness).abs() < 1e-9);
        assert_eq!(
            preset,
            Spring::physical(stiffness).bounce(bounce)
        );
        let duration = preset.prepare().unwrap().duration();
        assert!(
            (duration.as_secs_f64() - settles).abs() < 0.01,
            "documented {settles}s, settles in {duration:?}"
        );
    }
}

#[test]
fn a_spring_let_go_moving_follows_the_oscillator_equation() {
    for bounce in [0.7, 0.0, -0.375, 5e-7, -5e-7] {
        let ratio = if bounce < 0.0 {
            1.0 / (1.0 + bounce)
        } else {
            1.0 - bounce
        };
        let damping = 20.0 * ratio;
        let curve =
            Spring::physical(100.0).bounce(bounce).prepare().unwrap();
        // Away from the target and moving either way, or only moving.
        for (offset, velocity) in [
            (30.0, 0.0),
            (30.0, 400.0),
            (-12.0, 900.0),
            (0.0, -250.0),
        ] {
            let spring =
                curve.moving(offset, velocity, 0.25, 4.0).unwrap();
            let start = spring.sample(Duration::ZERO);
            assert!((start.offset - offset).abs() < 1e-9);
            assert!((start.velocity - velocity).abs() < 1e-9);
            for t in [0.02, 0.1, 0.3] {
                let h = 0.0001;
                let a = spring.sample(time(t - h));
                let b = spring.sample(time(t));
                let c = spring.sample(time(t + h));
                let derivative = (c.offset - a.offset) / (2.0 * h);
                let acceleration =
                    (c.offset - 2.0 * b.offset + a.offset) / (h * h);
                assert!((derivative - b.velocity).abs() < 0.01);
                assert!(
                    (acceleration
                        + damping * b.velocity
                        + 100.0 * b.offset)
                        .abs()
                        < 0.1,
                );
            }
        }
    }
}

#[test]
fn a_spring_let_go_moving_settles_within_its_tolerances_and_stays() {
    let curve = presets::SMOOTH.prepare().unwrap();
    let spring = curve.moving(100.0, -2_000.0, 0.25, 4.0).unwrap();
    let end = spring.duration().as_secs_f64();
    assert!(end > 0.0 && end < 2.0, "{end}");
    // Just before its end it is already within them.
    let before = spring.sample(time(end * 0.999));
    assert!(
        before.offset.abs() <= 0.25 && before.velocity.abs() <= 4.0
    );
    let early = spring.sample(time(end * 0.5));
    assert!(early.offset.abs() > 0.25 || early.velocity.abs() > 4.0);
    let after = spring.sample(spring.duration());
    assert_eq!((after.offset, after.velocity), (0.0, 0.0));
    // Thrown hard, it settles later; at rest on the target, at once.
    let harder = curve.moving(100.0, -8_000.0, 0.25, 4.0).unwrap();
    assert!(harder.duration() > spring.duration());
    let still = curve.moving(0.1, 1.0, 0.25, 4.0).unwrap();
    assert_eq!(still.duration(), Duration::ZERO);
    // From rest it is the prepared response, scaled.
    let rest = curve.moving(1.0, 0.0, 0.001, 0.01).unwrap();
    for t in [0.05, 0.2, 0.4] {
        let scaled = 1.0 - rest.sample(time(t)).offset;
        assert!(
            (scaled - curve.sample(time(t)).position).abs() < 1e-12
        );
    }
}

#[test]
fn a_spring_let_go_needs_finite_state_and_positive_tolerances() {
    let curve = presets::SMOOTH.prepare().unwrap();
    for (offset, velocity, delta, speed) in [
        (f64::NAN, 0.0, 0.25, 4.0),
        (1.0, f64::INFINITY, 0.25, 4.0),
        (1.0, 0.0, 0.0, 4.0),
        (1.0, 0.0, 0.25, -1.0),
    ] {
        let error =
            curve.moving(offset, velocity, delta, speed).unwrap_err();
        assert!(matches!(error, SpringError::InvalidParameter(_)));
    }
}
