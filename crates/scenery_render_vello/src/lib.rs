//! Records `scenery_render` frames into a `vello::Scene`: a [`Recorder`]
//! is a [`Sink`] that writes each item as it arrives.
#![warn(missing_docs)]

use std::sync::Arc;

use kurbo::{
    Affine, BezPath, Circle, Line, PathEl, RoundedRect, Shape,
};
use peniko::Fill;

use scenery_render::{Glyph, GlyphRun, Paint, Sink, StrokePaint};

/// A [`Sink`] that records each item into a `vello::Scene` as it arrives,
/// after what the scene already holds.
///
/// Vello flattens curves and dashes with tolerances that depend on the
/// shape's type, so each item is passed on as the kurbo shape it arrived
/// as, never converted to another.
///
/// # Examples
///
/// ```
/// use kurbo::{Affine, Circle, Point};
/// use peniko::Color;
/// use scenery_render::{Paint, Sink};
/// use scenery_render_vello::Recorder;
///
/// let mut scene = vello::Scene::new();
/// Recorder::new(&mut scene).circle(
///     Affine::translate((50.0, 50.0)),
///     Circle::new(Point::ZERO, 10.0),
///     Paint {
///         fill: Some(Color::WHITE),
///         stroke: None,
///     },
/// );
/// assert_eq!(scene.encoding().n_paths, 1);
/// ```
pub struct Recorder<'scene> {
    scene: &'scene mut vello::Scene,
}

impl<'scene> Recorder<'scene> {
    /// A recorder appending to `scene`.
    pub fn new(scene: &'scene mut vello::Scene) -> Self {
        Self { scene }
    }

    /// Fills, then strokes, `shape`.
    fn paint(
        &mut self,
        transform: Affine,
        paint: Paint<'_>,
        shape: &impl Shape,
    ) {
        if let Some(fill) = paint.fill {
            self.scene.fill(
                Fill::NonZero,
                transform,
                fill,
                None,
                shape,
            );
        }
        if let Some(stroke) = paint.stroke {
            self.scene.stroke(
                stroke.style,
                transform,
                stroke.color,
                None,
                shape,
            );
        }
    }
}

impl std::fmt::Debug for Recorder<'_> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("Recorder").finish_non_exhaustive()
    }
}

impl Sink for Recorder<'_> {
    #[inline]
    fn rect(
        &mut self,
        transform: Affine,
        shape: RoundedRect,
        paint: Paint<'_>,
    ) {
        self.paint(transform, paint, &shape);
    }

    #[inline]
    fn circle(
        &mut self,
        transform: Affine,
        shape: Circle,
        paint: Paint<'_>,
    ) {
        self.paint(transform, paint, &shape);
    }

    #[inline]
    fn segment(
        &mut self,
        transform: Affine,
        shape: Line,
        stroke: StrokePaint<'_>,
    ) {
        self.scene.stroke(
            stroke.style,
            transform,
            stroke.color,
            None,
            &shape,
        );
    }

    #[inline]
    fn outline(
        &mut self,
        transform: Affine,
        elements: &[PathEl],
        paint: Paint<'_>,
    ) {
        self.paint(transform, paint, &elements);
    }

    #[inline]
    fn path(
        &mut self,
        transform: Affine,
        geometry: &Arc<BezPath>,
        paint: Paint<'_>,
    ) {
        self.paint(transform, paint, &**geometry);
    }

    fn glyphs(
        &mut self,
        run: GlyphRun<'_>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
    ) {
        self.scene
            .draw_glyphs(run.font)
            .font_size(run.font_size)
            .normalized_coords(run.normalized_coords)
            .transform(run.transform)
            .brush(run.brush)
            .draw(
                Fill::NonZero,
                glyphs.map(|glyph| vello::Glyph {
                    id: glyph.id,
                    x: glyph.x,
                    y: glyph.y,
                }),
            );
    }
}

#[cfg(test)]
mod tests {
    use peniko::{Blob, FontData};

    use super::*;
    use scenery_render::DisplayList;
    use scenery_render::test_util::{Glyphs, frame};

    /// Recording a frame into a list and replaying it into Vello encodes
    /// exactly what recording it straight into Vello does. Glyph runs are
    /// left out: Vello parses their font while encoding, and the list's
    /// replay of them is checked without Vello in `display_list`.
    #[test]
    fn replaying_a_list_encodes_what_recording_directly_does() {
        let font = FontData::new(Blob::new(Arc::new([0u8; 4])), 0);
        let mut direct = vello::Scene::new();
        frame(
            &mut Recorder::new(&mut direct),
            &font,
            Glyphs::Without,
        );

        let mut list = DisplayList::new();
        frame(&mut list, &font, Glyphs::Without);
        let mut replayed = vello::Scene::new();
        list.replay(&mut Recorder::new(&mut replayed));

        let (a, b) = (direct.encoding(), replayed.encoding());
        assert!(a.n_paths > 0);
        // Vello's tag types implement no `Debug`.
        assert!(a.path_tags == b.path_tags, "path tags differ");
        assert_eq!(a.path_data, b.path_data);
        assert!(a.draw_tags == b.draw_tags, "draw tags differ");
        assert_eq!(a.draw_data, b.draw_data);
        assert_eq!(a.transforms, b.transforms);
        assert_eq!(a.styles, b.styles);
    }
}
