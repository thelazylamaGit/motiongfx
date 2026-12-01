//! Which sequences have a clip in a span of time, found without looking
//! at the rest: what lets a frame cost what is animating rather than
//! everything in the track.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::time::Duration;

use crate::action::ActionClip;
use crate::time::Range;

use super::Span;

/// Every clip of a track as an interval, sorted by start and laid out as
/// an implicit interval tree (the layout of Heng Li's cgranges): the
/// entry at index `i` is a tree node at the level given by the number of
/// trailing one bits of `i`, and each node also keeps the latest end in
/// its subtree, so a query skips every subtree that ended before it.
///
/// One entry per clip, no tuning, and a query costs `O(log n + k)` for
/// `k` clips found, however long the clips are.
#[derive(Debug, Clone, Default)]
pub(crate) struct ClipIndex {
    entries: Box<[Entry]>,
    /// Level of the root, whose index is `2^root_level - 1`.
    root_level: u32,
}

/// One clip. Times are whole nanoseconds, a third the size of a
/// `Duration` with its padding, and clamped at `u64::MAX` (584 years):
/// clamping keeps their order, so a query can find a clip it shouldn't,
/// which its caller's own checks then reject, but never miss one.
#[derive(Debug, Clone, Copy)]
struct Entry {
    start: u64,
    end: u64,
    /// The latest `end` in the subtree this entry roots.
    reach: u64,
    /// Index of the clip's sequence in the track.
    sequence: u32,
}

fn nanos(time: Duration) -> u64 {
    u64::try_from(time.as_nanos()).unwrap_or(u64::MAX)
}

impl ClipIndex {
    /// Indexes `clips`, grouped into the sequences `spans` describe, in
    /// `order` (the clips' indices sorted by start).
    pub fn new(
        clips: &[ActionClip],
        spans: &[Span],
        order: &[u32],
    ) -> Self {
        let mut sequence_of = Vec::with_capacity(clips.len());
        for (sequence, span) in spans.iter().enumerate() {
            sequence_of.extend(core::iter::repeat_n(
                sequence as u32,
                span.len,
            ));
        }
        let mut entries = order
            .iter()
            .map(|&clip| {
                let (clip, sequence) = (
                    &clips[clip as usize],
                    sequence_of[clip as usize],
                );
                let end = nanos(clip.end());
                Entry {
                    start: nanos(clip.start),
                    end,
                    reach: end,
                    sequence,
                }
            })
            .collect::<Box<[_]>>();
        let root_level = build_reach(&mut entries);
        Self {
            entries,
            root_level,
        }
    }

    /// Calls `found` with the sequence of every clip that shares a point
    /// with `range`, both ends included. A sequence with several such
    /// clips is found once per clip.
    pub fn touching(&self, range: Range, mut found: impl FnMut(u32)) {
        let entries = &*self.entries;
        let n = entries.len();
        if n == 0 {
            return;
        }
        let (from, to) = (nanos(range.start), nanos(range.end));

        // Depth-first from the root. Each frame is (level, index,
        // whether its left subtree is done); the stack holds at most one
        // frame per level plus the current one.
        let mut stack =
            [(0u32, 0usize, false); usize::BITS as usize + 1];
        stack[0] =
            (self.root_level, (1 << self.root_level) - 1, false);
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let (level, index, left_done) = stack[top];
            if level <= 3 {
                // A small subtree: scanning its entries in order is
                // cheaper than walking it.
                let first = index >> level << level;
                let last = (first + (1 << (level + 1)) - 1).min(n);
                for entry in entries.get(first..last).unwrap_or(&[]) {
                    if entry.start > to {
                        break;
                    }
                    if from <= entry.end {
                        found(entry.sequence);
                    }
                }
            } else if !left_done {
                stack[top] = (level, index, true);
                top += 1;
                // The left child can lie past the end and still have
                // entries below it: only skip it when its reach says
                // every clip under it ended before `from`.
                let left = index - (1 << (level - 1));
                if left >= n || entries[left].reach >= from {
                    stack[top] = (level - 1, left, false);
                    top += 1;
                }
            } else if index < n && entries[index].start <= to {
                if from <= entries[index].end {
                    found(entries[index].sequence);
                }
                // Starts only grow to the right, so the right subtree
                // is worth visiting only when this one starts in time.
                stack[top] =
                    (level - 1, index + (1 << (level - 1)), false);
                top += 1;
            }
        }
    }
}

