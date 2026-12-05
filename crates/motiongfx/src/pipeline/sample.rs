use alloc::boxed::Box;
use field_path::lens::Lens;

use crate::ThreadSafe;
use crate::action::{
    ActionId, ActionTable, EaseStorage, InterpStorage, SampleMode,
    Segment,
};
use crate::spring::SpringStorage;
use crate::subject::SubjectId;
use crate::world::SubjectSource;

/// Writes one baked clip's value into the world, at a [`SampleMode`]:
/// everything it needs (segment, curve, lens and subject) resolved when
/// the clip bakes, so sampling looks nothing up.
pub(crate) type Sampler<W> =
    Box<dyn Fn(&mut W, SampleMode) + Send + Sync>;

/// How an action moves along its segment: its interpolation, shaped by
/// its ease or spring.
pub(crate) struct Curve<T> {
    interp: InterpStorage<T>,
    ease: Option<EaseStorage>,
    spring: Option<SpringStorage>,
}

// By hand: deriving would require `T: Clone`, but only function pointers
// and a spring curve are copied.
impl<T> Clone for Curve<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Curve<T> {}

impl<T> Curve<T> {
    /// `id`'s curve, or `None` if it has no interpolation: sampling such
    /// an action writes nothing, so it only ever shows its end.
    pub(crate) fn of(
        action_table: &ActionTable,
        id: ActionId,
    ) -> Option<Self>
    where
        T: ThreadSafe,
    {
        let table = action_table.table();
        Some(Self {
            interp: *table.get::<InterpStorage<T>>(&id)?,
            ease: action_table.ease(&id).copied(),
            spring: table.get::<SpringStorage>(&id).copied(),
        })
    }

    /// The value `progress` of the way along `segment`.
    pub(crate) fn value_at(
        &self,
        segment: &Segment<T>,
        progress: f32,
    ) -> T {
        let t = if let Some(spring) = &self.spring {
            spring
                .0
                .sample(core::time::Duration::from_secs_f64(
                    f64::from(progress)
                        * spring.0.duration().as_secs_f64(),
                ))
                .position as f32
        } else {
            match &self.ease {
                Some(ease) => ease.0(progress),
                None => progress,
            }
        };

        self.interp.0(&segment.start, &segment.end, t)
    }
}

/// The sampler that writes `segment` along `curve` into `subject`'s
/// field through `lens`.
pub(crate) fn sampler<W, I, S, T>(
    segment: Segment<T>,
    curve: Curve<T>,
    lens: Lens<S, T>,
    subject: I,
) -> Sampler<W>
where
    W: SubjectSource<I, S>,
    I: SubjectId,
    S: 'static,
    T: Clone + ThreadSafe,
{
    Box::new(move |world: &mut W, mode: SampleMode| {
        // Start and end are copied out: the sampler runs every frame.
        let target = match mode {
            SampleMode::Start => segment.start.clone(),
            SampleMode::End => segment.end.clone(),
            SampleMode::Interp(t) => curve.value_at(&segment, t),
        };
        world.apply_source(subject, |source| {
            *lens.get_mut(source) = target;
        });
    })
}

/// [`sampler`] for an entrance that jumps to its start when it plays:
/// before then, the field shows the value earlier clips left, which is
/// the entrance's end.
pub(crate) fn entrance_sampler<W, I, S, T>(
    segment: Segment<T>,
    curve: Curve<T>,
    lens: Lens<S, T>,
    subject: I,
) -> Sampler<W>
where
    W: SubjectSource<I, S>,
    I: SubjectId,
    S: 'static,
    T: Clone + ThreadSafe,
{
    Box::new(move |world: &mut W, mode: SampleMode| {
        let target = match mode {
            SampleMode::Start | SampleMode::End => {
                segment.end.clone()
            }
            SampleMode::Interp(t) => curve.value_at(&segment, t),
        };
        world.apply_source(subject, |source| {
            *lens.get_mut(source) = target;
        });
    })
}

#[cfg(test)]
mod tests {
    use motiongfx_interp::interpolation::Interpolation;

    use super::*;
    use crate::registry::LensRegistry;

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

    /// The sampler of an `f32` action from 0 to 10, with `ease` if given.
    fn sampler_from_0_to_10(
        ease: Option<motiongfx_interp::ease::EaseFn>,
    ) -> Sampler<MockWorld> {
        let path = crate::path!(f32);
        let field = path.field.untyped();
        let mut lens_registry = LensRegistry::new();
        lens_registry.register(path);

        let mut action_table = ActionTable::new();
        let builder = action_table
            .add(0u32, field, |x: &f32| *x + 10.0)
            .with_interp(<f32 as Interpolation<()>>::interp);
        let id = match ease {
            Some(ease) => builder.with_ease(ease).id(),
            None => builder.id(),
        };
        let curve = Curve::of(&action_table, id)
            .expect("the action has an interpolation");
        let lens = lens_registry
            .get::<f32, f32>(&field)
            .expect("the field is registered");
        sampler(Segment::new(0.0, 10.0), curve, lens, 0u32)
    }

    /// The sampler writes the segment's start, end and interpolated
    /// values for the `SampleMode` the queue supplies.
    #[test]
    fn writes_start_end_and_interpolated_values() {
        let sample = sampler_from_0_to_10(None);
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
    fn applies_the_actions_ease() {
        let sample = sampler_from_0_to_10(Some(
            motiongfx_interp::ease::quad::ease_in,
        ));
        let mut world = MockWorld(0.0);
        sample(&mut world, SampleMode::Interp(0.5));

        // quad::ease_in(0.5) == 0.25, so the eased target is 2.5,
        // not the unmodified-t value of 5.0.
        assert!((world.0 - 2.5).abs() < f32::EPSILON);
    }
}
