//! Sorting algorithms shared by the sorting examples. They sort through a
//! [`Sorter`], comparing, swapping and reading values and moving them to
//! and from a scratch buffer, and know nothing about animation: each
//! example's `Sorter` animates what they do.
//!
//! To add an algorithm, write a function with the same signature as
//! [`bubble_sort`], give it an [`Algorithm`] constant and list it in the
//! examples.

use Loc::{Buffer, Main};

/// A place that holds one value: a slot of the main row, or of the scratch
/// buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loc {
    Main(usize),
    Buffer(usize),
}

/// The values being sorted, as an algorithm sees them. The scratch buffer
/// is as long as the main row and empty between sorts.
pub trait Sorter {
    /// Number of slots in the main row, and in the buffer.
    fn len(&self) -> usize;
    /// Whether the value in main slot `i` is smaller than the one in `j`.
    fn less(&mut self, i: usize, j: usize) -> bool;
    /// The value at `at`, to use as a key: its digits, or which counter it
    /// adds to.
    fn read(&mut self, at: Loc) -> usize;
    /// Swaps the values in main slots `i` and `j`.
    fn swap(&mut self, i: usize, j: usize);
    /// Moves the value at `from` to the empty place `to`.
    fn move_value(&mut self, from: Loc, to: Loc);
}

/// A sorting algorithm and the name shown while it runs.
#[derive(Clone, Copy)]
pub struct Algorithm {
    pub name: &'static str,
    pub sort: fn(&mut dyn Sorter),
}

pub const BUBBLE: Algorithm = Algorithm {
    name: "Bubble sort",
    sort: bubble_sort,
};
pub const SELECTION: Algorithm = Algorithm {
    name: "Selection sort",
    sort: selection_sort,
};
pub const INSERTION: Algorithm = Algorithm {
    name: "Insertion sort",
    sort: insertion_sort,
};
pub const COMB: Algorithm = Algorithm {
    name: "Comb sort",
    sort: comb_sort,
};
pub const QUICK: Algorithm = Algorithm {
    name: "Quick sort",
    sort: quick_sort,
};
pub const BITONIC: Algorithm = Algorithm {
    name: "Bitonic sort",
    sort: bitonic_sort,
};
pub const RADIX_MSD: Algorithm = Algorithm {
    name: "Radix sort (MSD)",
    sort: radix_msd_sort,
};
pub const MERGE: Algorithm = Algorithm {
    name: "Merge sort",
    sort: merge_sort,
};
pub const COUNTING: Algorithm = Algorithm {
    name: "Counting sort",
    sort: counting_sort,
};
pub const RADIX_LSD: Algorithm = Algorithm {
    name: "Radix sort (LSD, base 4)",
    sort: radix_lsd_sort,
};

/// Sweeps adjacent pairs, swapping those out of order; each sweep carries
/// the largest remaining value to the end. Stops after a sweep with no
/// swaps.
pub fn bubble_sort(a: &mut dyn Sorter) {
    for end in (1..a.len()).rev() {
        let mut swapped = false;
        for i in 0..end {
            if a.less(i + 1, i) {
                a.swap(i, i + 1);
                swapped = true;
            }
        }
        if !swapped {
            break;
        }
    }
}

/// Scans for the smallest remaining value and swaps it into the next slot.
pub fn selection_sort(a: &mut dyn Sorter) {
    for i in 0..a.len() {
        let mut smallest = i;
        for j in i + 1..a.len() {
            if a.less(j, smallest) {
                smallest = j;
            }
        }
        a.swap(i, smallest);
    }
}

/// Takes each value in turn and swaps it left past the larger values
/// before it.
pub fn insertion_sort(a: &mut dyn Sorter) {
    for i in 1..a.len() {
        let mut j = i;
        while j > 0 && a.less(j, j - 1) {
            a.swap(j, j - 1);
            j -= 1;
        }
    }
}

/// Bubble sort with a shrinking gap: compares values `gap` slots apart and
/// swaps those out of order, so small values near the end jump forward
/// instead of creeping one slot per sweep. The gap starts at the length and
/// shrinks by about 1.3 each sweep; at 1 it is a bubble sort, and it stops
/// after a sweep with no swaps.
pub fn comb_sort(a: &mut dyn Sorter) {
    let mut gap = a.len();
    let mut swapped = true;
    while gap > 1 || swapped {
        // Dividing by 1.3 works well in practice; integer maths avoids
        // rounding a float back to a slot count.
        gap = (gap * 10 / 13).max(1);
        swapped = false;
        // Saturating, so an empty array has no pairs instead of
        // underflowing.
        for i in 0..a.len().saturating_sub(gap) {
            if a.less(i + gap, i) {
                a.swap(i, i + gap);
                swapped = true;
            }
        }
    }
}

