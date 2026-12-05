# The compiled track's order, and finding a subject's sequences

Status: `Track::subject_sequences` implemented 2026-12-05; a single sort
in compile tried and rejected the same day.

## The layout

`TrackFragment::compile` lists a track's sequences (`sequences_spans`)
sorted by field, then subject, and `field_lookups` gives each field's run.
Two sorts produce it:

1. `Sequences::merged` sorts the fragment's entries by `ActionKey`
   (subject, then field), stably, and merges entries with the same key.
   Conflict resolution then groups sequences by (subject, source type),
   which this order already has.
2. Compile sorts the merged sequences by field, stably, so each field's
   sequences keep the subject order from step 1.

## Tried: one sort by (field, subject)

Profiling compile (1k circles in Scenery's authoring harness, 45.2M
instructions) showed both sorts together at about 7.7M, the first at 4.3M
and the second at 3.4M, sorting the same 100-byte entries twice. Sorting
once in `merged` by (field, subject) gives the same final order, so the
second sort looked redundant.

It made compiling slower: +8.7% at 1k circles and +17.7% at 10k
(callgrind, against `85ad13c`). Each original sort is cheap for its own
reason, and the combined one gets neither:

- Sorting by field has only a handful of distinct keys, which Rust's
  stable sort partitions in a few passes.
- Sorting by subject runs on entries authored mostly in subject order, as
  `all` and `flow` over a list of objects produce.
- The combined sort alone cost 8.6M, more than both together, and conflict
  resolution's own sort by (subject, source type), cheap when its input was
  already in that order, rose from almost nothing to 3.4M.

Reverted. The two-sort layout stays.

## `Track::subject_sequences`

```rust
pub fn subject_sequences(
    &self,
    subject: UntypedSubjectId,
    source: TypeId,
) -> impl Iterator<Item = &(ActionKey, Span)>
```

It returns the sequences animating one subject through fields of one source
type, at most one per field. `UntypedField` orders by source type first, so
a source's fields are one run of `field_lookups`. Each field's sequences are
in subject order, so finding the subject takes one binary search per field.
It doesn't sort or allocate.

### Why an integration needs it

Scenery's bindings derive values from properties the timeline animates. A
binding plan must know which sequences touch each property it reads or
writes, both to order itself after the timeline's writes and to reject a
binding whose destination is animated. To find them, Scenery collected
every sequence of every track into a list and sorted it by (subject, source
type). That was one sort of all animated sequences, whether a scene binds
one property or a thousand: 3.4M of the 45.2M instructions it takes to
compile 1k circles, 100 of them bound.

Searching the track's own layout instead (Scenery `bindings.rs`), compiling
1k and 10k circles took −8.0% and −10.2% instructions, with sampling
unchanged (callgrind, against `85ad13c` with Scenery `79b922b`).

### What the method relies on

The method needs each field's sequences in subject order. Compile already
produces that order, but nothing guaranteed it before. The field and
method docs now state it, and the test
`subject_sequences_finds_each_field_of_one_subject_and_source` covers it,
with subjects authored in reverse.

## Offering it upstream

`subject_sequences` is a separate commit that depends only on the order
above. Upstream's `TrackFragment` keeps sequences in a
`HashMap<ActionKey, Sequence>`, and its compile sorts them by field alone,
so within a field they come in hash order. On upstream, the method
therefore also needs compile to sort by `(field, subject)`. That sort has
no earlier sort to make redundant, but it compares more of each key than
sorting by field alone. Alternatively it could come after this fork's
fragments change (see [back.md](back.md), "Implemented alongside"),
where `merged` provides the subject order.
