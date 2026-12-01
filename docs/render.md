# scenery_render: design

Status: phase 7a done (2026-12-02); 7b next. Phase 7 of
[scenery-plan.md](scenery-plan.md).

`scenery_render` turns a **display list**, a plain value describing what a
frame draws, into pixels. It replaces `vello_motiongfx` and has no
dependency on MotionGfx, so anything that can describe a frame can use it.

## Two steps

- **7a, Vello only.** The display list, a Vello backend that encodes it
  into a `vello::Scene`, and the walk from `motiongfx_2d`'s `Canvas` into a
  display list. Hosts, the editor and the examples move to it, and
  `vello_motiongfx` is removed. The frames must be **identical** to
  today's: the same encoding, byte for byte.
- **7b, instanced pipelines beside Vello.** Our own wgpu pipelines for
  rectangles, circles and capped lines, with Vello for everything else and
  a Vello-only mode kept as reference, fallback and benchmark baseline.
  `scenery_render` takes over the GPU side from the hosts here.

Splitting them keeps the risk-free move checkable exactly; any difference
in 7b can only come from the new pipelines.

## Crates

| Crate | Owns |
| --- | --- |
| `scenery_render` | `DisplayList` and its primitives (kurbo and peniko types only); the `vello` feature adds the Vello backend |
| `motiongfx_2d` | `Painter`: walks a `Canvas` into a display list, with the caches that walk needs (visible path ranges, triangle outlines, shaped text) and the font system |
| hosts (`vello_winit_motiongfx`, `zgui_editor`) | the GPU side in 7a, unchanged: they encode the display list into their `vello::Scene` next to their own content (playback controls, custom demos) |

The display list has no dependency on Vello, so `motiongfx_2d` (portable
objects and geometry) depends only on `scenery_render`'s data types, not
on wgpu. The walk lives with the world, where `scenery_2d`'s will live
after phase 9. The preview controls' pixel font (`lettering`) moves to
the winit host, its only user.

## The display list

Taken from `zgui-scene`'s layout, which is built for the same job:

- **One `Vec` per primitive kind**, not one `Vec` of an enum, each
  element a plain `Copy` struct. A run of one kind is a contiguous slice,
  which is what an instanced pipeline uploads.
- **Variable-sized data in side tables addressed by index or range:**
  stroke styles (a dash pattern has variable length), outline path
  elements, shared path geometry, glyphs and variable-font coordinates.
- **Paint order** as a list of `(kind, index)` items. In 7b, ordering by a
  bounds tree (an item gets one more than the highest order it overlaps,
  so items at equal order never overlap and batch together) replaces it.
- **Per-frame tables.** The list is cleared and refilled each frame;
  indexes are IDs. zgui's persistent interned tables exist for replaying
  retained recordings, which a redrawn canvas never does.

Primitives in 7a, each with its transform, optional fill and optional
stroke:

| Primitive | Geometry | Drawn by Vello as |
| --- | --- | --- |
| `Rect` | rectangle and corner radius | `RoundedRect` |
| `Circle` | radius | `Circle` |
| `Segment` | two points (a line's shaft) | `Line` |
| `Outline` | a range of the shared path elements (triangles, chevrons) | the element slice |
| `Path` | shared `Arc<BezPath>` geometry (no copy per frame) | the path |
| `Glyphs` | font, size, coordinates, a range of glyphs | a glyph run |

Vello flattens curved shapes and dashes with tolerances that depend on the
shape's type, so the backend passes the same kurbo shape types the old
renderer did; that is what keeps the encoding identical.

**Precision.** The display list keeps kurbo's `f64` geometry and
transforms. An `f32` list would round values the old renderer passed in
full, so encodings would differ by an ulp here and there and the exact
check above would be lost. The instanced pipelines in 7b pack `f32`
instances when uploading, one linear pass per frame; zgui stores
upload-ready instances directly because a UI works in `f32` pixels
already.

## Borrowed from zgui (Apache-2.0, studied, not depended on)

Now: the display list as a value (testable without a GPU), one vector per
kind, side tables by index.

7b: draw order from a bounds tree; Vello content rendered into a scratch
texture and composited at its place in the order (Vello clears what it
draws into and can't draw mid-frame); one colour rule (premultiplied,
gamma-encoded values everywhere, no `*Srgb` attachments, which would move
blending into linear light); a persistent target copied to the surface;
a frame result saying whether work was submitted.

Not taken: damage and partial redraw, and persistent interned tables.
Both serve a retained UI.

## Later

- Custom shaders: an instanced kind defined outside the crate with its own
  WGSL, or an effect pass over a layer.
- Layers with their own camera and projection, composed in order (one
  layer draws straight to the target); a future 3D layer is one more
  pipeline.
- Glyphs from an atlas, for UI text.

## Verification

- **Same frames:** every example is sampled at 59 times (forward steps
  and jumps back and forth) and each frame's `vello::Scene` encoding is
  fingerprinted (all streams, glyph runs by font bytes). The fingerprints
  recorded with `vello_motiongfx` must match after the move. Set
  `MGFX_FINGERPRINTS=<dir>` when running the examples' tests to write them.
- **Cost:** instruction counts (callgrind) for drawing a mixed scene of
  2,000 objects, warm and cold, before and after. The display list adds a
  pass, which must not make encoding measurably slower.
- `vello_motiongfx`'s tests move with the code they test.

## 7a results

- **Same frames:** all 708 fingerprints (12 examples, 59 frames each)
  match the ones recorded with `vello_motiongfx`, and the 51 renderer
  tests, which compare encodings against scenes built with direct Vello
  calls, pass unchanged in `motiongfx_2d`.
- **Cost** (instruction counts, 2,000 mixed objects): +3.0% per warm frame
  (197M to 203M for 20 frames) and +7.4% for the cold first frame, where
  the list's buffers grow once. What remains is writing each item and
  stroke into the list and reading it back, about 60 instructions per item
  against roughly 4,900 per object for painting and Vello encoding
  together; `#[inline]` on the list's push methods took it from +4.2%.
  This is the price of Vello-only mode; in 7b, basic shapes skip Vello's
  encoding instead.
