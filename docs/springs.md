# Analytical springs

Status: initial implementation, 2026-11-13; settings simplified to stiffness or
duration plus bounce, with presets, 2026-12-06. This is a finite analytical animation
primitive, not a frame-stepped simulation or live UI spring controller.

## Ownership

- `motiongfx_interp::spring`: physical and timed settings, presets, checked
  analytical response, position/velocity sampling and finite settling times.
  Supports `no_std`.
- `motiongfx`: native spring actions, existing typed target baking/interpolation,
  sampling, continuation and overlap rejection. No graphics/authoring dependency.
- `scenery_motiongfx`: `.to(...).spring(...)` changes for properties and standalone signals.
- `peniko_motiongfx`: opt-in continuous point/vector/size interpolation.
- 2D/Vello/host: normal sampled properties, geometry and rendering. No spring engine.

## Configuration

A spring that starts at rest is fully described by two things: how fast it
moves and how much it bounces. Each kind sets the speed one way and shares
the same bounce:

```rust
let physical = Spring::physical(170.0).bounce(0.25); // ends when settled
let timed = Spring::timed(ms(500)).bounce(0.4);      // ends at 500 ms
let snappy = presets::SNAPPY;                         // Apple's `.snappy`
```

Constructors and setters are `const fn`, so settings and presets can be
constants. No `.build()` is required. Settings are validated when a spring
is scheduled or prepared; a consumer such as a curve visualizer can call
`.prepare()` for a reusable, Copy `SpringCurve` with `.sample(elapsed)` and
`.duration()`.

| Option | Default | Constraint |
| --- | --- | --- |
| stiffness | explicit constructor argument | finite, > 0 |
| timed duration | explicit constructor argument | > 0, <= 1 hour |
| bounce | 0.25 | finite, -1 <= bounce <= 1 |
| rest_delta | 0.001 | finite, > 0 |
| rest_speed | 0.01 | finite, > 0 |

### Why stiffness and bounce, without damping and mass

Stiffness, damping and mass describe the same two properties three ways:
mass only scales stiffness, and damping's effect depends on both, so raising
stiffness alone also made a spring bouncier. Physical springs now have unit
mass, so stiffness sets only the speed (one swing takes about
`2π / √stiffness` seconds), and bounce sets the damping ratio independently.
This is how current systems describe springs: SwiftUI's
`Spring(duration:bounce:)`, Compose's `spring(dampingRatio, stiffness)`, and
Motion's `bounce`. Settings from stiffness `k`, damping `c` and mass `m`
convert as stiffness `k / m` and damping ratio `c / (2 √(k m))`.

Bounce maps to damping ratio as in SwiftUI and Motion: `max(1 - bounce, 0.05)`
for nonnegative bounce, `1 / max(1 + bounce, 0.05)` for negative. Both
endpoints (-1 and 1) are valid; 1 means maximum supported bounce, with
finite damping, not endless oscillation. Negative is overdamped, zero
critically damped, and positive underdamped. All regimes use closed-form
responses; ratios within 1e-6 of critical use the critical limit for
numerical stability. The response starts at position 0 with velocity 0 and
targets 1.

### Presets

`presets::{SMOOTH, SNAPPY, BOUNCY}` are physical springs modelled on
SwiftUI's springs of the same names: stiffness `(2π / 0.5)²` (about 158, one
swing in 0.5 s) with bounce 0, 0.15 and 0.3. SwiftUI's `duration` sets that
pace rather than the end, so they are physical springs here; with the default
rest tolerances they settle in about 0.78 s, 0.75 s and 0.87 s. For an exact
end with the same feel, use a timed spring with the same bounce. Presets
adjust like any setting: `presets::SNAPPY.bounce(0.2)`.

### Removed: visual springs, arrival, settings interpolation

The first version (2026-11-13) also had `Spring::visual(duration)`, Motion's
`visualDuration`: SwiftUI's perceptual duration, scaled by 1.2. Its duration
set the pace, not the end, so on a timeline it behaved like a physical spring
with a different speed setting, and timed springs cover "this long, this
bouncy" with an exact end. It was removed with `SpringCurve::arrival` (the
first 95% crossing, computed by a 64-step search on every `prepare` but read
only by tests), `settle_duration` (`prepare()?.duration()`), and damping
and mass.

The `Interpolation` impl that blended settings, so a signal of spring
settings could animate, was also removed. A spring action takes fixed
settings, and a prepared spring keeps its coefficients, so animating
settings could only feed graphs and labels, never motion; its one user, the
curve demo, now shows the presets instead. It looked like it should affect
springs and couldn't. Bring it back with springs that read their settings
from a signal when they start: then animating settings changes motion,
for example a staggered row of springs each a little bouncier than the
last. That stays exact and seekable, since signals are timeline values
readable when compiling. Changing settings during a spring's motion is a
different feature: it has no closed form, so it would need simulating from
the spring's start on every sample or precomputing frames.

