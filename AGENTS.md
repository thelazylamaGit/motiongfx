# Working on this MotionGfx fork

This fork holds MotionGfx's core crates (`motiongfx`, `motiongfx_interp`,
`peniko_motiongfx`, `motiongfx_scene`), upstream's examples and the Bevy
integration. Its additions to upstream (springs, interruptions, cues,
`.back()` and faster sampling) are designed in [docs/](docs); keep each one
offerable upstream as its own change.

Its main user is [Scenery](https://github.com/thelazylamaGit/Scenery),
checked out at `../../Scenery`, which holds the native authoring layer
(`scenery_motiongfx` and its 2D `canvas` module), the examples and the callgrind
harnesses. Nothing here depends on Scenery. A core change Scenery needs is
verified in both repositories (Scenery's AGENTS.md); Scenery builds against
this checkout through a path dependency.

## Direction

- Keep core's timeline, interpolation, baking and sampling as the
  foundation; don't add a competing timeline or evaluator.
- Preserve arbitrary-time sampling, including backward seeks. Baking
  resolves action targets; it does not precompute every procedural frame.
- Keep the API small; remove what nothing uses. Only allocate what a case
  needs; check type sizes and per-item allocations.
- Measure before claiming a performance change, by instruction count with
  Scenery's `scripts/callgrind/ab.sh` (its harnesses sample through core).
  Use Criterion through `scripts/bench.ps1` only for effects counts can't
  show, against a baseline saved in the same session.
- Preserve user edits. Commit finished, verified work in focused commits on
  the current branch; don't push unless asked.

## Documentation

Follow the Rust API guidelines: a one-sentence summary in the reader's
terms, docs on every public item, `# Panics` and `# Errors` where they
apply. Comments explain *why*. Measurements and design history belong in
`docs/`, not doc comments.

## Verification

Check only the packages a change touches, never workspace-wide
(`--workspace`). The Bevy crates (`bevy_motiongfx`, `bevy_examples`) are
workspace members so they can be run by hand, but they're slow to build and
outside this work: build and test them only when a change touches them, or
breaks them through a core API they use. `velyst_motiongfx` stays parked
outside the workspace. Upstream's `vello_winit_example` builds with the
core: check it (`-p vello_winit_example`) when a core API it uses changes.

```sh
P="-p motiongfx -p motiongfx_interp -p peniko_motiongfx"
cargo test $P --all-targets
cargo test $P --doc
cargo check -p motiongfx --no-default-features
cargo clippy $P --all-targets --features diagnostics -- -D warnings
cargo fmt $P -- --check
```
