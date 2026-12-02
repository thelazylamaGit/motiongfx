//! [`DisplayList`]: a recorded frame, for backends that need all of it
//! before drawing.

use std::sync::Arc;

use kurbo::{
    Affine, BezPath, Circle, Line, PathEl, RoundedRect, Stroke,
};
use peniko::{Color, FontData};

use crate::{Glyph, GlyphRun, Paint, Sink, StrokePaint};

/// A frame recorded as one vector per primitive kind, plus side tables for
/// data whose size varies (stroke styles, outline path elements, shared
/// path geometry, fonts, glyphs). Clear and refill it each frame; it keeps
/// its allocations.
///
/// # Panics
///
/// Recording panics if a table would exceed `u32::MAX` entries in one
/// frame.
///
/// # Examples
///
/// ```
/// use kurbo::{Affine, Circle, Point};
/// use peniko::Color;
/// use scenery_render::{DisplayList, Paint, Sink};
///
/// let mut list = DisplayList::new();
/// list.circle(
///     Affine::IDENTITY,
///     Circle::new(Point::ZERO, 10.0),
///     Paint {
///         fill: Some(Color::WHITE),
///         stroke: None,
///     },
/// );
/// assert_eq!(list.len(), 1);
/// ```
#[derive(Debug, Clone, Default)]
pub struct DisplayList {
    order: Vec<Entry>,
    rects: Vec<RectItem>,
    circles: Vec<CircleItem>,
    segments: Vec<SegmentItem>,
    outlines: Vec<OutlineItem>,
    paths: Vec<PathItem>,
    glyph_runs: Vec<GlyphsItem>,
    strokes: Vec<(Stroke, Color)>,
    elements: Vec<PathEl>,
    geometries: Vec<Arc<BezPath>>,
    fonts: Vec<FontData>,
    coords: Vec<i16>,
    glyphs: Vec<Glyph>,
}

/// One item of a list, as [`DisplayList::items`] shows it.
#[cfg(feature = "gpu")]
#[derive(Debug, Clone, Copy)]
pub(crate) enum Item<'a> {
    Rect(Affine, &'a RoundedRect, Paint<'a>),
    Circle(Affine, &'a Circle, Paint<'a>),
    Segment(Affine, &'a Line, StrokePaint<'a>),
    /// Outlines, paths and glyph runs.
    Other,
}

/// Which kind an entry of the paint order is, and its index in that kind's
/// vector.
#[derive(Debug, Clone, Copy)]
enum Entry {
    Rect(u32),
    Circle(u32),
    Segment(u32),
    Outline(u32),
    Path(u32),
    Glyphs(u32),
}

/// A [`Paint`] with its stroke stored in the list's stroke table.
#[derive(Debug, Clone, Copy)]
struct StoredPaint {
    fill: Option<Color>,
    stroke: Option<u32>,
}

/// A range of one of the list's tables.
#[derive(Debug, Clone, Copy)]
struct Span {
    start: u32,
    end: u32,
}

#[derive(Debug, Clone, Copy)]
struct RectItem {
    transform: Affine,
    shape: RoundedRect,
    paint: StoredPaint,
}

#[derive(Debug, Clone, Copy)]
struct CircleItem {
    transform: Affine,
    shape: Circle,
    paint: StoredPaint,
}

#[derive(Debug, Clone, Copy)]
struct SegmentItem {
    transform: Affine,
    shape: Line,
    stroke: u32,
}

#[derive(Debug, Clone, Copy)]
struct OutlineItem {
    transform: Affine,
    elements: Span,
    paint: StoredPaint,
}

#[derive(Debug, Clone, Copy)]
struct PathItem {
    transform: Affine,
    geometry: u32,
    paint: StoredPaint,
}

#[derive(Debug, Clone, Copy)]
struct GlyphsItem {
    transform: Affine,
    font_size: f32,
    brush: Color,
    font: u32,
    coords: Span,
    glyphs: Span,
}

/// The index the next entry of a table gets.
fn next_index<T>(table: &[T]) -> u32 {
    u32::try_from(table.len())
        .expect("a display list table holds under 2^32 entries")
}

/// Appends `items` to `table`, returning where they landed.
fn extend<T: Copy>(table: &mut Vec<T>, items: &[T]) -> Span {
    let start = next_index(table);
    table.extend_from_slice(items);
    Span {
        start,
        end: next_index(table),
    }
}

fn slice<T>(table: &[T], span: Span) -> &[T] {
    &table[span.start as usize..span.end as usize]
}

impl DisplayList {
    /// An empty list.
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of items recorded.
    pub fn len(&self) -> usize {
        self.order.len()
    }