/// Picks the last value of a range as the pivot, moves everything no
/// larger than it to its left, puts it between the two groups, and sorts
/// each group the same way.
pub fn quick_sort(a: &mut dyn Sorter) {
    let len = a.len();
    quick_sort_range(a, 0, len);
}

/// Sorts main slots `lo..hi` and leaves the rest alone.
fn quick_sort_range(a: &mut dyn Sorter, lo: usize, hi: usize) {
    if hi - lo <= 1 {
        return;
    }
    let pivot = partition(a, lo, hi);
    quick_sort_range(a, lo, pivot);
    quick_sort_range(a, pivot + 1, hi);
}

/// Splits main slots `lo..hi` around the last one's value and returns the
/// pivot's final slot.
fn partition(a: &mut dyn Sorter, lo: usize, hi: usize) -> usize {
    let pivot = hi - 1;
    // The next slot for a value no larger than the pivot.
    let mut store = lo;
    for j in lo..pivot {
        if !a.less(pivot, j) {
            a.swap(store, j);
            store += 1;
        }
    }
    a.swap(store, pivot);
    store
}

/// Sorts the two halves in opposite directions, then merges them. A merge
/// compares pairs a fixed distance apart, so every comparison is chosen in
/// advance and never depends on the values. That is why it runs well on
/// parallel hardware. Splitting at the largest power of two below the
/// length lets it sort any length, not just powers of two.
pub fn bitonic_sort(a: &mut dyn Sorter) {
    let len = a.len();
    bitonic_sort_range(a, 0, len, true);
}

/// Sorts main slots `lo..hi` ascending or descending and leaves the rest
/// alone.
fn bitonic_sort_range(
    a: &mut dyn Sorter,
    lo: usize,
    hi: usize,
    ascending: bool,
) {
    if hi - lo <= 1 {
        return;
    }
    let mid = lo + (hi - lo) / 2;
    // Opposite directions make the whole range rise then fall (or fall
    // then rise), which is the shape a bitonic merge sorts.
    bitonic_sort_range(a, lo, mid, !ascending);
    bitonic_sort_range(a, mid, hi, ascending);
    bitonic_merge(a, lo, hi, ascending);
}

/// Sorts main slots `lo..hi`, which rise then fall (or the reverse), in
/// the given direction.
fn bitonic_merge(
    a: &mut dyn Sorter,
    lo: usize,
    hi: usize,
    ascending: bool,
) {
    let len = hi - lo;
    if len <= 1 {
        return;
    }
    // The largest power of two below `len`: half of it when `len` is
    // itself a power of two.
    let gap = 1 << (len - 1).ilog2();
    for i in lo..hi - gap {
        let j = i + gap;
        let out_of_order = if ascending {
            a.less(j, i)
        } else {
            a.less(i, j)
        };
        if out_of_order {
            a.swap(i, j);
        }
    }
    bitonic_merge(a, lo, lo + gap, ascending);
    bitonic_merge(a, lo + gap, hi, ascending);
}

/// Reads every value to find the largest. `None` if there are none.
fn max_value(a: &mut dyn Sorter) -> Option<usize> {
    let len = a.len();
    (0..len).map(|slot| a.read(Main(slot))).max()
}

/// Sorts by binary digit, starting from the highest bit any value uses:
/// values with that bit clear go left, values with it set go right, and
/// each side is then sorted by the next bit down. It never compares two
/// values, only reads their bits.
pub fn radix_msd_sort(a: &mut dyn Sorter) {
    // Bits above the largest value's highest set bit are clear everywhere.
    let Some(top_bit) = max_value(a).and_then(usize::checked_ilog2)
    else {
        return; // Empty, or all zeros: already sorted.
    };
    let len = a.len();
    radix_msd_range(a, 0, len, top_bit);
}

/// Sorts main slots `lo..hi` by `bit` and the bits below it, and leaves the
/// rest alone.
fn radix_msd_range(
    a: &mut dyn Sorter,
    lo: usize,
    hi: usize,
    bit: u32,
) {
    if hi - lo <= 1 {
        return;
    }
    let mask = 1 << bit;
    // `lo..zeros` holds values with the bit clear and `ones..hi` values
    // with it set. Each read shrinks the unread middle by one slot.
    let mut zeros = lo;
    let mut ones = hi;
    while zeros < ones {
        if a.read(Main(zeros)) & mask == 0 {
            zeros += 1;
        } else {
            ones -= 1;
            // The unread value from `ones` now waits at `zeros`, to be
            // read next.
            a.swap(zeros, ones);
        }
    }
    if bit > 0 {
        radix_msd_range(a, lo, zeros, bit - 1);
        radix_msd_range(a, zeros, hi, bit - 1);
    }
}

