//! Where each return goes: the value its field would have settled at
//! without the animation it returns from. See
//! [`TrackFragment::with_back`](super::TrackFragment::with_back).

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::action::{ActionId, ActionKey};

/// Where a return's base comes from, worked out when the track compiles
/// and followed when the return bakes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Base {
    /// What was captured when the anchor baked: nothing was taken over.
    Start,
    /// The end of the clip the anchor cut: where it was heading.
    Target(ActionId),
    /// The base of an earlier return the anchor's group took over from.
    Return(ActionId),
}

/// What an anchor keeps, when it bakes, for a return to go back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Capture {
    /// Its own start value: the anchor is on the return's field.
    Value,
    /// A copy of the whole source: the anchor is on an overlapping field
    /// (`position.x` for a return of `position`), so the return reads its
    /// own field from the copy.
    Source,
}

/// An interrupting clip taking over a field from an earlier clip: by
/// cutting it, or by dropping it before it started.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Takeover {
    /// The interrupting clip.
    pub by: ActionId,
    /// The clip taken over.
    pub from: ActionId,
    /// Whether `from` was cut (rather than dropped).
    pub cut: bool,
}

/// What a compiled track keeps about returns, read while baking. Empty,
/// and so free to query, when the track has none.
#[derive(Debug, Clone, Default)]
pub(crate) struct Returns {
    /// `(anchor, return, capture)`, sorted by anchor.
    anchored: Box<[(ActionId, ActionId, Capture)]>,
    /// Every return with its base, sorted by return.
    bases: Box<[(ActionId, Base)]>,
    /// Every clip some return's [`Base::Target`] names, sorted: those
    /// whose end baking keeps.
    targets: Box<[ActionId]>,
}

impl Returns {
    /// Whether the track has no returns, so baking can skip the lookups.
    pub fn is_empty(&self) -> bool {
        self.bases.is_empty()
    }

    /// What `anchor` keeps for each return it anchors.
    pub fn anchored_at(
        &self,
        anchor: ActionId,
    ) -> &[(ActionId, ActionId, Capture)] {
        let start =
            self.anchored.partition_point(|&(a, ..)| a < anchor);
        let len = self.anchored[start..]
            .partition_point(|&(a, ..)| a == anchor);
        &self.anchored[start..start + len]
    }

    /// Whether a return goes back to clip `id`'s end
    /// ([`Base::Target`]), so baking must keep it.
    pub fn is_target(&self, id: ActionId) -> bool {
        self.targets.binary_search(&id).is_ok()
    }

    /// Where return `id` goes back to, or `None` if `id` isn't a return.
    pub fn base_of(&self, id: ActionId) -> Option<Base> {
        self.bases
            .binary_search_by_key(&id, |&(ret, _)| ret)
            .ok()
            .map(|found| self.bases[found].1)
    }
}

/// Works out each return's [`Base`] from what its anchor's group took
/// over on the return's field:
///
/// 1. an earlier group that returns there too: that return's base;
/// 2. otherwise a cut clip: its end;
/// 3. otherwise nothing: what the anchor captured.
///
/// Takeovers count only when the anchor is on the return's own field:
/// core doesn't interrupt across overlapping fields.
///
/// `returns` pairs each return with its anchor, `keys` gives every clip's
/// field and `groups` every interrupting clip's group, both sorted by
/// clip. A clip that doesn't interrupt is a group of its own.
pub(crate) fn resolve(
    returns: &[(ActionId, Option<ActionId>)],
    keys: &[(ActionId, ActionKey)],
    groups: &[(ActionId, ActionId)],
    takeovers: &[Takeover],
) -> Returns {
    let key_of = |id: ActionId| {
        keys.binary_search_by_key(&id, |&(clip, _)| clip)
            .ok()
            .map(|found| keys[found].1)
    };
    let group_of = |id: ActionId| {
        groups
            .binary_search_by_key(&id, |&(clip, _)| clip)
            .map_or(id, |found| groups[found].1)
    };

    // Indexes sorted by (group, field), so each lookup below is a binary
    // search rather than a scan: a scene can retrigger thousands of times.
    let mut returns_by_group = returns
        .iter()
        .filter_map(|&(ret, _)| {
            Some(((group_of(ret), key_of(ret)?), ret))
        })
        .collect::<Vec<_>>();
    returns_by_group.sort_unstable();
    let mut takeovers_by_group = takeovers
        .iter()
        .filter_map(|takeover| {
            Some((
                (group_of(takeover.by), key_of(takeover.from)?),
                *takeover,
            ))
        })
        .collect::<Vec<_>>();
    takeovers_by_group.sort_unstable_by_key(|&(group, takeover)| {
        (group, takeover.by, takeover.from)
    });

    let return_in = |group: (ActionId, ActionKey)| {
        let found = returns_by_group
            .partition_point(|&(other, _)| other < group);
        returns_by_group
            .get(found)
            .filter(|&&(other, _)| other == group)
            .map(|&(_, ret)| ret)
    };

    let mut anchored = Vec::with_capacity(returns.len());
    let mut bases = Vec::with_capacity(returns.len());
    for &(ret, anchor) in returns {
        let (Some(anchor), Some(key)) = (anchor, key_of(ret)) else {
            // Nothing to return from: the return keeps its own start.
            bases.push((ret, Base::Start));
            continue;
        };
        if key_of(anchor) != Some(key) {
            anchored.push((anchor, ret, Capture::Source));
            bases.push((ret, Base::Start));
            continue;
        }
        let group = (group_of(anchor), key);
        let start = takeovers_by_group
            .partition_point(|&(other, _)| other < group);
        let took_over = takeovers_by_group[start..]
            .iter()
            .take_while(|&&(other, _)| other == group)
            .map(|&(_, takeover)| takeover);

        let mut base = Base::Start;
        for takeover in took_over {
            if let Some(earlier) =
                return_in((group_of(takeover.from), key))
            {
                base = Base::Return(earlier);
                break;
            }
            if takeover.cut {
                base = Base::Target(takeover.from);
            }
        }
        anchored.push((anchor, ret, Capture::Value));
        bases.push((ret, base));
    }
    anchored.sort_unstable_by_key(|&(anchor, ret, _)| (anchor, ret));
    bases.sort_unstable_by_key(|&(ret, _)| ret);
    let mut targets = bases
        .iter()
        .filter_map(|&(_, base)| match base {
            Base::Target(cut) => Some(cut),
            Base::Start | Base::Return(_) => None,
        })
        .collect::<Vec<_>>();
    targets.sort_unstable();
    targets.dedup();

    Returns {
        anchored: anchored.into_boxed_slice(),
        bases: bases.into_boxed_slice(),
        targets: targets.into_boxed_slice(),
    }
}
