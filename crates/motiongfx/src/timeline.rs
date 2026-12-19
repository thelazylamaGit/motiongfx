use core::cmp::Ordering;
use core::marker::PhantomData;
use core::time::Duration;

use alloc::boxed::Box;
use alloc::vec::Vec;
use field_path::field::UntypedField;
use field_path::path::Path;
use hashbrown::{DefaultHashBuilder, HashMap};
use indexmap::IndexMap;
use motiongfx_interp::interpolation::Interpolation;

use crate::ThreadSafe;
use crate::action::{
    Action, ActionBuilder, ActionId, ActionKey, ActionTable,
    InterpActionBuilder, SampleMode,
};
use crate::pipeline::bake::{BakeClipCtx, BakeScratch};
use crate::pipeline::sample::Sampler;
use crate::pipeline::{PipelineKey, Range};
use crate::registry::Registry;
use crate::subject::SubjectId;
use crate::track::{Span, Track, TrackList};
use crate::world::SubjectSource;

/// One track's samplers, per clip in its clip arena.
type TrackSamplers<W> = Box<[Option<Sampler<W>>]>;

/// Everything shared by clips baked against the same snapshot.
struct BakePass<'a, W> {
    registry: &'a Registry,
    world: &'a W,
    actions: &'a ActionTable,
    track: &'a Track,
    holding: &'a [ActionId],
    scratch: BakeScratch,
}

impl<W: 'static> BakePass<'_, W> {
    fn clip(
        &mut self,
        key: ActionKey,
        action_id: ActionId,
        cut: Option<f32>,
    ) -> Option<Sampler<W>> {
        self.registry.pipeline.bake_clip(
            &PipelineKey::from_action_key::<W>(key),
            BakeClipCtx {
                world: self.world,
                subject: *key.subject_id(),
                field: *key.field(),
                action_id,
                cut,
                returns: Some(self.track.returns())
                    .filter(|r| !r.is_empty()),
                holding: self.holding,
                scratch: &mut self.scratch,
                action_table: self.actions,
                lens_registry: &self.registry.lens,
            },
        )
    }
}

pub struct Timeline<W> {
    action_table: ActionTable,
    /// Track length is guaranteed to be at least 1 by construction.
    /// See [`TimelineBuilder::compile()`].
    tracks: Box<[Track]>,
    /// Per track, per clip in its clip arena: what writes the clip's
    /// value, made when [`Timeline::bake_actions`] baked it so sampling
    /// looks nothing up. `None` if the clip has nothing to write.
    samplers: Box<[TrackSamplers<W>]>,
    /// Fields to sample this frame, deduped per field and ordered so
    /// overlapping writes to aliasing memory resolve deterministically.
    queue: IndexMap<ActionKey, QueuedSample, DefaultHashBuilder>,
    /// One bit per sequence of the current track: those `queue_actions`
    /// visits this frame. Kept to reuse its allocation.
    touched: Vec<u64>,
    /// The current time of the current track.
    curr_time: Duration,
    /// The target time of the target track.
    target_time: Duration,
    /// The index of the current track.
    curr_index: usize,
    /// The index of the target track.
    target_index: usize,
    /// The entrances that are their field's first clip in the timeline,
    /// as (track, sequence) indices: the field holds the entrance's start
    /// from the beginning of the timeline until it plays. Made by
    /// [`Timeline::bake_actions`]; empty without entrances.
    holds: Box<[(u32, u32)]>,
    /// Whether the next [`queue_actions`](Self::queue_actions) writes the
    /// [`holds`](Self::holds), which the world doesn't show until then.
    /// Only after baking: nothing else writes a held field until its own
    /// track plays it, and switching back over it writes its start again.
    write_holds: bool,
    _marker: PhantomData<fn() -> W>,
}

/// A track switch only ever samples a sequence's first or last clip,
/// never mid-clip.
#[derive(Clone, Copy)]
enum BoundaryMode {
    Start,
    End,
}

impl From<BoundaryMode> for SampleMode {
    fn from(mode: BoundaryMode) -> Self {
        match mode {
            BoundaryMode::Start => Self::Start,
            BoundaryMode::End => Self::End,
        }
    }
}

/// One field's resolved sample for the current frame.
#[derive(Debug, Clone, Copy)]
///
/// The indices fit `u32`: `Track::compile` checks its clip count, and
/// `TimelineBuilder::compile` the track count.
struct QueuedSample {
    /// The clip's track, an index into [`Timeline::tracks`].
    track: u32,
    /// The clip's index in its track's clip arena.
    clip: u32,
    mode: SampleMode,
    /// The instant this sample represents.
    ///
    /// The clip's start for [`SampleMode::Start`] or end for
    /// [`SampleMode::End`], the playhead itself for
    /// [`SampleMode::Interp`].
    keyframe: Duration,
}

