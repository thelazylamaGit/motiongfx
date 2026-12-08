//! Actions on overlapping field paths of one subject: non-conflicting
//! ones compose through baking, conflicting ones drop the earlier at
//! compile.

use motiongfx::prelude::*;
use motiongfx::track::{chain, delay};

mod common;
use common::{
    CUBE, Transform, Vec3, World, lerp_f32, lerp_vec3, sample_at,
    world_starting_at,
};

#[test]
fn held_aliases_are_restored_when_seeking_in_either_direction() {
    let mut registry = Registry::new();
    let mut builder = registry.create_builder::<World>();
    let part = builder
        .act_builder(CUBE, path!(Transform.translation.x), |_| 6.0)
        .with_interp(lerp_f32)
        .play(s(1));
    let whole = builder
        .act_builder(CUBE, path!(Transform.translation), |_| Vec3 {
            x: 10.0,
            y: 20.0,
            z: 30.0,
        })
        .with_interp(lerp_vec3)
        .play(s(1));
    let later_part = builder
        .act_builder(CUBE, path!(Transform.translation.x), |_| 40.0)
        .with_interp(lerp_f32)
        .play(s(1));
    let sibling = builder
        .act_builder(CUBE, path!(Transform.translation.y), |_| 50.0)
        .with_interp(lerp_f32)
        .play(s(1));
    let track = chain([
        part,
        whole,
        delay(s(1), later_part),
        delay(s(1), sibling),
        delay(s(1), TrackFragment::default()),
    ]);
    let mut timeline = builder.compile(track.compile());
    let mut world = world_starting_at(Vec3::default());
    timeline.bake_actions(&registry, &world);

    // Include holds after both the parent and child writes, then revisit
    // them backwards and out of order. Held siblings must survive too.
    let times = [
        cs(50),
        cs(150),
        cs(250),
        cs(350),
        cs(450),
        cs(550),
        cs(650),
    ];
    let expected =
        times.map(|time| sample_at(&mut timeline, &mut world, time));
    for index in [6, 5, 4, 3, 2, 1, 0, 4, 2, 6, 1, 5, 3] {
        assert_eq!(
            sample_at(&mut timeline, &mut world, times[index]),
            expected[index],
            "seek to {:?}",
            times[index],
        );
    }
    sample_at(&mut timeline, &mut world, cs(250));
    sample_at(&mut timeline, &mut world, cs(260));
    assert_eq!(timeline.queued_len(), 0, "a hold needs no writes");
}

/// `translation.x` then a chained (non-overlapping) whole
/// `translation`. The second action bakes its start from the composed
/// `x`, so `x` eases from 6, not from the initial 0.
#[test]
fn sub_field_then_whole_field_composes() {
    let mut registry = Registry::new();
    let mut builder = registry.create_builder::<World>();

    let track = [
        builder
            .act_builder(CUBE, path!(Transform.translation.x), |_| {
                6.0
            })
            .with_interp(lerp_f32)
            .play(s(2)),
        builder
            .act_builder(CUBE, path!(Transform.translation), |_| {
                Vec3 {
                    x: 3.0,
                    y: 1.0,
                    z: 2.0,
                }
            })
            .with_interp(lerp_vec3)
            .play(s(2)),
    ]
    .ord_chain();

    let mut timeline = builder.compile(track.compile());
    let mut world = world_starting_at(Vec3 {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    });
    timeline.bake_actions(&registry, &world);

    // Step past `translation.x` so only the whole-`translation` clip
    // is live, then land halfway through it.
    sample_at(&mut timeline, &mut world, cs(210));
    let translation = sample_at(&mut timeline, &mut world, s(3));

    assert!(
        (translation.x - 4.5).abs() < 1e-3,
        "x should ease 6 -> 3, got {}",
        translation.x,
    );
}

/// Whole `translation` then a chained `translation.x`. `translation.x`
/// bakes its start from where `translation` left `x`.
#[test]
fn whole_field_then_sub_field_composes() {
    let mut registry = Registry::new();
    let mut builder = registry.create_builder::<World>();

    let track = [
        builder
            .act_builder(CUBE, path!(Transform.translation), |_| {
                Vec3 {
                    x: 5.0,
                    y: 5.0,
                    z: 5.0,
                }
            })
            .with_interp(lerp_vec3)
            .play(s(2)),
        builder
            .act_builder(CUBE, path!(Transform.translation.x), |_| {
                9.0
            })
            .with_interp(lerp_f32)
            .play(s(2)),
    ]
    .ord_chain();

    let mut timeline = builder.compile(track.compile());
    let mut world = world_starting_at(Vec3::default());
    timeline.bake_actions(&registry, &world);

    sample_at(&mut timeline, &mut world, cs(210));
    let translation = sample_at(&mut timeline, &mut world, s(3));

    assert!(
        (translation.x - 7.0).abs() < 1e-3,
        "x should ease 5 -> 9, got {}",
        translation.x,
    );
    assert!(
        (translation.y - 5.0).abs() < 1e-3
            && (translation.z - 5.0).abs() < 1e-3,
        "y and z hold where `translation` left them, got {translation:?}",
    );
}

