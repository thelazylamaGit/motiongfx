# Scenery and MotionGfx: plan

Status: proposed 2026-12-01, not yet approved. Nothing here is implemented.
Phases are done in order, and each needs explicit approval before it starts.
"Future" sections record directions to keep possible; they are not
instructions to build them.

## Goals

- Animation targets that are plain data where they can be, so scenes can be
  serialised, shown in an editor, edited in a node graph and hot reloaded.
- A `.back()` that returns a property to where it would have settled, even
  when it was interrupted (like a CSS transition).
- **Scenery**: a family of standalone 2D crates with no dependency on
  MotionGfx and no compromise between its two uses:
  - a data-oriented **canvas** world (`scenery_canvas`) built for many
    objects changing every frame: motion graphics, simulations, games;
  - a retained, incremental **UI** framework (`scenery_ui`, future) built
    for small changes doing small work, as zgui does;
  - shared, policy-free libraries underneath both: text, rendering,
    windowing and input, audio.
- MotionGfx stays world-agnostic. Scenery connects to it through one
  integration crate, `scenery_motiongfx`, the way Bevy connects through
  `bevy_motiongfx`.
- Authoring stays as flexible as today: signals, `.map`, `computed!` and
  `.fill(signal)` while building objects.

## Decisions

| Question | Decision |
| --- | --- |
| How targets are stored | A new core `Target<T>` (`To`, `Offset`, `Multiply`, later `Back`, `Custom`) behind every action. Additive: the `Action<T>` closure trait and existing methods stay, so Bevy and examples don't break. |
| `.back()` semantics | Returns to the value the property would have settled at without this animation. Resolved while baking. Sampling doesn't change. |
| `.wait(d)` | Sugar for `chain([self, wait(d)])`; the counterpart of `.delay(d)`. |
| Reactivity in `computed` | Stays as Rust closures. A data expression form only arrives with a node graph or scripting language. |
| Shared reactivity between timeline and UI | No. The timeline keeps authoring's prepared `BindingPlan`. A future UI picks a fine-grained system (`reactive_graph` is the lead candidate). |
| Middle 2D layer (`motiongfx_2d`) | Removed. Explicit integration crates instead. |
| Naming | `motiongfx_*` for crates that work with any world; `scenery_*` for the framework; `scenery_motiongfx*` for the integration. |
| World storage | Node table + typed per-kind tables + optional sparse sets. No general ECS and no scheduler. Confirmed by prototype first. |
| Parallelism | Data parallelism inside fixed pipeline stages, behind a feature. No system scheduler. |
| Adding and removing objects | Supported in the world and on the timeline (lifetimes that respawn on seek). |
| `.fill(signal)` with Scenery's builders | A typed `IntoField` trait in Scenery's builders. Fallback: `scene.bind(..)` after `add`. No macro-generated wrappers. |
| Macros | None that hide design. Kinds, fields and capabilities are ordinary traits and types. A `macro_rules!` may later remove purely mechanical repetition, written after the hand-written version exists. |
| Canvas and UI | Separate worlds, pipelines and reactivity, each optimised for its workload. They share only policy-free libraries (text, rendering, windowing and input, audio, easing and springs). See "Canvas and UI". |
| UI authoring | A builder API first. Later a Svelte-like component DSL (markup, Rust in place of `<script>`, scoped styles) that compiles to the builder API. |
| GUI, now and later | Now: zgui for GUI (the editor), showing the canvas through `zgui-wgpu`'s surface element. Later: our own `scenery_ui`, Stylo-free, taking much from zgui's design, reusing Scenery's shared crates and driven by the custom DSL. See "Relation to zgui". |
| Rendering | `scenery_render`: our own wgpu renderer with instanced pipelines for simple shapes (rects, rounded rects, circles, rings, borders, capped lines, box shadows, atlas glyphs) and Vello as one pipeline for general paths, dashed and joined strokes, and SVGs. Static vector content is rasterised once into an atlas. A display-list interface, as `zgui-render` has. Confirmed by measurement first. |
| `scene.add` | Kept: immediate and typed (unlike Bevy's deferred, untyped `spawn`). |
| Layout | Optional, per subtree, using Taffy. Layout and animation compose through separate transform layers. |
| Invalidation | Each field description states what changing it invalidates (transform, paint, shape, layout), like a browser's compositor/paint/layout tiers. |
| Serialisation | Scenery saves worlds. `motiongfx_scene` saves animations that refer to named fields, resolved by the integration. |

## Target architecture

### Crates

```
MotionGfx (agnostic of any world)
  motiongfx_interp     interpolation, springs                      no_std
  motiongfx            timeline, Target<T>, bake, sample           no_std
  motiongfx_authoring  Animation, Scene<M>, signals, bindings
  motiongfx_scene      serialisable animation documents

Scenery shared libraries (no MotionGfx dependency, no world of their own)
  scenery_text         shaping, layout, glyph mapping; later editing support
                                                         (was motiongfx_text)
  scenery_render       display list and wgpu renderer: instanced pipelines for
                       simple shapes, Vello for general vectors, atlases,
                       layers, effects; retained recordings for UI, batches
                       for the canvas                    (was vello_motiongfx)
  scenery_winit        window, surface, input events, accessibility adapter,
                       frame loop               (window half of vello_winit_motiongfx)
  scenery_audio        instruments, voices, mixer, output (engine half of motiongfx_audio)

Scenery canvas (no MotionGfx dependency)
  scenery_canvas       world: nodes, kinds, optional sets, transforms,
                       camera, draw order, change versions, registry
  future: canvas layout through Taffy (feature or scenery_canvas_layout)

Scenery UI (future; no MotionGfx dependency)
  scenery_ui           document tree, styles, incremental style → layout →
                       paint pipeline, events, focus, accessibility, widgets
  scenery_ui_dsl       Svelte-like component compiler targeting the builder API

Integration
  scenery_motiongfx    model, handles, field descriptions, builder hook,
                       Interpolation markers (absorbs peniko_motiongfx),
                       timeline sound events, playback module,
                       features: text, audio, layout, player (window)
  zgui_editor          zgui UI on scenery_motiongfx; shows the canvas
                       through zgui-wgpu's surface element

Unchanged and outside this work: bevy_motiongfx (excluded from the workspace)
```

Removed: `motiongfx_2d`, `motiongfx_text`, `motiongfx_audio`,
`peniko_motiongfx`, `vello_motiongfx`, `vello_winit_motiongfx`. Their
contents move as listed.

Guard rule: no `scenery_*` crate except the integration depends on a
`motiongfx` crate, apart from `motiongfx_interp` (easing and springs, which
has no timeline and could later be renamed to reflect that). A Scenery-only example
proves this with every change.

### What moves where

| Today | Goes to |
| --- | --- |
| `motiongfx_2d`: `Canvas`, shapes, geometry, styles, transforms, parenting, draw order, camera, background | `scenery_canvas` |
| `motiongfx_2d`: `Object<T, M>`, `Handle<T>`, field markers, capability traits, `bind_mut` targets, `Model2d`, aliases | `scenery_motiongfx` |
| `motiongfx_text`: shaping, layout, glyph mapping, bounds | `scenery_text` |
| `motiongfx_text`: `Interpolation` impls (`FontWeight`, …) | `scenery_motiongfx` (local marker type) |
| `peniko_motiongfx` | `scenery_motiongfx` |
| `motiongfx_audio`: synthesis, samples, voices, output | `scenery_audio` |
| `motiongfx_audio`: `instrument.note(..)` as an `Animation` | `scenery_motiongfx` (`audio` feature) |
| `vello_motiongfx`: drawing, caches | `scenery_render` (drawing API) and `scenery_canvas` (walking the canvas world into it) |
| `vello_winit_motiongfx`: window, surface, event loop | `scenery_winit` |
| `vello_winit_motiongfx`: clock, play/pause/seek, audio sync | `scenery_motiongfx::playback` |
| `vello_winit_motiongfx`: keyboard controls, preview window | `scenery_motiongfx`, `player` feature |

## MotionGfx changes

### Data targets (phase 1)

Today every action is a `Box<dyn Fn(&T) -> T>`. Even `.to(v)` becomes
`move |_| v.clone()`.

**Constraint: upstreamable.** The core change has to be mergeable upstream:
no breaking change for `bevy_motiongfx` or existing examples, a clean API,
and measured evidence. Two findings shape the design (both checked with
small `rustc` programs):

- A closure passed through `impl Into<X>` loses its inferred signature:
  `|x| x + 10.0` stops compiling ("implementation of `Fn` is not general
  enough") and needs `|x: &f32|`. So the existing methods must keep their
  direct closure bounds; replacing them with one generic entry point would
  break every closure call site (18 in the Bevy examples alone).
- `Box<dyn Action<T>>` already implements `Fn(&T) -> T`, so everything that
  produces closures today (including `motiongfx_scene`'s registry and the
  Bevy scene backend) can feed the new storage unchanged.

So phase 1 is **additive**: the `Action<T>` trait and every existing method
(`act`, `act_step`, `act_builder`, `spring`) stay as they are. Storage
changes underneath them, and one method adds the data path:

```rust
/// What a change sets its property to, worked out from the start value
/// while baking.
#[derive(Clone)]
pub struct Target<T>(Repr<T>);

#[derive(Clone)]
enum Repr<T> {
    To(T),
    Offset { by: T, add: fn(&T, &T) -> T },
    Multiply { by: T, mul: fn(&T, &T) -> T },
    Custom(Arc<dyn Fn(&T) -> T + Send + Sync>),
}

impl<T> Target<T> {
    pub fn to(value: T) -> Self;
    pub fn offset(by: T) -> Self where T: Clone + Add<Output = T>;
    pub fn multiply(by: T) -> Self where T: Clone + Mul<Output = T>;
    pub fn custom(f: impl Fn(&T) -> T + Send + Sync + 'static) -> Self;
    pub fn kind(&self) -> TargetKind<'_, T>;   // To(&T), Offset(&T), Multiply(&T), Custom
}

// TimelineBuilder
b.act(id, path!(Bar.x), |x| x + 10.0);              // unchanged: stored as Custom
b.change(id, path!(Bar.x), Target::to(5.0));        // new: data, no allocation
b.change(id, path!(Bar.x), Target::offset(10.0));
```

- Names: `Target<T>` in core, built with lower-case constructors
  (`Target::to(v)`), since a public enum's variants would fix its
  representation. In the fork's authoring crate, the handle that
  `rect.fill()` returns (today `Target<I, S, T, F>`) becomes `Property`,
  and today's `Property<I, S, T>` (a field chosen at runtime through a
  `Path`) becomes `PathProperty`. Examples name neither type, so authored
  code doesn't change.
- The representation is private: constructors carry the bounds (`Add`,
  `Mul`) instead of the type, the `fn` pointers capture `<T as Add>::add`
  where the bound is known, and `kind()` is the read-only view for editors
  and serialisation. Equality never compares `fn` pointers.
- `ActionStorage<T>` (a public struct nothing outside core uses) holds a
  `Target<T>`. `get_action` keeps returning something callable.
- Authoring's `.to`, `.set`, `.offset` and `.multiply` use the data path;
  `.to_with(|x| ..)` uses `Custom`.
- `motiongfx_scene`: additive too. Built-in ops (`To`, `Offset`,
  `Multiply`) compile straight to `Target` values; `register_op` keeps its
  signature for custom ops, so the Bevy backend is untouched.
- Check sizes: `Target<[f32; 4]>` is 24 bytes in the prototype, inline,
  with no heap allocation for constant targets.

Evidence for the PR:

- **Same-binary comparison**: `motiongfx/benches/action_storage.rs` gains
  data variants of its `build`, `bake` and `scrub` scenes beside the closure
  ones, so closure vs data is compared in one run without cross-build noise.
- **No regression**: A/B of the existing closure benches against a baseline
  saved before the change, through `scripts/bench.ps1`.
- **Allocation counts**: a test with a counting allocator shows constant
  targets allocate nothing.
- `scrub` should not move (sampling never reads targets); it doubles as a
  control.
- Upstream CI checks the Bevy crates; locally they stay unbuilt unless
  explicitly approved for the PR.

If the measured gain is small, the PR's case is what data enables (phase 2's
`.back()`, inspection, `motiongfx_scene` without double boxing), with
evidence of no regression. Phase 1 and phase 2 may go upstream as one PR for
that reason.