/// Sorts each half, then merges the two sorted halves: it repeatedly moves
/// the smaller of their first values into the buffer, then moves the
/// merged run back. Equal values keep their order, so the sort is stable.
pub fn merge_sort(a: &mut dyn Sorter) {
    let len = a.len();
    merge_sort_range(a, 0, len);
}

/// Sorts main slots `lo..hi` and leaves the rest alone.
fn merge_sort_range(a: &mut dyn Sorter, lo: usize, hi: usize) {
    if hi - lo <= 1 {
        return;
    }
    let mid = lo + (hi - lo) / 2;
    merge_sort_range(a, lo, mid);
    merge_sort_range(a, mid, hi);
    // The first value not yet merged from each half.
    let mut left = lo;
    let mut right = mid;
    for slot in lo..hi {
        // Taking the left value on a tie keeps the sort stable.
        let take_left =
            right == hi || (left < mid && !a.less(right, left));
        let from = if take_left { &mut left } else { &mut right };
        a.move_value(Main(*from), Buffer(slot));
        *from += 1;
    }
    for slot in lo..hi {
        a.move_value(Buffer(slot), Main(slot));
    }
}

/// Counts how many times each value appears, which gives each value's
/// first slot in the sorted order, then moves every value, in order, into
/// the next free slot for it. It never compares two values; it needs one
/// counter per value up to the largest.
pub fn counting_sort(a: &mut dyn Sorter) {
    sort_by_key_counts(a, |value| value);
}

/// Counting sort on one base-4 digit at a time, from the lowest. Each pass
/// fills four buckets, one per digit, side by side in the row.
/// Because each pass is stable, values with the same digit stay in the
/// order the lower digits set, so after the highest digit's pass the row
/// is sorted.
pub fn radix_lsd_sort(a: &mut dyn Sorter) {
    const RADIX: usize = 4;
    // The place value of the digit this pass sorts by: 1, 4, 16, ...
    let mut place = 1;
    loop {
        // Each pass reads every value anyway, so it also finds the largest
        // instead of a separate sweep before the first pass.
        let max =
            sort_by_key_counts(a, |value| value / place % RADIX);
        match place.checked_mul(RADIX) {
            Some(next) if next <= max => place = next,
            // `max` has no digit above this one.
            _ => break,
        }
    }
}

/// Rearranges the main row so keys ascend, keeping values with equal keys
/// in their current order, and returns the largest value (0 if there are
/// none).
///
/// Counts each key while moving every value into the buffer, which gives
/// each key's first slot. Then it moves every value back, in order, into
/// its key's next free slot.
fn sort_by_key_counts(
    a: &mut dyn Sorter,
    key: impl Fn(usize) -> usize,
) -> usize {
    // One counter per key up to the largest seen so far, so the counting
    // sweep needs no earlier sweep to find the largest key.
    let mut next_slot = Vec::new();
    let mut max = 0;
    for slot in 0..a.len() {
        let value = a.read(Main(slot));
        max = max.max(value);
        let value_key = key(value);
        if value_key >= next_slot.len() {
            next_slot.resize(value_key + 1, 0);
        }
        next_slot[value_key] += 1;
        a.move_value(Main(slot), Buffer(slot));
    }
    // Each key's first slot comes after every smaller key's values.
    let mut start = 0;
    for count in &mut next_slot {
        let key_total = *count;
        *count = start;
        start += key_total;
    }
    for slot in 0..a.len() {
        let bucket = &mut next_slot[key(a.read(Buffer(slot)))];
        a.move_value(Buffer(slot), Main(*bucket));
        *bucket += 1;
    }
    max
}

/// A small, seedable pseudo-random generator, so the examples need no
/// random-number dependency. Not suitable for anything security-related.
pub struct SplitMix64(pub u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Fisher–Yates shuffle: every ordering is (almost exactly) equally
    /// likely.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            // The result is at most `i`, so converting back to `usize`
            // can't truncate.
            let j = (self.next_u64() % (i as u64 + 1)) as usize;
            items.swap(i, j);
        }
    }
}
