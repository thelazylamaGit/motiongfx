# Scenery Render

What a 2D frame draws, and the backends that draw it. It has no dependency
on MotionGfx: anything that can describe a frame can paint one. See
[the design](../../docs/render.md).

A painter sends a frame's items to a `Sink`, one call per item in paint
order: rectangles (possibly rounded), circles, segments, short outlines,
shared paths and glyph runs. Shapes arrive as kurbo's own types and
paint as a fill colour plus an optional borrowed stroke, so each backend
gets exactly what the painter knows and copies only what it must.

- `vello::Recorder` (feature `vello`) records each item straight into a
  `vello::Scene`, after whatever the scene already holds, so a host can add
  its own content (controls, overlays) around it.
- `cpu::Renderer` (feature `cpu`) draws on the CPU with `vello_cpu`: paint
  into it, then `render` the frame over a background into a premultiplied
  RGBA8 buffer. No GPU is needed, for headless export, tests and machines
  without compute shaders.
- `DisplayList` records a whole frame, one vector per primitive kind plus
  side tables, for backends that need all of it before drawing. `replay`
  sends it to any sink. Clear and refill it each frame; it keeps its
  allocations.

```rust
use kurbo::{Affine, Rect, Stroke};
use peniko::Color;
use scenery_render::{DisplayList, Paint, Sink, StrokePaint};

let outline = Stroke::new(2.0);
let mut list = DisplayList::new();
list.rect(
    Affine::IDENTITY,
    Rect::new(0.0, 0.0, 40.0, 20.0).to_rounded_rect(4.0),
    Paint {
        fill: Some(Color::BLACK),
        stroke: Some(StrokePaint {
            style: &outline,
            color: Color::WHITE,
        }),
    },
);
assert_eq!(list.len(), 1);
```

Painters are generic over the sink, so calls are statically dispatched;
the trait isn't meant for `dyn Sink`. MotionGfx scenes are painted by
`motiongfx_2d::Painter`. An instanced wgpu backend is in progress.
