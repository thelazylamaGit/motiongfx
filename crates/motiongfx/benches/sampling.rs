//! Per-frame sampling cost of a timeline as its number of sequences grows,
//! for timelines shaped like real motion graphics.
//!
//! A sequence is every clip of one field of one subject. Each frame,
//! `queue_actions` looks at the current track's sequences and
//! `sample_queued_actions` writes the ones it queued. This bench measures
//! that pair, which is what a change to how sequences are found (see
//! docs/large-scenes.md, "C1") has to improve without making anything else
//! slower.
//!
//! Scenes (every one a 20 s track, one `f32` field per subject):
//!
//!   * `sparse`: each sequence has one 200 ms clip, their starts spread
//!     evenly over the track, like staggered entrances. About 1% of
//!     sequences are animating at any moment.
//!   * `bursty`: each sequence has 8 clips of 100 ms at random times, like
//!     the bars of a sorting visualisation. Every sequence spans the whole
//!     track with gaps between its clips; about 4% are animating at any
//!     moment.
//!   * `dense`: each sequence has one clip covering the whole track, so
//!     every sequence is animating every frame. Nothing can be skipped;
//!     this guards against regressions.
//!
//! Measurements, each per scene and sequence count:
//!
//!   * `build`: create every action and compile the timeline (any index a
//!     change adds is built here).
//!   * `play`: 120 frames at 60 fps, forwards, from 9 s.
//!   * `rewind`: the same 120 frames backwards.
//!   * `seek`: 64 jumps to seeded random times across the track.
//!
//! `play`, `rewind` and `seek` time only the frames: the jump to the first
//! frame happens outside the timed part. Throughput is per frame (or per
//! seek), so Criterion's time per element is the time per frame.
//!
//! Before the benches run, each scene prints how many sequences and clips
//! it has and how many sequences a frame of `play` queues on average, so a
//! result can be read against how much work there was to do.
//!
//! Run pinned to the performance cores, saving or comparing a baseline:
//!   ./scripts/bench.ps1 -p motiongfx --bench sampling -- --save-baseline before
//!   ./scripts/bench.ps1 -p motiongfx --bench sampling -- --baseline before

use std::hint::black_box;
use std::time::{Duration, Instant};

use criterion::{
    BenchmarkId, Criterion, Throughput, criterion_group,
    criterion_main,
};
use motiongfx::prelude::*;
use motiongfx::track::delay;

/// Subject identifier. Distinct ids give distinct sequences.
#[derive(
    Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Clone, Copy,
)]
struct Id(u32);

#[derive(Debug, Default, Clone, Copy)]
struct Point {
    x: f32,
}

/// Dense, index-addressed subjects, so the bench measures the timeline
/// rather than the world's lookups.
struct World {
    points: Vec<Point>,
}

impl SubjectSource<Id, Point> for World {
    fn get_source(&self, id: Id) -> Option<&Point> {
        self.points.get(id.0 as usize)
    }

    fn apply_source<R>(
        &mut self,
        id: Id,
        f: impl FnOnce(&mut Point) -> R,
    ) -> Option<R> {
        self.points.get_mut(id.0 as usize).map(f)
    }
}

fn lerp(a: &f32, b: &f32, t: f32) -> f32 {
    *a + (*b - *a) * t
}

/// Length of every scene's track.
const TRACK: Duration = Duration::from_secs(20);
/// Frames per `play` or `rewind` run: two seconds at 60 fps.
const FRAMES: u32 = 120;
/// Where `play` starts and `rewind` ends: mid-track, away from both ends.
const WINDOW_START: Duration = Duration::from_secs(9);
/// Jumps per `seek` run.
const SEEKS: usize = 64;

#[derive(Clone, Copy)]
enum Shape {
    Sparse,
    Bursty,
    Dense,
}

impl Shape {
    fn name(self) -> &'static str {
        match self {
            Shape::Sparse => "sparse",
            Shape::Bursty => "bursty",
            Shape::Dense => "dense",
        }
    }

    /// Sequence counts to measure. `bursty` has eight clips per sequence,
    /// so its largest count already holds 800k clips.
    fn counts(self) -> &'static [u32] {
        &[1_000, 10_000, 100_000]
    }

    /// Start and length of each clip of sequence `index` of `count`.
    fn clips(
        self,
        index: u32,
        count: u32,
        rng: &mut SplitMix64,
    ) -> Vec<(Duration, Duration)> {
        match self {
            Shape::Sparse => {
                let length = Duration::from_millis(200);
                let spread = TRACK - length;
                vec![(spread * index / count, length)]
            }
            Shape::Bursty => {
                // One clip somewhere in each eighth of the track, so a
                // sequence's clips never overlap.
                const CLIPS: u32 = 8;
                let length = Duration::from_millis(100);
                let window = TRACK / CLIPS;
                let room = (window - length).as_nanos() as u64;
                (0..CLIPS)
                    .map(|clip| {
                        let offset =
                            Duration::from_nanos(rng.next() % room);
                        (window * clip + offset, length)
                    })
                    .collect()
            }
            Shape::Dense => vec![(Duration::ZERO, TRACK)],
        }
    }
}

/// A timeline of `count` sequences shaped like `shape`, with its registry
/// and a world to sample into.
struct Scene {
    registry: Registry,
    timeline: Timeline<World>,
    world: World,
}