### Settling

**Rest tolerances are normalized**, unlike Motion's absolute property-unit
thresholds. Delta is a fraction of the start-to-target displacement; speed is
that fraction per second. For a 100-unit transition, delta 0.001 corresponds to
0.1 property units. This keeps timing independent of target distance: existing
track ordering schedules clips before core target baking. Absolute-unit
settling would need distance-aware duration resolution and is not implemented.

A physical spring settles when a decreasing oscillator-energy bound
guarantees BOTH rest tolerances stay satisfied; this can be later than a
transient low-speed or low-error sample. At the finite end, the small
residual snaps to the exact target and zero velocity.

### Exact-duration springs

`Spring::timed(duration).bounce(...)` fits the entire response into the requested
duration, including its settling tail. Preparation solves for natural frequency
using decreasing analytical bounds on displacement error and speed; both
tolerances are satisfied by the end. Near-critical bounds stay continuous,
avoiding unstable amplitude divisions. No integration or per-sample root
finding is involved.

The clip lasts exactly the requested duration and snaps the small residual to
the exact target there. Increasing bounce or tightening tolerances speeds up
the response to fit that time; high bounce and short durations can move rapidly.
Loose displacement tolerances still require at least 95% completion before the
end.

Timing must fit between nanosecond resolution and one hour. Non-finite, invalid,
non-settling, or numerically extreme configurations return `SpringError` instead
of entering playback. There is no initial velocity option in this first version.
Prepared coefficients are private and validated.

## Authoring and scheduling

```rust
scene.compile([
    ball.position_x().to(200.0).spring(physical),
    ball.position_x().to(-200.0).spring(presets::SNAPPY),
    progress.to(1.0).spring(physical),
    ball.position_x().to(200.0).spring(timed),
]);
```

A spring cannot be combined with `.over()` or `.ease()` (that panics at the
call). Springs lower to the same
core primitive available through `builder.spring(id, path, target_fn, settings)`
or `builder.act_builder(...).with_spring(settings)`. Core builders expose
`.play()` and checked `.try_play()` without an explicit duration argument.

Physical springs reserve their calculated settling duration; timed
springs reserve exactly their requested duration. Ordinary sequential actions
start after that clip ends; parallel, staggered and other composition use the existing
core ordering combinators without changes.

Existing conflict rules apply to all actions, including springs. In core, a
later-authored overlapping write on the same or an aliasing property drops the
earlier clip entirely; it does not preserve a prefix or inherit velocity.
Authoring's `Scene::compile` reports such overlaps as errors instead. Springs
settle for a while, so a spring followed by an overlapping change to the same
property is the usual way to hit this.
An interrupting change (`.interrupt()`) cuts a spring and starts from its
position, not its velocity; see [interruption](interruption.md).

`SpringValue<M>` opts continuous types into overshoot-capable interpolation
for core's `ActionBuilder::with_spring`. The core supports f32/f64; Peniko
integration supplies Point/Vec2/Size. Custom integrations can opt in with their
existing interpolation marker type.

`InterpActionBuilder::with_spring` instead springs whatever interpolation the
action already has, with no `SpringValue` bound. Authoring uses it, so any
interpolated property can spring; only discrete properties are refused.
Overshoot is the interpolation's own extrapolation: colour channels briefly
leave 0–1 and rendering saturates them (an alpha overshoot brightens slightly,
since colours are premultiplied first). Tween colours, or spring them in a
colour space suited to overshoot.

## Errors and compatibility

`SpringError` covers invalid spring settings. Core track compilation is unchanged.
`Scene::try_compile` returns `CompileError`:

- `CompileError::Binding(BindingError)` for existing relationship diagnostics.
- `CompileError::Animation(Vec<AnimationError>)` for invalid spring settings
  (`AnimationErrorKind::Spring(SpringError)`) and springs on discrete
  properties, each with the animation's file and line.

Code matching the old direct `BindingError` return needs to match its wrapper.
`Scene::compile` is the panicking convenience. Core low-level target baking,
queueing and sampling calls are otherwise unchanged.

## Demo and future scope

Run `cargo run -p vello_winit_example --example spring_curves` in Scenery.
It plots and plays the three presets side by side with actual
`.to(...).spring(...)` actions, labelled with their settings and settling
times. The graph uses the same public sampler as core spring actions.

Curves are sampled into ordinary Path geometry only when parameters change;
Vello retains its normal path cache. Native per-sample spring calculations still
have a cost; this feature is not a zero-cost easing function or a GPU simulation.

The implementation does not change active spring settings, inherit velocity,
blend overlapping actions, or handle live retargeting. Future interruption must
preserve the previous clip before takeover and seed the replacement from sampled
position/velocity, retaining the original time mapping when truncating a clip.
Interactive events additionally need a history policy for reproducible seeking.