// On the same side of the playhead, timestamp order already gives distance
// order. Avoid constructing two absolute differences for every comparison.
#[inline]
fn farthest_first(
    target: Duration,
    a: Duration,
    b: Duration,
) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    match (a <= target, b <= target) {
        (true, true) => a.cmp(&b),
        (false, false) => b.cmp(&a),
        _ => target.abs_diff(b).cmp(&target.abs_diff(a)),
    }
}

/// Maps a sample of a clip that an interrupting clip cut onto the part
/// of its original curve it kept: progress through the shortened clip
/// becomes progress through the first `kept` of the original, and its
/// end becomes the value it had reached at the cut.
#[inline]
fn cut_mode(mode: SampleMode, kept: Option<f32>) -> SampleMode {
    match (mode, kept) {
        (SampleMode::Interp(t), Some(kept)) => {
            SampleMode::Interp(t * kept)
        }
        (SampleMode::End, Some(kept)) => SampleMode::Interp(kept),
        (mode, _) => mode,
    }
}

/// Queues the sample sequence `key` needs after the playhead swept
/// `time_range` to `target_time`, if any.
fn queue_sequence(
    queue: &mut IndexMap<ActionKey, QueuedSample, DefaultHashBuilder>,
    track_index: u32,
    track: &Track,
    key: ActionKey,
    span: Span,
    time_range: Range,
    target_time: Duration,
) {
    if span.len == 0 {
        return;
    }

    let clips = track.clips(span);

    let (Some(first), Some(last)) = (clips.first(), clips.last())
    else {
        return;
    };
    let clips_range = Range {
        start: first.start,
        end: last.end(),
    };

    if !time_range.overlap(&clips_range) {
        return;
    }

    // If the returned `index` is `Ok`, the target time is
    // within `span[index]`.
    //
    // If the returned `index` is `Err`, the target time is
    // before the sequence if `index == 0`, otherwise,
    // after `span[index - 1]`
    let index = clips.binary_search_by(|clip| {
        if target_time < clip.start {
            Ordering::Greater
        } else if target_time > clip.end() {
            Ordering::Less
        } else {
            Ordering::Equal
        }
    });

    match index {
        // `target_time` is within a segment.
        Ok(index) => {
            let clip = &clips[index];

            queue.insert(
                key,
                QueuedSample {
                    track: track_index,
                    clip: (span.offset + index) as u32,
                    mode: cut_mode(
                        SampleMode::Interp(
                            clip.progress(target_time),
                        ),
                        track.cut(span, index),
                    ),
                    keyframe: target_time,
                },
            );
        }
        // `target_time` is out of bounds.
        Err(index) => {
            // The whole range lies inside the gap between two
            // clips: the value written on entering the gap still
            // holds, so there is nothing to write. Strict, so a
            // sample exactly on a clip's edge still writes.
            if index > 0
                && index < clips.len()
                && time_range.start > clips[index - 1].end()
                && time_range.end < clips[index].start
            {
                return;
            }
            let clip_index = index.saturating_sub(1);
            let clip = &clips[clip_index];

            // Target time before the sequence -> Start,
            // otherwise it is past `index - 1` -> End (the
            // saturating sub above handles the indexing).
            let (sample_mode, keyframe) = if index == 0 {
                (SampleMode::Start, clip.start)
            } else {
                (SampleMode::End, clip.end())
            };

            queue.insert(
                key,
                QueuedSample {
                    track: track_index,
                    clip: (span.offset + clip_index) as u32,
                    mode: cut_mode(
                        sample_mode,
                        track.cut(span, clip_index),
                    ),
                    keyframe,
                },
            );
        }
    }
}

/// The entrances that are their field's first clip in the timeline, as
/// (track, sequence) indices: the first clip of a sequence no earlier
/// track has. An entrance after an earlier clip of its field, in any
/// track, jumps at its own clip instead.
fn holds(
    tracks: &[Track],
    action_table: &ActionTable,
) -> Box<[(u32, u32)]> {
    if action_table.entrances().is_empty() {
        return Box::new([]);
    }
    let mut entrances = action_table.entrances().to_vec();
    entrances.sort_unstable();
    let mut holds = Vec::new();
    for (track_index, track) in tracks.iter().enumerate() {
        for (sequence, (key, span)) in
            track.sequences_spans().iter().enumerate()
        {
            let enters =
                track.clips(*span).first().is_some_and(|clip| {
                    entrances.binary_search(&clip.id).is_ok()
                });
            if enters
                && !tracks[..track_index]
                    .iter()
                    .any(|earlier| earlier.animates(key))
            {
                // Indices fit `u32`: see `QueuedSample`.
                holds.push((track_index as u32, sequence as u32));
            }
        }
    }
    holds.into_boxed_slice()
}

