use field_path::field::UntypedField;
use field_path::lens::Lens;
use typarena::type_table::TypeTable;

use crate::ThreadSafe;
use crate::action::{
    ActionId, ActionTable, InterpStorage, PrepareStorage, Segment,
    UntypedSubjectId,
};
use crate::pipeline::sample::{
    Curve, Interp, Sampler, Timing, entrance_sampler, sampler,
};
use crate::registry::LensRegistry;
use crate::subject::SubjectId;
use crate::track::{Base, Capture, Returns};
use crate::world::SubjectSource;

/// Working copies of the sources touched during one bake pass, and the
/// value each return goes back to.
#[derive(Default)]
pub struct BakeScratch {
    sources: TypeTable<UntypedSubjectId>,
    returns: ReturnValues,
}

/// What a track's returns go back to, kept while its clips bake.
#[derive(Default)]
struct ReturnValues {
    /// Each return's base, kept when its anchor bakes.
    bases: TypeTable<ActionId>,
    /// The end of each clip a return goes back to
    /// ([`Base::Target`]), kept when it bakes.
    ends: TypeTable<ActionId>,
}

impl BakeScratch {
    /// The working copy of `subject`'s source in `sources`, seeded from
    /// `seed` the first time it is asked for. Takes the table rather than
    /// `self` so the returns' bases stay usable while the copy is
    /// borrowed.
    fn source<S: Clone + ThreadSafe>(
        sources: &mut TypeTable<UntypedSubjectId>,
        subject: UntypedSubjectId,
        seed: impl FnOnce() -> Option<S>,
    ) -> Option<&mut S> {
        if !sources.contains::<S>(&subject) {
            sources.insert::<S>(subject, seed()?);
        }
        // TODO: collapse this contains + insert + get_mut once
        // typarena's `TypeTable` grows an entry API.
        Some(
            sources
                .get_mut::<S>(&subject)
                .expect("just inserted or already present"),
        )
    }
}

pub(crate) struct BakeClipCtx<'a, W> {
    pub world: &'a W,
    pub subject: UntypedSubjectId,
    pub field: UntypedField,
    pub action_id: ActionId,
    /// The fraction of its clip the action keeps if an interrupting
    /// clip cut it.
    pub cut: Option<f32>,
    /// The track's returns, or `None` if it has none.
    pub returns: Option<&'a Returns>,
    /// The entrances that hold their start from the beginning of the
    /// timeline, sorted: see `Timeline::holds`.
    pub holding: &'a [ActionId],
    pub scratch: &'a mut BakeScratch,
    pub action_table: &'a ActionTable,
    pub lens_registry: &'a LensRegistry,
}

/// Bakes one clip's [`Segment`] against the source's working copy, so
/// it composes on top of every earlier clip, and returns the sampler
/// that writes it. A cut clip leaves the value it reached at the cut,
/// where its interrupting clip starts.
///
/// `None` if the clip has nothing to write: its subject, lens, source or
/// target is missing, or its action has no interpolation, fixed or
/// prepared.
pub(crate) fn bake_clip<W, I, S, T>(
    ctx: BakeClipCtx<'_, W>,
) -> Option<Sampler<W>>
where
    W: SubjectSource<I, S>,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
{
    let &subject_id =
        ctx.action_table.get_id::<I>(&ctx.subject.uid())?;
    let lens = ctx.lens_registry.get::<S, T>(&ctx.field)?;
    let BakeScratch {
        sources,
        returns: kept,
    } = ctx.scratch;
    let source =
        BakeScratch::source::<S>(sources, ctx.subject, || {
            ctx.world.get_source(subject_id).cloned()
        })?;
    let start = lens.get_ref(source).clone();

    let end = match ctx.returns {
        None => target(ctx.action_table, ctx.action_id, &start),
        Some(returns) => target_with_returns(
            returns,
            ctx.action_table,
            kept,
            ctx.action_id,
            &*source,
            &start,
            |source: &S| lens.get_ref(source).clone(),
        ),
    };
    // No target: an entrance, from its start to where earlier clips left
    // the field. Unless it holds its start, the field shows that value
    // until it plays.
    let (segment, jumps) = match end {
        Some(end) => (Segment::new(start, end), false),
        None => (
            Segment::new(
                ctx.action_table
                    .get_from::<T>(&ctx.action_id)?
                    .clone(),
                start,
            ),
            ctx.holding.binary_search(&ctx.action_id).is_err(),
        ),
    };
    // A later return goes back to this clip's end: the sampler takes the
    // segment, so the scratch keeps its own copy of the end.
    if ctx
        .returns
        .is_some_and(|returns| returns.is_target(ctx.action_id))
    {
        kept.ends.insert(ctx.action_id, segment.end.clone());
    }

    let clip = Clip {
        segment,
        cut: ctx.cut,
        jumps,
        lens,
        subject: subject_id,
    };
    let table = ctx.action_table.table();
    // Interpolation functions are checked first, so actions with one
    // look up nothing new.
    if let Some(&interp) =
        table.get::<InterpStorage<T>>(&ctx.action_id)
    {
        let timing = Timing::of(ctx.action_table, ctx.action_id);
        return Some(clip.finish(source, Curve::new(interp, timing)));
    }
    if let Some(prepare) =
        table.get::<PrepareStorage<T>>(&ctx.action_id)
    {
        let path = prepare.0(&clip.segment.start, &clip.segment.end);
        let timing = Timing::of(ctx.action_table, ctx.action_id);
        return Some(clip.finish(source, Curve::new(path, timing)));
    }
    // An action without interpolation only ever shows its end.
    *lens.get_mut(source) = clip.segment.end;
    None
}

