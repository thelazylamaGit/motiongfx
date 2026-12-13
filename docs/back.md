# Returning with `.back()`

Status: implemented 2026-12-01 (core, authoring, sorting example).

## Problem

A highlight is "change this, then put it back": flash a bar white and fade
it back to its colour, pulse a scale to 1.2 and back, dim everything except
one item and restore it. Today a scene has to know the value to return to.
The sorting example keeps a `glow` signal per bar and computes the fill from
it, because when a flash retriggers while the previous one is still running,
"back" has to mean the bar's colour, not the half-white value the new flash
starts from.

## Using it

```rust
// Flash: to white over 40 ms, back over 100 ms. A retrigger takes over.
fill.to(WHITE).over(ms(40)).back().over(ms(100)).interrupt()

// Hold before returning.
fill.to(WHITE).wait(ms(150)).back()

// Every property the group changes returns, together, when it ends.
all([others.opacity().to(0.2), title.scale().to(1.2)]).wait(s(1)).back()
```

- `.back()` returns every property the animation changes, all at once,
  after the whole animation ends. It does not replay a chain backwards.
  Sounds and markers inside are not returned.
- `.over()`, `.ease()` and `.spring()` after `.back()` set the return's
  timing. Without them the return uses the scene defaults, like any change
  without its own timing.
- `.wait(d)` is `chain([self, wait(d)])`: the counterpart of `.delay(d)`.
- `.interrupt()` works in either order and makes the whole animation,
  return included, one interrupting group: `x.back().interrupt()` and
  `x.interrupt().back()` are the same.
- `.back()` on a wait, marker or sound returns it unchanged, as
  `.interrupt()` does.

## Where it returns to

Each property returns to its **settled value**: where it would have ended
up without this animation.

1. If this animation took over from an earlier one that would itself have
   returned with `.back()`, return to where that one would have returned to.
2. Otherwise, if it cut an earlier animation mid-way, return to where that
   animation was heading (its target).
3. Otherwise, return to the value the property had when this animation
   started.

"Took over" means the interrupt rules in [interruption.md](interruption.md):
this animation cut a clip that was running when it started, or dropped the
remaining parts of an interrupting group (such as a pending return).

Examples, for a bar whose colour is `C`:

| Scene | Returns to | Rule |
|---|---|---|
| `fill.to(WHITE).back()`, nothing else running | `C` | 3 |
| A second flash starts while the first fades in | `C` (the first would have returned to `C`) | 1 |
| A second flash starts while the first is fading back | `C` | 1 |
| A second flash starts during the first's `wait` (nothing running, its return dropped) | `C` | 1 |
| Three flashes, each retriggering the last | `C` | 1, recursively |
| A slide to `P`, interrupted by `pos.offset(d).back()` | `P` | 2 |
| `chain([x.to(1), x.to(2)])`, the first cut by a `.back()` animation | `1` | 2 |

The last row is the rule's one simplification: it returns to the target of
the clip it cut, not to the end of the cut animation's whole chain. Being
"where the property was heading" makes it easy to explain, and it needs no
replaying of the earlier animation's remaining closures.

Rules 1 and 3 together are what CSS transitions do: a retriggered transition
returns to the property's resting value, not to wherever the previous
transition had reached.

## Core (`motiongfx`)

Core resolves the settled value while baking, because only baking knows what
was cut and what each clip's start value is. Sampling is unchanged: a return
is an ordinary `Segment` once baked.

### API (additive)

```rust
// TimelineBuilder: an action with no target of its own; its end is set
// while baking.
pub fn back_builder<I, S, T>(&mut self, subject: I, path: Path<S, T>) -> ActionBuilder<'_, T>;
pub fn back<I, S, T, M>(&mut self, subject: I, path: Path<S, T>) -> InterpActionBuilder<'_, T>;

// TrackFragment: chain `returns` after `self`. Each clip in `returns` (made
// with `back`/`back_builder`) returns its field to the value it would have
// settled at without `self`.
pub fn with_back(self, returns: TrackFragment) -> TrackFragment;
```

A Bevy user writes:

```rust
let flash = b.act(id, path!(Sprite.color), |_| WHITE).play(ms(40))
    .with_back(b.back(id, path!(Sprite.color)).play(ms(100)))
    .interrupting();
```

`act`, `act_builder`, `ActionTable::add` and everything else keep their
signatures. Nothing is removed.

