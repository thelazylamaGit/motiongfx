# Scenery Render wgpu

Draws a [`scenery_render`](../scenery_render/README.md) display list with
one instanced wgpu pipeline for simple shapes, and Vello for everything
else. In progress: it draws and matches Vello closely; overlap ordering,
bounds-sized scratch textures and host integration come next. See
[the design](../../docs/render.md).

Each frame is split into runs in paint order. Rectangles with one corner
radius, circles and segments that the shape pipeline can draw exactly
become 60-byte instances (transform, geometry, colours packed as Vello
packs them), one instanced draw per run. Dashed outlines, bevelled
corners, paths, text and anything else go to a Vello renderer the caller
lends: straight into the target when nothing lies under it, otherwise into
a scratch texture composited in order.

`Renderer::render(device, queue, vello, frame, target)` draws into an
`Rgba8Unorm` texture (`TARGET_FORMAT`) with `RENDER_ATTACHMENT` and
`STORAGE_BINDING` usage. Edges are antialiased from the pixel's footprint
in each shape's own space: boxes by exact per-axis coverage, round edges
along their normals. `tests/against_vello.rs` compares every kind with
Vello on the machine's GPU (skipped without one).
