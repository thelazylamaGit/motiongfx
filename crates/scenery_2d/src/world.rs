//! [`World`]: every object of a 2D scene.

use core::ops::{Index, IndexMut};

use kurbo::Affine;

use crate::Transform;
use crate::kinds::{Draws, Kind, Kinds};
use crate::storage::{Changes, Id, RowSet, Tree};

/// Any object, whatever its kind: what a parent, a group member or a
/// transform belongs to. Every `Id<K>` converts into one.
pub type NodeId = Id<Node>;

/// The kind of [`NodeId`]: an object of any kind.
#[derive(Debug)]
pub enum Node {}

impl<K: Kind> From<Id<K>> for NodeId {
    fn from(id: Id<K>) -> Self {
        id.cast()
    }
}

/// Every object of a 2D scene, in a hierarchy: each has a transform and
/// an opacity relative to its parent, and its kind's own data (a
/// rectangle's size and colours, a circle's radius).
///
/// Change objects directly, then call [`update`](Self::update) before
/// painting, which recomputes transforms and the drawing order where
/// anything changed. Every write is recorded, so a painter or renderer can
/// skip what didn't change; [`clear_changes`](Self::clear_changes) once
/// they have been read.
///
/// # Examples
///
/// ```
/// use scenery_2d::{Circle, Group, Rectangle, Transform, World};
///
/// let mut world = World::new();
/// let row = world.add(Group);
/// let bar = world.add_to(row, Rectangle::new(20.0, 80.0));
/// let dot = world.add(Circle::new(5.0));
///
/// world.transform_mut(row).unwrap().position.x = 100.0;
/// world[bar].size.height = 120.0;
/// world.update();
/// assert_eq!(world.world_transform(bar), Some(Transform::at((100.0, 0.0)).affine()));
/// assert_eq!(world.parent(dot), None);
/// ```
#[derive(Debug, Default, Clone)]
pub struct World {
    pub(crate) tree: Tree,
    pub(crate) nodes: Nodes,
    pub(crate) kinds: Kinds,
}

/// The columns every node has, indexed by the tree's rows.
#[derive(Debug, Default, Clone)]
pub(crate) struct Nodes {
    pub draws: Vec<Draws>,
    pub local: Vec<Transform>,
    pub opacity: Vec<f64>,
    /// Whether the node, and so its subtree, is drawn.
    pub active: Vec<bool>,
    /// The drawing order without inactive subtrees: what is painted.
    pub drawn: Vec<u32>,
    /// Whether `drawn` is behind `active`.
    drawn_stale: bool,
    /// The parent's world transform, identity for a root: computed.
    pub inherited: Vec<Affine>,
    /// `inherited × local`: computed.
    pub world: Vec<Affine>,
    /// The product of the ancestors' opacities: computed.
    pub inherited_opacity: Vec<f64>,
    pub changes: Changes,
    /// Rows whose computed columns, and their descendants', are behind
    /// what was written. Unlike `changes`, only `update` clears it.
    pub moved: RowSet,
    /// Scratch for `update` and `remove`.
    rows: Vec<u32>,
}

impl Nodes {
    fn push(&mut self, draws: Draws) {
        let row = self.draws.len() as u32;
        self.draws.push(draws);
        self.local.push(Transform::IDENTITY);
        self.opacity.push(1.0);
        self.active.push(true);
        self.inherited.push(Affine::IDENTITY);
        self.world.push(Affine::IDENTITY);
        self.inherited_opacity.push(1.0);
        self.changes.set(row);
        self.moved.insert(row);
    }

    /// Marks `row` written: changed for consumers, and for `update` to
    /// recompute with its descendants.
    #[inline]
    fn touch(&mut self, row: u32) {
        self.changes.set(row);
        self.moved.insert(row);
    }

    fn swap_remove(&mut self, row: u32) {
        let r = row as usize;
        let last = (self.draws.len() - 1) as u32;
        // The last row's computed values move with it, so only a pending
        // recompute has to follow.
        self.moved.swap_remove(row, last);
        self.draws.swap_remove(r);
        self.local.swap_remove(r);
        self.opacity.swap_remove(r);
        self.active.swap_remove(r);
        self.inherited.swap_remove(r);
        self.world.swap_remove(r);
        self.inherited_opacity.swap_remove(r);
        if r < self.draws.len() {
            self.changes.set(row);
        }
    }

    /// Rebuilds `drawn` from the current order, stepping over inactive
    /// subtrees: paid when objects come or go, so painting a frame pays
    /// only for what is drawn.
    fn collect_drawn(&mut self, tree: &Tree) {
        self.drawn_stale = false;
        self.drawn.clear();
        let order = tree.order();
        let mut at = 0;
        while let Some(&row) = order.get(at) {
            if self.active[row as usize] {
                self.drawn.push(row);
                at += 1;
            } else {
                at += tree.subtree_len(row);
            }
        }
    }

