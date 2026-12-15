use alloc::boxed::Box;
use field_path::lens::Lens;

use crate::ThreadSafe;
use crate::action::{
    ActionId, ActionTable, EaseStorage, InterpStorage, PreparedPath,
    SampleMode, Segment,
};
use crate::spring::SpringStorage;
use crate::subject::SubjectId;
use crate::world::SubjectSource;

/// Writes one baked clip's value into the world, at a [`SampleMode`]:
/// everything it needs (segment, curve, lens and subject) resolved when
/// the clip bakes, so sampling looks nothing up.
pub(crate) type Sampler<W> =
    Box<dyn Fn(&mut W, SampleMode) + Send + Sync>;

/// How far along its path an action is at each point of its clip: its
/// ease or spring, or neither for linear progress.
#[derive(Clone, Copy)]
pub(crate) struct Timing {
    ease: Option<EaseStorage>,
    spring: Option<SpringStorage>,
}

impl Timing {
    /// Action `id`'s timing.
    pub(crate) fn of(
        action_table: &ActionTable,
        id: ActionId,
    ) -> Self {
        Self {
            ease: action_table.ease(&id).copied(),
            spring: action_table
                .table()
                .get::<SpringStorage>(&id)
                .copied(),
        }
    }

    /// How far along its path the action is `progress` of the way
    /// through its clip. A spring can overshoot past 1 or dip below 0.
    #[inline]
    fn at(&self, progress: f32) -> f32 {
        if let Some(spring) = &self.spring {
            spring.position_at(progress)
        } else {
            match &self.ease {
                Some(ease) => ease.0(progress),
                None => progress,
            }
        }
    }
}

/// The path an action's values follow from its start to its end.
pub(crate) trait Interp<T> {
    /// The value `t` of the way along `segment`.
    fn at(&self, segment: &Segment<T>, t: f32) -> T;

    /// The value before the clip plays: the segment's baked start.
    #[inline]
    fn start(&self, segment: &Segment<T>) -> T
    where
        T: Clone,
    {
        segment.start.clone()
    }

    /// The value after the clip plays: the segment's baked end.
    #[inline]
    fn end(&self, segment: &Segment<T>) -> T
    where
        T: Clone,
    {
        segment.end.clone()
    }
}

impl<T> Interp<T> for InterpStorage<T> {
    #[inline]
    fn at(&self, segment: &Segment<T>, t: f32) -> T {
        self.0(&segment.start, &segment.end, t)
    }
}

/// Prepared from the segment it samples when the action baked. Its ends
/// are the path's own, read when sampled, so a path may resolve values
/// that are only known after baking.
impl<T> Interp<T> for PreparedPath<T> {
    #[inline]
    fn at(&self, _: &Segment<T>, t: f32) -> T {
        self(t)
    }

    fn start(&self, _: &Segment<T>) -> T {
        self(0.0)
    }

    fn end(&self, _: &Segment<T>) -> T {
        self(1.0)
    }
}

/// How an action moves along its segment: its path, shaped by its
/// timing.
pub(crate) struct Curve<P> {
    path: P,
    timing: Timing,
}

impl<P> Curve<P> {
    pub(crate) fn new(path: P, timing: Timing) -> Self {
        Self { path, timing }
    }

    /// The value `progress` of the way through the clip of `segment`.
    #[inline]
    pub(crate) fn value_at<T>(
        &self,
        segment: &Segment<T>,
        progress: f32,
    ) -> T
    where
        P: Interp<T>,
    {
        self.path.at(segment, self.timing.at(progress))
    }
}

/// The sampler that writes `segment` along `curve` into `subject`'s
/// field through `lens`.
pub(crate) fn sampler<W, I, S, T, P>(
    segment: Segment<T>,
    curve: Curve<P>,
    lens: Lens<S, T>,
    subject: I,
) -> Sampler<W>
where
    W: SubjectSource<I, S>,
    I: SubjectId,
    S: 'static,
    T: Clone + ThreadSafe,
    P: Interp<T> + ThreadSafe,
{
    Box::new(move |world: &mut W, mode: SampleMode| {
        // Start and end are copied out: the sampler runs every frame.
        let target = match mode {
            SampleMode::Start => curve.path.start(&segment),
            SampleMode::End => curve.path.end(&segment),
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
pub(crate) fn entrance_sampler<W, I, S, T, P>(
    segment: Segment<T>,
    curve: Curve<P>,
    lens: Lens<S, T>,
    subject: I,
) -> Sampler<W>
where
    W: SubjectSource<I, S>,
    I: SubjectId,
    S: 'static,
    T: Clone + ThreadSafe,
    P: Interp<T> + ThreadSafe,
{
    Box::new(move |world: &mut W, mode: SampleMode| {
        let target = match mode {
            SampleMode::Start | SampleMode::End => {
                curve.path.end(&segment)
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
        let curve = Curve::new(
            InterpStorage(<f32 as Interpolation<()>>::interp),
            Timing::of(&action_table, id),
        );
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
