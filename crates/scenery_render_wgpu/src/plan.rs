//! [`Plan`]: how a display list is split between the shape pipeline and
//! Vello.

use std::ops::Range;

use scenery_render::{DisplayList, Item};

use crate::instance::Instance;

/// A stretch of the paint order drawn one way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Run {
    /// Drawn by the shape pipeline in one instanced draw: a range of
    /// [`Plan::instances`].
    Shapes(Range<u32>),
    /// Drawn by Vello: a range of the display list's paint order.
    Vector(Range<usize>),
}

/// A display list split into runs, in paint order, with the instances the
/// shape runs draw. Rebuilt every frame; it keeps its allocations.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    instances: Vec<Instance>,
    runs: Vec<Run>,
}

impl Plan {
    /// Splits `list`: each item the shape pipeline can draw exactly becomes
    /// an instance, the rest goes to Vello, and neighbours drawn the same
    /// way share a run.
    pub fn rebuild(&mut self, list: &DisplayList) {
        self.instances.clear();
        self.runs.clear();
        for (index, item) in list.items().enumerate() {
            let instance = match item {
                Item::Rect {
                    transform,
                    shape,
                    paint,
                } => Instance::rect(transform, shape, paint),
                Item::Circle {
                    transform,
                    shape,
                    paint,
                } => Instance::circle(transform, shape, paint),
                Item::Segment {
                    transform,
                    shape,
                    stroke,
                } => Instance::segment(transform, shape, stroke),
                // Outlines, paths, glyphs and any later kind go to Vello.
                _ => None,
            };
            match instance {
                Some(instance) => self.push_instance(instance),
                None => self.push_vector(index),
            }
        }
    }

    /// The shape runs' instances, in paint order.
    pub fn instances(&self) -> &[Instance] {
        &self.instances
    }

    /// The runs, in paint order.
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    fn push_instance(&mut self, instance: Instance) {
        let index = u32::try_from(self.instances.len())
            .expect("a frame holds under 2^32 instances");
        self.instances.push(instance);
        match self.runs.last_mut() {
            Some(Run::Shapes(range)) => range.end = index + 1,
            _ => self.runs.push(Run::Shapes(index..index + 1)),
        }
    }

    fn push_vector(&mut self, index: usize) {
        match self.runs.last_mut() {
            Some(Run::Vector(range)) => range.end = index + 1,
            _ => self.runs.push(Run::Vector(index..index + 1)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kurbo::{Affine, Circle, Point, Rect, Stroke};
    use peniko::{Blob, Color, FontData};

    use super::*;
    use scenery_render::test_util::{Glyphs, frame};
    use scenery_render::{Paint, Sink, StrokePaint};

    #[test]
    fn splits_the_test_frame_into_shapes_then_vello() {
        let font = FontData::new(Blob::new(Arc::new([0u8; 4])), 0);
        let mut list = DisplayList::new();
        frame(&mut list, &font, Glyphs::With);
        let mut plan = Plan::default();
        plan.rebuild(&list);
        // Two rectangles and a circle, then a dashed segment, an outline,
        // a path and glyphs, all for Vello.
        assert_eq!(
            plan.runs(),
            [Run::Shapes(0..3), Run::Vector(3..7)]
        );
        assert_eq!(plan.instances().len(), 3);
    }

    #[test]
    fn runs_cover_the_paint_order_once_each_in_order() {
        let outline = Stroke::new(1.0);
        let dashed = Stroke::new(1.0).with_dashes(0.0, [1.0, 1.0]);
        let filled = Paint {
            fill: Some(Color::WHITE),
            stroke: None,
        };
        let mut list = DisplayList::new();
        let mut expected = Vec::new();
        for index in 0..12 {
            let circle = Circle::new(Point::ZERO, 2.0);
            // Every third item goes to Vello.
            if index % 3 == 2 {
                let stroke = StrokePaint {
                    style: &dashed,
                    color: Color::WHITE,
                };
                list.circle(
                    Affine::IDENTITY,
                    circle,
                    Paint {
                        fill: None,
                        stroke: Some(stroke),
                    },
                );
                expected.push(false);
            } else if index % 2 == 0 {
                list.circle(Affine::IDENTITY, circle, filled);
                expected.push(true);
            } else {
                let rect = Rect::new(0.0, 0.0, 2.0, 2.0)
                    .to_rounded_rect(0.0);
                let stroke = StrokePaint {
                    style: &outline,
                    color: Color::WHITE,
                };
                list.rect(
                    Affine::IDENTITY,
                    rect,
                    Paint {
                        fill: None,
                        stroke: Some(stroke),
                    },
                );
                expected.push(true);
            }
        }
        let mut plan = Plan::default();
        plan.rebuild(&list);

        let mut drawn = Vec::new();
        let mut next_instance = 0;
        for run in plan.runs() {
            match run {
                Run::Shapes(range) => {
                    assert_eq!(range.start, next_instance);
                    next_instance = range.end;
                    drawn.extend(range.clone().map(|_| true));
                }
                Run::Vector(range) => {
                    assert_eq!(range.start, drawn.len());
                    drawn.extend(range.clone().map(|_| false));
                }
            }
        }
        assert_eq!(drawn, expected);
        assert_eq!(next_instance as usize, plan.instances().len());
        // Neighbouring runs always differ in how they draw.
        assert!(plan.runs().windows(2).all(|pair| {
            matches!(
                pair,
                [Run::Shapes(_), Run::Vector(_)]
                    | [Run::Vector(_), Run::Shapes(_)]
            )
        }));
    }
}
