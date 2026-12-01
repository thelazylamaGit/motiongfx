//! [`Sequences`]: a fragment's clips, by field.

use alloc::vec::Vec;
use core::mem;

use crate::action::ActionKey;
use crate::sequence::Sequence;

/// A [`TrackFragment`](super::TrackFragment)'s clips, by field.
///
/// A fragment for one change, the most common kind, holds one field
/// inline, with no allocation. Combining fragments appends to a list
/// without hashing; entries for the same field are merged once, when the
/// track compiles ([`Self::merged`]).
#[derive(Debug, Default)]
pub(crate) enum Sequences {
    #[default]
    Empty,
    One(ActionKey, Sequence),
    Many(Vec<(ActionKey, Sequence)>),
}

impl Sequences {
    /// Adds `sequence` for `key`, after any already there.
    pub fn push(&mut self, key: ActionKey, sequence: Sequence) {
        *self = match mem::take(self) {
            Self::Empty => Self::One(key, sequence),
            Self::One(first_key, first) => Self::Many(alloc::vec![
                (first_key, first),
                (key, sequence)
            ]),
            Self::Many(mut entries) => {
                entries.push((key, sequence));
                Self::Many(entries)
            }
        };
    }

    /// Every entry; a field may appear more than once until merged.
    pub fn iter(
        &self,
    ) -> impl Iterator<Item = (&ActionKey, &Sequence)> {
        let (one, many) = match self {
            Self::Empty => (None, &[][..]),
            Self::One(key, sequence) => {
                (Some((key, sequence)), &[][..])
            }
            Self::Many(entries) => (None, &entries[..]),
        };
        one.into_iter()
            .chain(many.iter().map(|(key, sequence)| (key, sequence)))
    }

    /// Every entry's sequence, to change.
    pub fn sequences_mut(
        &mut self,
    ) -> impl Iterator<Item = &mut Sequence> {
        let (one, many) = match self {
            Self::Empty => (None, &mut [][..]),
            Self::One(_, sequence) => (Some(sequence), &mut [][..]),
            Self::Many(entries) => (None, &mut entries[..]),
        };
        one.into_iter()
            .chain(many.iter_mut().map(|(_, sequence)| sequence))
    }

    /// Every entry, in the order added. Doesn't allocate.
    pub fn into_entries(
        self,
    ) -> impl Iterator<Item = (ActionKey, Sequence)> {
        let (one, many) = match self {
            Self::Empty => (None, Vec::new()),
            Self::One(key, sequence) => {
                (Some((key, sequence)), Vec::new())
            }
            Self::Many(entries) => (None, entries),
        };
        one.into_iter().chain(many)
    }

    /// One entry per field, sorted by key; each field's clips in the
    /// order they were added.
    pub fn merged(self) -> Vec<(ActionKey, Sequence)> {
        let mut entries = match self {
            Self::Empty => return Vec::new(),
            Self::One(key, sequence) => {
                return alloc::vec![(key, sequence)];
            }
            Self::Many(entries) => entries,
        };
        // Stable, so a field's clips keep the order they were added in.
        entries.sort_by_key(|&(key, _)| key);
        let mut merged: Vec<(ActionKey, Sequence)> =
            Vec::with_capacity(entries.len());
        for (key, sequence) in entries {
            match merged.last_mut() {
                Some((last, existing)) if *last == key => {
                    existing.extend(sequence);
                }
                _ => merged.push((key, sequence)),
            }
        }
        merged
    }
}
