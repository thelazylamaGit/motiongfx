//! Entrances: `from` starts an action at a given value instead of where
//! earlier actions left the field, animating back to it. An entrance
//! that is its field's first clip in the timeline also gives the field
//! its value before the clip, through every earlier track.

use std::time::Duration;

use motiongfx::prelude::*;
use motiongfx::track::{Track, all, chain, delay};

mod common;
use common::{
    CUBE, Transform, Vec3, World, lerp_f32, lerp_vec3, sample_at,
    world_starting_at,
};

/// Where the cube's `translation.x` starts in every test.
const START: f32 = 1.0;

fn x_path() -> Path<Transform, f32> {
    path!(Transform.translation.x)
}

/// A linear entrance of `translation.x` from `start` over `duration`.
fn from_x(
    b: &mut TimelineBuilder<'_, World>,
    start: f32,
    duration: Duration,
) -> TrackFragment {
    b.from(CUBE, x_path(), start).play(duration)
}

/// A linear `translation.x` change to `target` over `duration`.
fn to_x(
    b: &mut TimelineBuilder<'_, World>,
    target: f32,
    duration: Duration,
) -> TrackFragment {
    b.to_builder(CUBE, x_path(), target)
        .with_interp(lerp_f32)
        .play(duration)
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
        let sampled = sample_at(&mut timeline, &mut world, time).x;
        assert!(
            (sampled - x).abs() < 1e-4,
            "at {time:?}: {sampled}, expected {x}"
        );
    }
}

#[test]
fn the_first_clip_holds_its_start_until_it_begins() {
    check(
        |b| delay(s(1), from_x(b, 11.0, s(1))),
        &[
            (ms(500), 11.0),
            (ms(1500), 6.0),
            (s(2), START),
            (s(0), 11.0),
        ],
    );
}

#[test]
fn a_later_clip_jumps_to_its_start_and_returns_to_the_value_before() {
    // x goes to 5, then enters again from 0 back to 5.
    check(
        |b| chain([to_x(b, 5.0, s(1)), from_x(b, 0.0, s(1))]),
        &[
            (ms(500), 3.0),
            (ms(990), 4.96),
            (ms(1010), 0.05),
            (ms(1500), 2.5),
            (s(2), 5.0),
            (ms(250), 2.0),
        ],
    );
}

#[test]
fn the_earliest_in_time_holds_whatever_was_built_first() {
    // Built first but later in time: the delayed change doesn't give
    // the field its starting value; the entrance at 0 s does.
    check(
        |b| {
            let later = delay(s(2), to_x(b, 5.0, s(1)));
            all([later, from_x(b, 9.0, s(1))])
        },
        &[(s(0), 9.0), (ms(1500), START), (s(3), 5.0), (s(0), 9.0)],
    );
}

#[test]
fn an_interrupted_entrance_leaves_the_value_it_reached() {
    // The entrance from 0 to 1 is cut halfway by a change to 3.
    check(
        |b| {
            let enter = from_x(b, 0.0, s(1));
            let cut =
                delay(ms(500), to_x(b, 3.0, s(1))).interrupting();
            all([enter, cut])
        },
        &[(ms(500), 0.5), (s(1), 1.75), (ms(1500), 3.0), (s(0), 0.0)],
    );
}

#[test]
fn a_spring_starts_from_the_start() {
    let curve =
        Spring::timed(s(1)).prepare().expect("valid settings");
    check(
        |b| {
            b.from_builder(CUBE, x_path(), 11.0)
                .with_interp(lerp_f32)
                .play_spring(curve)
        },
        &[(s(0), 11.0), (curve.duration(), START), (s(0), 11.0)],
    );
}

