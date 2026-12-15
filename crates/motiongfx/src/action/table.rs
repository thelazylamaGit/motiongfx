use core::any::TypeId;
use core::marker::PhantomData;
use core::time::Duration;

use alloc::boxed::Box;
use alloc::vec::Vec;

use field_path::field::UntypedField;
use motiongfx_interp::ease::EaseFn;
use typarena::ColumnId;
use typarena::id::{GenId, IdGenerator};
use typarena::type_table::TypeTable;

use super::id_registry::{
    CleanupRegistry, IdRegistry, UId, cleanup_fn,
};
use super::{
    Action, ActionClip, ActionKey, ActionStorage, EaseStorage,
    FixedStart, FixedTarget, InterpFn, InterpStorage, PrepareStorage,
    PreparedPath, UntypedSubjectId,
};
use crate::ThreadSafe;
use crate::resources::Resources;
use crate::subject::SubjectId;
use crate::track::TrackFragment;

/// Phantom marker distinguishing [`ActionId`]'s [`GenId`] domain from
/// any other id domain.
pub struct ActionMarker;

/// The generational id backing [`ActionId`] and every column key in
/// an [`ActionTable`]'s [`TypeTable`].
pub type ActionId = GenId<ActionMarker>;

/// Heterogeneous storage for every action spawned via
/// [`Self::add`], keyed by [`ActionId`].
pub struct ActionTable {
    table: TypeTable<ActionId>,
    id_gen: IdGenerator<ActionMarker>,
    resources: Resources,
    key_col: ColumnId,
    ease_col: ColumnId,
    /// The actions added with [`add_from`](Self::add_from), which can
    /// hold their start before they play.
    entrances: Vec<ActionId>,
}

impl ActionTable {
    pub fn new() -> Self {
        let mut table = TypeTable::new();
        let key_col = table.ensure_column::<ActionKey>();
        let ease_col = table.ensure_column::<EaseStorage>();

        Self {
            table,
            id_gen: IdGenerator::new(),
            resources: Resources::default(),
            key_col,
            ease_col,
            entrances: Vec::new(),
        }
    }

    pub fn add<I, T>(
        &mut self,
        target: I,
        field: impl Into<UntypedField>,
        action: impl Action<T>,
    ) -> ActionBuilder<'_, T>
    where
        I: SubjectId,
        T: ThreadSafe,
    {
        let (id, key) = self.insert_key(target, field.into());
        self.table.insert(id, ActionStorage::new(action));
        self.builder(id, key)
    }

    /// Adds an action that changes `field` of `target` to `value`, stored
    /// as data rather than a closure.
    pub fn add_to<I, T>(
        &mut self,
        target: I,
        field: impl Into<UntypedField>,
        value: T,
    ) -> ActionBuilder<'_, T>
    where
        I: SubjectId,
        T: ThreadSafe,
    {
        let (id, key) = self.insert_key(target, field.into());
        self.table.insert(id, FixedTarget(value));
        self.builder(id, key)
    }

    /// Adds an entrance: an action that jumps `field` of `target` to
    /// `start` when it begins and animates to the value earlier actions
    /// left. If its clip is the field's first in time, the field holds
    /// `start` until the clip begins.
    pub fn add_from<I, T>(
        &mut self,
        target: I,
        field: impl Into<UntypedField>,
        start: T,
    ) -> ActionBuilder<'_, T>
    where
        I: SubjectId,
        T: ThreadSafe,
    {
        let (id, key) = self.insert_key(target, field.into());
        self.table.insert(id, FixedStart(start));
        self.entrances.push(id);
        self.builder(id, key)
    }

    /// Adds an action that returns `field` of `target` to the value it
    /// would have settled at. It has no target of its own: baking sets
    /// its end; see
    /// [`TrackFragment::with_back`](crate::track::TrackFragment::with_back).
    pub fn add_back<I, T>(
        &mut self,
        target: I,
        field: impl Into<UntypedField>,
    ) -> ActionBuilder<'_, T>
    where
        I: SubjectId,
        T: ThreadSafe,
    {
        let (id, key) = self.insert_key(target, field.into());
        self.builder(id, key)
    }