    /// Recomputes `rows`, in drawing order, from their parents' computed
    /// values.
    fn propagate(&mut self, tree: &Tree, rows: &[u32]) {
        for &row in rows {
            let r = row as usize;
            match tree.parent(row) {
                Some(parent) => {
                    let p = tree.row_of(parent) as usize;
                    self.inherited[r] = self.world[p];
                    self.inherited_opacity[r] =
                        self.inherited_opacity[p] * self.opacity[p];
                    self.world[r] =
                        self.world[p] * self.local[r].affine();
                }
                None => {
                    self.inherited[r] = Affine::IDENTITY;
                    self.inherited_opacity[r] = 1.0;
                    // Not `IDENTITY * local`, which can turn -0.0 into 0.0.
                    self.world[r] = self.local[r].affine();
                }
            }
        }
    }
}

impl World {
    /// An empty world.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `object` at the top level, drawn after everything added so far.
    pub fn add<K: Kind>(&mut self, object: K) -> Id<K> {
        self.insert(None, object)
    }

    /// Adds `object` as `parent`'s last child: it moves, turns, scales and
    /// fades with `parent`, and is drawn after `parent`'s other children.
    ///
    /// # Panics
    ///
    /// If `parent` has been removed.
    #[track_caller]
    pub fn add_to<K: Kind>(
        &mut self,
        parent: impl Into<NodeId>,
        object: K,
    ) -> Id<K> {
        let parent = parent.into();
        assert!(
            self.contains(parent),
            "adding a child to {parent:?}, which has been removed"
        );
        self.insert(Some(parent.index), object)
    }

    fn insert<K: Kind>(
        &mut self,
        parent: Option<u32>,
        object: K,
    ) -> Id<K> {
        let (index, generation, _) = self.tree.insert(parent);
        let draws = K::insert(&mut self.kinds, index, object);
        self.nodes.push(draws);
        Id::new(index, generation)
    }

    /// Removes `id` and everything under it. Returns whether it was there.
    pub fn remove(&mut self, id: impl Into<NodeId>) -> bool {
        let Some(row) = self.row(id.into()) else {
            return false;
        };
        let mut doomed = std::mem::take(&mut self.nodes.rows);
        self.tree.subtree(row, &mut doomed);
        // By slot, since removing a row moves another into it; backwards,
        // so children go before their parent.
        for row in &mut doomed {
            *row = self.tree.slot(*row);
        }
        for &slot in doomed.iter().rev() {
            self.remove_row(self.tree.row_of(slot));
        }
        self.nodes.rows = doomed;
        true
    }

    fn remove_row(&mut self, row: u32) {
        if let Some((node, draws)) =
            self.kinds.remove(self.nodes.draws[row as usize])
        {
            self.nodes.draws[self.tree.row_of(node) as usize] = draws;
        }
        self.tree.swap_remove(row);
        self.nodes.swap_remove(row);
    }

    /// Whether `id` is still in the world.
    pub fn contains(&self, id: impl Into<NodeId>) -> bool {
        self.row(id.into()).is_some()
    }

    /// How many objects the world holds, groups included.
    pub fn len(&self) -> usize {
        self.tree.len()
    }

