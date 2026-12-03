# Working on MotionGfx

Read [docs/architecture.md](docs/architecture.md) before changing the authoring,
signals, Vello, or preview architecture, and
[docs/authoring-redesign.md](docs/authoring-redesign.md) for how animations are
represented and compiled. Crate READMEs explain individual APIs; example source
is the reference for working usage.

## Project direction

- Build a concise, strongly typed Rust motion-graphics authoring experience,
  inspired by Motion Canvas and Manim. Support procedural code, reusable
  components, and seeking through orchestrated animations.
- Animations are values (`Animation`), combined with `chain`/`all`/`flow`/
  `wait`/`marker` and passed to `scene.compile(..)`, which lowers them to
  MotionGfx's existing timeline. Keep core's timeline, interpolation, baking
  and sampling as the foundation; don't add a competing timeline or evaluator.
- Keep window/GPU setup and playback controls out of animation descriptions.
  `scenery_motiongfx` owns shared scene/sampling and compiled-scene sound;
  `scenery_2d` owns the independent world/objects/painter; `motiongfx_2d`
  retains the old graphics authoring path during migration;
  `scenery_text` owns font shaping/layout; `scenery_audio` owns sound
  resources, voices, mixing, clock-driven playback and audio output;
  `scenery_render` owns the paint sink, the display list and the `Movie`
  players show, and the `scenery_render_*` crates the backends;
  `scenery_player` (the lightweight player) and `zgui_editor` play any
  `Movie`. No Scenery crate depends on MotionGfx, so they can move to their
  own repository; `motiongfx_2d`'s `PaintedScene` makes a compiled canvas a
  `Movie`. See [the implemented separation](docs/backend-separation.md).
- Prefer explicit object creation and understandable animated properties.
  Short examples must still describe their objects, math, and animation; hiding
  a whole demonstration behind an example-specific binding is not an API gain.
- Keep the API small. Improve the existing API before adding overlapping
  alternatives, a general UI framework, ECS, or a new reactive framework.
  Remove what nothing uses. Future ideas in the docs are not instructions to
  implement them.
- Only allocate what a case needs; check type sizes and per-item allocations
  when designing data structures.

## Authoring and correctness

- Reactive inputs are standalone `signal(..)`, `.map(..)`, `computed(..)` and
  `computed!`. Prefer expression closures for simple math; explicit `return`
  is welcome in multi-statement calculations.
- Borrow named reusable signal/computed descriptions in builders; inline
  temporaries can move. Explain ownership clearly when discussing it with
  users new to Rust.
- Preserve arbitrary-time sampling, including backward seeks. Timeline baking
  resolves action targets; it does not precompute every procedural frame.
- Report authoring mistakes with the user's file and line: `#[track_caller]`
  panics for misuse visible while building, collected `compile` errors for
  problems found while compiling.
- Measure before claiming a performance change (setup, sampling and rendering
  are separate costs). A/B CPU work by instruction count first:
  `scripts/callgrind/ab.sh` (callgrind in WSL; usage in the script) builds a
  gungraun harness against a revision and the working tree, with one codegen
  unit so unchanged code keeps its counts. Counts are deterministic, so no
  difference is noise; read per-function counts before attributing one. Wall-clock bench noise on this
  machine reaches ~30%; use Criterion through `scripts/bench.ps1` only for
  effects counts can't show (cache misses, memory bandwidth), against a
  baseline saved in the same session.
- Preserve user edits. Commit finished, verified work in focused commits on
  the current branch; don't push unless asked.

## Documentation

Follow the Rust API guidelines for doc comments:

- Start with one sentence saying what the item does or is, in the reader's
  terms. Don't restate the name, and don't list what it doesn't do.
- Document every public item. Add `# Panics` and `# Errors` sections where
  they apply, and a short `# Examples` block on main entry points. The
  authoring, 2D, Vello and host crates set `#![warn(missing_docs)]`, so
  clippy with `-D warnings` fails on an undocumented public item.
- Comments inside code explain *why*, not what the next line does.
- Performance notes, measurements and design history belong in `docs/`, not in
  doc comments.

Update the architecture note and relevant READMEs when a decision, public API,
or limitation changes. Keep this file short and link to details rather than
duplicating them.

## Verification

Build and test only the crates below. Never run workspace-wide commands
(`--workspace`). The Bevy crates (`bevy_motiongfx`, `bevy_examples`) are
excluded from the workspace and are outside this work.

```sh
P="-p scenery_text -p scenery_2d -p scenery_motiongfx -p motiongfx_2d -p scenery_audio -p scenery_render -p scenery_render_vello -p scenery_render_vello_cpu -p scenery_render_wgpu -p scenery_player -p vello_winit_example -p zgui_editor"
cargo test $P --all-targets
cargo test -p scenery_text -p scenery_2d -p scenery_motiongfx -p motiongfx_2d -p scenery_audio -p scenery_render -p scenery_render_vello -p scenery_render_vello_cpu -p scenery_render_wgpu -p scenery_player -p zgui_editor --doc
cargo clippy $P --all-targets -- -D warnings
cargo fmt $P -- --check
# Every audio backend and the host's audio feature:
cargo test -p scenery_audio -p scenery_motiongfx -p scenery_player -p zgui_editor --all-features --all-targets
cargo clippy -p scenery_audio -p scenery_motiongfx -p scenery_player -p zgui_editor -p vello_winit_example --all-features --all-targets -- -D warnings
# Independent and individually enabled audio backends:
cargo test -p scenery_audio -p scenery_motiongfx --no-default-features --all-targets
for F in fundsp rustysynth symphonia cpal; do
  cargo test -p scenery_audio -p scenery_motiongfx --no-default-features --features scenery_audio/$F,scenery_motiongfx/$F --all-targets
done
```

When core crates change (`motiongfx`, `motiongfx_interp`, `peniko_motiongfx`),
also test them, run `cargo check -p motiongfx --no-default-features` (no-std),
and clippy core with `--features diagnostics`.

```sh
cargo test -p motiongfx -p motiongfx_interp -p peniko_motiongfx --all-targets
cargo check -p motiongfx --no-default-features
cargo clippy -p motiongfx -p motiongfx_interp -p peniko_motiongfx --all-targets --features diagnostics -- -D warnings
cargo doc -p scenery_audio -p scenery_motiongfx --no-deps
cargo doc -p scenery_audio -p scenery_motiongfx --all-features --no-deps
```

Put meaningful engine/API tests in crate tests. Every example has a headless
build-and-sample test; avoid adding assertions that merely repeat an example's
authored sequence. Report whether windows were visually checked; compilation
is not visual validation; likewise, say whether audio was actually heard
(offline renders and tests are not a listening check).

The workspace excludes `velyst_motiongfx` pending compatible Bevy/Velyst
dependencies; do not treat it as a working native Vello text integration.