    /// A new action's ID and key, with the key stored.
    fn insert_key<I: SubjectId>(
        &mut self,
        target: I,
        field: UntypedField,
    ) -> (ActionId, ActionKey) {
        let uid = self
            .resources
            .get_or_insert_with(IdRegistry::new)
            .register_instance(target);
        self.resources
            .get_or_insert_with(CleanupRegistry::new)
            .insert(TypeId::of::<I>(), cleanup_fn::<I>);

        let key =
            ActionKey::new(UntypedSubjectId::new::<I>(uid), field);
        let id = self.id_gen.new_id();
        self.table.insert_by_column(id, key, self.key_col);
        (id, key)
    }

    fn builder<T>(
        &mut self,
        id: ActionId,
        key: ActionKey,
    ) -> ActionBuilder<'_, T> {
        ActionBuilder {
            table: &mut self.table,
            id,
            key,
            ease_col: self.ease_col,
            _phantom: PhantomData,
        }
    }

    pub fn remove(&mut self, id: ActionId) -> Option<ActionKey> {
        let key = *self
            .table
            .get_by_column::<ActionKey>(self.key_col, &id)?;

        let cleanup = self
            .resources
            .get::<CleanupRegistry>()
            .and_then(|fns| fns.get(&key.subject_id().type_id()))
            .copied();
        if let Some(cleanup) = cleanup {
            cleanup(&mut self.resources, key.subject_id().uid());
        }
        self.table.remove_row(&id);
        self.entrances.retain(|&entrance| entrance != id);
        self.id_gen.recycle(id);

        Some(key)
    }

    /// The fixed target of action `id`, if it was added with
    /// [`add_to`](Self::add_to).
    #[inline]
    pub(crate) fn get_fixed<T: ThreadSafe>(
        &self,
        id: &ActionId,
    ) -> Option<&T> {
        self.table.get::<FixedTarget<T>>(id).map(|fixed| &fixed.0)
    }

    /// The actions added with [`add_from`](Self::add_from), in the order
    /// they were added.
    pub(crate) fn entrances(&self) -> &[ActionId] {
        &self.entrances
    }

    /// The start of action `id`, if it was added with
    /// [`add_from`](Self::add_from).
    #[inline]
    pub(crate) fn get_from<T: ThreadSafe>(
        &self,
        id: &ActionId,
    ) -> Option<&T> {
        self.table.get::<FixedStart<T>>(id).map(|start| &start.0)
    }

    #[inline]
    pub fn get_action<T: ThreadSafe>(
        &self,
        id: &ActionId,
    ) -> Option<&impl Action<T>> {
        self.table.get::<ActionStorage<T>>(id).map(|a| &a.action)
    }

    #[inline]
    pub fn get_id<I: SubjectId>(&self, uid: &UId) -> Option<&I> {
        self.resources.get::<IdRegistry<I>>()?.get_id(uid)
    }

    /// The [`UId`] the table gave `id`, if any action animates it.
    pub fn get_uid<I: SubjectId>(&self, id: &I) -> Option<UId> {
        self.resources.get::<IdRegistry<I>>()?.get_uid(id).copied()
    }
}

impl ActionTable {
    /// Returns a immutable reference to the underlying storage.
    pub(crate) fn table(&self) -> &TypeTable<ActionId> {
        &self.table
    }

    /// Returns the [`ActionKey`] for `id`, using the cached column.
    pub(crate) fn key(&self, id: &ActionId) -> Option<&ActionKey> {
        self.table.get_by_column::<ActionKey>(self.key_col, id)
    }

    /// Returns the [`EaseStorage`] for `id`, if any, using the
    /// cached column.
    pub(crate) fn ease(&self, id: &ActionId) -> Option<&EaseStorage> {
        self.table.get_by_column::<EaseStorage>(self.ease_col, id)
    }
}

impl Default for ActionTable {
    fn default() -> Self {
        Self::new()
    }
}

