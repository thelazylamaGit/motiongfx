//! Bringing computed values up to date with what was written, and telling
//! consumers what changed.

use super::World;

impl World {
    /// Recomputes the drawing order, if the hierarchy changed, and the
    /// transforms and inherited opacities of objects written since the
    /// last update and of everything under them.
    pub fn update(&mut self) {
        if self.tree.update() || self.nodes.drawn_stale {
            self.nodes.collect_drawn(&self.tree);
        }
        let moved = self.nodes.moved.len();
        if moved == 0 {
            return;
        }
        // Past an eighth of the rows, one pass in drawing order is
        // cheaper than walking each written subtree.
        if moved * 8 > self.tree.len() {
            self.nodes.moved.clear();
            self.nodes.propagate(&self.tree, self.tree.order());
            return;
        }
        let mut rows = std::mem::take(&mut self.nodes.rows);
        self.nodes.moved.drain_into(&mut rows);
        // A subtree under another written row is recomputed twice, which
        // is harmless: each node reads only its parent, recomputed first.
        for &row in &rows {
            self.nodes
                .propagate(&self.tree, self.tree.subtree_rows(row));
        }
        self.nodes.rows = rows;
    }

    /// Whether anything was written since the last
    /// [`clear_changes`](Self::clear_changes): nothing changed means
    /// nothing needs drawing again.
    #[must_use]
    pub fn is_changed(&self) -> bool {
        self.view_changed
            || self.nodes.changes.any()
            || self.kinds.any_changed()
    }

    /// Forgets which objects changed, once a painter or renderer has
    /// caught up with them.
    pub fn clear_changes(&mut self) {
        self.view_changed = false;
        self.nodes.changes.clear();
        self.kinds.clear_changes();
    }

    /// Whether [`update`](Self::update) has run since the last change.
    pub(crate) fn is_current(&self) -> bool {
        self.nodes.moved.is_empty()
            && !self.nodes.drawn_stale
            && !self.tree.is_stale()
    }
}
