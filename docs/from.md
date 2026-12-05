# Entering with `from`

Status: implemented 2026-12-06 (core; authoring in Scenery's
`scenery_motiongfx`, text example).

## Problem

An entrance is "start somewhere else, end where the object is": letters
rising into place one after another, a dot popping in from scale 0. Every
core action started from the value earlier actions left, so the starting
state had to be a separate zero-length change at time 0, written apart
from the entrance it belongs to: one per part of a staggered entrance, or
parts waiting for their turn showed at their resting value.

## Using it

```rust
// Rise into place: from 40 below to where the letter is.
letter.position_y().from(-40.0).over(ms(400))
```

Core: `TimelineBuilder::from(target, path, start)`, or `from_builder` to
set the interpolation yourself, as with `to` and `to_builder`. There is no
"from one value to another": give the object its resting value when it
is created, as for any other entrance.

## Behaviour

- An entrance jumps the field to its start when its clip begins and
  animates to the value earlier actions left.
- If its clip is the field's first in the timeline, in **time** (not in
  build order) and in no earlier track, the field holds the start from
  the beginning of the timeline, through every earlier track. That keeps
  the parts of a staggered entrance, or an object entering on a later
  slide, hidden until their turn. Any other entrance jumps at its own
  clip, so one field can enter any number of times.
- Like every action in a later track, an entrance there bakes from the
  world as it was before the timeline, not from where earlier tracks left
  it: core bakes each track on its own.
- A return (`.back()`) goes to the value from before the entrance, not to
  its start. An interrupted entrance keeps the value it reached; a spring
  springs from the start.

## Design

An entrance is an action with a start and no target of its own, stored
like a fixed target: `FixedStart(T)`. Baking is unchanged for every other
action; a clip with neither a closure nor a fixed target, which baking
used to skip, is looked up as an entrance and plays from its start to the
value earlier clips left.

Before a field's first clip in a track, sampling writes that clip's
start, and a track switch backwards writes the start of every clip it
leaves. For any other action that start is the value before the clip;
for an entrance it is not, so baking gives each entrance one of two
samplers:

- One that **holds**, for an entrance that is its field's first clip in
  the timeline: before its clip it writes the start.
- One that **jumps**, for every other entrance: before its clip it writes
  its end, which is the value earlier clips left, the same frame any
  other action would show there.

A hold also has to be shown before anything samples its clip: a seek
writes only the fields whose clips it sweeps over, assuming the world
already shows the timeline everywhere else, and a later track's clips
aren't swept at all. So the table records which actions are entrances,
baking lists the holds across all tracks, and the first `queue_actions`
after baking writes them once. Nothing else writes a held field until
its own track plays it, and a switch back writes its start again.
Without entrances the list is empty, nothing is allocated, and the only
new work is one `bool` check per `queue_actions`.

Rejected, measured with the harness below at 10k circles:

- Writing every field on the first queue instead: +14.6% compiling, and
  +7.7% playing forward afterwards, because the reused queue keeps the capacity of
  that one full write and clearing it each frame scales with capacity.
- A `bool` on the table gating that full write: hides the cost until a
  scene uses one entrance, then charges the whole scene for it.
- Preferring the later clip where two meet: not needed, since either
  value is a valid frame at the instant one clip ends and the next begins.
- Holding per track, writing a track's holds on entering it from its
  start: the first version. An object entering on a later track showed
  through the earlier ones, at a different value when played into than
  when rewound into, and an entrance after an earlier track's clip on the
  same field held its start from the start of its track instead of
  jumping at its clip.
- A start computed from the resting value (`|rest| rest - 40.0`), like
  `act` computes an end from a start: every case so far knows the resting
  value when authoring, so `from(rest - 40.0)` covers it.
- `from_to(start, end)`: an entrance to a given value. Not needed, as
  above, and its second value made Scenery's per-change enum larger,
  which showed as extra copying while compiling.

## Instant changes (upstream issue 108)

Upstream reports zero-length changes (`.set(..)`) behaving inconsistently,
especially played backwards. On this fork, a set between two changes, at
the start, at the end, and two sets at one instant each sample the same
value forwards, backwards and after a jump, including exactly at the set.
Entrances also replace the main use of zero-length changes, a starting
state set at time 0.

## Measurements

Scenery's `scripts/callgrind/authoring` harness (10k circles animated with
fixed targets, closures and springs, no entrances), WSL Ubuntu,
2026-12-06: both repositories at the commits before `from`, then with the
first, per-track version.

| Case | Before | After | Change |
| --- | ---: | ---: | ---: |
| `setup_compile` 1k | 41,419,963 | 41,452,003 | +0.08% |
| `setup_compile` 10k | 402,163,209 | 402,576,808 | +0.10% |
| `sample_forward` 1k | 39,361,719 | 39,364,349 | +0.01% |
| `sample_forward` 10k | 114,425,973 | 114,422,385 | −0.00% |
| `seek_backward` 1k | 46,404,729 | 46,397,290 | −0.02% |
| `seek_backward` 10k | 184,290,861 | 184,274,097 | −0.01% |

Playback is unchanged: it moves less, in both directions, than
`setup_objects` (±0.02%), which runs none of the changed code. Per
function, compiling 10k adds about 1 to 2 instructions per change for the
`From` arm in Scenery's step `match`es, and about 0.2M in hash-map
functions whose code is the same, which moved between +1.8M and +0.1M
across builds of earlier versions and is attributed to code layout under
one codegen unit.

The timeline-wide holds replacing the per-track version, same harness and
day, with the per-track version as the baseline:

| Case | Per track | Timeline-wide | Change |
| --- | ---: | ---: | ---: |
| `setup_objects` 1k | 1,037,557 | 1,037,681 | +0.01% |
| `setup_objects` 10k | 10,230,912 | 10,233,014 | +0.02% |
| `setup_compile` 1k | 41,533,977 | 41,538,380 | +0.01% |
| `setup_compile` 10k | 403,205,508 | 402,953,102 | −0.06% |
| `sample_forward` 1k | 39,354,851 | 39,252,746 | −0.26% |
| `sample_forward` 10k | 114,430,481 | 114,163,131 | −0.23% |
| `seek_backward` 1k | 46,389,175 | 46,284,932 | −0.22% |
| `seek_backward` 10k | 184,291,399 | 183,929,411 | −0.20% |

No case is slower. The harness has one track and no entrances, so none
of the new code runs; the per-function profiles of the baseline were
overwritten, so the small decreases are not attributed and are not
claimed as a speed-up.