pub struct ActionBuilder<'w, T> {
    table: &'w mut TypeTable<ActionId>,
    id: ActionId,
    key: ActionKey,
    ease_col: ColumnId,
    _phantom: PhantomData<T>,
}

/// A builder struct to insert an interpolation method for the action
/// before compiling into an [`InterpActionBuilder`].
impl<T> ActionBuilder<'_, T> {
    /// Get the [`ActionId`] of the containing action.
    pub fn id(&self) -> ActionId {
        self.id
    }
}

impl<'w, T> ActionBuilder<'w, T>
where
    T: 'static,
{
    /// Select a core analytical spring instead of ordinary eased interpolation.
    pub fn with_spring<M>(
        self,
        spring: impl Into<crate::spring::Spring>,
    ) -> crate::spring::SpringActionBuilder<'w, T>
    where
        T: crate::spring::SpringValue<M>,
    {
        crate::spring::SpringActionBuilder {
            inner: self.with_interp(T::interp),
            spring: spring.into(),
        }
    }
    /// Set the interpolation method of the action.
    pub fn with_interp(
        self,
        interp: InterpFn<T>,
    ) -> InterpActionBuilder<'w, T> {
        self.table.insert(self.id, InterpStorage(interp));
        InterpActionBuilder { inner: self }
    }

    /// Set the interpolation to a path prepared from the action's start
    /// and end when it bakes, for a path that depends on both and is
    /// costly to work out per sample, such as a zoom's arc. `prepare`
    /// runs once per bake; its path is then called with the eased or
    /// sprung progress, as [`with_interp`](Self::with_interp)'s function
    /// would be, and should pass through the start at 0 and the end at 1.
    /// Before and after the clip, the field takes the path's values at 0
    /// and 1, read when sampled, so a path may read values its caller
    /// only knows after baking.
    ///
    /// # Examples
    ///
    /// ```
    /// use motiongfx::prelude::*;
    ///
    /// #[derive(Clone, Default)]
    /// struct Point {
    ///     x: f32,
    /// }
    /// struct World(Point);
    /// impl SubjectSource<u32, Point> for World {
    ///     fn get_source(&self, _: u32) -> Option<&Point> {
    ///         Some(&self.0)
    ///     }
    ///     fn apply_source<R>(
    ///         &mut self,
    ///         _: u32,
    ///         f: impl FnOnce(&mut Point) -> R,
    ///     ) -> Option<R> {
    ///         Some(f(&mut self.0))
    ///     }
    /// }
    ///
    /// let mut registry = Registry::new();
    /// let mut b = registry.create_builder::<World>();
    /// // Geometric rather than linear: halfway from 1 to 100 is 10.
    /// let grow = b
    ///     .act_builder(0, path!(Point.x), |_| 100.0)
    ///     .with_prepared_interp(|&start: &f32, &end: &f32| {
    ///         let ratio = end / start;
    ///         move |t: f32| start * ratio.powf(t)
    ///     })
    ///     .play(s(1));
    /// let mut timeline = b.compile(grow.compile());
    ///
    /// let mut world = World(Point { x: 1.0 });
    /// timeline.bake_actions(&registry, &world);
    /// timeline.set_target_time(ms(500));
    /// timeline.queue_actions();
    /// timeline.sample_queued_actions(&mut world);
    /// assert!((world.0.x - 10.0).abs() < 1e-4);
    /// ```
    pub fn with_prepared_interp<P, F>(
        self,
        prepare: P,
    ) -> InterpActionBuilder<'w, T>
    where
        P: Fn(&T, &T) -> F + Send + Sync + 'static,
        F: Fn(f32) -> T + Send + Sync + 'static,
    {
        let prepare = move |start: &T, end: &T| -> PreparedPath<T> {
            Box::new(prepare(start, end))
        };
        self.table
            .insert(self.id, PrepareStorage(Box::new(prepare)));
        InterpActionBuilder { inner: self }
    }
}

