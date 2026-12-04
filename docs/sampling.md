# Sampling through resolved samplers

Status: implemented 2026-12-05.

## Problem

Every queued write looked its action up again, every frame: the pipeline by
key, then the segment, interpolation, ease and spring columns, the action's
key, the field's lens and the subject's ID, about seven hash lookups and 200
instructions before the value was even computed. None of it changes after
baking.

## Change

`Timeline::bake_actions` ends by resolving one `Sampler<W>` per action: a
boxed closure holding the baked segment (moved out of the action table, its
only reader), interpolation, ease, spring, lens and subject ID. Clips index
their action's sampler, since a `Track` is `Clone` and one action can play in
several tracks. The queue records a clip's track and clip-arena index instead
of its action ID, so `sample_queued_actions` calls the sampler directly.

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

- One allocation per action for its sampler, at bake time.
- Baking does the lookups sampling used to do, once per action.
- `InterpStorage<T>` is now `Copy` for every `T` (it wraps a function
  pointer; the derive required `T: Copy`).

## Measurements

Instruction counts, callgrind in WSL, through Scenery's harnesses
(`scripts/callgrind/ab.sh`), 2026-12-05, against `97cc27d`:

| Case | Before | After | Change |
| --- | ---: | ---: | ---: |
| Frame: sample and paint 1k circles, 60 frames | 68,214,396 | 38,261,983 | -43.9% |
| Sample forward, 1k | 94,500,020 | 39,536,289 | -58.2% |
| Sample forward, 10k | 251,143,790 | 115,551,114 | -54.0% |
| Seek backward, 1k | 105,988,038 | 46,590,381 | -56.0% |
| Seek backward, 10k | 365,513,582 | 185,658,212 | -49.2% |
| Compile 1k | 64,328,612 | 71,455,351 | +11.1% |
| Compile 10k | 643,874,772 | 715,970,063 | +11.2% |

Compiling pays the lookups once (about 7k instructions per object here);
sampling saves more than that within the first few frames.