    /// Whether nothing is recorded.
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// Removes every item, keeping the allocations for the next frame.
    pub fn clear(&mut self) {
        let Self {
            order,
            rects,
            circles,
            segments,
            outlines,
            paths,
            glyph_runs,
            strokes,
            elements,
            geometries,
            fonts,
            coords,
            glyphs,
        } = self;
        order.clear();
        rects.clear();
        circles.clear();
        segments.clear();
        outlines.clear();
        paths.clear();
        glyph_runs.clear();
        strokes.clear();
        elements.clear();
        geometries.clear();
        fonts.clear();
        coords.clear();
        glyphs.clear();
    }

    /// Sends every item to `sink`, in paint order.
    pub fn replay(&self, sink: &mut impl Sink) {
        self.replay_range(0..self.order.len(), sink);
    }

    /// Sends the items at `range` of the paint order to `sink`.
    pub(crate) fn replay_range(
        &self,
        range: std::ops::Range<usize>,
        sink: &mut impl Sink,
    ) {
        for entry in &self.order[range] {
            match *entry {
                Entry::Rect(i) => {
                    let item = &self.rects[i as usize];
                    sink.rect(
                        item.transform,
                        item.shape,
                        self.paint(item.paint),
                    );
                }
                Entry::Circle(i) => {
                    let item = &self.circles[i as usize];
                    sink.circle(
                        item.transform,
                        item.shape,
                        self.paint(item.paint),
                    );
                }
                Entry::Segment(i) => {
                    let item = &self.segments[i as usize];
                    sink.segment(
                        item.transform,
                        item.shape,
                        self.stroke_paint(item.stroke),
                    );
                }
                Entry::Outline(i) => {
                    let item = &self.outlines[i as usize];
                    sink.outline(
                        item.transform,
                        slice(&self.elements, item.elements),
                        self.paint(item.paint),
                    );
                }
                Entry::Path(i) => {
                    let item = &self.paths[i as usize];
                    sink.path(
                        item.transform,
                        &self.geometries[item.geometry as usize],
                        self.paint(item.paint),
                    );
                }
                Entry::Glyphs(i) => {
                    let item = &self.glyph_runs[i as usize];
                    sink.glyphs(
                        GlyphRun {
                            transform: item.transform,
                            font: &self.fonts[item.font as usize],
                            font_size: item.font_size,
                            normalized_coords: slice(
                                &self.coords,
                                item.coords,
                            ),
                            brush: item.brush,
                        },
                        slice(&self.glyphs, item.glyphs)
                            .iter()
                            .copied(),
                    );
                }
            }
        }
    }

    /// Every item, in paint order, as a backend that draws some kinds
    /// itself sees them; the rest are [`Item::Other`].
    #[cfg(feature = "gpu")]
    pub(crate) fn items(
        &self,
    ) -> impl ExactSizeIterator<Item = Item<'_>> {
        self.order.iter().map(|entry| match *entry {
            Entry::Rect(i) => {
                let item = &self.rects[i as usize];
                Item::Rect(
                    item.transform,
                    &item.shape,
                    self.paint(item.paint),
                )
            }
            Entry::Circle(i) => {
                let item = &self.circles[i as usize];
                Item::Circle(
                    item.transform,
                    &item.shape,
                    self.paint(item.paint),
                )
            }
            Entry::Segment(i) => {
                let item = &self.segments[i as usize];
                Item::Segment(
                    item.transform,
                    &item.shape,
                    self.stroke_paint(item.stroke),
                )
            }
            Entry::Outline(_) | Entry::Path(_) | Entry::Glyphs(_) => {
                Item::Other
            }
        })
    }

    fn store(&mut self, paint: Paint<'_>) -> StoredPaint {
        StoredPaint {
            fill: paint.fill,
            stroke: paint
                .stroke
                .map(|stroke| self.store_stroke(stroke)),
        }
    }

    fn store_stroke(&mut self, stroke: StrokePaint<'_>) -> u32 {
        let index = next_index(&self.strokes);
        self.strokes.push((stroke.style.clone(), stroke.color));
        index
    }

    fn paint(&self, paint: StoredPaint) -> Paint<'_> {
        Paint {
            fill: paint.fill,
            stroke: paint
                .stroke
                .map(|stroke| self.stroke_paint(stroke)),
        }
    }

    fn stroke_paint(&self, index: u32) -> StrokePaint<'_> {
        let (style, color) = &self.strokes[index as usize];
        StrokePaint {
            style,
            color: *color,
        }
    }
}

impl Sink for DisplayList {
    #[inline]
    fn rect(
        &mut self,
        transform: Affine,
        shape: RoundedRect,
        paint: Paint<'_>,
    ) {
        let paint = self.store(paint);
        self.order.push(Entry::Rect(next_index(&self.rects)));
        self.rects.push(RectItem {
            transform,
            shape,
            paint,
        });
    }

    #[inline]
    fn circle(
        &mut self,
        transform: Affine,
        shape: Circle,
        paint: Paint<'_>,
    ) {
        let paint = self.store(paint);
        self.order.push(Entry::Circle(next_index(&self.circles)));
        self.circles.push(CircleItem {
            transform,
            shape,
            paint,
        });
    }