/// An action builder that has interpolation added. This builder
/// exposes more customizations for the action and allows it to be
/// compiled into a [`TrackFragment`].
pub struct InterpActionBuilder<'w, T> {
    inner: ActionBuilder<'w, T>,
}

impl<T> InterpActionBuilder<'_, T> {
    /// Play along a spring curve already prepared with
    /// [`Spring::prepare`](crate::spring::Spring::prepare), taking the
    /// curve's settle duration. Preparing searches numerically for when the
    /// spring settles, so actions with the same settings can share one
    /// curve instead of each preparing their own.
    pub fn play_spring(
        self,
        curve: crate::spring::SpringCurve,
    ) -> TrackFragment {
        self.inner.table.insert(
            self.inner.id,
            crate::spring::SpringStorage(curve),
        );
        TrackFragment::single(
            self.inner.key,
            ActionClip::new(self.inner.id, curve.duration()),
        )
    }
    /// Set the easing method of the action.
    pub fn with_ease(self, ease: EaseFn) -> Self {
        self.inner.table.insert_by_column(
            self.inner.id,
            EaseStorage(ease),
            self.inner.ease_col,
        );
        self
    }

    /// Get the [`ActionId`] of the containing action.
    pub fn id(&self) -> ActionId {
        self.inner.id()
    }

    /// Confirms the configuration of the action and creates a
    /// [`TrackFragment`].
    pub fn play(self, duration: Duration) -> TrackFragment {
        TrackFragment::single(
            self.inner.key,
            ActionClip::new(self.id(), duration),
        )
    }
}

impl<'w, T> InterpActionBuilder<'w, T> {
    /// Drive this action's interpolation with a spring instead of an
    /// ease. Spring progress overshoots past 1 (and can dip below 0),
    /// so the interpolation must extrapolate or clamp sensibly there.
    /// [`ActionBuilder::with_spring`] restricts this to
    /// [`SpringValue`](crate::spring::SpringValue) types instead.
    pub fn with_spring(
        self,
        spring: impl Into<crate::spring::Spring>,
    ) -> crate::spring::SpringActionBuilder<'w, T> {
        crate::spring::SpringActionBuilder {
            inner: self,
            spring: spring.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field() -> UntypedField {
        UntypedField::placeholder_with_path("x")
    }

    #[test]
    fn add_then_remove_round_trip() {
        let mut world = ActionTable::new();
        let id = world.add(1u32, field(), |x: &f32| x + 1.0).id();

        assert!(world.get_action::<f32>(&id).is_some());

        let key = world.remove(id);
        assert!(key.is_some());
        assert!(world.get_action::<f32>(&id).is_none());
    }

    #[test]
    fn id_recycling_produces_distinct_ids() {
        let mut world = ActionTable::new();

        let id1 = world.add(1u32, field(), |x: &f32| *x).id();
        world.remove(id1);

        let id2 = world.add(2u32, field(), |x: &f32| *x).id();

        // The recycled slot is reused, but the bumped generation
        // must keep the stale id from resolving to the new row.
        assert_ne!(id1, id2);
        assert!(world.get_action::<f32>(&id1).is_none());
        assert!(world.get_action::<f32>(&id2).is_some());
    }

    #[test]
    fn remove_decrements_registry_ref_count() {
        let mut world = ActionTable::new();

        // Two actions against the same `SubjectId` share one
        // `IdRegistry` entry (multi-instance ref-counting).
        let builder1 = world.add(7u32, field(), |x: &f32| *x);
        let uid = builder1.key.subject_id().uid();
        let id1 = builder1.id();

        let id2 = world.add(7u32, field(), |x: &f32| *x).id();

        assert_eq!(world.get_id::<u32>(&uid), Some(&7u32));

        world.remove(id1);
        // One instance remains, so the registry entry survives.
        assert_eq!(world.get_id::<u32>(&uid), Some(&7u32));

        world.remove(id2);
        // Last instance gone: the `Cleanup` closure must have
        // dropped the (now-empty) `IdRegistry<u32>` entry.
        assert_eq!(world.get_id::<u32>(&uid), None);
    }
}