### Storage

- A return action is added to the `ActionTable` with its key, interpolation,
  ease and spring like any action, but **no closure**: there is nothing to
  store, so the closure column is untouched and closure actions stay exactly
  as they are.
- `TrackFragment` gains `returns: Vec<(ActionId, ActionId)>`: each return
  clip with its **anchor**, the earliest clip of `self` on the same field.
  `with_back` fills it. Empty (no allocation) unless used, like
  `interrupting`. A return on a field `self` doesn't change has no anchor and
  returns to its own start value (rule 3, a no-op).
- `cut_interrupted` already finds every cut (`previous` cut by `clip`) and
  every clip `drop_taken_over` drops. When the fragment has returns, it also
  records, for each anchor, what its group took over on that field: the clip
  it cut, and the interrupting group whose return it dropped or cut. From
  that, compile works out each return's **base**:

  ```rust
  enum Base {
      Start,            // rule 3: the anchor's start value
      Target(ActionId), // rule 2: the end of the clip the anchor cut
      Return(ActionId), // rule 1: the base of the earlier group's return
  }
  ```

- `Track` gains a per-clip role array, like `cut_progress`: for each clip,
  whether it anchors returns (and which, with their `Base`) or is a return.
  Empty when the track has no returns.

### Baking

Clips bake in start order over the working copy, as now.

- **An anchor**, when it bakes, resolves the base of each return it anchors
  and keeps it in `BakeScratch` (typed, like the working copies): its own
  start value (`Start`), the baked end of the clip it cut (`Target`; that
  clip started earlier, so it is already baked), or the base already kept
  for the earlier return (`Return`; that return's anchor started earlier, so
  its base exists even if the return itself was dropped).
- **A return**, when it bakes, uses its kept base as its segment's end
  instead of calling a closure. Cutting it works as for any clip.

Resolving at the anchor rather than at the return is what makes rule 1 work
when the earlier return was dropped and never baked.

### Cost

- Scenes without returns: one empty-array bounds check per clip while
  baking; nothing while sampling. Measured A/B against a baseline (core
  `build`, `bake`, `scrub`, `mixed_*`).
- Scenes with returns: a few small vectors at compile, one typed value per
  return kept while baking, and no closure per return.

## Authoring (`scenery_motiongfx`)

- `Node::Back(Box<Animation<M>>, Timing)`. Boxed like `Interrupt`, so
  `Animation` stays within its 48-byte size test. `motion()` returns its
  timing, so `.over()`/`.ease()`/`.spring()` after `.back()` apply to the
  return.
- `Animation::back()` (`#[track_caller]`, so errors point at the user's
  line), `Animation::wait(d)`. Normalisation: `Interrupt(x).back()` becomes
  `Interrupt(x.back())`.
- Steps don't know about returns. The lowering helpers every step calls
  (`lower_change`, `lower_prepared_change`) record, while a `Back` is being
  lowered, how to return the property they change: `back_builder` with the
  property's interpolation, or the same prepared path. A change outside a
  `.back()` pays one `Option` check. `lower_prepared_change_with_return`
  takes a separate return path, for a chart follow, which retraces instead.
  (Until 2026-12-13 `Step` had `back_key` and `lower_back`, which every
  step implemented by repeating its `lower` with `back_builder`.)
- Lowering `Back`: lower the inner animation, collecting its recorded
  returns (a nested `.back()` passes its own on to the outer one); keep
  one return per distinct property key (a `chain` of two changes to `x`
  returns `x` once) and none for a part whose whole returns; combine them
  with `all` and attach them with `with_back`.

## Sorting example after this

```rust
fn flash(&self, value: usize) -> Animation {
    all([
        self.bars[value].fill().to(WHITE).over(LIGHT_TIME).back().over(FADE_TIME).interrupt(),
        self.instrument.note(bar_note(value)).over(NOTE_TIME),
    ])
}
```

`Bar`, the 64 `glow` signals, their mapped fills and 64 binding nodes go
away. Measured A/B on the sorting bench (`build`, `play`, `seek`).

## Tests

Core (`tests/back.rs`), each sampled forwards and with backward seeks:

- returns to the start value; after a relative (closure) change too
- retrigger during the change, during a hold, and during the return (rule 1)
- three retriggers in a row
- a `.back()` animation cutting a plain slide returns to the slide's target
  (rule 2)