    /// Whether the world holds no objects.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    fn row(&self, id: NodeId) -> Option<u32> {
        self.tree.row(id.index, id.generation)
    }

    /// `id`'s own data, if it is still in the world.
    #[inline]
    pub fn get<K: Kind>(&self, id: Id<K>) -> Option<&K> {
        let row = self.row(id.cast())?;
        K::get(&self.kinds, self.nodes.draws[row as usize])
    }

    /// `id`'s own data, mutably, if it is still in the world. Marks it
    /// changed.
    #[inline]
    pub fn get_mut<K: Kind>(&mut self, id: Id<K>) -> Option<&mut K> {
        let row = self.row(id.cast())?;
        K::get_mut(&mut self.kinds, self.nodes.draws[row as usize])
    }

    /// `id`'s transform relative to its parent.
    pub fn transform(
        &self,
        id: impl Into<NodeId>,
    ) -> Option<&Transform> {
        let row = self.row(id.into())?;
        Some(&self.nodes.local[row as usize])
    }

    /// `id`'s transform relative to its parent, mutably. Marks it changed.
    #[inline]
    pub fn transform_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut Transform> {
        let row = self.row(id.into())?;
        self.nodes.touch(row);
        Some(&mut self.nodes.local[row as usize])
    }

    /// `id`'s own opacity, 0 (invisible) to 1 (opaque); its children are
    /// multiplied by it.
    pub fn opacity(&self, id: impl Into<NodeId>) -> Option<f64> {
        let row = self.row(id.into())?;
        Some(self.nodes.opacity[row as usize])
    }

    /// `id`'s own opacity, mutably. Marks it changed.
    #[inline]
    pub fn opacity_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut f64> {
        let row = self.row(id.into())?;
        self.nodes.touch(row);
        Some(&mut self.nodes.opacity[row as usize])
    }

    /// Whether `id` is set to be drawn. It is drawn only if its ancestors
    /// are active too.
    pub fn is_active(&self, id: impl Into<NodeId>) -> Option<bool> {
        let row = self.row(id.into())?;
        Some(self.nodes.active[row as usize])
    }

    /// Takes `id` and everything under it out of the picture, or puts it
    /// back, without removing it: it keeps its ID, its data and its place
    /// among its siblings, and painting skips it. For objects that come
    /// and go over a timeline, where removing and adding again would
    /// allocate on every seek. Takes effect at the next [`update`](Self::update);
    /// transforms of inactive objects are kept current too.
    ///
    /// # Panics
    ///
    /// If `id` has been removed.
    #[track_caller]
    pub fn set_active(
        &mut self,
        id: impl Into<NodeId>,
        active: bool,
    ) {
        let id = id.into();
        let row = self.row(id).unwrap_or_else(|| {
            panic!("activating {id:?}, which has been removed")
        });
        let r = row as usize;
        if self.nodes.active[r] != active {
            self.nodes.active[r] = active;
            self.nodes.drawn_stale = true;
            // Shown or hidden, not moved.
            self.nodes.changes.set(row);
        }
    }

    /// `id`'s parent, if it has one.
    pub fn parent(&self, id: impl Into<NodeId>) -> Option<NodeId> {
        let row = self.row(id.into())?;
        let parent = self.tree.parent(row)?;
        Some(Id::new(parent, self.tree.generation(parent)))
    }

    /// Moves `id` under `parent` (or to the top level for `None`), drawn
    /// after its new siblings. Its own transform is kept, so it jumps to
    /// where that puts it under the new parent.
    ///
    /// # Panics
    ///
    /// If either has been removed, or `parent` is `id` or below it.
    #[track_caller]
    pub fn set_parent(
        &mut self,
        id: impl Into<NodeId>,
        parent: Option<NodeId>,
    ) {
        let id = id.into();
        let row = self.row(id).unwrap_or_else(|| {
            panic!("reparenting {id:?}, which has been removed")
        });
        if let Some(parent) = parent {
            let parent_row = self.row(parent).unwrap_or_else(|| {
                panic!("moving {id:?} under {parent:?}, which has been removed")
            });
            assert!(
                !self.tree.is_within(parent_row, id.index),
                "moving {id:?} under {parent:?} would make it its own ancestor"
            );
        }
        self.tree.set_parent(row, parent.map(|parent| parent.index));
        self.nodes.touch(row);
    }

    /// Draws `id` after its siblings.
    ///
    /// # Panics
    ///
    /// If `id` has been removed.
    #[track_caller]
    pub fn raise(&mut self, id: impl Into<NodeId>) {
        let id = id.into();
        let row = self.row(id).unwrap_or_else(|| {
            panic!("raising {id:?}, which has been removed")
        });
        self.tree.raise(row);
        // The order changed but no transform: changed, not moved.
        self.nodes.changes.set(row);
    }

    /// `id`'s transform on the canvas, after its ancestors': current as of
    /// the last [`update`](Self::update).
    pub fn world_transform(
        &self,
        id: impl Into<NodeId>,
    ) -> Option<Affine> {
        let row = self.row(id.into())?;
        Some(self.nodes.world[row as usize])
    }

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
    pub fn is_changed(&self) -> bool {
        self.nodes.changes.any() || self.kinds.any_changed()
    }

    /// Forgets which objects changed, once a painter or renderer has
    /// caught up with them.
    pub fn clear_changes(&mut self) {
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

impl<K: Kind> Index<Id<K>> for World {
    type Output = K;

    #[track_caller]
    fn index(&self, id: Id<K>) -> &K {
        self.get(id)
            .unwrap_or_else(|| panic!("{id:?} has been removed"))
    }
}

impl<K: Kind> IndexMut<Id<K>> for World {
    #[track_caller]
    fn index_mut(&mut self, id: Id<K>) -> &mut K {
        self.get_mut(id)
            .unwrap_or_else(|| panic!("{id:?} has been removed"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Circle, Group, Rectangle};
    use kurbo::Point;

    #[test]
    fn children_follow_their_parent() {
        let mut world = World::new();
        let row = world.add(Group);
        let bar = world.add_to(row, Rectangle::new(10.0, 10.0));
        *world.transform_mut(row).unwrap() =
            Transform::at((100.0, 0.0));
        *world.transform_mut(bar).unwrap() =
            Transform::at((0.0, 5.0));
        *world.opacity_mut(row).unwrap() = 0.5;
        world.update();
        let at = world.world_transform(bar).unwrap() * Point::ZERO;
        assert_eq!(at, Point::new(100.0, -5.0));
        let r = world.row(bar.into()).unwrap() as usize;
        assert_eq!(world.nodes.inherited_opacity[r], 0.5);
    }

    #[test]
    fn removing_a_parent_removes_its_subtree_and_keeps_the_rest() {
        let mut world = World::new();
        let a = world.add(Circle::new(1.0));
        let group = world.add(Group);
        let inner = world.add_to(group, Rectangle::new(1.0, 1.0));
        let deeper = world.add_to(inner, Circle::new(2.0));
        let b = world.add(Circle::new(3.0));
        assert!(world.remove(group));
        assert!(!world.contains(inner) && !world.contains(deeper));
        assert_eq!(world.len(), 2);
        assert_eq!(world[a].radius, 1.0);
        assert_eq!(world[b].radius, 3.0);
        assert_eq!(world.kinds.circles.len(), 2);
        assert_eq!(world.kinds.rectangles.len(), 0);
        assert!(!world.remove(group));
        // The freed slots are reused without reviving the old handles.
        let c = world.add(Circle::new(4.0));
        assert!(!world.contains(deeper));
        assert_eq!(world[c].radius, 4.0);
    }

    #[test]
    fn writes_are_recorded_until_cleared() {
        let mut world = World::new();
        let dot = world.add(Circle::new(1.0));
        world.update();
        world.clear_changes();
        assert!(!world.is_changed());
        world[dot].radius = 2.0;
        assert!(world.is_changed());
        world.clear_changes();
        world.transform_mut(dot).unwrap().scale = 2.0;
        assert!(world.is_changed());
        assert!(!world.is_current());
    }

    #[test]
    #[should_panic(expected = "its own ancestor")]
    fn a_cycle_is_refused() {
        let mut world = World::new();
        let a = world.add(Group);
        let b = world.add_to(a, Group);
        world.set_parent(a, Some(b.into()));
    }

    /// Writes, reparents and removals over many updates, each checked
    /// against recomputing every row from scratch.
    #[test]
    fn updating_written_subtrees_matches_a_full_recompute() {
        let mut world = World::new();
        let mut ids: Vec<NodeId> = Vec::new();
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut random = |bound: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % bound.max(1) as u64) as usize
        };
        for index in 0..400 {
            let parent = ids.get(random(ids.len() + 4)).copied();
            let id: NodeId = match parent {
                Some(parent) => world.add_to(parent, Group).into(),
                None => world.add(Group).into(),
            };
            *world.transform_mut(id).unwrap() =
                Transform::at((index as f64, 1.0));
            ids.push(id);
        }
        world.update();
        for _ in 0..200 {
            for _ in 0..random(6) {
                let id = ids[random(ids.len())];
                match random(8) {
                    0 => {
                        let target = ids[random(ids.len())];
                        let parent = (random(3) != 0
                            && world.contains(id)
                            && world.contains(target)
                            && world.parent(target) != Some(id)
                            && target != id)
                            .then_some(target);
                        if world.contains(id)
                            && parent.is_none_or(|p| {
                                let p = world.row(p).unwrap();
                                !world.tree.is_within(p, id.index)
                            })
                        {
                            world.set_parent(id, parent);
                        }
                    }
                    1 => {
                        world.remove(id);
                    }
                    2 => {
                        if let Some(opacity) = world.opacity_mut(id) {
                            *opacity *= 0.9;
                        }
                    }
                    _ => {
                        if let Some(transform) =
                            world.transform_mut(id)
                        {
                            transform.rotation += 0.1;
                            transform.scale *= 1.01;
                        }
                    }
                }
            }
            world.update();
            let mut full = world.clone();
            for row in 0..full.len() as u32 {
                full.nodes.moved.insert(row);
            }
            full.update();
            assert_eq!(world.nodes.world, full.nodes.world);
            assert_eq!(world.nodes.inherited, full.nodes.inherited);
            assert_eq!(
                world.nodes.inherited_opacity,
                full.nodes.inherited_opacity
            );
        }
        assert!(world.len() > 50, "the world kept objects");
    }

    #[test]
    fn a_kind_is_reached_only_through_its_own_ids() {
        let mut world = World::new();
        let dot = world.add(Circle::new(1.0));
        let as_rect: Id<Rectangle> = dot.cast();
        assert_eq!(world.get(as_rect), None);
    }
}