/// A seek that lands inside a later `translation.x` clip while the
/// earlier whole-`translation` clip resolves to its end in the same
/// pass. The `x` slide is newer and wins, whichever pipeline samples
/// first.
#[test]
fn boundary_crossing_seek_applies_child_alias_last() {
    let mut registry = Registry::new();
    let mut builder = registry.create_builder::<World>();

    let track = [
        builder
            .act_builder(CUBE, path!(Transform.translation), |_| {
                Vec3 {
                    x: 2.0,
                    y: 5.0,
                    z: 5.0,
                }
            })
            .with_interp(lerp_vec3)
            .play(s(2)),
        builder
            .act_builder(CUBE, path!(Transform.translation.x), |_| {
                9.0
            })
            .with_interp(lerp_f32)
            .play(s(2)),
    ]
    .ord_chain();

    let mut timeline = builder.compile(track.compile());
    let mut world = world_starting_at(Vec3::default());
    timeline.bake_actions(&registry, &world);

    // From t = 0 straight to t = 3: past the whole-`translation` clip
    // [0, 2] (-> its end) and halfway through `translation.x` [2, 4].
    let translation = sample_at(&mut timeline, &mut world, s(3));

    assert!(
        (translation.x - 5.5).abs() < 1e-3,
        "x eases 2 -> 9 and is not clobbered by `translation`'s end, got {}",
        translation.x,
    );
    assert!(
        (translation.y - 5.0).abs() < 1e-3
            && (translation.z - 5.0).abs() < 1e-3,
        "y and z hold where `translation` ended, got {translation:?}",
    );
}

/// `translation.x` and `translation.y` fully overlap in time but do
/// not alias, so both run.
#[test]
fn sibling_sub_fields_do_not_conflict() {
    let mut registry = Registry::new();
    let mut builder = registry.create_builder::<World>();

    let track = [
        builder
            .act_builder(CUBE, path!(Transform.translation.x), |_| {
                6.0
            })
            .with_interp(lerp_f32)
            .play(s(4)),
        builder
            .act_builder(CUBE, path!(Transform.translation.y), |_| {
                8.0
            })
            .with_interp(lerp_f32)
            .play(s(4)),
    ]
    .ord_all();

    let mut timeline = builder.compile(track.compile());
    let mut world = world_starting_at(Vec3::default());
    timeline.bake_actions(&registry, &world);

    let translation = sample_at(&mut timeline, &mut world, s(2));

    assert!(
        (translation.x - 3.0).abs() < 1e-3,
        "x eases 0 -> 6: {}",
        translation.x,
    );
    assert!(
        (translation.y - 4.0).abs() < 1e-3,
        "y eases 0 -> 8: {}",
        translation.y,
    );
}

/// Whole `translation` then an overlapping `translation.x`. The
/// `translation` clip is dropped at compile, so only the `x` slide
/// runs and `y`/`z` never move.
#[test]
fn overlapping_whole_and_sub_field_drops_the_earlier() {
    let mut registry = Registry::new();
    let mut builder = registry.create_builder::<World>();

    let track = [
        builder
            .act_builder(CUBE, path!(Transform.translation), |_| {
                Vec3 {
                    x: 5.0,
                    y: 5.0,
                    z: 5.0,
                }
            })
            .with_interp(lerp_vec3)
            .play(s(4)),
        builder
            .act_builder(CUBE, path!(Transform.translation.x), |_| {
                9.0
            })
            .with_interp(lerp_f32)
            .play(s(2)),
    ]
    .ord_flow(s(1));

    let mut timeline = builder.compile(track.compile());
    let mut world = world_starting_at(Vec3::default());
    timeline.bake_actions(&registry, &world);

    // The surviving `translation.x` clip is [1, 3]; halfway is t = 2.
    let translation = sample_at(&mut timeline, &mut world, s(2));

    assert!(
        (translation.x - 4.5).abs() < 1e-3,
        "x eases 0 -> 9: {}",
        translation.x,
    );
    assert!(
        translation.y == 0.0 && translation.z == 0.0,
        "`translation`'s y/z motion was dropped, got {translation:?}",
    );
}
