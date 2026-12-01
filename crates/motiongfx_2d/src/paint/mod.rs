//! [`Painter`]: walks a sampled [`Canvas`] into a
//! [`scenery_render::DisplayList`].

mod outline;
mod path_cache;
#[cfg(test)]
mod tests;
mod text_cache;
mod triangle_cache;

use kurbo::{Affine, Point};
use scenery_render::{
    CircleItem, DisplayList, Paint, RectItem, SegmentItem,
};

use crate::{
    Canvas, Chevron, Circle, DrawObject, EndpointTip, Geometry, Line,
    Model2d, Rectangle, Size, Triangle,
};
use outline::Outline;
use path_cache::PathGeometry;
use text_cache::TextLayout;
use triangle_cache::CachedTriangle;

/// Describes sampled 2D scenes as display lists. Keep one per view and
/// reuse it: it caches visible path ranges, text layout and rounded
/// triangles between frames, rebuilding an entry only when its object
/// changes.
///
/// # Examples
///
/// ```
/// use motiongfx::prelude::s;
/// use motiongfx_2d::prelude::*;
/// use motiongfx_2d::Painter;
/// use scenery_render::DisplayList;
///
/// let mut scene = Scene::new();
/// let dot = scene.add(Circle::new(12.0));
/// let mut animation = scene.compile([dot.position_x().to(100.0)]);
/// let mut painter = Painter::default();
/// let mut list = DisplayList::new();
/// let size = Size::new(800.0, 600.0);
/// animation.sample(s(1));
/// painter.paint(&animation, &mut list, size, size, 1.0);
/// assert_eq!(list.items().count(), 1);
/// ```
#[derive(Default)]
pub struct Painter {
    text_fonts: Option<motiongfx_text::FontSystem>,
    pub(crate) path_geometry: Vec<PathGeometry>,
    pub(crate) text_layouts: Vec<TextLayout>,
    pub(crate) triangle_geometry: Vec<CachedTriangle>,
}

impl Painter {
    /// The fonts text is shaped with (Fira Sans is built in). Register your
    /// own fonts here before painting text that uses them.
    pub fn fonts_mut(&mut self) -> &mut motiongfx_text::FontSystem {
        self.text_fonts.get_or_insert_with(Default::default)
    }

    /// Replaces `list`'s contents with `animation` as last sampled. The
    /// `canvas` (the scene's coordinate space, centred on the origin) is
    /// scaled to fit `viewport` (logical pixels), then multiplied by `dpi`.
    pub fn paint<M: Model2d>(
        &mut self,
        animation: &motiongfx_authoring::CompiledScene<M>,
        list: &mut DisplayList,
        viewport: Size,
        canvas: Size,
        dpi: f64,
    ) {
        self.paint_canvas(
            animation.model().canvas(),
            list,
            viewport,
            canvas,
            dpi,
        );
    }

    /// Like [`paint`](Self::paint), from the 2D objects directly.
    pub fn paint_canvas(
        &mut self,
        graphics: &Canvas,
        list: &mut DisplayList,
        viewport: Size,
        canvas: Size,
        dpi: f64,
    ) {
        list.clear();
        let fit = (viewport.width / canvas.width)
            .min(viewport.height / canvas.height);
        let screen = Affine::scale(dpi)
            * Affine::translate((
                viewport.width / 2.0,
                viewport.height / 2.0,
            ))
            * Affine::scale(fit)
            * graphics.camera_transform();
        self.path_geometry.truncate(graphics.paths().len());
        for path in &graphics.paths()[self.path_geometry.len()..] {
            self.path_geometry.push(PathGeometry::new(path));
        }
        self.text_layouts.truncate(graphics.texts().len());
        for _ in &graphics.texts()[self.text_layouts.len()..] {
            self.text_layouts.push(TextLayout::default());
        }
        self.triangle_geometry.truncate(graphics.triangles().len());
        for triangle in
            &graphics.triangles()[self.triangle_geometry.len()..]
        {
            self.triangle_geometry
                .push(CachedTriangle::new(triangle));
        }
        for (triangle, cache) in graphics
            .triangles()
            .iter()
            .zip(&mut self.triangle_geometry)
        {
            cache.update(triangle);
        }
        for object in graphics.draw_order() {
            match *object {
                DrawObject::Line(id) => line(
                    list,
                    &graphics.lines()[id.index()],
                    screen,
                    graphics,
                    &self.triangle_geometry,
                ),
                DrawObject::Triangle(id) => triangle(
                    list,
                    &graphics.triangles()[id.index()],
                    screen,
                    1.0,
                    self.triangle_geometry[id.index()].geometry,
                ),
                DrawObject::Chevron(id) => {
                    let chevron_object =
                        &graphics.chevrons()[id.index()];
                    chevron(
                        list,
                        chevron_object,
                        screen,
                        1.0,
                        chevron_object.geometry(),
                    );
                }
                DrawObject::Circle(id) => {
                    let circle_object =
                        &graphics.circles()[id.index()];
                    circle(
                        list,
                        circle_object,
                        screen
                            * graphics.circle_parent_transform(
                                circle_object,
                            ),
                        1.0,
                    );
                }
                DrawObject::Rectangle(id) => rectangle(
                    list,
                    &graphics.rectangles()[id.index()],
                    screen,
                ),
                DrawObject::Path(id) => self.path_geometry
                    [id.index()]
                .paint(&graphics.paths()[id.index()], list, screen),
                DrawObject::Text(id) => {
                    let text = &graphics.texts()[id.index()];
                    self.text_layouts[id.index()].paint(
                        text,
                        list,
                        screen * graphics.text_parent_transform(text),
                        &mut self.text_fonts,
                        graphics.text_selections(),
                    );
                }
            }
        }
    }
}

