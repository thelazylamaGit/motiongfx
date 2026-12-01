//! Fixed targets: `TimelineBuilder::to` animates like the equivalent
//! closure passed to `act`, without allocating for the target.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use motiongfx::prelude::*;
use motiongfx::track::{all, delay};

mod common;
use common::{
    CUBE, Transform, Vec3, World, lerp_f32, lerp_vec3, sample_at,
    world_starting_at,
};

/// Counts allocations per thread, so a test can tell how many building
/// took while other tests run on other threads.
struct Counting;

thread_local! {
    // `const` so reading it never allocates inside the allocator.
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: forwards every call to the system allocator unchanged; the
// counter has no effect on the memory handed out.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        // SAFETY: the caller upholds `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller upholds `dealloc`'s contract.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

const TARGET: Vec3 = Vec3 {
    x: 10.0,
    y: 0.0,
    z: 0.0,
};

#[test]
fn to_animates_like_the_equivalent_closure() {
    let samples = |fixed: bool| {
        let mut registry = Registry::new();
        let mut b = registry.create_builder::<World>();
        let path = path!(Transform.translation);
        let action = if fixed {
            b.to_builder(CUBE, path, TARGET)
        } else {
            b.act_builder(CUBE, path, |_| TARGET)
        };
        let fragment = action.with_interp(lerp_vec3).play(s(2));
        let mut timeline = b.compile(fragment.compile());
        let mut world = world_starting_at(Vec3::default());
        timeline.bake_actions(&registry, &world);
        [s(2), s(1), s(0)].map(|time| {
            sample_at(&registry, &mut timeline, &mut world, time)
        })
    };
    assert_eq!(samples(true), samples(false));
    assert_eq!(samples(true)[1].x, 5.0);
}

#[test]
fn to_works_with_interrupts_and_returns() {
    // Two flashes of x made with `to`, the second retriggering halfway
    // through the first: back to the start value.
    let mut registry = Registry::new();
    let mut b = registry.create_builder::<World>();
    let flash = |b: &mut TimelineBuilder<'_, World>| {
        let path = path!(Transform.translation.x);
        let out = b
            .to_builder(CUBE, path, 10.0)
            .with_interp(lerp_f32)
            .play(s(1));
        let back = b
            .back_builder(CUBE, path)
            .with_interp(lerp_f32)
            .play(s(1));
        out.with_back(back).interrupting()
    };
    let first = flash(&mut b);
    let second = delay(ms(500), flash(&mut b));
    let mut timeline = b.compile(all([first, second]).compile());
    let mut world = world_starting_at(Vec3 {
        x: 1.0,
        ..Vec3::default()
    });
    timeline.bake_actions(&registry, &world);
    let mut x = |time| {
        sample_at(&registry, &mut timeline, &mut world, time).x
    };
    assert_eq!(x(ms(1500)), 10.0);
    assert_eq!(x(ms(2500)), 1.0);
}

/// Allocations made while adding `count` actions to a builder whose
/// storage has already grown to fit them.
fn allocations_to_add(count: u32, fixed: bool) -> usize {
    let mut registry = Registry::new();
    let mut b = registry.create_builder::<World>();
    let path = path!(Transform.translation);
    // One action per subject first, so every column and registry entry
    // already exists and only the targets differ below.
    let mut warm = Vec::with_capacity(count as usize);
    for subject in 0..count {
        warm.push(
            b.to_builder(subject, path, TARGET)
                .with_interp(lerp_vec3)
                .play(s(1)),
        );
    }

    let before = ALLOCATIONS.get();
    for subject in 0..count {
        // A value computed at runtime, as authored targets are.
        let target = Vec3 {
            x: subject as f32,
            ..TARGET
        };
        let action = if fixed {
            b.to_builder(subject, path, target)
        } else {
            b.act_builder(subject, path, move |_| target)
        };
        let _ = action.id();
    }
    ALLOCATIONS.get() - before
}

#[test]
fn a_fixed_target_allocates_nothing_a_captured_closure_does() {
    const COUNT: u32 = 256;
    let closures = allocations_to_add(COUNT, false);
    let fixed = allocations_to_add(COUNT, true);
    // Storage can still grow while adding, equally for both; each
    // captured closure is also boxed.
    assert!(
        closures >= fixed + COUNT as usize,
        "closures: {closures} allocations, fixed: {fixed}",
    );
}
