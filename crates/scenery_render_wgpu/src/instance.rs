//! [`Instance`]: one simple shape as the shape pipeline draws it, and which
//! shapes it can draw exactly.

use bytemuck::{Pod, Zeroable};
use kurbo::{Affine, Cap, Circle, Join, Line, RoundedRect, Stroke};
use peniko::Color;

use scenery_render::{Item, Paint, StrokePaint};

/// One shape, uploaded as-is to the shape pipeline's instance buffer.
///
/// Values are converted the way Vello converts them (`f32` transform
/// coefficients, premultiplied RGBA8 colours), so the two paths start from
/// the same numbers.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct Instance {
    /// The affine from the shape's space to the target's pixels, as
    /// kurbo's coefficients `[a, b, c, d, e, f]`.
    pub transform: [f32; 6],
    /// Per kind: a rectangle's `[x0, y0, x1, y1]`, a circle's
    /// `[cx, cy, r, 0]`, a segment's `[x0, y0, x1, y1]`.
    pub geometry: [f32; 4],
    /// A rectangle's corner radius; zero otherwise.
    pub radius: f32,
    /// The stroke's width in the shape's space; zero when not stroked.
    pub stroke_width: f32,
    /// The fill, premultiplied RGBA8 with red in the low byte; zero when
    /// not filled.
    pub fill: u32,
    /// The stroke's colour, packed as `fill` is.
    pub stroke: u32,
    /// The [`Kind`] in the low byte and its [`Ends`] in the next.
    pub shape: u32,
}

const _: () = assert!(size_of::<Instance>() == 60);

/// Which distance function draws an instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Rect = 0,
    Circle = 1,
    Segment = 2,
}

/// How a stroke ends where the shape doesn't: a sharp rectangle's corners
/// or a segment's caps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Ends {
    /// Sharp corners (a miter join), or no extension past a segment's end
    /// (a butt cap). Closed curved shapes use this too.
    Sharp = 0,
    /// Rounded by half the stroke width.
    Round = 1,
    /// Extended by half the stroke width with square corners (a square
    /// cap).
    Square = 2,
}

/// A rectangle's corner meets at a right angle; a miter join stays sharp
/// only while the stroke's miter limit allows `1 / sin(45°)`.
const RIGHT_ANGLE_MITER: f64 = std::f64::consts::SQRT_2;

impl Instance {
    /// `item` as an instance, or `None` if the shape pipeline can't draw it
    /// exactly, so it goes to Vello.
    pub fn of(item: &Item<'_>) -> Option<Self> {
        match *item {
            Item::Rect {
                transform,
                shape,
                paint,
            } => Self::rect(transform, shape, paint),
            Item::Circle {
                transform,
                shape,
                paint,
            } => Self::circle(transform, shape, paint),
            Item::Segment {
                transform,
                shape,
                stroke,
            } => Self::segment(transform, shape, stroke),
            // Outlines, paths, glyphs and any later kind.
            _ => None,
        }
    }

    /// `shape` as an instance, or `None` if the pipeline can't draw it
    /// exactly: corners of different radii, a dashed outline, or a sharp
    /// corner joined other than mitered or rounded.
    pub fn rect(
        transform: Affine,
        shape: &RoundedRect,
        paint: Paint<'_>,
    ) -> Option<Self> {
        let radius = shape.radii().as_single_radius()?;
        let ends = match paint.stroke {
            // A rounded corner is a smooth curve, so the join never shows.
            Some(stroke) if radius == 0.0 => corner(stroke.style)?,
            _ => Ends::Sharp,
        };
        let rect = shape.rect();
        let instance = Self::new(
            transform,
            [rect.x0, rect.y0, rect.x1, rect.y1],
            radius,
            paint,
            Kind::Rect,
            ends,
        )?;
        Some(instance)
    }

    /// `shape` as an instance, or `None` if its outline is dashed.
    pub fn circle(
        transform: Affine,
        shape: &Circle,
        paint: Paint<'_>,
    ) -> Option<Self> {
        let Circle { center, radius } = *shape;
        Self::new(
            transform,
            [center.x, center.y, radius, 0.0],
            0.0,
            paint,
            Kind::Circle,
            Ends::Sharp,
        )
    }

    /// `shape` as an instance, or `None` if it is dashed or its two ends
    /// have different caps.
    pub fn segment(
        transform: Affine,
        shape: &Line,
        stroke: StrokePaint<'_>,
    ) -> Option<Self> {
        let style = stroke.style;
        if style.start_cap != style.end_cap {
            return None;
        }
        let ends = match style.start_cap {
            Cap::Butt => Ends::Sharp,
            Cap::Round => Ends::Round,
            Cap::Square => Ends::Square,
        };
        let Line { p0, p1 } = *shape;
        Self::new(
            transform,
            [p0.x, p0.y, p1.x, p1.y],
            0.0,
            Paint {
                fill: None,
                stroke: Some(stroke),
            },
            Kind::Segment,
            ends,
        )
    }

    /// The parts every kind shares, or `None` for a dashed outline or a
    /// transform the pipeline can't invert.
    fn new(
        transform: Affine,
        geometry: [f64; 4],
        radius: f64,
        paint: Paint<'_>,
        kind: Kind,
        ends: Ends,
    ) -> Option<Self> {
        if !transform.is_finite() || transform.determinant() == 0.0 {
            return None;
        }
        let (stroke_width, stroke) = match paint.stroke {
            Some(stroke) if !stroke.style.dash_pattern.is_empty() => {
                return None;
            }
            Some(stroke) => {
                (stroke.style.width, packed(stroke.color))
            }
            None => (0.0, 0),
        };
        Some(Self {
            transform: transform.as_coeffs().map(|c| c as f32),
            geometry: geometry.map(|g| g as f32),
            radius: radius as f32,
            stroke_width: stroke_width as f32,
            fill: paint.fill.map_or(0, packed),
            stroke,
            shape: u32::from(kind as u8) | u32::from(ends as u8) << 8,
        })
    }
}

