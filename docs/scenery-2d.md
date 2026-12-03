# scenery_2d: storage design (phase 8)

Status: design, 2026-12-03. Phase 8 of [scenery-plan.md](scenery-plan.md):
build the storage as the real `scenery_2d` crate (no throwaway prototype),
measure the open questions below, record the decisions here, then migrate
in phase 9. Nothing is implemented yet.

Scenery is built for motion graphics: timeline-driven scenes, custom
animations and reusable components. Simulations that only step forward
work, but don't drive the design; games and open-ended simulations are
better served by an ECS (Bevy or a separate crate).

## The workload

What a frame does today, and what storage decides about it:

| Stage | Cost today | Set by storage? |
| --- | --- | --- |
| Sampling: queue the touched sequences, write each value | 75–95 ns per write ([large-scenes.md](large-scenes.md#measurements)); most of it core's hash lookups and queue, a few ns the write itself | Barely. Phase 5 (a dense sampling plan in core) is the lever |
| Bindings (`computed`, `bind_mut`) | Only those whose inputs changed | No |
| Parent transforms | Recomputed per object while painting (`parent_transform` recursion) | Yes |
| Painting: walk every object in draw order into the display list | 14 µs for the 64-bar sorting frame | Yes: walk order, locality, skipping unchanged work |
| Drawing | 0.33 ms for that frame, mostly Vello's fixed cost ([render.md](render.md#measurements)) | Only through change tracking (caching static runs) |

So storage is chosen for walking, hierarchy, change tracking and adding
or removing objects, with direct typed writes for sampling.

## Requirements

1. **Typed handles.** `rect.fill()` is checked at compile time; a handle
   can't name a field its kind lacks.
2. **Direct writes.** A sampled value lands with an index and a field
   projection: no hashing, no type lookup.
3. **Draw order** walked front to back cheaply, and changeable (bring to
   front, reparent).
4. **Hierarchy.** Any object can be a parent (today only rectangles and
   circles), groups have no geometry, children inherit transform and
   opacity. Flat scenes pay nothing for it.
5. **Adding and removing** objects in O(1), and timeline lifetimes later:
   a despawned object frees its slot and caches, and seeking back into its
   lifetime brings it back under the same authored handle.
6. **Change tracking** cheap enough to run on every write, so the painter
   and renderer skip what didn't change and an idle editor does no work.
7. **Layout later** (cephal over the node tree, phase 14) without
   reshaping storage.
8. **Custom kinds** defined outside the crate, still typed.
9. **3D-ready boundary**: world machinery kept apart from 2D specifics.
10. **Small objects**: no allocation per object except variable-size data
    (paths, text).

## Proposed design

### The world

```rust
pub struct World {
    nodes: Nodes,              // every object: hierarchy, transform, opacity
    rectangles: Table<Rectangle>,
    circles: Table<Circle>,
    lines: Table<Line>,
    paths: Table<Path>,
    texts: Table<Text>,
    triangles: Table<Triangle>,
    chevrons: Table<Chevron>,
    custom: CustomTables,      // tables registered by other crates
    camera: Camera,
    background: Color,
}
```

Built-in kinds are fields, so access is static. Custom kinds live in a
small type-keyed list looked up once when a handle is created, not per
access (see "Custom kinds").

### Nodes: what every object has

```rust
struct Nodes {
    // Columns, indexed by dense node index.
    kind: Vec<KindSlot>,         // which table and row draws this node
    parent: Vec<Option<NodeIndex>>,
    local: Vec<Transform>,       // position, scale, rotation (authored)
    world: Vec<Affine>,          // computed: parent world × local
    opacity: Vec<f32>,           // authored; multiplied down the tree
    visible: Vec<bool>,
    // Derived, rebuilt when the hierarchy changes (rare on a timeline).
    order: Vec<NodeIndex>,       // draw order: parents before children
    slots: Slots,                // generational handle → dense index
    changed: ChangeBits,
}
```

- **Transform and opacity move to the node.** Every kind has them today,
  each in its own struct. On the node they are one column for every
  object: `position()`, `rotation()` and `opacity()` are the same field
  for every kind, propagation is one pass, and layout writes beside them.
  How a kind applies scale (a rectangle scales its size but not its
  stroke) stays the kind's painting rule. *Open: measure that per-kind
  scale rules survive the move; see M1.*
- **Columns here, structs in kind tables.** The node fields are read
  together by one pass (propagation) over every object, where columns
  help; a kind's fields are read together per object by its painter,
  where a struct helps.
- **Draw order** is `order`: a depth-first walk, siblings in the order
  added. It is rebuilt only when the hierarchy or a sibling order
  changes, which a timeline does rarely, so the dense columns stay in
  insertion order and removal stays a swap.
- **Untouched objects cost nothing to update:** `update` recomputes only
  written rows and the subtrees under them, and a node without a parent
  just copies `local` to `world`.

### Kind tables: one struct per kind

```rust
pub struct Table<T> {
    rows: Vec<T>,                // dense
    node: Vec<NodeIndex>,        // each row's node
    slots: Slots,                // generational handle → dense row
    changed: ChangeBits,
}
```

Each kind is one plain struct (`Rectangle { size, anchor, fill, stroke,
stroke_width, radius, cap, join }`, about 90 bytes once transform and
opacity move to the node). Rare fields could move to a side table; at
this size they don't need to.

Why a struct per kind rather than a column per field:

- Field lenses stay plain projections (`path!(Rectangle.fill)`), exactly
  as today: zero-cost and checked by the compiler.
- The painter reads all of an object's fields together.
- Sampling writes are scattered (a few fields of some objects), so
  columns save nothing there.
- Column-per-field wins only for wide passes over one field of many
  objects, which on a timeline happen in the node table, already columns.

*Open: M1 compares this against hot and cold column groups at 100k
objects.*

### Handles and IDs

```rust
pub struct Id<K> { index: u32, generation: u32, _kind: PhantomData<K> }
```

- 8 bytes, typed by kind; a stale handle (its object removed) is detected
  by the generation, never aliases a newer object.
- A handle reaches both the kind row and its node; the table row stores
  its node index, so one handle is enough.
- `Slots` maps index to dense row with free-list reuse (slot-map style);
  removal swaps the last row into the gap and patches its slot.

### Lifetimes: inactive objects

Objects that come and go over a timeline are all added once and switched
with `world.set_active(id, bool)`, as `SetActive` does in Unity. An
inactive object keeps its ID, row, data, caches and place among its
siblings. It and its subtree aren't painted, though its transform is still
kept current. Seeking never allocates, and the compiled timeline's IDs stay
valid. `world.remove` stays for removing outright, which bumps the
generation; a simulation or an editor deleting an object uses it.

`update` keeps a second order, `drawn`, without inactive subtrees. It is
rebuilt only on updates where something was activated, deactivated or
moved in the hierarchy, stepping over each inactive subtree in one jump.
Steady frames pay only for what is drawn, however many objects are
inactive. Replaying spawn and despawn events on a seek belongs to
`scenery_motiongfx`.

### Change tracking

- Every `get_mut` through a table or the node columns sets one bit per
  row (`ChangeBits`: one `u64` word per 64 rows, plus a word-level summary
  bit so a scan skips clean regions) and bumps the table's version.
  Sampling's `apply_source` goes through `get_mut`, so it is tracked
  without anything extra.
- The painter clears the bits once it has consumed a frame. A frame with
  no bits set anywhere is skipped entirely (the editor at rest, a paused
  player).
- Later consumers: caching unchanged Vello runs ([render.md](render.md),
  "Later"), uploading only changed instances, layout re-running only on
  dirty subtrees.

### Variable-size data

Paths keep `Arc<BezPath>` (shared, cheap to clone and compare). Text keeps
its string and shaped layout in its row, with the shaping cache as today.
No arena until a measurement asks for one.

### Custom kinds

```rust
pub trait Kind: Sized + 'static {
    fn paint(&self, node: NodeView<'_>, sink: &mut impl Sink, cx: &mut PaintCx);
    fn bounds(&self, node: NodeView<'_>) -> Option<Rect>;
}
```

Built-in kinds implement the same trait. A custom kind registers its
table once (`world.register::<Gauge>()`); its `Id<Gauge>` then reaches the
table through an index resolved at registration, so access stays typed
and needs no lookup per sample.

### Text selections and composites

Text selections stay a side table owned by the text kind (ranges of one
text object, not nodes). Composite objects (a line with tips, a labelled
arrow, a plot) become subtrees under a group node, which also gives them
a transform and opacity of their own.

### Module boundary for 3D

```
scenery_2d
  storage/ ids, slots, Table<T>, change bits, row sets, node hierarchy
           and order, with no 2D types
  world    the World: node columns, propagation, the kind tables
  kinds/   Rectangle, Circle, Line, Path, Text, …: data and geometry
  paint/   the Painter (moved from motiongfx_2d): walks `order` into a Sink
  camera, background, colors
```

Nothing in `storage/` is generic over the transform type yet; that waits
for `scenery_3d`, when it moves to `scenery_world`.

## What moves where (phase 9)

| From | To |
| --- | --- |
| `motiongfx_2d`: object structs, geometry, styles, camera, `Canvas`, `Painter`, caches | `scenery_2d` (world rebuilt as above) |
| `motiongfx_2d`: `Object<T, M>` builders, `Handle<T>`, field macros, capabilities, `Input`, `Model2d` | `scenery_motiongfx` |
| `motiongfx_authoring`: `Scene`, `Animation` and combinators, signals, `computed`, bindings, springs, simulations | `scenery_motiongfx` (folded in: one model, so `World<M>` and `WorldObject` become direct access to Scenery's world) |
| `motiongfx_audio`: engine, voices, decoding, output, player | `scenery_audio`, with no MotionGfx dependency |
| `motiongfx_audio`: instruments and samples as `Animation`s, scores | `scenery_motiongfx` (`audio` feature) |
| `motiongfx_text` | `scenery_text` |
| `peniko_motiongfx`, `Interpolation` markers | `scenery_motiongfx` |

MotionGfx keeps `motiongfx` and `motiongfx_interp`, world-agnostic, which
Bevy uses.

## Measurements

Built as benches in `scenery_2d` and run through `scripts/bench.ps1`,
against today's `Canvas` where a counterpart exists:

| # | Measures | Scenes | Decides |
| --- | --- | --- | --- |
| M1 | Painting into a display list | 10k and 100k rectangles and circles, flat; and nested three deep | Node table plus struct per kind vs today's `Canvas`; struct vs hot/cold columns; per-kind scale rules from the node transform |
| M2 | Sampling writes through `apply_source` | 10k writes a frame to random objects | Generational lookup plus change bit vs a plain `Vec` index (expected within a few ns) |
| M3 | Transform propagation | 100k flat; 10k in a deep tree; one changed parent with 1k children | Order walk; skipping clean subtrees |
| M4 | Add, remove, despawn and respawn | 10k objects, a seek across 1k lifetimes | Inactive objects vs swap removal |
| M5 | An idle frame | 100k objects, nothing changed | Change bits let the frame be skipped |
| M6 | Memory per object | each kind | Struct sizes and column overhead |
| M7 | A cephal pass | 10k nodes in rows | That cephal's tree traits fit the node table (cost only; layout itself is phase 14) |

### Results so far

Measured with `scenery_2d`'s `world` bench and `motiongfx_2d`'s `paint`
bench (Criterion means, pinned to the performance cores):

| # | Case | Result |
| --- | --- | --- |
| M1 | Paint 10k / 100k flat | 168 µs / 1.85 ms; `Canvas` 172 µs / 1.91 ms |
| M1 | Paint 10k nested | 47 µs |
| M1 | Parity | Bit-identical items to `motiongfx_2d` (`motiongfx_2d/tests/scenery_2d_parity.rs`) |
| M2 | 10k transform writes through IDs | 25 µs (2.5 ns each); plain `Vec` 9.7 µs |
| M3 | One write, 100k flat | 0.33 µs (was 416 µs as a full pass) |
| M3 | 10k writes, 100k flat | 255–270 µs, writes included |
| M3 | One write over a 10k tree | 47 µs (the whole tree) |
| M4 | Remove and add 1k of 10k | 85–99 µs (was 102 ms) |
| M4 | Seek across 1k lifetimes of 10k, there and back | 14 µs |
| M4 | Paint 1k active of 100k | 16.7 µs if their rows are adjacent, 27 µs if every hundredth; 1k objects alone 16.7 µs |
| M5 | Idle, 100k | 1.4 ns |
| M6 | Per node | 193 B of columns; Rectangle 88 B, Circle 48 B, +4 B each |

Decided by them:

- **Hierarchy:** each node's children are a doubly linked list by slot,
  so add, remove, raise and reparent are O(1). The flat drawing order is
  rebuilt only after the hierarchy changes, and it records where each
  subtree's run starts and how long it is, so a subtree is a slice of it.
  The first design re-sorted the whole order on every removal, which made
  M4 cost 102 ms.
- **Propagation:** writes mark their row in a set that only `update`
  clears, separate from the consumer's change bits. `update` recomputes
  each marked row's subtree run, or does one pass in drawing order once
  more than an eighth of the rows are marked. Walking the linked lists
  instead of the run cost 40% more on a deep tree.
- **Removal** takes a subtree backwards in drawing order, by slot, so
  children always go before their parent even when a reparented child sits
  in a lower row.
- **Lifetimes:** `set_active` rather than removing and adding, 7× cheaper
  per seek and with no allocation. Painting from the `drawn` order rather
  than skipping inactive subtrees while painting: skipping cost 207 µs a
  frame with 99k inactive objects, against 27 µs. The rebuild makes a seek
  cost 14 µs instead of 2.7 µs, paid only on frames where something comes
  or goes.
- **Inactive objects cost nothing per frame;** the scattered case is
  slower only because each shown object's columns sit on cache lines of
  their own. Objects that appear together are usually added together,
  so this is left alone; if it ever matters, rows can be reordered into
  drawing order when the hierarchy changes.
- **Hot/cold columns:** not needed. The struct-per-kind tables already
  paint faster than `Canvas`.

Still to measure: M7.

Phase 5 (core's dense sampling plan) is the larger lever for sampling
cost and is independent of this storage; it can run before, during or
after phase 8.

## Exit criteria

- `scenery_2d` builds with no MotionGfx dependency (its `independence`
  check extended), with the world, tables, nodes, built-in kinds and the
  Painter.
- M1–M7 measured and recorded here, each open question above decided.
- Painting matches today's frames exactly (the 708 fingerprints) once
  phase 9 moves the examples over.