/// Bakes `tracks` from x = `START`, then samples each
/// `(track, time, x)` in order.
fn check_tracks(
    build: impl FnOnce(&mut TimelineBuilder<'_, World>) -> Vec<Track>,
    expected: &[(usize, Duration, f32)],
) {
    let mut registry = Registry::new();
    let mut b = registry.create_builder::<World>();
    let tracks = motiongfx::track::TrackList::collect(build(&mut b))
        .expect("at least one track");
    let mut timeline = b.compile(tracks);
    let mut world = world_starting_at(Vec3 {
        x: START,
        ..Vec3::default()
    });
    timeline.bake_actions(&registry, &world);
    for &(track, time, x) in expected {
        timeline.set_target_track(track);
        let sampled = sample_at(&mut timeline, &mut world, time).x;
        assert!(
            (sampled - x).abs() < 1e-4,
            "track {track} at {time:?}: {sampled}, expected {x}"
        );
    }
}

#[test]
fn a_first_entrance_holds_through_earlier_tracks() {
    // Track 0 only moves y; track 1 enters x from 9. Track 0 shows x at
    // 9 whether it is played into or rewound into.
    check_tracks(
        |b| {
            let y = b
                .to_builder(CUBE, path!(Transform.translation.y), 5.0)
                .with_interp(lerp_f32)
                .play(s(1));
            vec![y.compile(), from_x(b, 9.0, s(1)).compile()]
        },
        &[
            (0, ms(500), 9.0),
            (1, ms(500), 5.0),
            (1, s(1), START),
            (0, s(1), 9.0),
            (0, ms(500), 9.0),
        ],
    );
}

#[test]
fn an_entrance_after_an_earlier_track_does_not_hold() {
    // Track 0 slides x to 5; track 1 waits 1 s, then enters from 9. x
    // was changed before, so it doesn't show 9 until the entrance plays.
    // Like every action in a later track, the entrance bakes from the
    // world before the timeline, so it returns to x's original value.
    check_tracks(
        |b| {
            vec![
                to_x(b, 5.0, s(1)).compile(),
                delay(s(1), from_x(b, 9.0, s(1))).compile(),
            ]
        },
        &[
            (0, s(1), 5.0),
            (1, ms(500), 5.0),
            (1, ms(1500), 5.0),
            (1, s(2), START),
            (1, ms(500), START),
            (0, s(1), 5.0),
        ],
    );
}

#[test]
fn a_hold_in_the_current_track_follows_the_playhead() {
    // A hold two tracks ahead stays written while the playhead moves
    // through the tracks before it.
    check_tracks(
        |b| {
            vec![
                wait_track(b),
                wait_track(b),
                delay(ms(500), from_x(b, 9.0, s(1))).compile(),
            ]
        },
        &[
            (0, ms(500), 9.0),
            (1, ms(500), 9.0),
            (2, ms(250), 9.0),
            (2, s(1), 5.0),
            (0, s(0), 9.0),
        ],
    );
}

/// A one-second track that animates nothing the tests read.
fn wait_track(b: &mut TimelineBuilder<'_, World>) -> Track {
    b.to_builder(CUBE, path!(Transform.translation.z), 1.0)
        .with_interp(lerp_f32)
        .play(s(1))
        .compile()
}

#[test]
fn a_whole_vector_enters_from_its_start() {
    let below = Vec3 {
        x: START,
        y: -40.0,
        z: 0.0,
    };
    let mut registry = Registry::new();
    let mut b = registry.create_builder::<World>();
    let enter = b
        .from_builder(CUBE, path!(Transform.translation), below)
        .with_interp(lerp_vec3)
        .play(s(1));
    let mut timeline = b.compile(delay(s(1), enter).compile());
    let mut world = world_starting_at(Vec3 {
        x: START,
        ..Vec3::default()
    });
    timeline.bake_actions(&registry, &world);
    for (time, y) in
        [(ms(500), -40.0), (ms(1500), -20.0), (s(2), 0.0)]
    {
        let sampled = sample_at(&mut timeline, &mut world, time);
        assert_eq!((sampled.x, sampled.y), (START, y), "at {time:?}");
    }
}