impl<W: 'static> Timeline<W> {
    /// Bakes every clip's [`Segment`](crate::action::Segment) into the
    /// sampler that writes it. Clips are visited in start-time order over
    /// a per-track working copy of each source, so an action composes on
    /// top of every earlier one.
    pub fn bake_actions(
        &mut self,
        registry: &Registry,
        subject_world: &W,
    ) {
        self.bake_actions_where(registry, subject_world, |_| true);
    }

    /// Bake only fields accepted by `include`, leaving other sequences
    /// inactive until [`Self::bake_sequence`] supplies their starting state.
    ///
    /// Defer only independent fields. Aliasing paths and returns that share
    /// a base must be baked together. Calling this replaces previous samplers.
    pub fn bake_actions_where(
        &mut self,
        registry: &Registry,
        subject_world: &W,
        include: impl Fn(&ActionKey) -> bool,
    ) {
        self.holds = holds(&self.tracks, &self.action_table);
        self.write_holds = !self.holds.is_empty();
        // The holding entrances' actions, for baking to tell them from
        // entrances that jump; empty, so unallocated, without them.
        let mut holding: Vec<ActionId> = self
            .holds
            .iter()
            .map(|&(track, sequence)| {
                let track = &self.tracks[track as usize];
                let (_, span) =
                    track.sequences_spans()[sequence as usize];
                track.clips(span)[0].id
            })
            .collect();
        holding.sort_unstable();
        let action_table = &self.action_table;
        self.samplers = self
            .tracks
            .iter()
            .map(|track| {
                let mut pass = BakePass {
                    registry,
                    world: subject_world,
                    actions: action_table,
                    track,
                    holding: &holding,
                    scratch: BakeScratch::default(),
                };
                let mut samplers = Vec::new();
                samplers
                    .resize_with(track.clip_arena().len(), || None);

                for (index, clip, cut) in track.bake_clips_with_cuts()
                {
                    let Some(&key) = action_table.key(&clip.id)
                    else {
                        continue;
                    };
                    if !include(&key) {
                        continue;
                    }
                    samplers[index] = pass.clip(key, clip.id, cut);
                }
                samplers.into_boxed_slice()
            })
            .collect();
    }

    /// Bake an independent sequence from the world's current value.
    ///
    /// After [`Self::bake_actions_where`], sample the inputs of a deferred
    /// field at its first clip's start, then call this with the index in
    /// [`Track::sequences_spans`]. Seeking before the first clip invokes
    /// `restore` instead of writing a frozen copy of the inherited value.
    /// A holding entrance still shows its explicit start.
    ///
    /// # Panics
    ///
    /// Panics for invalid indices or if the timeline has not been baked.
    pub fn bake_sequence(
        &mut self,
        registry: &Registry,
        subject_world: &W,
        track_index: usize,
        sequence: usize,
        restore: impl Fn(&mut W) + ThreadSafe,
    ) {
        let track = &self.tracks[track_index];
        let (key, span) = track.sequences_spans()[sequence];
        let clips = track.clips(span);
        let Some(first) = clips.first() else { return };
        let holding = self
            .holds
            .binary_search(&(track_index as u32, sequence as u32))
            .is_ok();
        let mut pass = BakePass {
            registry,
            world: subject_world,
            actions: &self.action_table,
            track,
            holding: if holding {
                core::slice::from_ref(&first.id)
            } else {
                &[]
            },
            scratch: BakeScratch::default(),
        };
        let samplers = &mut self.samplers[track_index];
        for (index, clip) in clips.iter().enumerate() {
            samplers[span.offset + index] =
                pass.clip(key, clip.id, track.cut(span, index));
        }
        if holding {
            self.write_holds = true;
        } else if (track_index != 0 || !first.start.is_zero())
            && let Some(sample) = samplers[span.offset].take()
        {
            samplers[span.offset] =
                Some(Box::new(move |world, mode| match mode {
                    SampleMode::Start => restore(world),
                    _ => sample(world, mode),
                }));
        }
    }

    /// Determines which actions are active at the current target time
    /// and marks them for sampling.
    ///
    /// This step is intentionally separate from
    /// [`Self::sample_queued_actions`] so that multiple timelines can
    /// queue concurrently. Queuing only requires `&mut self`, whereas
    /// sampling requires `&mut W`, which would prevent parallel
    /// execution across timelines sharing the same world.
    pub fn queue_actions(&mut self) {
        if self.tracks.is_empty() {
            return;
        }

        self.queue.clear();
        // Current time will change if the track index changes.
        let mut curr_time = self.curr_time();

        // Handle index changes.
        if self.target_index() != self.curr_index() {
            let (boundary, track_range) = if self.target_index()
                > self.curr_index()
            {
                // From the start.
                curr_time = Duration::ZERO;
                (
                    BoundaryMode::End,
                    self.curr_index()..self.target_index(),
                )
            } else {
                // From the end.
                curr_time = self.tracks[self.target_index].duration();
                (
                    BoundaryMode::Start,
                    (self.target_index() + 1)
                        ..(self.curr_index() + 1),
                )
            };

            for i in track_range {
                for (key, span) in self.tracks[i].sequences_spans() {
                    if span.len == 0 {
                        continue;
                    }

                    let clips = self.tracks[i].clips(*span);

                    let entry = match boundary {
                        BoundaryMode::Start => {
                            clips.first().map(|c| (c, 0, c.start))
                        }
                        BoundaryMode::End => clips
                            .last()
                            .map(|c| (c, clips.len() - 1, c.end())),
                    };
                    let Some((_, index, keyframe)) = entry else {
                        continue;
                    };

                    self.queue.insert(
                        *key,
                        QueuedSample {
                            track: i as u32,
                            clip: (span.offset + index) as u32,
                            mode: cut_mode(
                                boundary.into(),
                                self.tracks[i].cut(*span, index),
                            ),
                            keyframe,
                        },
                    );
                }
            }

            self.curr_index = self.target_index;
        }

        if core::mem::take(&mut self.write_holds) {
            self.queue_holds();
        }

        let time_range = Range {
            start: curr_time.min(self.target_time()),
            end: curr_time.max(self.target_time()),
        };

        // Start with clips crossed by the seek. Aliasing fields below
        // also restore settled values that another member could overwrite.
        let track = &self.tracks[self.curr_index];
        let spans = track.sequences_spans();
        let touched = &mut self.touched;
        touched.clear();
        touched.resize(spans.len().div_ceil(64), 0);
        let mut crossed_clip = false;
        track.sequences_touching(time_range, |sequence| {
            crossed_clip = true;
            touched[sequence as usize / 64] |= 1 << (sequence % 64);
        });
        let restore_boundaries = !self.queue.is_empty();
        if crossed_clip || restore_boundaries {
            for group in track.alias_groups() {
                if group.iter().any(|&sequence| {
                    touched[sequence / 64] & (1 << (sequence % 64))
                        != 0
                        || (restore_boundaries
                            && self
                                .queue
                                .contains_key(&spans[sequence].0))
                }) {
                    for &sequence in group.iter() {
                        touched[sequence / 64] |=
                            1 << (sequence % 64);
                    }
                }
            }
        }
        // The interval index already filtered untouched independent
        // sequences. Use the full range here so alias restoration isn't
        // skipped just because its own clips lie outside the seek.
        let restore_range = Range {
            start: Duration::ZERO,
            end: track.duration(),
        };
        for (word_index, &word) in touched.iter().enumerate() {
            let mut word = word;
            while word != 0 {
                let sequence =
                    word_index * 64 + word.trailing_zeros() as usize;
                word &= word - 1;
                let (key, span) = spans[sequence];
                queue_sequence(
                    &mut self.queue,
                    self.curr_index as u32,
                    track,
                    key,
                    span,
                    restore_range,
                    self.target_time,
                );
            }
        }

        // Farthest keyframe first, closest last, so overlapping
        // writes to aliasing memory land on the value nearest the
        // playhead every frame. `Interp` sits exactly on the playhead
        // (distance zero), so it always sorts last on its own.
        let target_time = self.target_time;
        self.queue.sort_unstable_by(|_, a, _, b| {
            farthest_first(target_time, a.keyframe, b.keyframe)
        });

        self.curr_time = self.target_time;
    }

    /// Queues every [`hold`](Self::holds) the playhead hasn't passed:
    /// the current track's for the target time, as if a seek had swept
    /// the whole track, and later tracks' at their start.
    fn queue_holds(&mut self) {
        for &(track_index, sequence) in &self.holds {
            let track = &self.tracks[track_index as usize];
            let (key, span) =
                track.sequences_spans()[sequence as usize];
            match (track_index as usize).cmp(&self.curr_index) {
                // Entered already: the world shows what its track left.
                Ordering::Less => {}
                Ordering::Equal => queue_sequence(
                    &mut self.queue,
                    track_index,
                    track,
                    key,
                    span,
                    Range {
                        start: Duration::ZERO,
                        end: track.duration(),
                    },
                    self.target_time,
                ),
                Ordering::Greater => {
                    self.queue.insert(
                        key,
                        QueuedSample {
                            track: track_index,
                            clip: span.offset as u32,
                            mode: SampleMode::Start,
                            // The farthest keyframe, so the current
                            // track's writes to aliasing memory land last.
                            keyframe: Duration::MAX,
                        },
                    );
                }
            }
        }
    }

    /// Writes every sample marked by [`Self::queue_actions`] into the
    /// world, through what [`Self::bake_actions`] resolved; sample only
    /// after baking.
    pub fn sample_queued_actions(&self, subject_world: &mut W) {
        debug_assert_eq!(
            self.samplers.len(),
            self.tracks.len(),
            "sample only after bake_actions"
        );
        for queued in self.queue.values() {
            let sampler = self
                .samplers
                .get(queued.track as usize)
                .and_then(|clips| clips.get(queued.clip as usize))
                .and_then(Option::as_ref);
            // `None`: the clip has nothing to write, such as one whose
            // action has no interpolation.
            if let Some(sampler) = sampler {
                sampler(subject_world, queued.mode);
            }
        }
    }
}