- a return cut by a later plain change behaves like any cut clip
- a return on a field the animation doesn't change does nothing
- nested `.back()`
- spring returns
- tracks without returns compile to the same clips as before

Authoring (`tests/animation.rs`): a single change and an `all` of several
properties; `.over()`/`.ease()` after `.back()`; `.interrupt()` before and
after `.back()`; `.wait()`; signals; one return for repeated changes to a
property; `.back()` on a wait, marker or sound returns it unchanged; overlap
errors unchanged.

## Decisions

1. **Return timing default:** the scene defaults, like any change without
   its own timing. Copying the forward change's timing is ambiguous for a
   group whose changes have different timings.
2. **Rule 2:** return to the cut clip's target, not to the end of the cut
   animation's whole remaining chain, which would mean replaying its later
   closures while baking.
3. **Core names:** `back`, `back_builder` and `TrackFragment::with_back`,
   following core's `with_*` convention for adding to an action.
4. **Several returns for one property:** an animation that changes a
   property more than once returns it once; changes to a whole and one of
   its parts (`position` and `position.x`) return the whole.
5. **Overlapping fields:** a return goes back to the value from before the
   animation's first change to its field *or any overlapping one*. After
   changing `position.x` and then `position`, returning `position` restores
   both. The anchor then keeps a copy of the whole source for the return
   to read its field from. Interrupt rules 1 and 2 apply only when the
   anchor is on the return's own field, since core doesn't interrupt
   across overlapping fields.

## Implemented alongside

- **Fixed targets** (`TimelineBuilder::to`/`to_builder`,
  `ActionTable::add_to`): a value stored in its own column instead of a
  closure, so a runtime value needs no allocation. Closure actions are
  stored exactly as before, and baking checks closures first. Authoring's
  `.to(value)` and `.set(value)` use it; `.to_with`, `.offset` and
  `.multiply` stay closures (their operand is often another type).
- **Fragment storage**: a fragment for one field keeps it inline, and
  combining fragments appends to a list instead of a hash map; same-field
  entries merge once when the track compiles.
- **Binding setup**: no per-subject list when no binding reads a property.

## Measurements

Instruction counts and allocations with `gungraun` 0.20.1 (Valgrind's
callgrind and DHAT) in WSL2: the original code (`c0ffa8b`) against the
changes, with the same harness and lock file, each version built in its
own target directory (a shared one let Cargo reuse one version's binary
for the other). Counts are deterministic, so small differences are real.

| Benchmark (1,000 items) | Instructions | Allocations (blocks) |
| --- | --- | --- |
| core build, closures | -33.5% | 1,134 -> 136 |
| core bake, no returns | -1.2% | 23 -> 23 (same bytes) |
| core scrub, 61 frames | -7.0% | 20 -> 20 |
| authoring compile, `.to(value)` | -29.2% | 3,216 -> 209 |

Allocations per authored `.to(value)` change while compiling: 3.10 before,
0.10 after (binding setup 1, captured closure 1, fragment map 1).

Bake measured between +1.5% and -1.2% across versions of this work
whose bake code differed only outside the no-returns path. That spread is
not extra work in baking: it allocates exactly
the same as before; the difference is `memcpy` inside `realloc` (+36k
instructions) while the working-copy table grows: with about a thousand
fewer allocations before baking, the heap is laid out differently and some
growths move instead of extending in place. Without it, baking's own code
is about 0.6% cheaper (`ActionTable::key` and segment writes fewer, return
checks a few instructions per clip). Pre-sizing the working copies would
remove those reallocations for both versions, but `typarena`'s
`TypeTable` has no way to reserve capacity yet.

`#[inline]` on `ActionTable::get_id`, `get_action` and the fixed-target
lookup matters: without it, bake measured +3.3% and scrub +0.2%. Sampling
calls `get_id` too, which is where most of scrub's -5% comes from.

Ruled out while finding this: the bake context growing from 120 to 128
bytes (restoring the original layout with a separate entry point for
tracks with returns changed nothing measurable), and passing the context
by reference (slightly worse).

`.back()` over many properties stays linear: compiling `.back()` over
1,000 changed properties adds 1.6 ms (4,000: 7.1 ms) on Windows, where a
first version that compared every pair added 3.9 ms (51 ms). The returns
themselves are one more action per property, so `.back()` roughly doubles
what compiles. Core's `with_back` finds anchors with one sort and binary
searches for the same reason.
