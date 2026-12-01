# Scenery Render

What a 2D frame draws, as a value, and the renderers that draw it. It has no
dependency on MotionGfx: anything that can describe a frame can fill a
`DisplayList`. See [the design](../../docs/render.md).

A `DisplayList` holds one vector per primitive kind (rounded rectangles,
circles, segments, short outlines, paths, glyph runs), plus side tables for
data whose size varies: stroke styles, outline path elements, shared path
geometry, glyphs and variable-font coordinates. Items are read back in paint
order with `items()`. Clear and refill the list each frame; it keeps its
allocations. Geometry and transforms stay kurbo `f64` values, so a backend
passes on exactly what it was given.

```rust
use kurbo::{Affine, Rect};
use peniko::Color;
use scenery_render::{DisplayList, Paint, RectItem};

let mut list = DisplayList::new();
let outline = list.stroke(kurbo::Stroke::new(2.0), Color::WHITE);
list.rect(RectItem {
    transform: Affine::IDENTITY,
    rect: Rect::new(0.0, 0.0, 40.0, 20.0),
    radius: 4.0,
    paint: Paint {
        fill: Some(Color::BLACK),
        stroke: Some(outline),
    },
});
```

With the `vello` feature, `scenery_render::vello::encode(&list, &mut scene)`
records a list into a `vello::Scene`, after whatever the scene already holds,
so a host can add its own content (controls, overlays) around it. The host
still submits the scene through Vello's GPU renderer; the GPU side moves here
with the instanced pipelines.

MotionGfx scenes are painted into a list by `motiongfx_2d::Painter`.