### `.back()` and `.wait()` (phase 2)

```rust
fill.to(WHITE).over(LIGHT_TIME).back().over(FADE_TIME).interrupt()
fill.to(WHITE).wait(ms(150)).back()
all([others.opacity().to(0.2), title.scale().to(1.2)]).wait(s(1)).back()
```

Semantics:

- `.back()` returns every property the animation touched to its settled
  value, all at once, after the whole animation ends. It doesn't replay a
  chain backwards. Sounds and markers inside are left alone.
- **Settled value**: the value the property would have reached without this
  animation. With no interrupt, that is its start value. If it interrupted an
  earlier group, it is where that group would have finished. If that group
  ended in a `.back()`, that is its own settled value, and so on back.
- `.over()` and `.ease()` after `.back()` set the return's timing. Without
  them the return copies the timing of the way there.
- `.interrupt()` stays explicit. Retriggering without it remains a compile
  error at the author's line.
- `.wait(d)` is `chain([self, wait(d)])`.

Implementation:

- Authoring: `Node::Back(Box<Animation>, Timing)`. It lowers to the inner
  animation followed by one `Target::Back` clip per property touched, all in
  one interrupt group, so `drop_taken_over` already drops a pending return
  when a new flash takes over.
- Core, `cut_interrupted`: also record which group took over from which on
  each field, and keep the dropped clips' IDs (their actions are needed to
  replay where an interrupted group would have finished).