/// `object`'s outline as a stroke in `list`, if it would show.
fn stroke(
    list: &mut DisplayList,
    object: &impl Outline,
    opacity: f32,
) -> Option<scenery_render::StrokeId> {
    object
        .outline(opacity)
        .map(|(style, color)| list.stroke(style, color))
}

fn rectangle(
    list: &mut DisplayList,
    rectangle: &Rectangle,
    screen: Affine,
) {
    let opacity = rectangle.opacity.clamp(0.0, 1.0) as f32;
    if opacity == 0.0 {
        return;
    }
    let fill = rectangle.fill;
    let paint = Paint {
        fill: Some(fill.with_alpha(fill.components[3] * opacity)),
        stroke: stroke(list, rectangle, opacity),
    };
    list.rect(RectItem {
        transform: screen * rectangle.transform(),
        rect: rectangle.local_rect(),
        radius: rectangle.radius * rectangle.transform.scale.abs(),
        paint,
    });
}

fn circle(
    list: &mut DisplayList,
    circle: &Circle,
    parent_transform: Affine,
    inherited_opacity: f32,
) {
    let opacity =
        circle.opacity.clamp(0.0, 1.0) as f32 * inherited_opacity;
    let transform = parent_transform * circle.transform();
    if opacity == 0.0
        || circle.radius <= 0.0
        || transform.determinant() == 0.0
    {
        return;
    }
    let fill = (circle.fill.components[3] > 0.0).then(|| {
        circle.fill.with_alpha(circle.fill.components[3] * opacity)
    });
    let paint = Paint {
        fill,
        stroke: stroke(list, circle, opacity),
    };
    if paint == Paint::default() {
        return;
    }
    list.circle(CircleItem {
        transform,
        radius: circle.radius,
        paint,
    });
}

fn line(
    list: &mut DisplayList,
    line: &Line,
    screen: Affine,
    graphics: &Canvas,
    triangle_geometry: &[CachedTriangle],
) {
    let opacity = line.opacity.clamp(0.0, 1.0) as f32;
    if opacity <= 0.0 || line.reveal <= 0.0 {
        return;
    }
    let Some(layout) = line.layout(graphics, |id| {
        triangle_geometry[id.index()].geometry
    }) else {
        return;
    };
    if let Some((start, end)) = layout.shaft
        && let Some(stroke) = stroke(list, line, opacity)
    {
        list.segment(SegmentItem {
            transform: screen,
            from: Point::new(start.x, -start.y),
            to: Point::new(end.x, -end.y),
            stroke,
        });
    }
    for placement in layout.tips.into_iter().flatten() {
        let frame = screen
            * Affine::translate((
                placement.position.x,
                -placement.position.y,
            ))
            * Affine::rotate(-placement.rotation)
            * Affine::scale(placement.scale);
        match placement.tip {
            EndpointTip::Circle(id) => circle(
                list,
                &graphics.circles()[id.index()],
                frame,
                opacity,
            ),
            EndpointTip::Triangle(id) => triangle(
                list,
                &graphics.triangles()[id.index()],
                frame,
                opacity,
                triangle_geometry[id.index()].geometry,
            ),
            EndpointTip::Chevron(id) => {
                let chevron_object = &graphics.chevrons()[id.index()];
                chevron(
                    list,
                    chevron_object,
                    frame,
                    opacity,
                    chevron_object.geometry(),
                );
            }
        }
    }
}

/// The transform and opacity a pointed shape draws with, or `None` if it
/// would draw nothing.
fn wedge_frame(
    size: f64,
    opacity: f64,
    inherited_opacity: f32,
    transform: Affine,
) -> Option<(Affine, f32)> {
    let opacity = opacity.clamp(0.0, 1.0) as f32 * inherited_opacity;
    (size > 0.0 && opacity > 0.0 && transform.determinant() != 0.0)
        .then_some((transform, opacity))
}

fn triangle(
    list: &mut DisplayList,
    triangle: &Triangle,
    parent_transform: Affine,
    inherited_opacity: f32,
    geometry: Geometry,
) {
    let Some((transform, opacity)) = wedge_frame(
        triangle.size,
        triangle.opacity,
        inherited_opacity,
        parent_transform * triangle.transform(),
    ) else {
        return;
    };
    let fill = (triangle.fill.components[3] > 0.0).then(|| {
        triangle
            .fill
            .with_alpha(triangle.fill.components[3] * opacity)
    });
    let paint = Paint {
        fill,
        stroke: stroke(list, triangle, opacity),
    };
    if paint != Paint::default() {
        list.outline(transform, geometry.canvas().elements(), paint);
    }
}

fn chevron(
    list: &mut DisplayList,
    chevron: &Chevron,
    parent_transform: Affine,
    inherited_opacity: f32,
    geometry: Geometry,
) {
    let Some((transform, opacity)) = wedge_frame(
        chevron.size,
        chevron.opacity,
        inherited_opacity,
        parent_transform * chevron.transform(),
    ) else {
        return;
    };
    if let Some(stroke) = stroke(list, chevron, opacity) {
        list.outline(
            transform,
            geometry.canvas().elements(),
            Paint {
                fill: None,
                stroke: Some(stroke),
            },
        );
    }
}
