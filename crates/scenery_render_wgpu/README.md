# Scenery Render wgpu

Draws a [`scenery_render`](../scenery_render/README.md) display list with
one instanced wgpu pipeline for simple shapes, and Vello for everything
else. In progress: the plan exists, the GPU side is next. See
[the design](../../docs/render.md).

Each frame is split into runs in paint order. Rectangles with one corner
radius, circles and segments that the shape pipeline can draw exactly
become 60-byte instances (transform, geometry, colours packed as Vello
packs them), one instanced draw per run. Dashed outlines, bevelled
corners, paths, text and anything else go to Vello, rendered into a
scratch texture and composited in order.