- Core, `bake_clip`: when a group's first clip on a field bakes, compute its
  settled value (replay the group it took over from, or use that group's
  settled value if it ends in `.back()`; otherwise the current value). An
  `Target::Back` clip's segment ends at it. The extra work only happens for
  interrupting groups that contain a `.back()`.
- Sampling doesn't change: a return clip is an ordinary `Segment` once baked,
  so arbitrary-time sampling and backward seeks keep working.

Tests: retrigger during the way there, the hold and the return; interrupt
chains three deep; backward seeks; `.back()` on `all`; springs; relative
targets inside an interrupted group. Docs: a section in `interruption.md`.
A/B core benches.

Open: whether a spring's return should reuse its parameters (needs a visual
check).

### Sorting flash (phase 3)

```rust
// before: a glow signal per bar, a mapped fill, a Bar struct
fn flash(&self, value: usize) -> Animation {
    let glow = &self.bars[value].glow;
    all([
        chain([glow.to(1.0).over(LIGHT_TIME), glow.to(0.0).over(FADE_TIME)]).interrupt(),
        self.instrument.note(bar_note(value)).over(NOTE_TIME),
    ])
}

// after
fn flash(&self, value: usize) -> Animation {
    all([
        self.bars[value].fill().to(WHITE).over(LIGHT_TIME).back().over(FADE_TIME).interrupt(),
        self.instrument.note(bar_note(value)).over(NOTE_TIME),
    ])
}
```

