use alloc::boxed::Box;

use crate::ThreadSafe;
use crate::action::{
    ActionId, ActionKey, ActionTable, EaseStorage, InterpStorage,
    SampleMode, Segment,
};
use crate::registry::LensRegistry;
use crate::spring::SpringStorage;
use crate::subject::SubjectId;
use crate::world::SubjectSource;

/// Writes one action's value into the world, at a [`SampleMode`]:
/// everything it needs (segment, interpolation, ease, spring, lens and
/// subject) resolved once, by [`plan`], so sampling looks nothing up.
pub(crate) type Sampler<W> =
    Box<dyn Fn(&mut W, SampleMode) + Send + Sync>;

/// What [`plan`] resolves an action from, once it is baked.
pub(crate) struct PlanCtx<'a> {
    /// The baked action to sample.
    pub action_id: ActionId,
    /// The action's key, which named the pipeline.
    pub key: ActionKey,
    /// Gives up the action's baked segment to the sampler.
    pub action_table: &'a mut ActionTable,
    /// Where the action's field finds its lens.
    pub lens_registry: &'a LensRegistry,
}

/// Resolves the [`Sampler`] for a baked action, moving its baked segment
/// out of the table into the sampler, or `None` if it has nothing to
/// write: no baked segment or interpolation, or a field or subject
/// without a registered lens or id.
pub(crate) fn plan<W, I, S, T>(ctx: PlanCtx<'_>) -> Option<Sampler<W>>
where
    W: SubjectSource<I, S>,
    I: SubjectId,
    S: 'static,
    T: Clone + ThreadSafe,
{
    let PlanCtx {
        action_id: id,
        key,
        action_table,
        lens_registry,
    } = ctx;
    let table = action_table.table();
    let interp = *table.get::<InterpStorage<T>>(&id)?;
    let spring = table.get::<SpringStorage>(&id).copied();
    let ease = action_table.ease(&id).copied();
    let lens = lens_registry.get::<S, T>(key.field())?;
    let &subject =
        action_table.get_id::<I>(&key.subject_id().uid())?;
    // Last, so an action that can't be sampled keeps its segment.
    let segment = action_table.take_segment::<T>(id)?;

    Some(Box::new(move |world: &mut W, mode: SampleMode| {
        // Start and end are copied out: the sampler runs every frame.
        let target = match mode {
            SampleMode::Start => segment.start.clone(),
            SampleMode::End => segment.end.clone(),
            SampleMode::Interp(t) => value_at(
                &segment,
                &interp,
                ease.as_ref(),
                spring.as_ref(),
                t,
            ),
        };
        world.apply_source(subject, |source| {
            *lens.get_mut(source) = target;
        });
    }))
}

pub(crate) fn value_at<T>(
    segment: &Segment<T>,
    interp: &InterpStorage<T>,
    ease: Option<&EaseStorage>,
    spring: Option<&SpringStorage>,
    progress: f32,
) -> T {
    let t = if let Some(spring) = spring {
        spring
            .0
            .sample(core::time::Duration::from_secs_f64(
                progress as f64 * spring.0.duration().as_secs_f64(),
            ))
            .position as f32
    } else {
        match ease {
            Some(ease) => ease.0(progress),
            None => progress,
        }
    };

    interp.0(&segment.start, &segment.end, t)
}

/// The value an interrupted action had reached when it was cut, `kept`
/// of the way through its original clip.
pub(crate) fn cut_value<T: Clone + ThreadSafe>(
    action_table: &ActionTable,
    id: ActionId,
    segment: &Segment<T>,
    kept: f32,
) -> T {
    let table = action_table.table();
    match table.get::<InterpStorage<T>>(&id) {
        Some(interp) => value_at(
            segment,
            interp,
            action_table.ease(&id),
            table.get::<SpringStorage>(&id),
            kept,
        ),
        // Sampling writes nothing for an action without interpolation,
        // so it only ever shows its end.
        None => segment.end.clone(),
    }
}

#[cfg(test)]
mod tests {
    use motiongfx_interp::interpolation::Interpolation;

    use super::*;

    struct MockWorld(f32);

    impl SubjectSource<u32, f32> for MockWorld {
        fn get_source(&self, _id: u32) -> Option<&f32> {
            Some(&self.0)
        }

        fn apply_source<R>(
            &mut self,
            _id: u32,
            f: impl FnOnce(&mut f32) -> R,
        ) -> Option<R> {
            Some(f(&mut self.0))
        }
    }

    fn sampler(
        action_table: &mut ActionTable,
        lens_registry: &LensRegistry,
        action_id: ActionId,
    ) -> Sampler<MockWorld> {
        let key =
            *action_table.key(&action_id).expect("the action exists");
        plan::<MockWorld, u32, f32, f32>(PlanCtx {
            action_id,
            key,
            action_table,
            lens_registry,
        })
        .expect("the action is baked and its field registered")
    }

    /// The sampler writes the segment's start, end and interpolated
    /// values for the `SampleMode` the queue supplies.
    #[test]
    fn sample_join_reads_all_required_columns() {
        let path = crate::path!(f32);
        let field = path.field.untyped();

        let mut lens_registry = LensRegistry::new();
        lens_registry.register(path);

        let mut action_table = ActionTable::new();
        let id = action_table
            .add(0u32, field, |x: &f32| *x + 10.0)
            .with_interp(<f32 as Interpolation<()>>::interp)
            .id();
        let seg_col = action_table.ensure_segment_column::<f32>();
        action_table.set_segment_by_column(
            id,
            Segment::new(0.0f32, 10.0f32),
            seg_col,
        );

        let sample = sampler(&mut action_table, &lens_registry, id);
        let mut world = MockWorld(0.0);

        sample(&mut world, SampleMode::Start);
        assert_eq!(world.0, 0.0);
        sample(&mut world, SampleMode::End);
        assert_eq!(world.0, 10.0);
        sample(&mut world, SampleMode::Interp(0.5));
        assert!((world.0 - 5.0).abs() < f32::EPSILON);
    }

    /// An action's ease reshapes `t` before interpolating.
    #[test]
    fn sample_join_applies_custom_ease() {
        let path = crate::path!(f32);
        let field = path.field.untyped();

        let mut lens_registry = LensRegistry::new();
        lens_registry.register(path);

        let mut action_table = ActionTable::new();
        let id = action_table
            .add(0u32, field, |x: &f32| *x + 10.0)
            .with_interp(<f32 as Interpolation<()>>::interp)
            .with_ease(motiongfx_interp::ease::quad::ease_in)
            .id();
        let seg_col = action_table.ensure_segment_column::<f32>();
        action_table.set_segment_by_column(
            id,
            Segment::new(0.0f32, 10.0f32),
            seg_col,
        );
        let sample = sampler(&mut action_table, &lens_registry, id);
        let mut world = MockWorld(0.0);
        sample(&mut world, SampleMode::Interp(0.5));

        // quad::ease_in(0.5) == 0.25, so the eased target is 2.5,
        // not the unmodified-t value of 5.0.
        assert!((world.0 - 2.5).abs() < f32::EPSILON);
    }
}
