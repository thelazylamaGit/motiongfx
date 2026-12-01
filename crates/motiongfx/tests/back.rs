//! Returns: `TrackFragment::with_back` sends a field back to the value it
//! would have settled at without the fragment, also when the fragment
//! retriggers while an earlier one is still running.

use std::time::Duration;

use motiongfx::prelude::*;
use motiongfx::track::{all, chain, delay};

mod common;
use common::{
    CUBE, Transform, Vec3, World, lerp_f32, lerp_vec3, sample_at,
    world_starting_at,
};

/// Where the cube's `translation.x` starts in every test.
const START: f32 = 1.0;

/// A linear `translation.x` change to `target` over `duration`.
fn slide_x(
    b: &mut TimelineBuilder<'_, World>,
    target: f32,
    duration: Duration,
) -> TrackFragment {
    b.act_builder(CUBE, path!(Transform.translation.x), move |_| {
        target
    })
    .with_interp(lerp_f32)
    .play(duration)
}

/// A linear return of `translation.x` over `duration`.
fn back_x(
    b: &mut TimelineBuilder<'_, World>,
    duration: Duration,
) -> TrackFragment {
    b.back_builder(CUBE, path!(Transform.translation.x))
        .with_interp(lerp_f32)
        .play(duration)
}

/// Out to 10 over 1 s, hold for `hold`, back over 1 s, retriggerable.
fn flash(
    b: &mut TimelineBuilder<'_, World>,
    hold: Duration,
) -> TrackFragment {
    let out =
        chain([slide_x(b, 10.0, s(1)), TrackFragment::silent(hold)]);
    let back = back_x(b, s(1));
    out.with_back(back).interrupting()
}