/// A baked clip, waiting for its curve.
struct Clip<S, T, I> {
    segment: Segment<T>,
    /// The fraction of its clip the action keeps if an interrupting
    /// clip cut it.
    cut: Option<f32>,
    /// Whether it is an entrance that jumps to its start when it plays.
    jumps: bool,
    lens: Lens<S, T>,
    subject: I,
}

impl<S, T, I> Clip<S, T, I>
where
    S: 'static,
    T: Clone + ThreadSafe,
    I: SubjectId,
{
    /// Leaves `source` where the clip ends, or where it was cut, and
    /// returns the sampler that writes it along `curve`.
    fn finish<W, P>(
        self,
        source: &mut S,
        curve: Curve<P>,
    ) -> Sampler<W>
    where
        W: SubjectSource<I, S>,
        P: Interp<T> + ThreadSafe,
    {
        *self.lens.get_mut(source) = match self.cut {
            Some(kept) => curve.value_at(&self.segment, kept),
            None => self.segment.end.clone(),
        };
        if self.jumps {
            entrance_sampler(
                self.segment,
                curve,
                self.lens,
                self.subject,
            )
        } else {
            sampler(self.segment, curve, self.lens, self.subject)
        }
    }
}

/// The end of action `id` from `start`: its closure's result, or its
/// fixed value. Closures are checked first, so scenes without fixed
/// targets look up nothing new.
#[inline]
fn target<T: Clone + ThreadSafe>(
    action_table: &ActionTable,
    id: ActionId,
    start: &T,
) -> Option<T> {
    if let Some(action) = action_table.get_action::<T>(&id) {
        Some(action(start))
    } else {
        action_table.get_fixed::<T>(&id).cloned()
    }
}

/// [`target`] in a track with returns. Before this clip changes
/// anything, keeps what the returns it anchors go back to. A return then
/// follows its [`Base`] to its end. Kept out of line so tracks without
/// returns bake exactly as before.
#[inline(never)]
fn target_with_returns<
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
>(
    returns: &Returns,
    action_table: &ActionTable,
    kept: &mut ReturnValues,
    id: ActionId,
    source: &S,
    start: &T,
    field_of: impl Fn(&S) -> T,
) -> Option<T> {
    // Kept now rather than when each return bakes: a later group can drop
    // a return that an even later one still needs the base of.
    for &(_, ret, capture) in returns.anchored_at(id) {
        match capture {
            Capture::Value => {
                kept.bases.insert(ret, start.clone());
            }
            Capture::Source => {
                kept.bases.insert(ret, source.clone());
            }
        }
    }
    let Some(mut base) = returns.base_of(id) else {
        return target(action_table, id, start);
    };
    // Follow earlier returns this one took over from, in a loop: a flash
    // can retrigger thousands of times.
    let mut ret = id;
    loop {
        match base {
            Base::Return(earlier) => match returns.base_of(earlier) {
                Some(next) => {
                    ret = earlier;
                    base = next;
                }
                None => break,
            },
            Base::Target(cut) => {
                if let Some(end) = kept.ends.get::<T>(&cut) {
                    return Some(end.clone());
                }
                break;
            }
            Base::Start => break,
        }
    }
    // What `ret`'s anchor captured; a return whose anchor never baked
    // goes back to where it starts.
    let captured = kept
        .bases
        .get::<T>(&ret)
        .cloned()
        .or_else(|| kept.bases.get::<S>(&ret).map(&field_of));
    Some(captured.unwrap_or_else(|| start.clone()))
}
