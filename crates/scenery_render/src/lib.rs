//! What a 2D frame draws, as a value, and the renderers that draw it.
//!
//! A [`DisplayList`] holds one vector per primitive kind, plus side tables
//! for data whose size varies (stroke styles, outline path elements, shared
//! path geometry, glyphs). Anything that can describe a frame fills one; a
//! renderer reads it back in paint order with [`DisplayList::items`]. The
//! `vello` feature adds [`vello::encode`], which records a list into a
//! `vello::Scene`.
//!
//! The list keeps kurbo's `f64` geometry and transforms, so a backend can
//! pass exactly what it was given. See `docs/render.md` for the design.
//!
//! # Examples
//!
//! ```
//! use kurbo::{Affine, Rect};
//! use peniko::Color;
//! use scenery_render::{DisplayList, Paint, RectItem};
//!
//! let mut list = DisplayList::new();
//! let outline = list.stroke(kurbo::Stroke::new(2.0), Color::WHITE);
//! list.rect(RectItem {
//!     transform: Affine::IDENTITY,
//!     rect: Rect::new(0.0, 0.0, 40.0, 20.0),
//!     radius: 4.0,
//!     paint: Paint {
//!         fill: Some(Color::BLACK),
//!         stroke: Some(outline),
//!     },
//! });
//! assert_eq!(list.items().count(), 1);
//! ```
#![warn(missing_docs)]

use std::ops::Range;
use std::sync::Arc;

use kurbo::{Affine, BezPath, PathEl, Point, Rect, Stroke};
use peniko::{Color, FontData};

#[cfg(feature = "vello")]
pub mod vello;

/// A stroke style and colour in a list's stroke table, shared by the
/// items that name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrokeId(u32);

/// How an item is painted: its interior, its outline, or both. Fill is
/// drawn first.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Paint {
    /// The interior's colour, if filled.
    pub fill: Option<Color>,
    /// The outline's style and colour, if stroked.
    pub stroke: Option<StrokeId>,
}

/// A rectangle with rounded corners.
#[derive(Debug, Clone, Copy)]
pub struct RectItem {
    /// From the rectangle's space to the target's pixels.
    pub transform: Affine,
    /// The rectangle, in its own space.
    pub rect: Rect,
    /// The corner radius, in the rectangle's space.
    pub radius: f64,
    /// Its fill and outline.
    pub paint: Paint,
}

/// A circle centred on its space's origin.
#[derive(Debug, Clone, Copy)]
pub struct CircleItem {
    /// From the circle's space to the target's pixels.
    pub transform: Affine,
    /// The radius, in the circle's space.
    pub radius: f64,
    /// Its fill and outline.
    pub paint: Paint,
}

/// A straight stroked segment, such as a line's shaft.
#[derive(Debug, Clone, Copy)]
pub struct SegmentItem {
    /// From the segment's space to the target's pixels.
    pub transform: Affine,
    /// Where it starts.
    pub from: Point,
    /// Where it ends.
    pub to: Point,
    /// Its style and colour.
    pub stroke: StrokeId,
}

/// A short outline (a triangle or chevron) stored in the list's shared
/// path elements.
#[derive(Debug, Clone, Copy)]
pub struct OutlineItem {
    /// From the outline's space to the target's pixels.
    pub transform: Affine,
    /// Which of the list's path elements it is.
    elements: (u32, u32),
    /// Its fill and outline.
    pub paint: Paint,
}

/// A general path whose geometry is shared rather than copied each frame.
#[derive(Debug, Clone, Copy)]
pub struct PathItem {
    /// From the path's space to the target's pixels.
    pub transform: Affine,
    /// Which of the list's shared geometries it is.
    geometry: u32,
    /// Its fill and outline.
    pub paint: Paint,
}

/// One positioned glyph of a [`GlyphsItem`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    /// The glyph's ID in its font.
    pub id: u32,
    /// Its horizontal position, in the run's space.
    pub x: f32,
    /// Its vertical position, in the run's space.
    pub y: f32,
}

/// A run of glyphs in one font, size and colour.
#[derive(Debug, Clone, Copy)]
pub struct GlyphsItem {
    /// From the run's space to the target's pixels.
    pub transform: Affine,
    /// The font size, in pixels per em of the run's space.
    pub font_size: f32,
    /// The glyphs' colour.
    pub brush: Color,
    font: u32,
    coords: (u32, u32),
    glyphs: (u32, u32),
}

/// The settings of a glyph run, for [`DisplayList::glyphs`].
#[derive(Debug, Clone, Copy)]
pub struct GlyphRun<'a> {
    /// From the run's space to the target's pixels.
    pub transform: Affine,
    /// The font the glyphs are from.
    pub font: &'a FontData,
    /// The font size, in pixels per em of the run's space.
    pub font_size: f32,
    /// The font's variation coordinates, normalised (empty for a font
    /// without variations).
    pub normalized_coords: &'a [i16],
    /// The glyphs' colour.
    pub brush: Color,
}