/// Bakes `fragment` from x = `START`, then samples each `(time, x)` in
/// order, so later entries check backward seeks.
fn check(
    build: impl FnOnce(&mut TimelineBuilder<'_, World>) -> TrackFragment,
    expected: &[(Duration, f32)],
) {
    let mut registry = Registry::new();
    let mut b = registry.create_builder::<World>();
    let fragment = build(&mut b);
    let mut timeline = b.compile(fragment.compile());
    let mut world = world_starting_at(Vec3 {
        x: START,
        ..Vec3::default()
    });
    timeline.bake_actions(&registry, &world);
    for &(time, x) in expected {
        let sampled =
            sample_at(&registry, &mut timeline, &mut world, time).x;
        assert!(
            (sampled - x).abs() < 1e-4,
            "at {time:?}: {sampled}, expected {x}"
        );
    }
}

#[test]
fn returns_to_the_start_value() {
    check(
        |b| flash(b, Duration::ZERO),
        &[
            (s(1), 10.0),
            (ms(1500), 5.5),
            (s(2), START),
            (ms(500), 5.5),
        ],
    );
}

#[test]
fn returns_to_the_start_after_a_relative_change() {
    check(
        |b| {
            let out = b
                .act_builder(
                    CUBE,
                    path!(Transform.translation.x),
                    |x| x + 4.0,
                )
                .with_interp(lerp_f32)
                .play(s(1));
            out.with_back(back_x(b, s(1)))
        },
        &[(s(1), 5.0), (s(2), START), (ms(500), 3.0)],
    );
}

#[test]
fn a_retrigger_while_changing_still_returns_to_the_start() {
    // The first flash is cut at 0.5 s (x = 5.5) and its return dropped.
    check(
        |b| {
            all([
                flash(b, Duration::ZERO),
                delay(ms(500), flash(b, Duration::ZERO)),
            ])
        },
        &[
            (ms(1500), 10.0),
            (ms(2500), START),
            (ms(1000), 7.75),
            (ms(250), 3.25),
        ],
    );
}

#[test]
fn a_retrigger_while_holding_still_returns_to_the_start() {
    // Nothing runs at 1.5 s, but the first flash's pending return is
    // dropped, so the second takes over from it.
    check(
        |b| all([flash(b, s(1)), delay(ms(1500), flash(b, s(1)))]),
        &[(ms(2500), 10.0), (ms(4500), START), (ms(1200), 10.0)],
    );
}

#[test]
fn a_retrigger_while_returning_still_returns_to_the_start() {
    // The first return is cut at 1.5 s, halfway from 10 to 1.
    check(
        |b| {
            all([
                flash(b, Duration::ZERO),
                delay(ms(1500), flash(b, Duration::ZERO)),
            ])
        },
        &[(ms(1500), 5.5), (ms(2500), 10.0), (ms(3500), START)],
    );
}

#[test]
fn repeated_retriggers_return_to_the_start() {
    check(
        |b| {
            all([
                flash(b, Duration::ZERO),
                delay(ms(500), flash(b, Duration::ZERO)),
                delay(ms(1000), flash(b, Duration::ZERO)),
                delay(ms(1700), flash(b, Duration::ZERO)),
            ])
        },
        &[(ms(3700), START), (ms(2700), 10.0), (ms(3700), START)],
    );
}

#[test]
fn cutting_a_plain_change_returns_to_its_target() {
    // A slide to 20 is cut at 1 s by a flash: back to where it was heading.
    check(
        |b| {
            all([
                slide_x(b, 20.0, s(2)),
                delay(s(1), flash(b, Duration::ZERO)),
            ])
        },
        &[(s(1), 10.5), (s(2), 10.0), (s(3), 20.0)],
    );
}

#[test]
fn a_cut_return_behaves_like_any_cut_clip() {
    check(
        |b| {
            all([
                flash(b, Duration::ZERO),
                delay(
                    ms(1500),
                    slide_x(b, -5.0, s(1)).interrupting(),
                ),
            ])
        },
        &[(ms(1500), 5.5), (ms(2500), -5.0), (ms(2000), 0.25)],
    );
}

#[test]
fn a_return_on_an_unchanged_field_stays_put() {
    check(
        |b| {
            let out = TrackFragment::silent(s(1));
            out.with_back(back_x(b, s(1)))
        },
        &[(s(2), START), (ms(500), START)],
    );
}

#[test]
fn nested_returns_each_return_to_their_own_start() {
    // Inner: out to 10 and back to 1. Outer: then to 20, and back to 1.
    check(
        |b| {
            let inner = flash(b, Duration::ZERO);
            let outer = chain([inner, slide_x(b, 20.0, s(1))]);
            outer.with_back(back_x(b, s(1)))
        },
        &[(s(2), START), (s(3), 20.0), (s(4), START), (s(1), 10.0)],
    );
}

#[test]
fn a_spring_return_settles_on_the_start() {
    let settings = Spring::timed(ms(500));
    check(
        |b| {
            let out = slide_x(b, 10.0, s(1));
            let back = b
                .back_builder(CUBE, path!(Transform.translation.x))
                .with_spring::<()>(settings)
                .play();
            out.with_back(back)
        },
        &[(s(1), 10.0), (s(3), START)],
    );
}

#[test]
fn returns_a_whole_vector() {
    let start = Vec3 {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    let mut registry = Registry::new();
    let mut b = registry.create_builder::<World>();
    let path = path!(Transform.translation);
    let out = b
        .act_builder(CUBE, path, |_| Vec3::default())
        .with_interp(lerp_vec3)
        .play(s(1));
    let back =
        b.back_builder(CUBE, path).with_interp(lerp_vec3).play(s(1));
    let mut timeline = b.compile(out.with_back(back).compile());
    let mut world = world_starting_at(start);
    timeline.bake_actions(&registry, &world);
    assert_eq!(
        sample_at(&registry, &mut timeline, &mut world, s(1)),
        Vec3::default()
    );
    assert_eq!(
        sample_at(&registry, &mut timeline, &mut world, s(2)),
        start
    );
}

#[test]
fn returning_a_whole_undoes_an_earlier_change_to_its_part() {
    // `translation.x` changes first, then the whole `translation`: the
    // return goes back to the translation from before both.
    let start = Vec3 {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    let mut registry = Registry::new();
    let mut b = registry.create_builder::<World>();
    let whole = path!(Transform.translation);
    let part = slide_x(&mut b, 10.0, s(1));
    let then_whole = b
        .act_builder(CUBE, whole, |v: &Vec3| Vec3 { y: 20.0, ..*v })
        .with_interp(lerp_vec3)
        .play(s(1));
    let back = b
        .back_builder(CUBE, whole)
        .with_interp(lerp_vec3)
        .play(s(1));
    let mut timeline = b
        .compile(chain([part, then_whole]).with_back(back).compile());
    let mut world = world_starting_at(start);
    timeline.bake_actions(&registry, &world);
    assert_eq!(
        sample_at(&registry, &mut timeline, &mut world, s(3)),
        start
    );
}
