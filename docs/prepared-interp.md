# Prepared interpolation

Status: implemented 2026-12-11.

`ActionBuilder::with_prepared_interp` sets an action's interpolation to a
path worked out from its start and end when the action bakes, instead of an
`InterpFn` called with `(start, end, t)` on every sample.

```rust
// From the method's doc test: geometric, so halfway from 1 to 100 is 10.
b.act_builder(0, path!(Point.x), |_| 100.0)
    .with_prepared_interp(|&start: &f32, &end: &f32| {
        let ratio = end / start; // worked out once per bake
        move |t: f32| start * ratio.powf(t)
    })
    .play(s(1))
```

## Why

An `InterpFn` is a function pointer: it sees only the two ends and `t`.
Some paths depend on both ends through a costly or data-dependent setup:

- a van Wijk–Nuij zoom solves for its arc from the two views;
- a zoom bounded to its data searches for the largest curvature that keeps
  the view inside the data;
- a zoom that fits y to the visible data samples the data along the path.

Solving these per sample is slow, and caching the solution inside the value
type (a plan carried by the end value and matched back to the start during
sampling) is fragile: the plan can match a later segment it wasn't made for.
Baking already resolves each action's start and end, so preparing the path
there keeps sampling a pure function of time, including backward seeks.

## Model

The value at progress `p` of a clip is `path(timing(p))`:

- **timing** is the ease, or a spring's position, exactly as for an
  `InterpFn` action. A spring can overshoot, so a prepared path is called
  with `t` outside 0–1 and should extrapolate or clamp sensibly there, as
  an `InterpFn` must.
- **path** is the prepared closure, called with that `t`.

Springs stay a timing concern, separate from paths: any path composes with
any ease or spring, and `with_spring` works after `with_prepared_interp`.

Each bake prepares each clip's path once, from that clip's segment:

- a return (`.back()`) prepares from its own segment, so going back takes
  the path from where the field is to where it returns, not the reverse of
  the outgoing path;
- a clip cut by an interrupting clip samples its prepared path up to the
  cut and leaves the value it reached for the interrupter;
- rebaking (a new world) prepares again.

### Ends read when sampled

Before and after its clip, a field shows the clip's start or end. For an
`InterpFn` action these are the baked segment's values. A prepared action
takes them from its path instead, `path(0)` and `path(1)`, read when
sampled (added 2026-12-15). A path already passes through its ends, so
this changes no value a well-formed path gives. It lets a path read values
known only after baking, through a cell its caller fills later: Scenery
measures a layout transition's boxes by sampling the baked timeline, then
fills the cells its paths read. The core test is
`a_prepared_paths_ends_are_read_when_sampled`.

The rule a path keeps is unchanged: it starts at the value before it. A
jump (Scenery's transition moving a box back to where it was) is its own
zero-length change, as `set` then `to` is anywhere else, so seeking back
past it restores the value before.

## Storage and cost

A prepared action stores a boxed `Fn(&T, &T) -> Box<dyn Fn(f32) -> T>` in
the action table instead of an `InterpStorage`. Baking checks for an
`InterpStorage` first, so actions with an interpolation function look up
nothing new. The sampler is generic over the path: actions with an
`InterpFn` compile to the same sampler as before, and only prepared actions
pay for the boxed path's indirect call and allocation.

Measured with Scenery's authoring harness (callgrind, 1k and 10k animated
circles; compile, forward sampling, backward seeks): within 0.05% of the
previous instruction counts. The remainder is one call per sprung sample:
spring sampling moved into `SpringStorage::position_at`, kept out of line
so samplers inline only the eased path.

Reading the ends from the path, measured the same way: within 0.06% in
every case, up and down (one codegen unit's layout); actions with an
`InterpFn` keep the baked values' clone and compile as before.