`Bar`, the 64 `glow` signals and their 64 binding nodes go away. Measure the
sorting bench before and after.

## The canvas world (`scenery_canvas`)

### Three layers of storage

```
node table     every object: parent, ordered children, local transform,
               layout offset, world transform, visibility, clip, draw layer
               (dense; a traversal-order array, parents before children)
kind tables    Rectangles, Circles, Paths, Texts, …: render data per kind
               (dense columns, typed generational IDs)
optional sets  LayoutStyle, LayoutResult, Interactive, Focus, user components
               (sparse sets keyed by node, EnTT-style)
```

- **Kind tables** are column-oriented (struct of arrays). Hot fields used by
  rendering (transform, size, fill, opacity) are separate columns. Cold fields
  (stroke dash, cap, join) are grouped. The prototype tunes this.
- **Typed IDs** (`RectId`) mean that `.fill()` on a handle is checked when
  compiling. With an ECS, handles would be untyped entities and a missing
  component a runtime error.
- **Variable-size data** (path commands, strings) lives in arenas, with
  handles in the columns.
- **Custom data** on any object: an optional set defined by any crate.
- **Composite objects** (a plot, a labelled arrow): a subtree of built-in
  nodes under a group node. This covers most custom objects and keeps them on
  the fast rendering paths.
- **New kinds of primitive**: `Kind` is a trait. A user crate defines a kind
  table, registers it once and supplies its render function. Access stays
  typed (no type lookup per sample).

Why not a general ECS: our object kinds are a small fixed set, objects don't
change kind, and the frame is a fixed pipeline. An archetype ECS (Flecs,
`bevy_ecs`, `hecs`) is best at runtime-composed component sets and
scheduling systems, which we don't use. Per-kind tables are effectively
archetype tables declared at compile time. Optional sets give EnTT's
strengths where data really is optional. If Scenery ever needs
runtime-composed objects, revisit then.

### Object lifetimes

- `world.add(..) -> RectId` and `world.remove(id)` are immediate and O(1)
  (swap-remove plus a generational index), for games and sims.
- On a timeline, an object has a **lifetime**. Outside it, the object is not
  in the dense columns, so sampling, transforms and rendering skip it.
- Despawning frees dense column slots, render caches (path encodings, text
  layouts, later GPU instances) and sampled state. It keeps the object's
  description (its initial values), which is small.
- Baking is deterministic, so seeking back into a lifetime re-inserts the
  object from its description and samples it to the right state.
- Authored handles are stable keys that map to "current slot or absent", so
  they stay valid across despawn and respawn.
- Combined with sampling only clips near the playhead (C1 in
  `large-scenes.md`), despawned objects cost nothing per frame.

Uses: different bar counts per sorting algorithm, transitions between scenes
with different objects, freeing off-screen objects in large zoom-outs.

### Transforms

```
world = parent_world × layout_offset × local_transform
```

Layout writes `layout_offset`. Animation and game code write
`local_transform`. A laid-out box can still move, scale or `.back()` without
fighting its layout (CSS keeps `transform` separate from layout the same way).
Nodes with no parent and no layout have `world = local`, so flat scenes pay
nothing for hierarchy.

### Change tracking and the registry

- A version per column and per chunk (not per element). Render caches and a
  future retained UI redraw only what changed. Animation pays one cheap
  version bump per written column.