// Getter methods.
impl<W> Timeline<W> {
    /// Returns the current playback time.
    #[inline]
    pub fn curr_time(&self) -> Duration {
        self.curr_time
    }

    /// Returns the target playback time.
    #[inline]
    pub fn target_time(&self) -> Duration {
        self.target_time
    }

    /// Returns the current track index.
    #[inline]
    pub fn curr_index(&self) -> usize {
        self.curr_index
    }

    /// Returns the target track index.
    #[inline]
    pub fn target_index(&self) -> usize {
        self.target_index
    }

    /// The sequences the last [`Self::queue_actions`] call queued: those
    /// [`Self::sample_queued_actions`] writes. Anything derived from other
    /// sequences can skip recalculating.
    pub fn queued_keys(&self) -> impl Iterator<Item = &ActionKey> {
        self.queue.keys()
    }

    /// How many sequences [`Self::queued_keys`] lists.
    pub fn queued_len(&self) -> usize {
        self.queue.len()
    }

    /// Whether the last [`Self::queue_actions`] call queued `key`.
    pub fn is_queued(&self, key: &ActionKey) -> bool {
        self.queue.contains_key(key)
    }

    /// Read-only action metadata for inspecting compiled targets.
    pub fn action_table(&self) -> &ActionTable {
        &self.action_table
    }