/// How a sharp rectangle's stroke meets at its corners, or `None` if the
/// pipeline can't draw that join.
fn corner(style: &Stroke) -> Option<Ends> {
    match style.join {
        Join::Round => Some(Ends::Round),
        Join::Miter if style.miter_limit >= RIGHT_ANGLE_MITER => {
            Some(Ends::Sharp)
        }
        // A bevel, or a miter past its limit, which Vello draws bevelled.
        Join::Miter | Join::Bevel => None,
    }
}

/// `color` packed as Vello packs a solid colour: premultiplied RGBA8, red
/// in the low byte.
fn packed(color: Color) -> u32 {
    color.premultiply().to_rgba8().to_u32()
}

#[cfg(test)]
mod tests {
    use kurbo::{Point, Rect, RoundedRectRadii};

    use super::*;

    fn stroked(style: &Stroke) -> Paint<'_> {
        Paint {
            fill: None,
            stroke: Some(StrokePaint {
                style,
                color: Color::WHITE,
            }),
        }
    }

    const FILLED: Paint<'static> = Paint {
        fill: Some(Color::WHITE),
        stroke: None,
    };

    fn rect(radius: f64) -> RoundedRect {
        Rect::new(-4.0, -2.0, 4.0, 2.0).to_rounded_rect(radius)
    }

    #[test]
    fn packs_values_as_vello_does() {
        let spin =
            Affine::translate((3.0, 4.0)) * Affine::rotate(0.5);
        let color = Color::from_rgba8(255, 0, 0, 128);
        let paint = Paint {
            fill: Some(color),
            stroke: None,
        };
        let instance = Instance::rect(spin, &rect(1.5), paint)
            .expect("drawable");
        assert_eq!(
            instance.transform,
            spin.as_coeffs().map(|c| c as f32)
        );
        assert_eq!(instance.geometry, [-4.0, -2.0, 4.0, 2.0]);
        assert_eq!(instance.radius, 1.5);
        // Red halved by the alpha, alpha in the high byte.
        assert_eq!(instance.fill, 0x80_00_00_80);
        assert_eq!(instance.stroke_width, 0.0);
        assert_eq!(instance.shape, Kind::Rect as u32);
    }

    #[test]
    fn rectangles_need_one_radius_and_a_drawable_corner() {
        let id = Affine::IDENTITY;
        let uneven = RoundedRect::from_rect(
            Rect::new(0.0, 0.0, 4.0, 4.0),
            RoundedRectRadii::new(1.0, 2.0, 1.0, 1.0),
        );
        assert!(Instance::rect(id, &uneven, FILLED).is_none());

        // kurbo's strokes default to round joins.
        let miter = Stroke::new(1.0).with_join(Join::Miter);
        let round = Stroke::new(1.0).with_join(Join::Round);
        let bevel = Stroke::new(1.0).with_join(Join::Bevel);
        let clipped = Stroke::new(1.0)
            .with_join(Join::Miter)
            .with_miter_limit(1.2);
        let shape_of = |stroke: &Stroke, radius| {
            Instance::rect(id, &rect(radius), stroked(stroke))
                .map(|instance| instance.shape)
        };
        assert_eq!(shape_of(&miter, 0.0), Some(Kind::Rect as u32));
        assert_eq!(
            shape_of(&round, 0.0),
            Some(Kind::Rect as u32 | (Ends::Round as u32) << 8)
        );
        assert_eq!(shape_of(&bevel, 0.0), None);
        assert_eq!(shape_of(&clipped, 0.0), None);
        // Rounded corners hide the join, so any join draws.
        assert_eq!(shape_of(&bevel, 1.0), Some(Kind::Rect as u32));
    }

    #[test]
    fn dashes_and_degenerate_transforms_go_to_vello() {
        let dashed = Stroke::new(1.0).with_dashes(0.0, [2.0, 1.0]);
        let circle = Circle::new(Point::ZERO, 3.0);
        assert!(
            Instance::circle(
                Affine::IDENTITY,
                &circle,
                stroked(&dashed)
            )
            .is_none()
        );
        let flat = Affine::scale_non_uniform(1.0, 0.0);
        assert!(Instance::circle(flat, &circle, FILLED).is_none());
        assert!(
            Instance::circle(Affine::IDENTITY, &circle, FILLED)
                .is_some()
        );
    }

    #[test]
    fn segments_need_matching_caps() {
        let line = Line::new((0.0, 0.0), (5.0, 0.0));
        let white = |style| StrokePaint {
            style,
            color: Color::WHITE,
        };
        let square = Stroke::new(1.0).with_caps(Cap::Square);
        let instance = Instance::segment(
            Affine::IDENTITY,
            &line,
            white(&square),
        )
        .expect("drawable");
        assert_eq!(
            instance.shape,
            Kind::Segment as u32 | (Ends::Square as u32) << 8
        );
        let mixed = Stroke::new(1.0)
            .with_start_cap(Cap::Round)
            .with_end_cap(Cap::Butt);
        assert!(
            Instance::segment(Affine::IDENTITY, &line, white(&mixed))
                .is_none()
        );
    }
}
