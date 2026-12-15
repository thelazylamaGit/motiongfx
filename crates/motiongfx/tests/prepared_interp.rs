//! Prepared interpolation: `ActionBuilder::with_prepared_interp` works
//! out an action's path once per bake from its start and end, and
//! samples it with the action's ease or spring like any interpolation.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use motiongfx::prelude::*;
use motiongfx::track::delay;

mod common;
use common::{
    CUBE, Transform, Vec3, World, lerp_f32, sample_at,
    world_starting_at,
};

/// A geometric path from `start` to `end`: halfway from 1 to 100 is 10,
/// which no interpolation function of `t` alone can give without
/// working out the ratio on every sample.
fn geometric(
    &start: &f32,
    &end: &f32,
) -> impl Fn(f32) -> f32 + use<> {
    let ratio = end / start;
    move |t| start * ratio.powf(t)
}

/// A linear path, prepared, to compare against [`lerp_f32`].
fn linear(&start: &f32, &end: &f32) -> impl Fn(f32) -> f32 + use<> {
    move |t| start + (end - start) * t
}

/// An action changing `translation.x` to `target`, before its
/// interpolation is set.
fn to_x<'b>(
    b: &'b mut TimelineBuilder<'_, World>,
    target: f32,
) -> ActionBuilder<'b, f32> {
    b.act_builder(CUBE, path!(Transform.translation.x), move |_| {
        target
    })
}

