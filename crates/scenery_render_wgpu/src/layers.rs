//! [`Layers`]: which layer each item is drawn in, so content that doesn't
//! overlap shares a run.
//!
//! An item must be drawn after every earlier item it overlaps. Within one
//! pipeline a single draw keeps that order, so an overlap only needs the
//! same layer or a later one; across pipelines it needs a later layer. Items
//! in one layer then never overlap across pipelines, and each layer can be
//! drawn as one Vello run and one shape run.

use kurbo::Rect;

/// The two ways an item is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pipeline {
    Shapes = 0,
    Vello = 1,
}

impl Pipeline {
    fn other(self) -> Self {
        match self {
            Pipeline::Shapes => Pipeline::Vello,
            Pipeline::Vello => Pipeline::Shapes,
        }
    }
}

/// Cell size of the overlap grid, in pixels. Coarser cells cost less per
/// item but separate items that only share a cell; neither is ever wrong.
const CELL: f64 = 32.0;

/// Places items in layers by overlap, tracking per grid cell the highest
/// layer each pipeline has drawn there.
#[derive(Debug, Default)]
pub(crate) struct Layers {
    columns: usize,
    rows: usize,
    /// Per cell and pipeline, one more than the highest layer drawn there;
    /// zero when nothing is.
    cells: Vec<[u32; 2]>,
}

impl Layers {
    /// Forgets every item, for a frame `width` × `height` pixels.
    pub fn reset(&mut self, width: u32, height: u32) {
        self.columns =
            (f64::from(width) / CELL).ceil().max(1.0) as usize;
        self.rows =
            (f64::from(height) / CELL).ceil().max(1.0) as usize;
        self.cells.clear();
        self.cells.resize(self.columns * self.rows, [0; 2]);
    }

    /// The layer an item drawn by `pipeline` over `bounds` (pixels, already
    /// clipped to the frame) goes in, after every item placed before it.
    pub fn place(&mut self, bounds: Rect, pipeline: Pipeline) -> u32 {
        let (columns, rows) = self.covered(bounds);
        let mut layer = 0;
        for row in rows.clone() {
            for column in columns.clone() {
                let cell = self.cells[row * self.columns + column];
                let same = cell[pipeline as usize].saturating_sub(1);
                let after_other = cell[pipeline.other() as usize];
                layer = layer.max(same).max(after_other);
            }
        }
        for row in rows {
            for column in columns.clone() {
                let cell =
                    &mut self.cells[row * self.columns + column];
                cell[pipeline as usize] =
                    cell[pipeline as usize].max(layer + 1);
            }
        }
        layer
    }

    /// The columns and rows of the cells `bounds` touches.
    fn covered(
        &self,
        bounds: Rect,
    ) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let cell = |value: f64, count: usize| {
            ((value / CELL).floor().max(0.0) as usize).min(count - 1)
        };
        let columns = cell(bounds.x0, self.columns)
            ..cell(bounds.x1, self.columns) + 1;
        let rows = cell(bounds.y0, self.rows)
            ..cell(bounds.y1, self.rows) + 1;
        (columns, rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layers() -> Layers {
        let mut layers = Layers::default();
        layers.reset(320, 200);
        layers
    }

    const LEFT: Rect = Rect::new(0.0, 0.0, 40.0, 40.0);
    const RIGHT: Rect = Rect::new(200.0, 100.0, 260.0, 160.0);

    #[test]
    fn content_that_doesnt_overlap_shares_the_first_layer() {
        let mut layers = layers();
        assert_eq!(layers.place(LEFT, Pipeline::Shapes), 0);
        assert_eq!(layers.place(RIGHT, Pipeline::Vello), 0);
        assert_eq!(layers.place(RIGHT, Pipeline::Vello), 0);
    }

    #[test]
    fn overlapping_another_pipeline_moves_to_a_later_layer() {
        let mut layers = layers();
        assert_eq!(layers.place(LEFT, Pipeline::Shapes), 0);
        assert_eq!(layers.place(LEFT, Pipeline::Vello), 1);
        assert_eq!(layers.place(LEFT, Pipeline::Shapes), 2);
        // Something elsewhere is unaffected.
        assert_eq!(layers.place(RIGHT, Pipeline::Shapes), 0);
    }

    #[test]
    fn overlapping_the_same_pipeline_keeps_the_layer() {
        let mut layers = layers();
        assert_eq!(layers.place(LEFT, Pipeline::Vello), 0);
        assert_eq!(layers.place(LEFT, Pipeline::Shapes), 1);
        assert_eq!(layers.place(LEFT, Pipeline::Shapes), 1);
    }
}
