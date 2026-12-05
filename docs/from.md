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

Core: `TimelineBuilder::from_builder(target, path, start)`. There is no
"from one value to another": give the object its resting value when it
is created, as for any other entrance.

## Behaviour

- An entrance jumps the field to its start when its clip begins and
  animates to the value earlier actions left.
- If its clip is the field's first in **time** (not in build order), the
  field holds the start from the beginning of the timeline, which keeps
  the parts of a staggered entrance hidden until their turn. A later
  entrance jumps at its own start, so one field can enter any number of
  times.
- A return (`.back()`) goes to the value from before the entrance, not to
  its start. An interrupted entrance keeps the value it reached; a spring
  springs from the start.

## Design

An entrance is an action with a start and no target of its own, stored
like a fixed target: `FixedStart(T)`. Baking is unchanged for every other
action; a clip with neither a closure nor a fixed target, which baking
used to skip, is looked up as an entrance and plays from its start to the
value earlier clips left.

Holding the start before the first clip needs one addition. Sampling a
time before a field's first clip already writes that clip's start, but a
seek writes only the fields whose clips it sweeps over, assuming the world
already shows the timeline everywhere else. That held because every clip
started from the world's value; an entrance can start elsewhere. So the
table records which actions are entrances, baking lists per track the
sequences whose first clip is one, and the first `queue_actions` after
baking, and after entering a track from its start, queues just those.
Without entrances the list is empty and nothing else changes.

Rejected, measured with the harness below at 10k circles:

- Writing every field on the first queue instead: +14.6% compiling, and
  +7.7% playing forward afterwards, because the reused queue keeps the capacity of
  that one full write and clearing it each frame scales with capacity.
- A `bool` on the table gating that full write: hides the cost until a
  scene uses one entrance, then charges the whole scene for it.
- Preferring the later clip where two meet: not needed, since either
  value is a valid frame at the instant one clip ends and the next begins.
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
2026-12-06: both repositories at the commits before `from`, then with it.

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