/// Compiles `build`'s fragment and bakes it from x = `start`.
fn bake(
    start: f32,
    build: impl FnOnce(&mut TimelineBuilder<'_, World>) -> TrackFragment,
) -> (Registry, Timeline<World>, World) {
    let mut registry = Registry::new();
    let mut b = registry.create_builder::<World>();
    let fragment = build(&mut b);
    let mut timeline = b.compile(fragment.compile());
    let world = world_starting_at(Vec3 {
        x: start,
        ..Vec3::default()
    });
    timeline.bake_actions(&registry, &world);
    (registry, timeline, world)
}

/// Samples each `(seconds, x)` in order, so later entries check
/// backward seeks.
fn check(
    timeline: &mut Timeline<World>,
    world: &mut World,
    expected: &[(f32, f32)],
) {
    for &(seconds, x) in expected {
        let time = Duration::from_secs_f32(seconds);
        let sampled = sample_at(timeline, world, time).x;
        assert!(
            (sampled - x).abs() < 1e-3,
            "at {seconds}s: {sampled}, expected {x}"
        );
    }
}

#[test]
fn a_prepared_path_is_prepared_once_per_bake_and_seeks_both_ways() {
    let prepared = Arc::new(AtomicUsize::new(0));
    let (registry, mut timeline, mut world) = bake(1.0, |b| {
        let prepared = Arc::clone(&prepared);
        to_x(b, 100.0)
            .with_prepared_interp(move |start, end| {
                prepared.fetch_add(1, Ordering::Relaxed);
                geometric(start, end)
            })
            .play(s(2))
    });

    check(
        &mut timeline,
        &mut world,
        &[
            (1.0, 10.0),
            (2.0, 100.0),
            (0.5, 10f32.sqrt()),
            (0.0, 1.0),
            (1.5, 1000f32.sqrt()),
        ],
    );
    assert_eq!(prepared.load(Ordering::Relaxed), 1);

    let unbaked = world_starting_at(Vec3 {
        x: 1.0,
        ..Vec3::default()
    });
    timeline.bake_actions(&registry, &unbaked);
    assert_eq!(prepared.load(Ordering::Relaxed), 2);
}

#[test]
fn a_prepared_path_takes_the_actions_ease() {
    let (_, mut timeline, mut world) = bake(0.0, |b| {
        to_x(b, 10.0)
            .with_prepared_interp(linear)
            .with_ease(ease::quad::ease_in)
            .play(s(1))
    });

    // quad::ease_in(0.5) == 0.25.
    check(&mut timeline, &mut world, &[(0.5, 2.5)]);
}

#[test]
fn a_sprung_prepared_path_matches_a_sprung_interpolation() {
    let spring = Spring::physical(100.0).bounce(0.7);
    let (_, mut prepared, mut prepared_world) = bake(0.0, |b| {
        to_x(b, 10.0)
            .with_prepared_interp(linear)
            .with_spring(spring)
            .play()
    });
    let (_, mut interp, mut interp_world) = bake(0.0, |b| {
        to_x(b, 10.0)
            .with_interp(lerp_f32)
            .with_spring(spring)
            .play()
    });

    let mut overshot = false;
    for millis in [100, 200, 300, 450, 600, 150, 0] {
        let time = ms(millis);
        let x = sample_at(&mut prepared, &mut prepared_world, time).x;
        let expected =
            sample_at(&mut interp, &mut interp_world, time).x;
        assert!(
            (x - expected).abs() < 1e-5,
            "{time:?}: {x}, {expected}"
        );
        overshot |= x > 10.0;
    }
    // The prepared path is sampled past 1 where the spring overshoots.
    assert!(overshot, "the spring never overshot the target");
}

#[test]
fn a_return_prepares_from_its_own_segment() {
    let segments = Arc::new(Mutex::new(Vec::new()));
    let (_, mut timeline, mut world) = bake(1.0, |b| {
        let out = to_x(b, 10.0).with_interp(lerp_f32).play(s(1));
        let segments = Arc::clone(&segments);
        let back = b
            .back_builder(CUBE, path!(Transform.translation.x))
            .with_prepared_interp(move |start: &f32, end: &f32| {
                segments
                    .lock()
                    .expect("lock poisoned")
                    .push((*start, *end));
                geometric(start, end)
            })
            .play(s(1));
        out.with_back(back)
    });

    assert_eq!(
        *segments.lock().expect("lock poisoned"),
        [(10.0, 1.0)]
    );
    check(
        &mut timeline,
        &mut world,
        &[(1.5, 10f32.sqrt()), (2.0, 1.0), (0.5, 5.5)],
    );
}

#[test]
fn a_cut_prepared_clip_hands_over_the_value_it_reached() {
    let (_, mut timeline, mut world) = bake(1.0, |b| {
        // A: 1 -> 16 geometrically over [0, 4]. B: -> 20 over [1, 3],
        // cutting A at 1, where A has reached 16^(1/4) = 2.
        let a =
            to_x(b, 16.0).with_prepared_interp(geometric).play(s(4));
        let b = to_x(b, 20.0).with_interp(lerp_f32).play(s(2));
        [a, delay(s(1), b.interrupting())].ord_all()
    });

    check(
        &mut timeline,
        &mut world,
        &[(0.5, 2f32.sqrt()), (2.0, 11.0), (3.5, 20.0), (1.0, 2.0)],
    );
}

#[test]
fn a_prepared_paths_ends_are_read_when_sampled() {
    // A value its caller only knows after baking, such as a box measured
    // by sampling the baked timeline.
    let later = Arc::new(Mutex::new(0.0f32));
    let read = |later: &Arc<Mutex<f32>>| {
        let later = Arc::clone(later);
        move || *later.lock().expect("lock poisoned")
    };
    let (_, mut timeline, mut world) = bake(1.0, |b| {
        // Jump to the later value at once, hold it for a second, then
        // move from it to 0.
        let hold_at = read(&later);
        let hold = to_x(b, 0.0)
            .with_prepared_interp(move |_: &f32, _: &f32| {
                let hold_at = hold_at.clone();
                move |_: f32| hold_at()
            })
            .play(Duration::ZERO);
        let from = read(&later);
        let leave = to_x(b, 0.0)
            .with_prepared_interp(move |_: &f32, &end: &f32| {
                let from = from.clone();
                move |t: f32| from() + (end - from()) * t
            })
            .play(s(1));
        [hold, delay(s(1), leave)].ord_all()
    });
    *later.lock().expect("lock poisoned") = 40.0;

    check(
        &mut timeline,
        &mut world,
        &[
            (0.5, 40.0),
            (1.5, 20.0),
            (2.0, 0.0),
            (0.5, 40.0),
            (1.0, 40.0),
        ],
    );
}