    /// Returns a reference slice to all tracks.
    #[inline]
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// Every clip dropped across the tracks to resolve overlapping
    /// actions on aliasing field paths.
    #[cfg(feature = "diagnostics")]
    pub fn conflicts(
        &self,
    ) -> impl Iterator<Item = &crate::track::FieldConflict> {
        self.tracks.iter().flat_map(Track::conflicts)
    }

    /// Returns a reference to the current playing track.
    #[inline]
    pub fn curr_track(&self) -> &Track {
        // SAFETY: Track length is guaranteed to be at least 1.
        &self.tracks[self.curr_index]
    }

    /// Get the index of the last track. This is essentially the largest
    /// index you can provide in [`Timeline::set_target_track`].
    #[inline]
    pub fn last_track_index(&self) -> usize {
        // SAFETY: Track length is guaranteed to be at least 1.
        self.tracks.len() - 1
    }

    /// Returns `true` if the current track is the last track.
    #[inline]
    pub fn is_last_track(&self) -> bool {
        self.curr_index == self.last_track_index()
    }

    /// Has [`Self::curr_time()`] reached the end of the track at
    /// [`Self::curr_index()`]?
    #[inline]
    pub fn is_track_end(&self) -> bool {
        // SAFETY: Track length is guaranteed to be at least 1.
        self.curr_time >= self.tracks[self.curr_index()].duration()
    }

    /// Is [`Self::is_last_track()`] and [`Self::is_track_end()`].
    #[inline]
    pub fn is_complete(&self) -> bool {
        self.is_last_track() && self.is_track_end()
    }
}

// Setter methods.
impl<W> Timeline<W> {
    /// Set the target time of the target track, clamping the value
    /// within \[0.0..=track.duration\]
    pub fn set_target_time(
        &mut self,
        target_time: Duration,
    ) -> &mut Self {
        let duration = self.tracks[self.target_index].duration();

        self.target_time = target_time.min(duration);
        self
    }

    /// Steps forward, clamping at the track's end.
    pub fn advance_time(&mut self, time: Duration) -> &mut Self {
        let target_time = self.target_time.saturating_add(time);

        self.set_target_time(target_time)
    }

    /// Steps backward, saturating at [`Duration::ZERO`].
    ///
    /// [`Duration`] carries no sign, hence a separate method.
    pub fn rewind_time(&mut self, time: Duration) -> &mut Self {
        let target_time = self.target_time.saturating_sub(time);

        self.set_target_time(target_time)
    }

    /// Set the target track index, clamping the value within
    /// \[0..=track_count - 1\].
    pub fn set_target_track(
        &mut self,
        target_index: usize,
    ) -> &mut Self {
        let max_index = self.last_track_index();

        self.target_index = target_index.clamp(0, max_index);
        self
    }
}

pub struct TimelineBuilder<'a, W> {
    registry: &'a mut Registry,
    action_table: ActionTable,
    pipeline_counts: HashMap<PipelineKey, u32>,
    _marker: PhantomData<fn() -> W>,
}