fn build(shape: Shape, count: u32) -> Scene {
    let mut registry = Registry::new();
    let mut builder = registry.create_builder::<World>();
    let mut rng = SplitMix64(0x5EED);
    let fragments = (0..count)
        .flat_map(|index| {
            shape
                .clips(index, count, &mut rng)
                .into_iter()
                .map(move |clip| (index, clip))
        })
        .map(|(index, (start, length))| {
            let fragment = builder
                .act_builder(Id(index), path!(Point.x), |x| x + 1.0)
                .with_interp(lerp)
                .play(length);
            delay(start, fragment)
        })
        .collect::<Vec<_>>();
    let mut timeline = builder.compile(fragments.ord_all().compile());
    let world = World {
        points: vec![Point::default(); count as usize],
    };
    timeline.bake_actions(&registry, &world);
    Scene {
        registry,
        timeline,
        world,
    }
}

impl Scene {
    /// Samples one frame at `time`.
    fn frame(&mut self, time: Duration) {
        self.timeline.set_target_time(time);
        self.timeline.queue_actions();
        self.timeline
            .sample_queued_actions(&self.registry, &mut self.world);
    }
}

/// The `play` window's frame times, forwards.
fn window() -> impl DoubleEndedIterator<Item = Duration> {
    let frame = Duration::from_secs(1) / 60;
    (1..=FRAMES).map(move |index| WINDOW_START + frame * index)
}

/// Criterion samples per measurement: fewer for large scenes, whose runs
/// take tens to hundreds of milliseconds each, so a full run stays within
/// minutes. Ten is Criterion's minimum.
fn sample_size(count: u32) -> usize {
    if count <= 1_000 {
        100
    } else if count <= 10_000 {
        30
    } else {
        10
    }
}

/// Seeded random times across the track for `seek`.
fn seek_times() -> Vec<Duration> {
    let mut rng = SplitMix64(0x5EEC);
    let track = TRACK.as_nanos() as u64;
    (0..SEEKS)
        .map(|_| Duration::from_nanos(rng.next() % track))
        .collect()
}

/// Prints how much there is to sample in each scene, once.
fn describe(shape: Shape, count: u32, scene: &mut Scene) {
    let track = &scene.timeline.tracks()[0];
    let sequences = track.sequences_spans().len();
    let clips: usize = track
        .sequences_spans()
        .iter()
        .map(|(_, span)| span.len)
        .sum();
    scene.frame(WINDOW_START);
    let mut queued = 0;
    for time in window() {
        scene.frame(time);
        queued += scene.timeline.queued_len();
    }
    eprintln!(
        "{}/{count}: {sequences} sequences, {clips} clips, {:.1} queued \
         per frame",
        shape.name(),
        queued as f64 / f64::from(FRAMES),
    );
}

const SHAPES: [Shape; 3] =
    [Shape::Sparse, Shape::Bursty, Shape::Dense];

fn bench_build(c: &mut Criterion) {
    let mut group = c.benchmark_group("build");
    group.sample_size(10);
    for shape in SHAPES {
        for &count in shape.counts() {
            group.throughput(Throughput::Elements(u64::from(count)));
            group.bench_with_input(
                BenchmarkId::new(shape.name(), count),
                &count,
                |b, &count| b.iter(|| black_box(build(shape, count))),
            );
        }
    }
    group.finish();
}

fn bench_frames(c: &mut Criterion) {
    for shape in SHAPES {
        for &count in shape.counts() {
            let mut scene = build(shape, count);
            describe(shape, count, &mut scene);
            let id = BenchmarkId::new(shape.name(), count);

            let mut group = c.benchmark_group("play");
            group.sample_size(sample_size(count));
            group.throughput(Throughput::Elements(u64::from(FRAMES)));
            group.bench_function(id.clone(), |b| {
                b.iter_custom(|iterations| {
                    let mut timed = Duration::ZERO;
                    for _ in 0..iterations {
                        scene.frame(WINDOW_START);
                        let start = Instant::now();
                        for time in window() {
                            scene.frame(black_box(time));
                        }
                        timed += start.elapsed();
                    }
                    timed
                })
            });
            group.finish();

            let mut group = c.benchmark_group("rewind");
            group.sample_size(sample_size(count));
            group.throughput(Throughput::Elements(u64::from(FRAMES)));
            let end = window().last().expect("the window has frames");
            group.bench_function(id.clone(), |b| {
                b.iter_custom(|iterations| {
                    let mut timed = Duration::ZERO;
                    for _ in 0..iterations {
                        scene.frame(end);
                        let start = Instant::now();
                        for time in window().rev().skip(1) {
                            scene.frame(black_box(time));
                        }
                        scene.frame(black_box(WINDOW_START));
                        timed += start.elapsed();
                    }
                    timed
                })
            });
            group.finish();

            let mut group = c.benchmark_group("seek");
            group.sample_size(sample_size(count));
            group.throughput(Throughput::Elements(SEEKS as u64));
            let times = seek_times();
            group.bench_function(id, |b| {
                b.iter_custom(|iterations| {
                    let mut timed = Duration::ZERO;
                    for _ in 0..iterations {
                        scene.frame(Duration::ZERO);
                        let start = Instant::now();
                        for &time in &times {
                            scene.frame(black_box(time));
                        }
                        timed += start.elapsed();
                    }
                    timed
                })
            });
            group.finish();
        }
    }
}

/// A small seeded generator, so the scenes are the same on every run.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

criterion_group!(benches, bench_build, bench_frames);
criterion_main!(benches);
