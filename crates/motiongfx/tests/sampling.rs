//! Sampling through the samplers `bake_actions` resolves: one per
//! action, however many tracks play it, and rebuilt by every bake.

use motiongfx::prelude::*;
use motiongfx::track::TrackList;

mod common;
use common::{CUBE, Transform, Vec3, World, lerp_vec3, sample_at};

/// A timeline whose track moves the cube to x = 10 over 2 s, played
/// `copies` times in a row by cloning the track.
fn timeline(
    registry: &mut Registry,
    copies: usize,
) -> Timeline<World> {
    let mut builder = registry.create_builder::<World>();
    let track = builder
        .act_builder(CUBE, path!(Transform.translation), |_| Vec3 {
            x: 10.0,
            ..Default::default()
        })
        .with_interp(lerp_vec3)
        .play(s(2))
        .compile();
    let tracks = TrackList::collect(vec![track; copies])
        .expect("at least one copy");
    builder.compile(tracks)
}

fn assert_x(actual: Vec3, expected: f32, what: &str) {
    assert!(
        (actual.x - expected).abs() < 1e-3,
        "{what}: x = {}, expected {expected}",
        actual.x
    );
}

/// A cloned track plays the same action as the original: both tracks
/// must sample it, though only one sampler holds its segment.
#[test]
fn an_action_in_two_tracks_samples_in_both() {
    let mut registry = Registry::new();
    let mut timeline = timeline(&mut registry, 2);
    let mut world = common::world_starting_at(Vec3::default());
    timeline.bake_actions(&registry, &world);

    assert_x(
        sample_at(&mut timeline, &mut world, s(1)),
        5.0,
        "first track",
    );
    timeline.set_target_track(1);
    assert_x(
        sample_at(&mut timeline, &mut world, s(1)),
        5.0,
        "second track",
    );
}

/// Baking again rebuilds every sampler from freshly baked segments.
#[test]
fn baking_twice_samples_the_same() {
    let mut registry = Registry::new();
    let mut timeline = timeline(&mut registry, 1);
    let mut world = common::world_starting_at(Vec3::default());
    timeline.bake_actions(&registry, &world);
    timeline.bake_actions(&registry, &world);

    assert_x(
        sample_at(&mut timeline, &mut world, s(1)),
        5.0,
        "midway",
    );
    assert_x(sample_at(&mut timeline, &mut world, s(2)), 10.0, "end");
}
