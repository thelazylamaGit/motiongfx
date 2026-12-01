use field_path::field::UntypedField;
use typarena::type_table::TypeTable;

use crate::ThreadSafe;
use crate::action::{
    ActionId, ActionTable, Segment, UntypedSubjectId,
};
use crate::pipeline::sample::cut_value;
use crate::registry::LensRegistry;
use crate::subject::SubjectId;
use crate::track::{Base, Capture, Returns};
use crate::world::SubjectSource;

/// Working copies of the sources touched during one bake pass, and the
/// value each return goes back to.
#[derive(Default)]
pub struct BakeScratch {
    sources: TypeTable<UntypedSubjectId>,
    /// Each return's base, kept when its anchor bakes.
    bases: TypeTable<ActionId>,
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

pub struct BakeClipCtx<'a, W> {
    pub world: &'a W,
    pub subject: UntypedSubjectId,
    pub field: UntypedField,
    pub action_id: ActionId,
    /// The fraction of its clip the action keeps if an interrupting
    /// clip cut it.
    pub cut: Option<f32>,
    /// The track's returns, or `None` if it has none.
    pub(crate) returns: Option<&'a Returns>,
    pub scratch: &'a mut BakeScratch,
    pub action_table: &'a mut ActionTable,
    pub lens_registry: &'a LensRegistry,
}

/// Bakes one clip's [`Segment`] against the source's working copy, so
/// it composes on top of every earlier clip. A cut clip leaves the value
/// it reached at the cut, where its interrupting clip starts.
pub fn bake_clip<W, I, S, T>(ctx: BakeClipCtx<'_, W>)
where
    W: SubjectSource<I, S>,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
{
    let Some(&subject_id) =
        ctx.action_table.get_id::<I>(&ctx.subject.uid())
    else {
        return;
    };
    let Some(lens) = ctx.lens_registry.get::<S, T>(&ctx.field) else {
        return;
    };
    let BakeScratch { sources, bases } = ctx.scratch;
    let Some(source) =
        BakeScratch::source::<S>(sources, ctx.subject, || {
            ctx.world.get_source(subject_id).cloned()
        })
    else {
        return;
    };
    let start = lens.get_ref(source).clone();

    let end = match ctx.returns {
        None => target(ctx.action_table, ctx.action_id, &start),
        Some(returns) => target_with_returns(
            returns,
            ctx.action_table,
            bases,
            ctx.action_id,
            &*source,
            &start,
            |source: &S| lens.get_ref(source).clone(),
        ),
    };
    let Some(end) = end else {
        return;
    };
    let segment = Segment::new(start, end);
    let reached = match ctx.cut {
        Some(kept) => {
            cut_value(ctx.action_table, ctx.action_id, &segment, kept)
        }
        None => segment.end.clone(),
    };

    let seg_col = ctx.action_table.ensure_segment_column::<T>();
    ctx.action_table.set_segment_by_column(
        ctx.action_id,
        segment,
        seg_col,
    );

    *lens.get_mut(source) = reached;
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
    bases: &mut TypeTable<ActionId>,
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
                bases.insert(ret, start.clone());
            }
            Capture::Source => {
                bases.insert(ret, source.clone());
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
                if let Some(segment) =
                    action_table.table().get::<Segment<T>>(&cut)
                {
                    return Some(segment.end.clone());
                }
                break;
            }
            Base::Start => break,
        }
    }
    // What `ret`'s anchor captured; a return whose anchor never baked
    // goes back to where it starts.
    let captured = bases
        .get::<T>(&ret)
        .cloned()
        .or_else(|| bases.get::<S>(&ret).map(&field_of));
    Some(captured.unwrap_or_else(|| start.clone()))
}
