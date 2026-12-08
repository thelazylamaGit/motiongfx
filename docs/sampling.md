# Sampling through resolved samplers

Status: implemented 2026-12-05.

## Held alias restoration (2026-12-08)

The clip interval index must include held ancestor/descendant fields when
another field of the same subject writes. For example, animate a vector's
`x`, then the whole vector, hold, and animate `x` again. Seeking backwards
into the hold crosses only the last `x` clip. Sampling its sequence alone
restores the earlier `x` target and misses the whole-vector target that
superseded it.

Compilation now groups connected aliasing paths by subject and source
type. Sampling expands touched sequences to their alias group and uses the
existing keyframe ordering to restore the held values. Groups are stored
only for actual aliases; idle holds skip the group scan and write nothing.
The core regression checks forward, backward and shuffled seeks through
parent and child holds. Scenery also covers a fitted chart zoom followed
by direct x/y domain animations; six CPU-rendered NVDA frames across the
zoom and its settled hold matched byte for byte in both seek directions.

## Problem

Every queued write looked its action up again, every frame: the pipeline by
key, then the segment, interpolation, ease and spring columns, the action's
key, the field's lens and the subject's ID, about seven hash lookups and 200
instructions before the value was even computed. None of it changes after
baking.

## Change

Baking a clip now also returns the sampler that writes it: a boxed
closure holding the clip's segment, its action's interpolation, ease and
spring, the lens and the subject's ID, all of which baking already had in
hand. The timeline keeps one per clip in each track's clip arena, and the
queue records a clip's track and clip-arena index instead of its action ID,
so `sample_queued_actions` calls the sampler directly.

Segments no longer go into the action table: the sampler owns its clip's
segment. A `.back()` return that goes back to the end of a clip its
anchor cut reads that end from the bake's scratch, kept only for clips
some return names.

The queue, its farthest-keyframe-first order and arbitrary-time seeking are
unchanged: only how a queued write reaches the world changed.

`sample_queued_actions` no longer takes the registry:

```rust
// Before
timeline.sample_queued_actions(&registry, &mut world);
// After
timeline.sample_queued_actions(&mut world);
```

Sampling must follow baking, as before (a debug assertion says so).

## Costs

- One allocation per clip for its sampler, at bake time (about 45% of
  what baking costs more now).
- An action played in two tracks (a cloned `Track`) gets a sampler in
  each, baked against that track.
- `InterpStorage<T>` is now `Copy` for every `T` (it wraps a function
  pointer; the derive required `T: Copy`).

## Measurements

Instruction counts, callgrind in WSL, through Scenery's harnesses
(`scripts/callgrind/ab.sh`), 2026-12-05, against `97cc27d`:

| Case | Before | After | Change |
| --- | ---: | ---: | ---: |
| Frame: sample and paint 1k circles, 60 frames | 68,214,396 | 38,095,911 | -44.2% |
| Sample forward, 1k | 94,500,020 | 39,234,955 | -58.5% |
| Sample forward, 10k | 251,143,790 | 114,428,282 | -54.4% |
| Seek backward, 1k | 105,988,038 | 46,270,381 | -56.3% |
| Seek backward, 10k | 365,513,582 | 184,280,516 | -49.6% |
| Compile 1k | 64,328,612 | 66,255,111 | +3.0% |
| Compile 10k | 643,874,772 | 659,067,134 | +2.4% |

The first version (`ab7cc2d`) resolved samplers in a separate pass after
baking, looking up again what baking had just found and moving each
segment back out of the action table, and deduplicated actions shared by
tracks through a map: compiling cost +11.1% and +11.2%. Building the
sampler as each clip bakes removed that pass, the table's segment column
and the map.

## Tried: one sampler list per pipeline type

Storing samplers inline in one typed list per pipeline type, behind a
trait object per list, instead of boxing each one (2026-12-05, against
`f373803`) removed the per-clip allocation but made every case slower:
compiling +0.05% at 1k and +0.44% at 10k (the lists grow by copying their
samplers, and each clip finds its list by type), sampling +2.2% to +2.4%
and the frame +1.5% (a list lookup and a bounds check before each write).
Reverted. Allocation is about 0.86M instructions of compiling 1k objects,
1.3%; the rest of compiling is lowering animations (54%, a third of it
preparing springs) and compiling tracks (20%).

## Candidates, not yet tried

Measured on 1k circles (Scenery's authoring harness) after `f373803`;
each needs its own A/B before it's kept.

- **The sample queue.** Deciding what to write is now about half of
  sampling (19M of 39M instructions forward): inserting into the
  `IndexMap` that keeps one write per field is 9.4M (24%) and sorting it
  farthest keyframe first 2.8M (7%), more than the samplers' 9M. A
  cheaper dedupe that keeps the same write order, such as a per-sequence
  slot instead of hashing each `ActionKey`, is the largest per-frame cost
  left.
- **Spring preparation (done, 2026-12-05).** `Spring::prepare` was about
  a third of compiling (21M of 66M), dominated by `exp` and `sincos`, and
  ran once per action even when every action used the same settings.
  `InterpActionBuilder::play_spring` is now public, so an integration can
  prepare each distinct setting once and share the curve; Scenery keeps
  its 16 most recent settings while compiling. Compiling 1k and 10k
  circles: −32.0% and −32.2% instructions, sampling unchanged.

## Cache behaviour

Both decisions above rest on instruction counts, which can't see cache
effects. Neither needs a Criterion run, because what each change reads
from memory points the same way as its count:

- **Samplers resolved at bake.** A write used to make about seven hash
  lookups, each landing on its own buckets and table columns. Now it reads
  the clip's sampler pointer from a contiguous array and follows it to one
  small allocation holding the segment, curve, lens and subject (one or two
  cache lines), then calls through a vtable that stays hot. Samplers are
  allocated once, in bake order, so ones of the same size usually sit side
  by side. Fewer instructions and fewer cache lines touched: cache effects
  can only add to the gain. A Criterion run would give the size of the
  gain in time, not change the decision.
- **One sampler list per pipeline type (rejected).** Its samplers were
  contiguous, but a write followed two pointers (the list table to the
  boxed list, then its buffer) where the kept design follows one, and the
  queue writes farthest keyframe first, so consecutive writes jump between
  types' lists and get little from the contiguity. Its memory access, like
  its instruction count, is no better than what was kept.
