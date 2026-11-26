//! Building, sampling and encoding the two sorting examples, so changes to
//! the timeline, authoring or renderer can be judged on real scenes:
//!
//!   * `sorting`: 64 bars for every algorithm (a few hundred sequences).
//!   * `sorting_counts`: 24 to 1024 bars per algorithm, about 3,800 bars
//!     in all, each a rectangle with its own animated fields (tens of
//!     thousands of sequences, most of them idle at any moment).
//!
//! Measurements, each per scene:
//!
//!   * `build`: author every animation and compile the scene.
//!   * `play`: ten windows of 60 frames at 60 fps, spread evenly over the
//!     scene so most land mid-sort. Each window starts with a jump that
//!     isn't timed. Throughput is per frame.
//!   * `seek`: 64 jumps to seeded random times. Throughput is per seek.
//!   * `encode`: the renderer recording one frame into a `vello::Scene`
//!     (CPU only; no GPU work), at a time mid-way through the scene.
//!
//! `play` against `encode` shows how much of a frame's CPU time sampling
//! takes, which bounds what a faster sampler can save.
//!
//! Run pinned to the performance cores, saving or comparing a baseline:
//!   ./scripts/bench.ps1 -p vello_winit_example --bench sorting -- --save-baseline before
//!   ./scripts/bench.ps1 -p vello_winit_example --bench sorting -- --baseline before

#![allow(
    clippy::duplicate_mod,
    reason = "each example loads its own copy of the shared support files"
)]

use std::hint::black_box;
use std::time::{Duration, Instant};

use criterion::{
    BenchmarkId, Criterion, Throughput, criterion_group,
    criterion_main,
};
use motiongfx_2d::{CompiledScene, Size};
use vello_motiongfx::Renderer;

#[allow(dead_code, reason = "only `build_animation` is used here")]
#[path = "../examples/sorting.rs"]
mod sorting;

#[allow(dead_code, reason = "only `build_animation` is used here")]
#[path = "../examples/sorting_counts.rs"]
mod sorting_counts;

/// Windows per `play` run, and frames per window.
const WINDOWS: u32 = 10;
const FRAMES: u32 = 60;
/// Jumps per `seek` run.
const SEEKS: usize = 64;

type Build = fn() -> CompiledScene;

fn scenes() -> [(&'static str, Build); 2] {
    [
        ("sorting", || {
            sorting::build_animation(&sorting::sine_instrument())
        }),
        ("sorting_counts", || {
            sorting_counts::build_animation(
                &sorting_counts::sine_instrument(),
            )
        }),
    ]
}

/// The first frame of each `play` window, spread evenly over `duration`.
fn window_starts(
    duration: Duration,
) -> impl Iterator<Item = Duration> {
    (0..WINDOWS).map(move |window| {
        duration * (2 * window + 1) / (2 * WINDOWS)
    })
}

fn seek_times(duration: Duration) -> Vec<Duration> {
    let mut state = 0x5EEC_u64;
    (0..SEEKS)
        .map(|_| {
            // SplitMix64, so the times are the same on every run.
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            Duration::from_nanos(z % duration.as_nanos() as u64)
        })
        .collect()
}

fn bench_build(c: &mut Criterion) {
    let mut group = c.benchmark_group("build");
    group.sample_size(10);
    for (name, build) in scenes() {
        group.bench_function(name, |b| b.iter(|| black_box(build())));
    }
    group.finish();
}

fn bench_sample(c: &mut Criterion) {
    let frame = Duration::from_secs(1) / 60;
    for (name, build) in scenes() {
        let mut animation = build();
        let duration = animation.duration();
        eprintln!("{name}: {:.1} s long", duration.as_secs_f64());

        let mut group = c.benchmark_group("play");
        group.throughput(Throughput::Elements(u64::from(
            WINDOWS * FRAMES,
        )));
        group.bench_function(
            BenchmarkId::from_parameter(name),
            |b| {
                b.iter_custom(|iterations| {
                    let mut timed = Duration::ZERO;
                    for _ in 0..iterations {
                        for start in window_starts(duration) {
                            animation.sample(start);
                            let begin = Instant::now();
                            for index in 1..=FRAMES {
                                animation.sample(black_box(
                                    start + frame * index,
                                ));
                            }
                            timed += begin.elapsed();
                        }
                    }
                    timed
                })
            },
        );
        group.finish();

        let mut group = c.benchmark_group("seek");
        group.throughput(Throughput::Elements(SEEKS as u64));
        let times = seek_times(duration);
        group.bench_function(
            BenchmarkId::from_parameter(name),
            |b| {
                b.iter_custom(|iterations| {
                    let mut timed = Duration::ZERO;
                    for _ in 0..iterations {
                        animation.sample(Duration::ZERO);
                        let begin = Instant::now();
                        for &time in &times {
                            animation.sample(black_box(time));
                        }
                        timed += begin.elapsed();
                    }
                    timed
                })
            },
        );
        group.finish();

        let mut group = c.benchmark_group("encode");
        let size = Size::new(1280.0, 720.0);
        let mut renderer = Renderer::default();
        let mut scene = vello::Scene::new();
        animation.sample(duration / 2);
        group.bench_function(
            BenchmarkId::from_parameter(name),
            |b| {
                b.iter(|| {
                    scene.reset();
                    renderer.render(
                        &animation, &mut scene, size, size, 1.0,
                    );
                    black_box(&scene);
                })
            },
        );
        group.finish();
    }
}

criterion_group!(benches, bench_build, bench_sample);
criterion_main!(benches);