/// Fills each entry's `reach` bottom-up and returns the root's level.
fn build_reach(entries: &mut [Entry]) -> u32 {
    let n = entries.len();
    if n == 0 {
        return 0;
    }
    // Leaves are the even indices, and reach their own end. `last` is the
    // reach of the subtree holding the last entry at the current level:
    // nodes whose right child lies past the end take it instead.
    let mut last_index = (n - 1) & !1;
    let mut last = entries[last_index].reach;
    let mut level = 1;
    while 1 << level <= n {
        let half = 1 << (level - 1);
        let mut index = (1 << level) - 1;
        while index < n {
            let left = entries[index - half].reach;
            let right =
                entries.get(index + half).map_or(last, |e| e.reach);
            entries[index].reach =
                entries[index].end.max(left).max(right);
            index += 1 << (level + 1);
        }
        last_index = if last_index >> level & 1 == 1 {
            last_index - half
        } else {
            last_index + half
        };
        if let Some(entry) = entries.get(last_index) {
            last = last.max(entry.reach);
        }
        level += 1;
    }
    level - 1
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use typarena::id::IdGenerator;

    use crate::action::ActionMarker;

    use super::*;

    struct Rng(u64);
    impl Rng {
        fn below(&mut self, bound: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % bound
        }
    }

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    /// Random clips in `sequences` sequences, with lengths from zero to
    /// most of the track, indexed as a track would index them.
    fn random(
        rng: &mut Rng,
        clips: usize,
        sequences: usize,
    ) -> (Vec<ActionClip>, Vec<u32>, ClipIndex) {
        let mut ids = IdGenerator::<ActionMarker>::new();
        let mut grouped = vec![Vec::new(); sequences];
        for _ in 0..clips {
            // Mostly short clips, some spanning much of the track.
            let longest = if rng.below(4) == 0 { 1_000 } else { 30 };
            let mut clip =
                ActionClip::new(ids.new_id(), ms(rng.below(longest)));
            clip.start = ms(rng.below(1_000));
            grouped[rng.below(sequences as u64) as usize].push(clip);
        }
        let spans = grouped
            .iter()
            .scan(0, |offset, clips| {
                let span = Span {
                    offset: *offset,
                    len: clips.len(),
                };
                *offset += clips.len();
                Some(span)
            })
            .collect::<Vec<_>>();
        let sequence_of = grouped
            .iter()
            .enumerate()
            .flat_map(|(sequence, clips)| {
                core::iter::repeat_n(sequence as u32, clips.len())
            })
            .collect::<Vec<_>>();
        let arena = grouped.into_iter().flatten().collect::<Vec<_>>();
        let mut order = (0..arena.len() as u32).collect::<Vec<_>>();
        order.sort_unstable_by_key(|&i| arena[i as usize].start);
        let index = ClipIndex::new(&arena, &spans, &order);
        (arena, sequence_of, index)
    }

    #[test]
    fn finds_exactly_the_clips_touching_a_range() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        // Sizes around powers of two exercise the entries past the end.
        for clips in
            [0, 1, 2, 3, 7, 8, 9, 15, 16, 17, 31, 33, 100, 257, 1_000]
        {
            let (arena, sequence_of, index) =
                random(&mut rng, clips, 13);
            for _ in 0..200 {
                let a = ms(rng.below(1_100));
                let b = if rng.below(3) == 0 {
                    a
                } else {
                    ms(rng.below(1_100))
                };
                let range = Range {
                    start: a.min(b),
                    end: a.max(b),
                };
                let mut expected = arena
                    .iter()
                    .zip(&sequence_of)
                    .filter(|(clip, _)| {
                        clip.start <= range.end
                            && range.start <= clip.end()
                    })
                    .map(|(_, &sequence)| sequence)
                    .collect::<Vec<_>>();
                let mut found = Vec::new();
                index
                    .touching(range, |sequence| found.push(sequence));
                expected.sort_unstable();
                found.sort_unstable();
                assert_eq!(
                    found, expected,
                    "{clips} clips, {range:?}"
                );
            }
        }
    }
}