    #[inline]
    fn segment(
        &mut self,
        transform: Affine,
        shape: Line,
        stroke: StrokePaint<'_>,
    ) {
        let stroke = self.store_stroke(stroke);
        self.order.push(Entry::Segment(next_index(&self.segments)));
        self.segments.push(SegmentItem {
            transform,
            shape,
            stroke,
        });
    }

    #[inline]
    fn outline(
        &mut self,
        transform: Affine,
        elements: &[PathEl],
        paint: Paint<'_>,
    ) {
        let paint = self.store(paint);
        let elements = extend(&mut self.elements, elements);
        self.order.push(Entry::Outline(next_index(&self.outlines)));
        self.outlines.push(OutlineItem {
            transform,
            elements,
            paint,
        });
    }

    #[inline]
    fn path(
        &mut self,
        transform: Affine,
        geometry: &Arc<BezPath>,
        paint: Paint<'_>,
    ) {
        let paint = self.store(paint);
        let index = next_index(&self.geometries);
        self.geometries.push(Arc::clone(geometry));
        self.order.push(Entry::Path(next_index(&self.paths)));
        self.paths.push(PathItem {
            transform,
            geometry: index,
            paint,
        });
    }

    fn glyphs(
        &mut self,
        run: GlyphRun<'_>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
    ) {
        let font = next_index(&self.fonts);
        self.fonts.push(run.font.clone());
        let coords = extend(&mut self.coords, run.normalized_coords);
        let start = next_index(&self.glyphs);
        self.glyphs.extend(glyphs);
        let glyphs = Span {
            start,
            end: next_index(&self.glyphs),
        };
        self.order.push(Entry::Glyphs(next_index(&self.glyph_runs)));
        self.glyph_runs.push(GlyphsItem {
            transform: run.transform,
            font_size: run.font_size,
            brush: run.brush,
            font,
            coords,
            glyphs,
        });
    }
}

#[cfg(test)]
mod tests {
    use peniko::Blob;

    use super::*;
    use crate::test_frame::{Glyphs, frame};

    /// Writes down every call it receives, so two ways of painting a frame
    /// can be compared call by call.
    #[derive(Default)]
    struct Log(Vec<String>);

    impl Sink for Log {
        fn rect(&mut self, t: Affine, s: RoundedRect, p: Paint<'_>) {
            self.0.push(format!("rect {t:?} {s:?} {p:?}"));
        }
        fn circle(&mut self, t: Affine, s: Circle, p: Paint<'_>) {
            self.0.push(format!("circle {t:?} {s:?} {p:?}"));
        }
        fn segment(
            &mut self,
            t: Affine,
            s: Line,
            p: StrokePaint<'_>,
        ) {
            self.0.push(format!("segment {t:?} {s:?} {p:?}"));
        }
        fn outline(&mut self, t: Affine, e: &[PathEl], p: Paint<'_>) {
            self.0.push(format!("outline {t:?} {e:?} {p:?}"));
        }
        fn path(
            &mut self,
            t: Affine,
            g: &Arc<BezPath>,
            p: Paint<'_>,
        ) {
            self.0.push(format!("path {t:?} {g:?} {p:?}"));
        }
        fn glyphs(
            &mut self,
            run: GlyphRun<'_>,
            glyphs: impl Iterator<Item = Glyph> + Clone,
        ) {
            let glyphs: Vec<Glyph> = glyphs.collect();
            self.0.push(format!("glyphs {run:?} {glyphs:?}"));
        }
    }

    #[test]
    fn replay_sends_exactly_what_was_recorded() {
        let font = FontData::new(Blob::new(Arc::new([1u8, 2, 3])), 0);
        let mut direct = Log::default();
        frame(&mut direct, &font, Glyphs::With);

        let mut list = DisplayList::new();
        frame(&mut list, &font, Glyphs::With);
        assert_eq!(list.len(), direct.0.len());
        let mut replayed = Log::default();
        list.replay(&mut replayed);
        assert_eq!(replayed.0, direct.0);
    }

    #[test]
    fn replaying_a_range_sends_just_those_items() {
        let font = FontData::new(Blob::new(Arc::new([1u8, 2, 3])), 0);
        let mut direct = Log::default();
        frame(&mut direct, &font, Glyphs::With);
        let mut list = DisplayList::new();
        frame(&mut list, &font, Glyphs::With);
        let mut part = Log::default();
        list.replay_range(2..5, &mut part);
        assert_eq!(part.0, direct.0[2..5]);
    }

    #[test]
    fn a_cleared_list_replays_nothing() {
        let font = FontData::new(Blob::new(Arc::new([1u8, 2, 3])), 0);
        let mut list = DisplayList::new();
        frame(&mut list, &font, Glyphs::With);
        list.clear();
        assert!(list.is_empty());
        let mut replayed = Log::default();
        list.replay(&mut replayed);
        assert!(replayed.0.is_empty());
    }
}