- A static description of every kind, component and field (names, value
  types, invalidation tier), written as ordinary trait impls (see "Rust
  patterns"). Serialisation, the integration's field resolution and a future
  node graph all read it.

### Frame pipeline and invalidation tiers

The host calls each stage explicitly; there is no plugin system or scheduler:

```
sample → bindings → layout → bindings that read layout → transforms
       → text layout → render preparation → render
```

Each field description states what a write invalidates:

| Tier | Examples | Work after a write |
| --- | --- | --- |
| Transform | `local_transform`, `layout_offset` | propagate that subtree (nothing for flat nodes) |
| Paint | fill, opacity, stroke colour | instance data only |
| Shape | path, text content, font size | rebuild that object's geometry or text layout |
| Layout | gap, padding, size of a laid-out node | re-run layout for its layout root, write `layout_offset` |

The sampler marks the right stages dirty from the tier, so a scene that only
animates transforms and colours never runs layout or shape rebuilding (the
browser's "compositor-only properties" fast path).

### Parallelism

Data parallelism inside each stage, behind a feature (Wasm and no_std may
lack threads):

- Sampling: columns are separate `Vec`s, so Rust gives disjoint `&mut`
  borrows without `unsafe`, and each column splits into chunks.
- Transforms: parallel subtrees from the traversal order.
- Render preparation: per kind, then per chunk.
- Text layout: one task per changed text.
- Bindings: parallel graph levels only if measurements justify it.
- Vello encoding: possibly chunks encoded into separate scenes and appended;
  untested.

Requirements designed in now: no global mutable state, separately borrowable
columns, `Send + Sync` closures (authoring already requires them). Measured
at 10k+ objects; at 64 bars threads cost more than they save.

## Integration (`scenery_motiongfx`)

### Sources for core

Core's `SubjectSource<I, S>` lends a source by ID. With column storage each
animatable column becomes a source type, so fields that share a value type
become newtypes (`Fill(Color)`, `Stroke(Color)`). A dense sampling plan,
resolved when compiling and sorted by column, writes one column at a time.

### Builders and `.fill(signal)`

Rust only lets `scenery_canvas` add methods to its own `Rectangle` builder, so the
integration can't add an inherent `.fill(signal)`. Scenery's builders
instead take any value that can provide a field, through a trait other
crates can implement for their own types:

```rust
// scenery: no reactivity, only "a value for this field, maybe provided later"
pub trait Extension: 'static { type Pending: Default; }
impl Extension for () { type Pending = (); }

/// A value for a field of type `T`, in a builder extended by `X`.
pub trait IntoField<X: Extension, T> {
    fn into_field(self, field: FieldKey, value: &mut T, pending: &mut X::Pending);
}
impl<X: Extension, T> IntoField<X, T> for T { /* store the constant */ }

impl<X: Extension> Build<Rectangle, X> {
    pub fn fill(mut self, fill: impl IntoField<X, Color>) -> Self { .. }
}

// scenery_motiongfx
pub struct Motion;  // Pending = the binding requests to register on `add`
impl<T: Clone + Send + Sync + 'static> IntoField<Motion, T> for &Signal<T> { .. }
impl<T: Clone + Send + Sync + 'static> IntoField<Motion, T> for &Computed<T> { .. }
```

- `X` comes before `T` on purpose: the orphan rule lets a downstream crate
  implement a foreign trait only if a local type (`Motion`) appears before
  any uncovered type parameter (`T`).
- `Rectangle::new(..).fill(&glow_color)` infers `X = Motion`. `scene.add`
  accepts `Build<K, Motion>` and turns the requests into bindings;
  `world.add` accepts `Build<K, ()>`, so a game carries no reactive state.
- A builder that is never passed to `add` (stored detached) may need its type
  written out, the same limitation as today's detached `Object<Circle>`.
- To confirm in the prototype: coherence accepts the blanket impl next to
  the integration's impls, inference with constants and signals mixed, and
  readable errors (`#[diagnostic::on_unimplemented]` on `IntoField`).

If the hook fails those checks, the fallback is `scene.bind(handle.field(),
input)` after `add`, not generated wrapper builders.

Everything else stays in the integration's hands: handles, `.fill().to(..)`,
`.back()`, `.interrupt()`, signals, `computed!`, `compiled.get(handle)`, and
interpolation through local marker types.

### `scene.add`

Kept. It calls `world.add`, records the object for compiling and returns a
typed handle. Building is single-threaded and immediate, so Bevy's deferred
`Commands::spawn` (made for parallel systems) has no advantage here.

### Playback and the player

- `scenery_motiongfx::playback`: clock, play/pause/seek, looping, audio sync
  (`audio` feature). No window; the editor uses it too.
- `player` feature: keyboard controls and the preview window on
  `scenery_winit`. Becomes its own crate only if it grows its own UI.

### Layout animation (`layout` feature)

- **Animated layout inputs** (gap, padding, sizes, `flex_grow`): layout
  re-runs for that subtree on each sample. Seeking works because layout is a
  pure function of its inputs.
- **Animated structural changes** (reorder, insert, remove): while compiling,
  the integration computes layout before and after the change and emits
  transform clips on `layout_offset` (FLIP, as in Framer Motion's `layout`).
  Playing them costs the same as an ordinary move.

## Reactivity

- Timeline: authoring's `BindingPlan`, prepared once, sorted, pulled once per
  sample, deterministic for backward seeks. Unchanged.
- `BindingPlan` gains "layout" as a node in its order, so a `computed` that
  reads a laid-out size runs after layout.
- UI (future): push-based fine-grained reactivity with effects and owned
  cleanup. Chosen when `scenery_ui` starts; `reactive_graph` (from Leptos)
  is the lead candidate, to be checked for weight and executor needs then.
  Only `scenery_ui` would depend on it.
- The two meet at the world: UI writes columns, the editor's inspector reads
  sampled values from the world.

## Serialisation and node graphs (future)

- `scenery_canvas` saves and loads worlds (and `scenery_ui` documents, later): entities and components through the
  registry, `serde` behind a feature. Useful to games without MotionGfx.
- `motiongfx_scene` saves animations that refer to entities and named fields
  (`FieldRef("Fill", ".color")`). `scenery_motiongfx` resolves names through
  Scenery's registry. Its current per-field "stage" seeds become a reference
  to a Scenery world snapshot.
- Gaps to fill in `motiongfx_scene` then: `any`, markers, sounds,
  `.interrupt()`, `.back()`, springs, object creation, bindings as named
  nodes. Evaluate its compiler and registry fully before extending them.
- A node graph lists nodes from the registry (components, animatable fields,
  their types) and emits `Target` values. Its expressions plug into the
  `BindingPlan`'s node slots alongside Rust closures.
- Data, not closures, also enables hot-reload diffing: compare old and new
  animation data and rebake only changed tracks.

## Rendering (`scenery_render`)

Vello encodes the whole scene on the CPU and runs its full compute pipeline
on the GPU every frame. A kept `Scene` can be appended again to skip CPU
encoding of unchanged content, but the GPU work repeats. For many simple
shapes an instanced renderer is cheaper: one instance (about 48–64 bytes) per
shape, only changed instances uploaded, antialiasing from a distance
function in the fragment shader, one draw per batch. It also needs no
compute shaders. zgui's `zgui-render-wgpu` uses this split (instanced marks
plus Vello for vectors) and is the reference to study (Apache-2.0; borrow
with attribution, don't depend on its internal crates).

| Instanced pipelines | Vello pipeline |
| --- | --- |
| rects, rounded rects, circles, ellipses, rings, borders | general paths, Béziers |
| straight lines with caps; possibly triangles and chevrons | dashes, joins, open path strokes |
| box shadows (analytic blurred rounded rect) | SVGs |
| glyphs from an atlas (UI text) | text under heavy scale animation (to measure) |
| atlas copies of static vector content rasterised once by Vello | vector content whose shape changes |

Hard parts, all inside `scenery_render`:

- **Draw order across pipelines.** Batch only where no other pipeline's
  content lies between in draw order; regroup batches whose bounds don't
  overlap. Vello output is rasterised separately and composited as a quad in
  order.
- **One colour and blending convention for every pipeline.** Premultiplied
  values, one encoding, attachment formats that don't silently move blending
  into linear light (zgui documents this trap: 50% grey over white reads 191
  as CSS specifies, 225 with an sRGB attachment).
- **Matching antialiasing** between distance-function AA and Vello coverage.
- **Effects** (layer blur, masks, layer opacity) as our own passes over both
  pipelines; Vello alone has no general blur.
- **Partial redraw** into a persistent target, for the UI.

Measure before moving anything: instanced quads vs Vello on 10k shapes, CPU
and GPU time per frame (GPU via timestamp queries).

## Canvas and UI

The canvas and the UI have opposite workloads, so each gets its own world,
pipeline and reactivity. Forcing one model onto both would slow one of them:

| | Canvas (`scenery_canvas`) | UI (`scenery_ui`) |
| --- | --- | --- |
| Typical change | many values every frame | a few values per event |
| Goal | throughput: dense writes, instanced drawing | latency: a small change does small work |
| Storage | a node tree in traversal order (fast per-frame propagation, optional Taffy layout) plus typed column tables | a document tree that keeps child order under frequent insertion and removal |
| Retention | geometry and text caches; instances rebuilt per frame | style, layout, text and paint recordings kept per node, each invalidated separately |
| Time | seekable timeline, deterministic | live; transitions run forward only |
| Reactivity | the timeline's prepared `BindingPlan` (in MotionGfx) | fine-grained push (`reactive_graph` is the lead candidate) |
| Styling | plain properties | style rules with states (hover, focus, pressed), tokens, transitions |

What they share has no opinion on either model, so sharing it costs neither
side anything:

- `kurbo` and `peniko` (geometry and colour).
- `scenery_text`: shaping, layout and glyph caches. The UI adds inline flow
  and editing on top; the canvas uses source-text selections.
- `scenery_render`: a display list and wgpu renderer that accepts both
  retained recordings (UI: reuse a node's recording until it changes) and
  batches (canvas: instanced runs of one kind). Layers, clipping, damage
  regions, atlases and effects live here. See "Rendering".
- `scenery_winit`: window, surface, input events, accessibility adapter.
- `scenery_audio`.
- `motiongfx_interp`'s easing and springs (`no_std`, no timeline) for UI
  transitions.
- Taffy, run by each world over its own tree through Taffy's tree traits.

Both worlds have hierarchies; they differ in how the tree is stored and
updated, not in whether it exists.

Visual features (strokes, gradients, shadows, clipping, masks, blend modes,
blur, images) are implemented once in `scenery_render`, so both worlds get
them. Each world then exposes a feature in its own terms: an animatable
column and field description in the canvas, a style property in the UI.
Vello currently offers a blurred rounded rectangle (enough for box shadows)
but no general layer blur or filters; those would need passes of our own in
`scenery_render`.

They connect without merging: a UI element can host a canvas (an editor
viewport draws a canvas world into its rectangle through `scenery_render`),
and a canvas can lay out its own subtrees with Taffy for layout animations.

### Canvas future work

- Layout: Taffy over the node table through its low-level tree traits;
  measures text through `scenery_text`.
- Feeding instanced pipelines straight from kind-table columns.

### UI future work

- Pipeline: reactive update → style → layout → paint recording → composite,
  each stage keeping what it can reuse, as zgui does.
- Hit testing (a spatial index only when something is interactive), input
  routing and bubbling, focus, scrolling and clipping, text editing
  (Parley), accessibility (an AccessKit tree from the document), theme
  tokens.
- Authoring, in order:
  1. A plain builder API, the source of truth.
  2. A Svelte-like component DSL: a markup section with bindings, Rust in
     place of `<script>`, and a scoped `<style>` section. It compiles to the
     builder API. Styles are parsed and checked at build time into typed
     style values, so there is no runtime CSS engine; state-dependent rules
     (`:hover`, `:focus`) become typed variants. The DSL is a language, so
     a procedural macro or build-time compiler is the right tool there; it
     hides no design, because everything it emits is the public builder API.
  Svelte is a good model here: it compiles components into direct,
  fine-grained updates with no virtual DOM, which matches a retained,
  incremental pipeline.

## Relation to zgui

[zgui](https://github.com/zortax/zgui) is a browser-engine-style application
framework: Leptos's `reactive_graph`, Stylo for real CSS (selectors,
cascade, media queries, transitions), its own block/inline/flex/grid layout,
a retained display list, Vello and wgpu rendering, AccessKit, several
platforms (winit, Wayland, DRM, web, headless) and a component library,
across about 60 crates.

`scenery_ui` aims at the same retained, incremental behaviour, with two
deliberate differences:

- **Styles compile to typed values** (from the builder API or the DSL's
  scoped styles) instead of running Stylo's cascade at runtime. Scoped styles
  can mostly be resolved per component at build time.
- **It shares text, rendering and windowing** with a canvas world designed
  for motion graphics.

zgui's breadth (full CSS, block and inline flow, many platforms, IME,
clipboard, drag and drop, a component library) is the scope to match over
time, not a starting point.

Decided order:

1. **Now:** build the canvas side (`scenery_canvas`, `scenery_render`,
   `scenery_motiongfx`). GUI is zgui: `zgui_editor` stays on zgui and shows
   the canvas through `zgui-wgpu`'s surface element, which exists to show
   textures from another wgpu renderer.
2. **Later:** our own `scenery_ui`. Stylo-free and lighter overall. It takes
   a lot from zgui's design (the document arena, animation tiers, retained
   pipeline, marks renderer, partial redraw), reuses Scenery's shared crates
   (`scenery_text`, `scenery_render`, `scenery_winit`, easing and springs),
   and is authored through the builder API and the custom Svelte-inspired
   DSL. The editor moves to it only once it covers what the editor needs.

Why not zgui for motion graphics as well: every animated object would be a
document element carrying records built for parallel selector matching and
the cascade; free-form shapes would live in `zgui-canvas` shape lists
updated as a whole by revision, without per-shape animatable fields; its
transitions run forward on a clock, while MotionGfx needs arbitrary seeking.
A `zgui_motiongfx` integration (writing sampled values into zgui's per-node
override columns) could still suit animating real UIs; it is not planned.

Why our own DSL rather than Svelte's compiler: Svelte's compiler is a
JavaScript toolchain whose parser expects JavaScript expressions and whose
output targets the DOM. The DSL borrows Svelte's design instead: `{#if}`,
keyed `{#each}`, `bind:`, event attributes, `class:` directives, scoped
`<style>`, runes as signals, `transition:` and `animate:flip` (the same
FLIP idea as canvas layout animation). A procedural macro inside `.rs`
files keeps the Rust code under rust-analyzer; prior art: Leptos `view!`,
Dioxus `rsx!`, `zgui-view-macro`. Styles are parsed at build time with
`cssparser` into typed values.

## Rust patterns

The design should read as a reference for clean library code. The patterns
it uses, and where:

- **Newtypes**: typed IDs (`RectId`), columns that share a value type
  (`Fill(Color)`, `Stroke(Color)`).
- **Generational indices**: stable handles that detect use after removal.
- **Traits with associated types and constants** describe kinds and fields
  without macros:

  ```rust
  pub trait Column: Copy + Send + Sync + 'static {
      type Value;
      const NAME: &'static str;
      const TIER: Tier;
  }
  /// A kind whose table stores column `C`.
  pub trait HasColumn<C: Column>: Kind {
      fn column(table: &Self::Table) -> &[C];
      fn column_mut(table: &mut Self::Table) -> &mut [C];
  }
  ```

  A capability is a bound: `impl<K: HasColumn<Fill>> Handle<K> { fn fill(..) }`
  gives every kind with a fill column a `.fill()` handle method, replacing
  today's `Fillable`-style traits.
- **Zero-sized marker types**: `Motion` for the builder extension;
  `Interpolation` markers, which let a crate implement a foreign trait for a
  foreign type (the orphan rule needs one local type in the impl).
- **Blanket impls**: constants are `IntoField` for their own type.
- **Typestate, where a wrong call would be a bug**: `Scene` →
  `CompiledScene` (exists); `BindingPlan` → a prepared plan returned by
  `prepare`, replacing today's runtime `prepared: bool` flag; the window
  builder. Not for runtime facts such as whether an object is currently
  alive, and not for builders whose fields all have defaults.
- **Builders by value** with `#[must_use]`.
- **Split borrows** of separate column fields for parallel stages, with no
  `unsafe`.
- **Errors**: `#[track_caller]` panics for misuse visible while building,
  typed error enums from `compile`, `#[diagnostic::on_unimplemented]` for
  readable trait errors.
- **`#[non_exhaustive]`** on public structs and enums that may grow;
  additive Cargo features only.
- **Macros**: none that hide a design decision. `macro_rules!` only for
  mechanical repetition, after the hand-written version exists; no
  procedural macros in the core design.

## Phases

Each phase leaves every example building, its headless test passing, and
verification clean. Each starts only when approved.

### Before the split

Everything here works in today's crates and carries over unchanged, or moves
as a whole module, when the crates split.

| # | Phase | Main crates | Exit criteria |
| --- | --- | --- | --- |
| 1 | Data targets (`Target<T>`), additive; `motiongfx_scene` built-in ops compile to it | `motiongfx`, `motiongfx_authoring`, `motiongfx_scene` | No box for constant targets; sizes checked; setup A/B measured |
| 2 | `.back()`, `.wait()` | `motiongfx`, `motiongfx_authoring` | Tests listed above; `interruption.md` updated; core A/B measured |
| 3 | Sorting flash on `.back()` | example | `glow` and `Bar` removed; sorting bench A/B |
| 4 | Prepared binding plan as a type (`prepare` returns it), replacing the runtime `prepared` flag | `motiongfx_authoring` | Misuse is a compile error; no behaviour change |
| 5 | Dense sampling plan in core: lens, subject, ease and interpolation resolved once when compiling, sorted by source type and field | `motiongfx` | Sampling A/B measured; backward seeks still tested |
| 6 | Crate seams that match the future split | text, renderer, host, audio | `motiongfx_text` no longer depends on `motiongfx_interp` (its `Interpolation` impls move to `motiongfx_2d` with a local marker); `vello_motiongfx` draws from `Canvas` alone (no `CompiledScene` or core types); `vello_winit_motiongfx` keeps window and loop separate from playback; `motiongfx_audio` keeps its timeline events in one module so the engine needs no authoring |
| 7 | Renderer prototype: instanced pipeline for rects, circles and capped lines beside Vello, one colour convention, GPU timestamps | `vello_motiongfx` (feature) | CPU and GPU frame times on 10k shapes, Vello vs instanced; decision recorded |
| 8 | Storage and builder prototype and decision record | scratch crate or benches | Measured: storage layouts, sampling writes, instance gathering, add/remove/seek, a Taffy pass over 10k nodes, parallel stages; `IntoField` checked for coherence, inference and errors on three examples |

### The split and after

| # | Phase | Main crates | Exit criteria |
| --- | --- | --- | --- |
| 9 | Create `scenery_canvas`; `motiongfx_2d` becomes `scenery_motiongfx` | `scenery_canvas`, integration | World and objects free of MotionGfx; examples on the integration |
| 10 | `scenery_text`, `scenery_render` | text, renderer | The display list knows no world; the canvas walks its world into it; instanced pipelines if phase 7 justified them |
| 11 | `scenery_winit`, playback and `player`; `scenery_audio` | hosts, audio | Old host crates removed; editor on the integration (zgui UI, canvas through `zgui-wgpu`) |
| 12 | Standalone proof and docs | example, docs | Scenery-only example (a sim) runs; dependency guard holds; AGENTS.md, architecture.md, READMEs updated |
| 13 | Object lifetimes on the timeline | `scenery_canvas`, integration | Despawn/respawn across seeks tested; sorting uses a bar count per algorithm |
| 14 | Canvas layout and layout animation | layout, integration | Animated inputs and FLIP reorders; sorting bars as children of a row |
| later | World serialisation and `motiongfx_scene` rework; `scenery_ui` and its DSL | | Separate plans |

AGENTS.md's verification list changes in phases 9–12 as crates are renamed.

## Risks and costs

- **Migration size.** Phases 9–12 touch every example, both hosts and the
  editor. Done one crate at a time with examples passing at each step.
- **Builder hook ergonomics.** Coherence, inference across mixed constants
  and signals, and error messages are unproven; the fallback (`scene.bind`
  after `add`) is longer to write.
- **Newtype sources.** Column storage needs a newtype per animatable column
  that shares a value type with another.
- **Layout compile cost.** FLIP needs layout at compile time for each
  structural change.
- **Scope.** A retained UI on zgui's level is a large project of its own.
  It stays future work with its own plan; nothing in the canvas or
  MotionGfx phases waits for it, but the shared libraries are designed with
  its needs in mind (retained recordings, damage regions, editing).
- **Two reactive systems** once a UI exists, by design.
- **`bevy_motiongfx`** drifts further from the native crates. It is excluded
  and not maintained in this work.
- **Crate count** stays at 11 through phase 12 (six removed, six added), but
  the integration gains feature combinations to verify (`text`, `audio`,
  `layout`, `player`), and the future crates add three more.

## Rejected alternatives

- Building `.back()` as a sample-time layer (Core Animation's model value):
  adds a second value per property and work to the sampling loop.
- A `motiongfx_2d` middle layer for both Scenery and Bevy: designed against
  one real implementation; a stack of associated types with an adapter
  underneath anyway.
- A data expression language for `computed` now: two ways to write the same
  thing, worse errors and slower evaluation, with closures still needed.
- One reactive system for timeline and UI: different workloads (prepared
  pull per frame vs dynamic push per event).
- A general ECS with a scheduler: its strengths are runtime-composed objects
  and system scheduling, which we don't use.
- Separate systems for layout animations and other animations: duplicates the
  timeline and sampling; invalidation tiers give the fast path instead.