/// One item of a list, in paint order, with its side-table data resolved.
#[derive(Debug, Clone, Copy)]
pub enum Item<'a> {
    /// A rounded rectangle.
    Rect(&'a RectItem),
    /// A circle.
    Circle(&'a CircleItem),
    /// A stroked segment.
    Segment(&'a SegmentItem),
    /// A short outline and its path elements.
    Outline(&'a OutlineItem, &'a [PathEl]),
    /// A path and its geometry.
    Path(&'a PathItem, &'a BezPath),
    /// A glyph run, its font, variation coordinates and glyphs.
    Glyphs(&'a GlyphsItem, &'a FontData, &'a [i16], &'a [Glyph]),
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

/// Everything a frame draws, in paint order. Clear and refill it each
/// frame; it keeps its allocations.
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

/// An index into a table, which the list keeps below `u32::MAX` entries.
fn index(len: usize) -> u32 {
    u32::try_from(len)
        .expect("a display list holds under 2^32 entries")
}

fn span(range: Range<usize>) -> (u32, u32) {
    (index(range.start), index(range.end))
}

fn slice<T>(table: &[T], (start, end): (u32, u32)) -> &[T] {
    &table[start as usize..end as usize]
}

impl DisplayList {
    /// An empty list.
    pub fn new() -> Self {
        Self::default()
    }

    /// Removes every item, keeping the allocations for the next frame.
    #[inline]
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

    /// Adds a stroke style and colour for items to name.
    #[inline]
    pub fn stroke(
        &mut self,
        style: Stroke,
        color: Color,
    ) -> StrokeId {
        self.strokes.push((style, color));
        StrokeId(index(self.strokes.len() - 1))
    }

    /// The style and colour `id` names.
    ///
    /// # Panics
    ///
    /// If `id` came from another list or from before a [`clear`](Self::clear).
    #[inline]
    pub fn stroke_style(&self, id: StrokeId) -> &(Stroke, Color) {
        &self.strokes[id.0 as usize]
    }

    /// Draws a rounded rectangle next.
    #[inline]
    pub fn rect(&mut self, item: RectItem) {
        self.order.push(Entry::Rect(index(self.rects.len())));
        self.rects.push(item);
    }

    /// Draws a circle next.
    #[inline]
    pub fn circle(&mut self, item: CircleItem) {
        self.order.push(Entry::Circle(index(self.circles.len())));
        self.circles.push(item);
    }

    /// Draws a stroked segment next.
    #[inline]
    pub fn segment(&mut self, item: SegmentItem) {
        self.order.push(Entry::Segment(index(self.segments.len())));
        self.segments.push(item);
    }

    /// Draws a short outline next, copying its `elements`.
    #[inline]
    pub fn outline(
        &mut self,
        transform: Affine,
        elements: &[PathEl],
        paint: Paint,
    ) {
        let start = self.elements.len();
        self.elements.extend_from_slice(elements);
        self.order.push(Entry::Outline(index(self.outlines.len())));
        self.outlines.push(OutlineItem {
            transform,
            elements: span(start..self.elements.len()),
            paint,
        });
    }

    /// Draws a path next, sharing `geometry` rather than copying it.
    #[inline]
    pub fn path(
        &mut self,
        transform: Affine,
        geometry: Arc<BezPath>,
        paint: Paint,
    ) {
        self.geometries.push(geometry);
        self.order.push(Entry::Path(index(self.paths.len())));
        self.paths.push(PathItem {
            transform,
            geometry: index(self.geometries.len() - 1),
            paint,
        });
    }

    /// Draws a run of `glyphs` next.
    pub fn glyphs(
        &mut self,
        run: GlyphRun<'_>,
        glyphs: impl IntoIterator<Item = Glyph>,
    ) {
        self.fonts.push(run.font.clone());
        let coords = self.coords.len();
        self.coords.extend_from_slice(run.normalized_coords);
        let first = self.glyphs.len();
        self.glyphs.extend(glyphs);
        self.order.push(Entry::Glyphs(index(self.glyph_runs.len())));
        self.glyph_runs.push(GlyphsItem {
            transform: run.transform,
            font_size: run.font_size,
            brush: run.brush,
            font: index(self.fonts.len() - 1),
            coords: span(coords..self.coords.len()),
            glyphs: span(first..self.glyphs.len()),
        });
    }

    /// Every item, in paint order.
    pub fn items(&self) -> impl Iterator<Item = Item<'_>> + '_ {
        self.order.iter().map(|entry| match *entry {
            Entry::Rect(i) => Item::Rect(&self.rects[i as usize]),
            Entry::Circle(i) => {
                Item::Circle(&self.circles[i as usize])
            }
            Entry::Segment(i) => {
                Item::Segment(&self.segments[i as usize])
            }
            Entry::Outline(i) => {
                let item = &self.outlines[i as usize];
                Item::Outline(
                    item,
                    slice(&self.elements, item.elements),
                )
            }
            Entry::Path(i) => {
                let item = &self.paths[i as usize];
                Item::Path(
                    item,
                    &self.geometries[item.geometry as usize],
                )
            }
            Entry::Glyphs(i) => {
                let item = &self.glyph_runs[i as usize];
                Item::Glyphs(
                    item,
                    &self.fonts[item.font as usize],
                    slice(&self.coords, item.coords),
                    slice(&self.glyphs, item.glyphs),
                )
            }
        })
    }
}
