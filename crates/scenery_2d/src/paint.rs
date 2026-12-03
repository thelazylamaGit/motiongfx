//! [`Painter`]: sends a world's objects to a [`Sink`] in drawing order.

use kurbo::{Affine, Point, Size, Stroke};
use peniko::Color;
use scenery_render::{Paint, Sink, StrokePaint};

use crate::kinds::Draws;
use crate::{Circle, Rectangle, Transform, World};

/// How the canvas maps onto the pixels it is drawn into: the canvas (the
/// scene's coordinate space, centred on the origin) is scaled to fit the
/// viewport, then by the scale factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// The drawing area, in logical pixels.
    pub viewport: Size,
    /// The part of the canvas to fit into it.
    pub canvas: Size,
    /// Physical pixels per logical pixel.
    pub scale_factor: f64,
}

impl View {
    /// From canvas coordinates (y up) to the target's pixels (y down).
    fn screen(&self) -> Affine {
        let fit = (self.viewport.width / self.canvas.width)
            .min(self.viewport.height / self.canvas.height);
        Affine::scale(self.scale_factor)
            * Affine::translate((
                self.viewport.width / 2.0,
                self.viewport.height / 2.0,
            ))
            * Affine::scale(fit)
    }
}

/// Paints a [`World`] into any [`Sink`]. Keep one per view and reuse it.
///
/// # Examples
///
/// ```
/// use scenery_2d::{Circle, Painter, View, World};
/// use scenery_render::DisplayList;
/// use kurbo::Size;
///
/// let mut world = World::new();
/// world.add(Circle::new(12.0));
/// world.update();
/// let size = Size::new(800.0, 600.0);
/// let view = View { viewport: size, canvas: size, scale_factor: 1.0 };
/// let mut list = DisplayList::new();
/// Painter::default().paint(&world, view, &mut list);
/// assert_eq!(list.len(), 1);
/// ```
#[derive(Debug, Default)]
pub struct Painter {}

impl Painter {
    /// Sends `world` to `sink` in drawing order, after whatever `sink`
    /// already holds.
    ///
    /// # Panics
    ///
    /// If the world changed since its last [`World::update`].
    #[track_caller]
    pub fn paint(
        &mut self,
        world: &World,
        view: View,
        sink: &mut impl Sink,
    ) {
        assert!(
            world.is_current(),
            "call World::update after changing the world and before painting it"
        );
        let screen = view.screen();
        let nodes = &world.nodes;
        for &row in &nodes.drawn {
            let r = row as usize;
            let draws = nodes.draws[r];
            if draws == Draws::Nothing {
                continue;
            }
            // `screen * inherited` only below a parent: a root keeps
            // `screen` itself, so its frame matches one painted without
            // a hierarchy to the last bit.
            let base = match world.tree.parent(row) {
                Some(_) => screen * nodes.inherited[r],
                None => screen,
            };
            let local = &nodes.local[r];
            let opacity =
                nodes.inherited_opacity[r] * nodes.opacity[r];
            match draws {
                Draws::Nothing => {}
                Draws::Rectangle(at) => {
                    rectangle(
                        sink,
                        world.kinds.rectangles.get(at),
                        base,
                        local,
                        opacity,
                    );
                }
                Draws::Circle(at) => {
                    circle(
                        sink,
                        world.kinds.circles.get(at),
                        base,
                        local,
                        opacity,
                    );
                }
            }
        }
    }
}

/// `color` with `opacity` applied, if an outline `width` wide would show.
fn visible(color: Color, width: f64, opacity: f32) -> Option<Color> {
    let alpha = color.components[3] * opacity;
    (width > 0.0 && alpha > 0.0).then(|| color.with_alpha(alpha))
}

fn stroke_paint(
    outline: &Option<(Stroke, Color)>,
) -> Option<StrokePaint<'_>> {
    outline.as_ref().map(|(style, color)| StrokePaint {
        style,
        color: *color,
    })
}

fn rectangle(
    sink: &mut impl Sink,
    rectangle: &Rectangle,
    base: Affine,
    local: &Transform,
    opacity: f64,
) {
    let opacity = opacity.clamp(0.0, 1.0) as f32;
    if opacity == 0.0 {
        return;
    }
    let outline =
        visible(rectangle.stroke, rectangle.stroke_width, opacity)
            .map(|color| {
                let style = Stroke::new(rectangle.stroke_width)
                    .with_caps(rectangle.line_cap)
                    .with_join(rectangle.line_join);
                (style, color)
            });
    let shape = rectangle
        .local_rect(local.scale)
        .to_rounded_rect(rectangle.radius * local.scale.abs());
    let fill = rectangle.fill;
    sink.rect(
        base * local.without_scale(),
        shape,
        Paint {
            fill: Some(fill.with_alpha(fill.components[3] * opacity)),
            stroke: stroke_paint(&outline),
        },
    );
}

