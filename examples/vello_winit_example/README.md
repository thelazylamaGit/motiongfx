# Vello / Winit examples

`moving_square`, `insertion_sort`, `sorting`, `sorting_counts`, `commit_graph`, `camera_zoom`, `sine_unit_circle`, `lissajous`, `simulations`
and `bezier_explainer` / `radius_area` use the plain native
authoring API: each builds a list of animations and passes it to
`scene.compile`. The other comparison scenes retain the low-level MotionGfx API.
`procedural_wave_low_level` is a custom `VelloDemo` host-extension reference
using direct Vello drawing with no MotionGfx timeline or authoring API.
All share the same play/pause and
scrubbing controls from `vello_winit_motiongfx`:

| Example | Source | What it exercises |
| --- | --- | --- |
| `lissajous` | Lissajous table | Procedural path construction, reactive reference dots, nested timing, one-time grid intro and a looping curve chapter |
| `procedural_wave_low_level` | Custom host integration | Direct Vello drawing from preview time; no MotionGfx timeline, with shared pause/seek controls |
| `insertion_sort` | Canvas Commons sorting | Procedural creation, nested position targets, moving text labels, discrete pass captions |
| `sorting` | Sorting visualizer | Coloured bars; ten sorting algorithms run at build time, animating each compare, swap and buffer move as it happens, with signal-driven highlights |
| `sorting_counts` | Sorting visualizer, varied sizes | The same sorts with 24 to 1024 bars each; beats and notes scale with the count, and bars split or join between counts |
| `insertion_sort_low_level` | Previous annotated version | Same sorting choreography using raw MotionGfx and Vello calls |
| `commit_graph` | Canvas Commons commit graph | A reusable circle/ring component, path reveal, staggered back easing, ordinary ring scale/opacity tracks |
| `moving_square` | Manim `MovingAround` | Typed property handles, sequential translation, fill interpolation, relative scale, and rotation |
| `camera_zoom` | Manim-style `Zoom` | Parallel camera pan/zoom, a hold, and returning to the original view |
| `sine_unit_circle` | Manim `SineCurveUnitCircle` | Shared progress signal, `.map`/`computed!` positions, reactive object inputs, and cached path reveal |
| `bezier_explainer` | Quadratic Bézier lesson | Typed signals/computed values, source-aware object creation, exact quadratic geometry, and ping-pong playback |
| `text_animation` | Native font text | Embedded Fira Sans, fade/slide/scale and typed word fill/opacity animation |
| `simulations` | Manim `RotationUpdater` and a bouncing ball | Fixed-step simulations run at compile: one reads a timeline-switched rate, one is free-running physics; both scrub exactly |
| `radius_area` | Motion Canvas radius/area signals | One animated radius drives circle size, a dashed line with inline triangle tips, label positions and computed area text; labels share a typed `TextStyle` |

```sh
cargo run -p vello_winit_example --example commit_graph
cargo run -p vello_winit_example --example moving_square
cargo run -p vello_winit_example --example camera_zoom
cargo run -p vello_winit_example --example sine_unit_circle
cargo run -p vello_winit_example --example bezier_explainer
cargo run -p vello_winit_example --example radius_area
cargo run -p vello_winit_example --example text_animation
cargo run -p vello_winit_example --example simulations
cargo run -p vello_winit_example --example sorting
cargo run -p vello_winit_example --example sorting_counts
```

With the `zgui` feature, the examples that open `Window` run in the
[zgui editor](../../crates/zgui_editor/README.md) instead of the winit preview
(the `VelloDemo` ones always use winit):

```sh
cargo run -p vello_winit_example --example sorting --features zgui
```

