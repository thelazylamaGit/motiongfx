//! Recording a [`DisplayList`] into a `vello::Scene`.
//!
//! Vello flattens curves and dashes with tolerances that depend on the
//! shape's type, so each item is passed as the kurbo shape it describes
//! (`RoundedRect`, `Circle`, `Line`, an element slice, a `BezPath`), never
//! converted to another.

use kurbo::{Circle, Line, Point, Shape};
use peniko::Fill;

use crate::{DisplayList, Item, Paint};

/// Records every item of `list` into `scene`, in paint order, after what
/// `scene` already holds.
///
/// # Examples
///
/// ```
/// use kurbo::Affine;
/// use peniko::Color;
/// use scenery_render::{CircleItem, DisplayList, Paint};
///
/// let mut list = DisplayList::new();
/// list.circle(CircleItem {
///     transform: Affine::translate((50.0, 50.0)),
///     radius: 10.0,
///     paint: Paint {
///         fill: Some(Color::WHITE),
///         stroke: None,
///     },
/// });
/// let mut scene = vello::Scene::new();
/// scenery_render::vello::encode(&list, &mut scene);
/// assert_eq!(scene.encoding().n_paths, 1);
/// ```
pub fn encode(list: &DisplayList, scene: &mut vello::Scene) {
    for item in list.items() {
        match item {
            Item::Rect(rect) => {
                let shape = rect.rect.to_rounded_rect(rect.radius);
                paint(
                    scene,
                    list,
                    rect.transform,
                    rect.paint,
                    &shape,
                );
            }
            Item::Circle(circle) => {
                let shape = Circle::new(Point::ZERO, circle.radius);
                paint(
                    scene,
                    list,
                    circle.transform,
                    circle.paint,
                    &shape,
                );
            }
            Item::Segment(segment) => {
                let (style, color) =
                    list.stroke_style(segment.stroke);
                scene.stroke(
                    style,
                    segment.transform,
                    *color,
                    None,
                    &Line::new(segment.from, segment.to),
                );
            }
            Item::Outline(outline, elements) => paint(
                scene,
                list,
                outline.transform,
                outline.paint,
                &elements,
            ),
            Item::Path(path, geometry) => {
                paint(
                    scene,
                    list,
                    path.transform,
                    path.paint,
                    geometry,
                );
            }
            Item::Glyphs(run, font, coords, glyphs) => {
                scene
                    .draw_glyphs(font)
                    .font_size(run.font_size)
                    .normalized_coords(coords)
                    .transform(run.transform)
                    .brush(run.brush)
                    .draw(
                        Fill::NonZero,
                        glyphs.iter().map(|glyph| vello::Glyph {
                            id: glyph.id,
                            x: glyph.x,
                            y: glyph.y,
                        }),
                    );
            }
        }
    }
}

/// Fills, then strokes, `shape`.
fn paint(
    scene: &mut vello::Scene,
    list: &DisplayList,
    transform: kurbo::Affine,
    paint: Paint,
    shape: &impl Shape,
) {
    if let Some(fill) = paint.fill {
        scene.fill(Fill::NonZero, transform, fill, None, shape);
    }
    if let Some(stroke) = paint.stroke {
        let (style, color) = list.stroke_style(stroke);
        scene.stroke(style, transform, *color, None, shape);
    }
}