fn circle(
    sink: &mut impl Sink,
    circle: &Circle,
    base: Affine,
    local: &Transform,
    opacity: f64,
) {
    let opacity = opacity.clamp(0.0, 1.0) as f32;
    let transform = base * local.affine();
    if opacity == 0.0
        || circle.radius <= 0.0
        || transform.determinant() == 0.0
    {
        return;
    }
    let outline =
        visible(circle.stroke, circle.stroke_width, opacity)
            .map(|color| (Stroke::new(circle.stroke_width), color));
    let paint = Paint {
        fill: (circle.fill.components[3] > 0.0).then(|| {
            circle
                .fill
                .with_alpha(circle.fill.components[3] * opacity)
        }),
        stroke: stroke_paint(&outline),
    };
    if !paint.is_empty() {
        sink.circle(
            transform,
            kurbo::Circle::new(Point::ZERO, circle.radius),
            paint,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Group;
    use scenery_render::{DisplayList, Item};

    const VIEW: View = View {
        viewport: Size::new(200.0, 100.0),
        canvas: Size::new(200.0, 100.0),
        scale_factor: 1.0,
    };

    fn paint(world: &World) -> DisplayList {
        let mut list = DisplayList::new();
        Painter::default().paint(world, VIEW, &mut list);
        list
    }

    #[test]
    fn draws_in_tree_order_with_inherited_transform_and_opacity() {
        let mut world = World::new();
        let group = world.add(Group);
        let late = world.add(Circle::new(3.0));
        let child = world.add_to(group, Rectangle::new(10.0, 20.0));
        world.transform_mut(group).unwrap().position.x = 50.0;
        *world.opacity_mut(group).unwrap() = 0.5;
        world.update();
        let list = paint(&world);
        let items: Vec<Item<'_>> = list.items().collect();
        assert_eq!(items.len(), 2);
        let Item::Rect {
            transform,
            shape,
            paint,
        } = items[0]
        else {
            panic!("the child is drawn first, right after its group");
        };
        // The canvas origin is the view's centre; the group moved it 50 right.
        assert_eq!(transform * Point::ZERO, Point::new(150.0, 50.0));
        assert_eq!(shape.width(), 10.0);
        assert_eq!(paint.fill.unwrap().components[3], 0.5);
        assert!(matches!(items[1], Item::Circle { .. }));
        let _ = (late, child);
    }

    /// The radii of the circles painted, in order.
    fn radii(world: &World) -> Vec<f64> {
        paint(world)
            .items()
            .filter_map(|item| match item {
                Item::Circle { shape, .. } => Some(shape.radius),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_inactive_object_hides_its_subtree_and_returns_in_place() {
        let mut world = World::new();
        world.add(Circle::new(1.0));
        let group = world.add(Group);
        let inner = world.add_to(group, Circle::new(2.0));
        world.add_to(inner, Circle::new(3.0));
        world.add(Circle::new(4.0));
        world.set_active(group, false);
        world.update();
        assert_eq!(radii(&world), [1.0, 4.0]);
        assert_eq!(world.is_active(group), Some(false));
        assert_eq!(world.is_active(inner), Some(true));

        // Moved while hidden, it comes back where it now is.
        world.transform_mut(group).unwrap().position.x = 10.0;
        world.update();
        world.set_active(group, true);
        assert!(world.is_changed() && !world.is_current());
        world.update();
        assert_eq!(radii(&world), [1.0, 2.0, 3.0, 4.0]);
        let x = world.world_transform(inner).unwrap() * Point::ZERO;
        assert_eq!(x.x, 10.0);

        // Removal moves rows; the flag moves with them.
        world.remove(group);
        assert_eq!(world.is_active(inner), None);
        let late = world.add(Circle::new(5.0));
        world.set_active(late, false);
        world.update();
        assert_eq!(radii(&world), [1.0, 4.0]);
    }

    #[test]
    fn a_rectangle_scales_its_size_but_not_its_stroke() {
        let mut world = World::new();
        let bar = world.add(
            Rectangle::new(10.0, 10.0).stroke(Color::BLACK, 2.0),
        );
        world.transform_mut(bar).unwrap().scale = 3.0;
        world.update();
        let list = paint(&world);
        let Some(Item::Rect { shape, paint, .. }) =
            list.items().next()
        else {
            panic!("one rectangle");
        };
        assert_eq!(shape.width(), 30.0);
        assert_eq!(paint.stroke.unwrap().style.width, 2.0);
    }

    #[test]
    fn invisible_objects_draw_nothing() {
        let mut world = World::new();
        let dot = world.add(Circle::new(3.0));
        world.add(Circle::new(0.0));
        *world.opacity_mut(dot).unwrap() = 0.0;
        world.update();
        assert_eq!(paint(&world).len(), 0);
    }

    #[test]
    #[should_panic(expected = "call World::update")]
    fn painting_a_changed_world_without_updating_panics() {
        let mut world = World::new();
        world.add(Circle::new(3.0));
        paint(&world);
    }
}