The radius/area example mirrors the supplied signal relationships: radius
starts at 3, grows to 4 over 2s, returns to 3 over 2s, then holds for 1s.
It uses cubic in/out easing, matching Motion Canvas's signal tween default
([implementation](https://github.com/motion-canvas/motion-canvas/blob/main/packages/core/src/signals/SignalContext.ts)).
The displayed area is `PI * r * r`, in mathematical units; only geometry uses
the 100px/unit scale. Source y-down label positions are converted to y-up,
with a 20px top inset replacing the source's text padding. The radius line
uses reusable native dash/arrow/endpoint-trim support, with its tip 8px inside
the circle. Authored Text uses embedded Fira Sans through Parley/Vello; metrics can differ
from the source scene font.
`scene.set_background(..)` selects a light clear color without a background
rectangle, making the supplied red/dark annotation colors easy to inspect.
No explicit bindings or update callbacks are needed in the example.

The commit graph preserves the source's blue/mauve fallbacks and timing
(3.88s total). `Path` creates the trunk and fork explicitly, with their visible
end initially zero. A local `Commit` constructor creates a filled `Circle`
and a stroked child ring, anchored with `relative_to(dot)`; its `appear` and
`pulse` methods return animations. `flow` staggers only the dots' scales; the
rings inherit the appearance transform.
The pulse uses ordinary ring scale (1 to 2.4) and opacity (1 to 0) tracks in
parallel, equivalent to the source's linear pulse expressions. No pulse-specific
library binding or general signal evaluator is introduced. Coordinates are
converted from Canvas Commons' y-down to this API's y-up convention.

The square uses one-second actions with Manim's `smooth`
easing (4s total); changing its fill leaves its blue stroke unchanged.
The authoring crate supplies those duration/easing defaults, and the shared
palette supplies `BLUE`/`ORANGE`; the example only declares overrides.
The sine scene uses the same 0.25 turns/second for 8.5s, then holds for the
source's final default one-second wait. It precomputes a `Path` and animates
its `end` from a progress signal, rather than accumulating segments in a dt
updater. `.map` calculates a shared orbit position, and `computed!` calculates
the connector's curve endpoint. Object builders connect these inputs. Bindings
are ordered/validated during construction and skip calculations for unchanged
inputs. The same relationships reconstruct when seeking backwards. There are
no manual registry, world, sampler, geometry cache, or window implementations
in this example. `try_compile` reports binding errors before opening the window.
Its four `MathTex` labels are represented by ASCII `PI` labels; no new
typesetting dependency is introduced for these baseline comparisons.

The square creates a `Rectangle` once and schedules `position.offset`,
`fill.to`, `scale.multiply`, and `rotation.offset` on its returned handle.
`Scene::compile` runs once to build and bake an ordinary MotionGfx
timeline. The host samples it and renders the stored rectangle each frame.
Coordinates are centered logical canvas units with positive y upward;
rotation is counterclockwise radians. There is no scripting or expression
graph evaluator. The low-level-equivalence and seek tests now live in
`crates/vello_motiongfx/src/tests.rs`.

The **insertion sort** example recreates the supplied Canvas Commons scene
using typed rectangle/text handles and `all`:

```sh
cargo run -p vello_winit_example --example insertion_sort
cargo run -p vello_winit_example --example insertion_sort_low_level
```

It uses `[5, 2, 8, 1, 6, 3]`, 64px-wide rounded bars, height `value * 36`,
a shared bottom baseline, 90px slot spacing, and the `#89b4fa` fallback
color. Each of the five insertion passes animates every bar in parallel
for 400ms with cubic ease-in/out, followed by a 600ms final hold (2.6s total).
The source's theme-variable lookup is represented by that fixed fallback.
The algorithm runs during construction; scrubbing only samples the compiled
timeline. Edit the `VALUES` slice to change the number or values of the bars.
Only the handle ordering changes during construction; the stored objects
keep their identities and initial geometry. This scene explicitly overrides
the library's duration/easing defaults with 400ms and cubic ease-in-out.

The title, dynamic input caption, per-bar value labels, and pass caption are
`Text` scene objects. Each value label is anchored to its rectangle with
`relative_to(bar)` and a local position. Only the rectangle's `position_x()`
is animated; labels inherit the movement automatically. The sorting order
stores `(value, rectangle_handle)` pairs, without a separate component wrapper
or label animation tracks. The pass caption uses
`status.set_content(...)`, so seeking also restores its text.
The ordinary Rust sorting loop pushes one `all([..])` of bar moves per pass
onto a list of steps, which is then compiled.
The example contains only scene creation and choreography; reusable-crate tests
cover nested properties, anchoring, text changes, rendering caches and seeking.
Authored Text uses cached real-font shaping. The original annotated low-level
version retains the legacy immediate lettering and remains as
`insertion_sort_low_level` for comparisons.

The **sorting** example shuffles `BAR_COUNT` (64) bars with a seeded
generator, then sorts them with ten algorithms in turn (bubble, selection,
insertion, comb, quick, bitonic, MSD radix, merge, counting and LSD radix
sort), reshuffling between them; the title names the current algorithm. Bar
hue follows height, so the sorted bars form a rainbow.

Each sort is ordinary Rust that works through the `Sorter` trait: `less`
compares two values, `swap` exchanges two slots, `read` reads a value as a
key (for the radix and counting sorts) and `move_value` moves a value to or
from a scratch buffer as long as the main row. The algorithms live in
`examples/support/sorts.rs`, shared by both sorting examples. They read like
their textbook versions and know nothing about animation; the example's
`Bars` implements `Sorter` and animates what each call does as it does it, as
a Motion Canvas or Manim scene would. To add an algorithm, write a
`fn(&mut dyn Sorter)` in `sorts.rs` and list it in `ALGORITHMS`.

A comparison or read starts a beat, and the swap or move it decides happens
in the same beat. Compared and read bars light up: each bar's fill is a
`computed!` mix of its `color` signal and a `glow` signal, so a flash only
animates `glow` and never collides with a change of colour. `SWAP_STYLE`
chooses whether swapped bars slide or exchange heights, and `BUFFER_STYLE`
whether the buffer is drawn as a second row (opened by a sort's first move,
shrinking the main row) or hidden, in which case a value moved back
overwrites the bar in its slot. Beats start `BEAT` (20 ms) apart, so a sort
that does more work takes longer. Bars are anchored at their bottom edge, so
a bar's position depends only on its slot and a change of value only
animates its height and colour. Moves take `MOVE_TIME` without holding up
the next beat, and each beat is marked `.interrupt()`, so a bar lit again
mid-fade lights up from there and a bar moved again mid-slide turns towards
its new place from wherever it is.

Each lit bar also plays a note (`motiongfx_audio`) whose pitch follows its
height on a three-octave pentatonic scale, held for `NOTE_TIME`. Beats come
faster than notes end, so several overlap; each is its own voice. The
interruption cuts the fade but never the note. The final left-to-right sweep
climbs the scale. The notes use a fundsp sine synth. Sound plays while time
moves forwards and stops on a pause or seek (`Window::audio()`).

The **sorting_counts** example runs the same algorithms with a bar count
each (`SORTS`): a few dozen bars for the quadratic sorts, up to 1024 for the
fast ones, rising, falling and staying the same between sorts. Beats are
spaced so a sort lasts about `sort_time(n)` (longer for more bars, at most
23 s, never more than 20 ms apart), and notes are thinned to at most one
beat's worth per 20 ms, so large sorts sound no busier than small ones. The
sweep takes about a second whatever the count.

Between sorts the count changes the way a histogram is re-binned: with
more bars, each bar splits into strips that exactly cover it and then ease
apart into the new bars; with fewer, neighbouring bars ease together into
the bar they become. A sorted row of any count is the same rainbow, so each
part of the row keeps its colour throughout. Each algorithm's section
starts with a marker named after it.

Every bar is still an ordinary rectangle with its own animations, so its
cost grows with the total number of bars and changes. It is the starting
point and the measuring stick for [large scenes](../../docs/large-scenes.md).
The `sorting` bench builds, samples and encodes both sorting examples:

```sh
./scripts/bench.ps1 -p vello_winit_example --bench sorting -- --save-baseline before
```

Run from the workspace root:

```sh
cargo run -p vello_winit_example --example timeline_wave
```

The **timeline wave** is the small MotionGfx authoring reference. A single
timeline grows the wave, animates phase/frequency/marker radius together,
holds, reshapes it, moves it backward, and flattens it. Holds actually stop
the wave because geometry reads sampled properties, not wall-clock time.
Its path buffer and styles are created once, and geometry is only updated
when the sampled time or viewport changes. It uses the existing MotionGfx
API with no speculative wrappers or macros. The preview duration comes
from the compiled timeline.

For the larger mathematical explainer:

```sh
cargo run -p vello_winit_example --example bezier_explainer
```

The **Bezier explainer** draws a grid and three control points, then
demonstrates de Casteljau's construction. Gold points A and B slide along
the control polygon. Pink point Q slides between A and B, tracing the
teal quadratic curve. Moving P1 bends the entire construction. Playback
automatically reverses so you can see that the same timeline works in
both directions. Close the window to exit.

The shared Winit host provides these controls for **all** examples:

- Click or drag the bottom timeline bar to scrub. Scrubbing pauses playback.
- Press **Space** to pause or resume.
- Press **Left/Right** to seek backward/forward by 0.25 seconds and pause.
- Press **Home/End** to jump to the beginning/end and pause.
- Click the play/pause icon at the left of the control strip.

After a manual seek, playback resumes forward. Losing window focus pauses
the animation. The Bezier demo automatically reverses at the end;
Lissajous plays its introduction once and then loops its curve chapter.

The controls are independent of `motiongfx::Timeline`. Each demo receives
a `PlaybackState` in `rebuild_scene` and uses its absolute `time`. A
timeline demo calls `set_target_time(playback.time)`; a procedural demo
can simply evaluate its own math at `playback.time.as_secs_f64()`.

Override `VelloDemo::playback_config` to choose the preview duration and
mode (`Once`, `Loop`, `PingPong`, or `LoopFrom`). The default is a 30-second
preview that stops at the end. The range can be any useful test interval;
it doesn't have to be a timeline's duration. The host reserves a separate
control strip, so each demo's `size_changed` still describes its drawable
area and doesn't need to know how the controls are laid out.

For a low-level **custom host integration** using **no MotionGfx timeline**, run:

```sh
cargo run -p vello_winit_example --example procedural_wave_low_level
```

This implements `VelloDemo` manually to demonstrate how custom drawing can use
the shared preview controls. It is not the recommended scene-authoring pattern;
use the authored examples for that, or `timeline_wave` for the orchestrated
MotionGfx wave comparison. Its wave is a pure function of time, so scrubbing
reconstructs the picture
directly. Stateful simulations belong in `scene.simulate` instead, which runs
them at compile so they can be scrubbed (see the `simulations` example).

Read `examples/bezier_explainer.rs` in order: reusable grid construction,
signals/computed geometry, object creation, then the timeline. It uses
standalone `signal(...)` for guide opacity, probe position and bend. `.map(...)`
and `computed!` describe shared calculations without borrowing the scene. Computed
positions feed circles, connecting lines and the exact quadratic directly in
their constructors; no `scene.bind_mut` or explicit `scene.bind` calls are used.
The reusable grid helper creates styled lines whose `reveal` properties are
animated together in the timeline without procedural point-buffer updates.

The lesson keeps its original 14.4-second timing and automatic reverse playback,
using `Window::playback_mode(PlaybackMode::PingPong)`. An exact quadratic replaces
the old 180-segment curve; changing bend updates its control point, while holds
reuse geometry. Labels are anchored `Text` objects. Chapter changes are discrete
timeline events, so changing durations does not require fixing time thresholds.
The readout is computed from `t` and `scene.time()`; the shared controls display
pause/reverse status. The scene footer gives input instructions.

Start experimenting with the control points, relative bend offsets, or action
durations. Coordinates now use the shared authoring convention: centered, with
positive y upward. Signal/builder type safety, exact curve math, cache reuse and
backward seeking are covered by reusable backend tests:

```sh
cargo test -p vello_motiongfx
```

To include the shared clock/control tests and all demos:

```sh
cargo test -p vello_winit_example --all-targets
```

The existing, more elaborate Lissajous table is also available:

```sh
cargo run -p vello_winit_example --example lissajous
```

This example now uses `Scene`, `Line`, `Circle`, and precomputed `Path` objects.
Each curve has start/end signals: reveal the end, hold, then advance the start
to erase it. Reference dots derive their positions from the appropriate first
row/column end signal. All curves on a diagonal start together, with 80ms
between diagonals; each draws for 1.5s, holds for 0.8s, then erases for 1.5s.
The original 1% cutoff hides tiny curve remnants at both ends.

One timeline runs the grid intro and then the staggered diagonal groups.
Nested `flow` groups describe the grid pairs; `all` diagonal groups contain
each curve's reveal/hold/erase `chain`. These helpers use core
ordering without manual delay calculations or raw fragment plumbing.
A `marker("loop")` between the intro and the waves gives `LoopFrom` its
start, keeping playback timing derived from the authored actions. At the default 12x6 size,
the intro is 1.25s and the curve chapter is 5.08s. Drawing uses centred y-up
coordinates and the standard host's canvas fitting on resize. There is no
custom world, subject registration, timeline sampling, or Vello draw loop in
the example. Its reusable ring/crosshair/dot component and procedural math
remain visible in the animation file. Headless conversion regressions live
separately in `examples/support/lissajous_tests.rs`.

## Crate boundaries

Authored examples import their shapes, styles, signals and 2D scene alias from
`motiongfx_2d`. The shared lifecycle lives in `motiongfx_authoring`.
`vello_winit_motiongfx::Window` samples that animation and uses a separate
`vello_motiongfx::Renderer` to record Vello commands. Geometry and text caches
belong to the renderer. Existing low-level examples intentionally keep their
custom Vello drawing. See [architecture](../../docs/architecture.md).

## Analytical spring comparison

```sh
cargo run -p vello_winit_example --example spring_curves
```

Three panels compare physical, visual and timed springs, with settling-time
readouts, moving balls and synchronized curve markers. Edit/add presets in
`experiments()` using the normal Spring builders: stiffness, damping, mass,
duration, bounce and rest tolerances are available as appropriate to each mode.
Balls alternate direction automatically. Each run waits for the longest spring;
the shared graph time axis automatically expands to show every settling tail.
Settings smoothly morph between runs; labels show their current main parameters
and settling duration. The shared time axis changes continuously during a morph.
Active spring coefficients stay fixed during each ball run.
After each run, curve markers rewind smoothly along the current curves before
the next settings morph; demonstration balls hold their settled endpoints.
The preview supports the existing Space/playback/scrubbing controls.

Rest tolerances are normalized fractions, not pixels. See
[spring semantics and current limits](../../docs/springs.md).