impl<'a, W: 'static> TimelineBuilder<'a, W> {
    /// A spring is a core action, using the same target baking and typed lenses.
    pub fn spring<I, S, T, M>(
        &mut self,
        target: I,
        path: Path<S, T>,
        action: impl Action<T>,
        spring: impl Into<crate::spring::Spring>,
    ) -> crate::spring::SpringActionBuilder<'_, T>
    where
        W: SubjectSource<I, S>,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: crate::spring::SpringValue<M> + Clone + ThreadSafe,
    {
        self.act_builder(target, path, action)
            .with_spring::<M>(spring)
    }
    /// Creates an empty timeline builder.
    pub fn new(registry: &'a mut Registry) -> Self {
        Self {
            registry,
            action_table: ActionTable::new(),
            pipeline_counts: HashMap::new(),
            _marker: PhantomData,
        }
    }

    /// Access the underlying runtime registry (needed by the scene
    /// compile step to look up typed lenses).
    pub fn registry(&self) -> &Registry {
        self.registry
    }

    /// Add an [`Action`] with interpolation using
    /// [`Interpolation::interp`].
    pub fn act<I, S, T, M>(
        &mut self,
        target: I,
        path: Path<S, T>,
        action: impl Action<T>,
    ) -> InterpActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Interpolation<M> + Clone + ThreadSafe,
    {
        self.act_builder(target, path, action)
            .with_interp(T::interp)
    }

    /// Add an [`Action`] using step interpolation.
    pub fn act_step<I, S, T>(
        &mut self,
        target: I,
        path: Path<S, T>,
        action: impl Action<T>,
    ) -> InterpActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Clone + ThreadSafe,
    {
        self.act_builder(target, path, action).with_interp(
            |a, b, t| {
                if t < 1.0 { a.clone() } else { b.clone() }
            },
        )
    }

    /// Add an [`Action`] without interpolation, returning an
    /// [`ActionBuilder`] for manual configuration.
    pub fn act_builder<I, S, T>(
        &mut self,
        target: I,
        path: Path<S, T>,
        action: impl Action<T>,
    ) -> ActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Clone + ThreadSafe,
    {
        let field = self.register::<I, S, T>(path);
        self.action_table.add(target, field, action)
    }

    /// Change `path` of `target` to `value`, with interpolation using
    /// [`Interpolation::interp`]. Like [`act`](Self::act) with `|_| value`,
    /// but the value is stored as data, so it needs no allocation even when
    /// computed at runtime.
    pub fn to<I, S, T, M>(
        &mut self,
        target: I,
        path: Path<S, T>,
        value: T,
    ) -> InterpActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Interpolation<M> + Clone + ThreadSafe,
    {
        self.to_builder(target, path, value).with_interp(T::interp)
    }

    /// [`to`](Self::to) without interpolation, returning an
    /// [`ActionBuilder`] for manual configuration.
    pub fn to_builder<I, S, T>(
        &mut self,
        target: I,
        path: Path<S, T>,
        value: T,
    ) -> ActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Clone + ThreadSafe,
    {
        let field = self.register::<I, S, T>(path);
        self.action_table.add_to(target, field, value)
    }

    /// Return `path` of `target` to the value it would have settled at,
    /// with interpolation using [`Interpolation::interp`]. Attach it with
    /// [`TrackFragment::with_back`](crate::track::TrackFragment::with_back),
    /// which works out that value.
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
    /// // Out to 10, then back to wherever x was.
    /// let out = b.act(0, path!(Point.x), |_| 10.0).play(s(1));
    /// let back = b.back(0, path!(Point.x)).play(s(1));
    /// let mut timeline = b.compile(out.with_back(back).compile());
    ///
    /// let mut world = World(Point { x: 3.0 });
    /// timeline.bake_actions(&registry, &world);
    /// timeline.set_target_time(s(2));
    /// timeline.queue_actions();
    /// timeline.sample_queued_actions(&mut world);
    /// assert_eq!(world.0.x, 3.0);
    /// ```
    pub fn back<I, S, T, M>(
        &mut self,
        target: I,
        path: Path<S, T>,
    ) -> InterpActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Interpolation<M> + Clone + ThreadSafe,
    {
        self.back_builder(target, path).with_interp(T::interp)
    }

    /// [`back`](Self::back) without interpolation, returning an
    /// [`ActionBuilder`] for manual configuration.
    pub fn back_builder<I, S, T>(
        &mut self,
        target: I,
        path: Path<S, T>,
    ) -> ActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Clone + ThreadSafe,
    {
        let field = self.register::<I, S, T>(path);
        self.action_table.add_back(target, field)
    }

    /// An entrance of `path` of `target`, with interpolation using
    /// [`Interpolation::interp`]: see [`from_builder`](Self::from_builder).
    pub fn from<I, S, T, M>(
        &mut self,
        target: I,
        path: Path<S, T>,
        start: T,
    ) -> InterpActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Interpolation<M> + Clone + ThreadSafe,
    {
        self.from_builder(target, path, start)
            .with_interp(T::interp)
    }

    /// An entrance of `path` of `target`: from `start` to the value
    /// earlier actions left it at. Without interpolation, returning an
    /// [`ActionBuilder`] for manual configuration.
    ///
    /// If no earlier clip changes the field, in this track or an earlier
    /// one, the field holds `start` from the beginning of the timeline
    /// until this clip begins, so an object can wait hidden for its turn.
    /// Otherwise it jumps to `start` when this clip begins.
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
    /// // Waits a second at 0, then enters to where x is.
    /// let enter = b
    ///     .from_builder(0, path!(Point.x), 0.0)
    ///     .with_interp(|a: &f32, b: &f32, t| a + (b - a) * t)
    ///     .play(s(1));
    /// let mut timeline =
    ///     b.compile(motiongfx::track::delay(s(1), enter).compile());
    ///
    /// let mut world = World(Point { x: 4.0 });
    /// timeline.bake_actions(&registry, &world);
    /// for (time, x) in [(ms(500), 0.0), (ms(1500), 2.0), (s(2), 4.0)] {
    ///     timeline.set_target_time(time);
    ///     timeline.queue_actions();
    ///     timeline.sample_queued_actions(&mut world);
    ///     assert_eq!(world.0.x, x);
    /// }
    /// ```
    pub fn from_builder<I, S, T>(
        &mut self,
        target: I,
        path: Path<S, T>,
        start: T,
    ) -> ActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Clone + ThreadSafe,
    {
        let field = self.register::<I, S, T>(path);
        self.action_table.add_from(target, field, start)
    }

    /// Register the pipeline that bakes and samples `path`, returning
    /// its field.
    fn register<I, S, T>(&mut self, path: Path<S, T>) -> UntypedField
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Clone + ThreadSafe,
    {
        let field = path.field;
        self.registry.register::<W, I, S, T>(path);
        let key = PipelineKey::new::<W, I, S, T>();

        match self.pipeline_counts.get_mut(&key) {
            Some(count) => *count += 1,
            None => {
                self.pipeline_counts.insert(key, 1);
            }
        }
        field.into()
    }

    /// Remove an [`Action`].
    pub fn unact(&mut self, id: ActionId) -> bool {
        if let Some(key) = self.action_table.remove(id) {
            let pipeline_key = PipelineKey::from_action_key::<W>(key);

            let count = self
                .pipeline_counts
                .get_mut(&pipeline_key)
                .unwrap_or_else(|| {
                    panic!(
                        "Field counts not registered for {:?}!",
                        key.field()
                    )
                });

            *count -= 1;
            if *count == 0 {
                self.pipeline_counts.remove(&pipeline_key);
            }

            return true;
        }

        false
    }

    /// Compile into a [`Timeline`].
    ///
    /// # Panics
    ///
    /// If `tracks` holds more than `u32::MAX` tracks.
    pub fn compile(
        self,
        tracks: impl Into<TrackList>,
    ) -> Timeline<W> {
        // `pipeline_counts` is builder-only; baking resolves a
        // pipeline per clip.
        let tracks = tracks.into().into_boxed_slice();
        assert!(
            u32::try_from(tracks.len()).is_ok(),
            "a timeline holds at most u32::MAX tracks, not {}",
            tracks.len()
        );
        Timeline {
            action_table: self.action_table,
            tracks,
            samplers: Box::new([]),
            queue: IndexMap::default(),
            touched: Vec::new(),
            curr_time: Duration::ZERO,
            holds: Box::new([]),
            write_holds: false,
            target_time: Duration::ZERO,
            curr_index: 0,
            target_index: 0,
            _marker: PhantomData,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn timestamp_order_matches_absolute_distance_order() {
        use core::time::Duration;
        let times = [
            Duration::ZERO,
            Duration::from_nanos(1),
            Duration::from_millis(500),
            Duration::from_secs(1),
            Duration::new(u64::MAX, 999_999_999),
        ];
        for target in times {
            for a in times {
                for b in times {
                    assert_eq!(
                        super::farthest_first(target, a, b),
                        target.abs_diff(b).cmp(&target.abs_diff(a))
                    );
                }
            }
        }
    }

    use alloc::vec;

    use super::*;
    use crate::prelude::*;
    use crate::track::delay;

    #[derive(
        Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Clone, Copy,
    )]
    struct Id(u32);

    #[derive(Debug, Default, Clone, Copy)]
    struct Point {
        x: f32,
        y: f32,
    }

    struct World(Vec<Point>);

    impl SubjectSource<Id, Point> for World {
        fn get_source(&self, id: Id) -> Option<&Point> {
            self.0.get(id.0 as usize)
        }

        fn apply_source<R>(
            &mut self,
            id: Id,
            f: impl FnOnce(&mut Point) -> R,
        ) -> Option<R> {
            self.0.get_mut(id.0 as usize).map(f)
        }
    }

    fn lerp(a: &f32, b: &f32, t: f32) -> f32 {
        *a + (*b - *a) * t
    }

    #[test]
    fn a_deferred_sequence_inherits_at_its_start_and_releases_on_rewind()
     {
        let mut registry = Registry::new();
        let mut builder = registry.create_builder::<World>();
        let parent = builder
            .act_builder(Id(0), path!(Point.x), |_| 10.0)
            .with_interp(lerp)
            .play(ms(100));
        let child = builder
            .act_builder(Id(1), path!(Point.x), |v| v + 4.0)
            .with_interp(lerp)
            .play(ms(100));
        let mut timeline = builder.compile(
            [parent, delay(ms(50), child)].ord_all().compile(),
        );
        let mut world = World(vec![Point::default(); 2]);
        let uid = timeline.action_table().get_uid(&Id(1)).unwrap();
        let index = timeline.tracks()[0]
            .sequences_spans()
            .iter()
            .position(|(key, _)| key.subject_id().uid() == uid)
            .unwrap();
        timeline.bake_actions_where(&registry, &world, |key| {
            key.subject_id().uid() != uid
        });
        timeline.set_target_time(ms(50)).queue_actions();
        timeline.sample_queued_actions(&mut world);
        assert_eq!(world.0[1].x, 0.0);
        world.0[1].x = world.0[0].x;
        timeline.bake_sequence(
            &registry,
            &world,
            0,
            index,
            |world| world.0[1].x = -1.0,
        );
        for (time, value) in
            [(100, 7.0), (150, 9.0), (0, -1.0), (50, 5.0)]
        {
            timeline.set_target_time(ms(time)).queue_actions();
            timeline.sample_queued_actions(&mut world);
            assert_eq!(world.0[1].x, value);
        }
    }

    struct Rng(u64);

    impl Rng {
        fn below(&mut self, bound: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % bound
        }
    }

    /// What a queued sample says, comparable.
    fn summary(
        queue: &IndexMap<ActionKey, QueuedSample, DefaultHashBuilder>,
    ) -> Vec<(ActionKey, u32, u32, Duration, u8, u32)> {
        queue
            .iter()
            .map(|(key, sample)| {
                let (mode, progress) = match sample.mode {
                    SampleMode::Start => (0, 0.0),
                    SampleMode::End => (1, 0.0),
                    SampleMode::Interp(t) => (2, t),
                };
                (
                    *key,
                    sample.track,
                    sample.clip,
                    sample.keyframe,
                    mode,
                    progress.to_bits(),
                )
            })
            .collect()
    }

    /// Scrubbing and seeking queue exactly what checking every sequence
    /// would, in the same order: the clip index only skips sequences
    /// that would queue nothing.
    #[test]
    fn queues_what_checking_every_sequence_would() {
        let mut rng = Rng(0x5EED_1234_ABCD);
        let mut registry = Registry::new();
        let mut builder = registry.create_builder::<World>();
        let subjects = 200;
        let mut fragments = Vec::new();
        for subject in 0..subjects {
            for _ in 0..rng.below(5) {
                // Millisecond starts and lengths, so samples land on clip
                // edges and inside gaps often.
                let start = ms(rng.below(10_000));
                let longest =
                    if rng.below(5) == 0 { 4_000 } else { 300 };
                let length = ms(rng.below(longest));
                let fragment = if rng.below(3) == 0 {
                    builder
                        .act_builder(
                            Id(subject),
                            path!(Point.y),
                            |y| y + 1.0,
                        )
                        .with_interp(lerp)
                        .play(length)
                } else {
                    builder
                        .act_builder(
                            Id(subject),
                            path!(Point.x),
                            |x| x + 1.0,
                        )
                        .with_interp(lerp)
                        .play(length)
                };
                fragments.push(delay(start, fragment));
            }
        }
        let mut timeline =
            builder.compile(fragments.ord_all().compile());
        let mut world =
            World(vec![Point::default(); subjects as usize]);
        timeline.bake_actions(&registry, &world);

        let mut time = Duration::ZERO;
        for _ in 0..2_000 {
            time = match rng.below(4) {
                0 => ms(rng.below(11_000)),
                1 => time.saturating_sub(ms(rng.below(50))),
                _ => time + ms(rng.below(50)),
            };
            let from = timeline.curr_time;
            timeline.set_target_time(time);
            let to = timeline.target_time;
            let range = Range {
                start: from.min(to),
                end: from.max(to),
            };

            let track = &timeline.tracks[0];
            let mut expected = IndexMap::default();
            for &(key, span) in track.sequences_spans() {
                queue_sequence(
                    &mut expected,
                    0,
                    track,
                    key,
                    span,
                    range,
                    to,
                );
            }
            expected.sort_unstable_by(|_, a, _, b| {
                to.abs_diff(b.keyframe).cmp(&to.abs_diff(a.keyframe))
            });

            timeline.queue_actions();
            assert_eq!(
                summary(&timeline.queue),
                summary(&expected),
                "sweeping {range:?}"
            );
            timeline.sample_queued_actions(&mut world);
        }
    }
}
