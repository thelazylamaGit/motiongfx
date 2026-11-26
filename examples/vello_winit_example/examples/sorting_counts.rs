//! Sorting algorithms, each with its own number of bars ([`SORTS`]): a few
//! dozen for sorts whose work grows with the square of the count, up to a
//! thousand for the fast ones. As in the `sorting` example, each sort
//! shuffles its bars, sorts them while [`Bars`] animates every comparison,
//! swap and move, and sweeps up the sorted row. The algorithms are in
//! `support/sorts.rs`, shared by both examples.
//!
//! What changes with the count:
//!
//! - **Pace.** Beats are spaced so a sort takes about [`sort_time`], and
//!   only one beat's notes play per [`NOTE_GAP`], so large sorts don't run
//!   for minutes or sound like noise.
//! - **The row.** Between sorts each bar splits into the bars it covers
//!   at the next count, or neighbouring bars join into one, so each part
//!   of the row keeps its colour while the count changes.
//!
//! Every bar is an ordinary rectangle with its own animations, so the cost
//! grows with the total number of bars and changes; see
//! `docs/large-scenes.md` for where large counts go next.

use motiongfx::prelude::{ease, ms};
use motiongfx_2d::{
    Animation, Color, CompiledScene, Handle, Point, Rectangle, Scene,
    Signal, Text, all, anchor, chain,
    colors::{WHITE, hsl},
    computed, flow, marker, signal, wait,
};
use motiongfx_audio::Instrument;
use motiongfx_audio::fundsp::prelude32::{adsr_live, sine_hz};
use sorts::Loc::{self, Buffer, Main};
use sorts::{Algorithm, Sorter, SplitMix64};
use std::time::Duration;
use vello_winit_example::Window;

#[path = "support/sorts.rs"]
mod sorts;

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

/// The sorts to show, in order, each with how many bars it sorts. Counts
/// can grow, shrink or stay the same from one sort to the next.
#[rustfmt::skip]
const SORTS: &[(Algorithm, usize)] = &[
    (sorts::BUBBLE, 24),
    (sorts::SELECTION, 32),
    (sorts::INSERTION, 48),
    (sorts::COMB, 128),
    (sorts::QUICK, 256),
    (sorts::BITONIC, 512),
    (sorts::RADIX_MSD, 256),
    (sorts::MERGE, 512),
    (sorts::COUNTING, 1024),
    (sorts::RADIX_LSD, 1024),
];

/// Seed for the shuffles, so every run shows the same choreography.
const SEED: u64 = 0x5EED;

/// Width the bars spread across, in canvas units.
const SPREAD: f64 = 1200.0;
/// The bars' row while no buffer row is shown (y points up, 0 is the
/// window's centre).
const FULL_ROW: RowLayout = RowLayout {
    baseline: -310.0,
    max_height: 540.0,
};
/// The main row while a buffer row is shown below it.
const MAIN_ROW: RowLayout = RowLayout {
    baseline: -10.0,
    max_height: 260.0,
};
/// The buffer row, below the main one.
const BUFFER_ROW: RowLayout = RowLayout {
    baseline: -310.0,
    max_height: 260.0,
};

/// The longest time between beats. Small sorts use it; larger ones beat
/// faster so they finish in about [`sort_time`].
const BEAT: Duration = ms(20);
/// How long a swapped or moved bar takes to reach its new place. Moves run
/// alongside the beats, so this doesn't lengthen the sort.
const MOVE_TIME: Duration = ms(100);
/// How long a bar takes to turn white when the cursor reaches it.
const LIGHT_TIME: Duration = ms(40);
/// How long it then takes to fade back to its own colour, leaving a short
/// trail behind the cursor.
const FADE_TIME: Duration = ms(100);
/// How long the rows take to make room for the buffer row, and to close
/// it again.
const SPLIT_TIME: Duration = ms(500);
/// How long the bars take to scatter before each sort.
const SHUFFLE_TIME: Duration = ms(800);
/// How long the sweep up the sorted row takes, whatever the count.
const SWEEP_TIME: Duration = ms(1000);
/// The longest gap between bars in the sweep, so small rows don't crawl.
const SWEEP_GAP: Duration = ms(15);
/// Pause before each sort starts.
const PAUSE_BEFORE: Duration = ms(500);
/// Pause to admire the sorted bars before moving on.
const PAUSE_AFTER: Duration = ms(600);

/// How long bars take to split apart into more bars, or join into fewer.
const RESIZE_TIME: Duration = ms(700);

/// How long each lit bar's note is held. Several notes overlap; each rings
/// out on its own.
const NOTE_TIME: Duration = ms(80);
/// Notes start at least this far apart. Beats closer together than this
/// play only some of their notes.
const NOTE_GAP: Duration = ms(20);
/// Notes of the major pentatonic scale, in semitones above the octave's
/// first note. Any two of them sound pleasant together.
const PENTATONIC: [u8; 5] = [0, 2, 4, 7, 9];
/// The shortest bar's note: C3, as a MIDI note number.
const LOWEST_NOTE: u8 = 48;
/// How many scale notes the bars span (three octaves).
const SCALE_NOTES: usize = 15;
/// Each note's peak level. Many notes overlap, so this stays low.
const VOLUME: f32 = 0.1;

/// About how long a sort of `n` bars takes: longer for more bars, but
/// never more than 23 s. Sorts with fewer beats than this allows run at
/// [`BEAT`] and finish sooner.
fn sort_time(n: usize) -> Duration {
    let seconds = 3.0 + 2.0 * (n.max(1) as f64).log2();
    Duration::from_secs_f64(seconds.min(23.0))
}

/// How often to play a note when events come `gap` apart: every event
/// for gaps of at least [`NOTE_GAP`], otherwise every second, third, ...
fn notes_every(gap: Duration) -> usize {
    if gap.is_zero() {
        return 1;
    }
    (NOTE_GAP.as_secs_f64() / gap.as_secs_f64()).ceil().max(1.0)
        as usize
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

/// A row of bars: where their bottom edge sits and how tall the tallest is.
#[derive(Clone, Copy)]
struct RowLayout {
    baseline: f64,
    max_height: f64,
}

impl RowLayout {
    /// The middle of `slot`'s bottom edge in a row of `n`, where its bar is
    /// anchored.
    fn base(self, slot: usize, n: usize) -> Point {
        Point::new(slot_x(slot, n), self.baseline)
    }

    /// Height of the bar for `value` (`0..n`); the smallest is still
    /// visible.
    fn height(self, value: usize, n: usize) -> f64 {
        (value + 1) as f64 / n as f64 * self.max_height
    }
}

/// Distance between the centres of neighbouring bars in a row of `n`.
fn pitch(n: usize) -> f64 {
    SPREAD / n as f64
}

/// Width of one bar in a row of `n`; the rest of the pitch is the gap
/// between bars.
fn bar_width(n: usize) -> f64 {
    pitch(n) * 0.75
}

/// Horizontal centre of `slot` in a row of `n`; the middle slot sits at
/// x = 0.
fn slot_x(slot: usize, n: usize) -> f64 {
    (slot as f64 - (n as f64 - 1.0) / 2.0) * pitch(n)
}

/// Colour for `value` of `n`: hue follows height, so a sorted row of any
/// count is the same rainbow.
fn bar_color(value: usize, n: usize) -> Color {
    let hue = 360.0 * value as f32 / n as f32;
    hsl(hue, 1.0, 0.5)
}

/// Note for `value` of `n`: taller bars play higher notes of the
/// pentatonic scale. With more bars than scale notes, neighbouring values
/// share one.
fn bar_note(value: usize, n: usize) -> u8 {
    let degree = value * SCALE_NOTES / n;
    // `degree` is below `SCALE_NOTES`, so the octave fits in a `u8`.
    let octave = (degree / PENTATONIC.len()) as u8;
    LOWEST_NOTE + 12 * octave + PENTATONIC[degree % PENTATONIC.len()]
}

// ---------------------------------------------------------------------------
// Rows
// ---------------------------------------------------------------------------

/// One bar on screen.
struct Bar {
    rect: Handle<Rectangle>,
    /// The bar's own colour.
    color: Signal<Color>,
    /// How brightly it is lit: 0 shows its colour, 1 white. Lighting is
    /// its own signal, so a flash and a change of colour never animate the
    /// same property and can run at once.
    glow: Signal<f64>,
}

impl Bar {
    /// Turns the bar white over `light` and fades it back.
    fn flash(&self, light: Duration) -> Animation {
        chain([
            self.glow.to(1.0).over(light),
            self.glow.to(0.0).over(FADE_TIME),
        ])
    }
}

/// The bars of one sort. Bar `v` always shows value `v`: bars change
/// places, never values.
struct Row {
    bars: Vec<Bar>,
}

impl Row {
    /// Adds a row of `n` bars, each starting as `look` gives it. Hidden
    /// unless `shown`.
    fn new(
        scene: &mut Scene,
        n: usize,
        look: impl Fn(usize) -> Look,
        shown: bool,
    ) -> Self {
        let bars = (0..n)
            .map(|value| {
                let look = look(value);
                let color = signal(look.color);
                let glow = signal(0.0);
                // Anchored at the bottom, so a bar's position depends only
                // on its slot and its height grows up from the baseline.
                let rect = scene.add(
                    Rectangle::new(look.width, look.height)
                        .anchor(anchor::BOTTOM)
                        .position((look.x, FULL_ROW.baseline))
                        .opacity(if shown { 1.0 } else { 0.0 })
                        .fill(computed!((color, glow) => {
                            color.lerp_rect(WHITE, glow as f32)
                        })),
                );
                Bar { rect, color, glow }
            })
            .collect();
        Self { bars }
    }

    fn len(&self) -> usize {
        self.bars.len()
    }

    /// Eases every bar to the look `look` gives it, over [`RESIZE_TIME`].
    fn reshape(&self, look: impl Fn(usize) -> Look) -> Animation {
        let ease = ease::cubic::ease_in_out;
        all(self.bars.iter().enumerate().flat_map(
            |(value, Bar { rect, color, .. })| {
                let look = look(value);
                [
                    rect.position().to((look.x, FULL_ROW.baseline)),
                    rect.width().to(look.width),
                    rect.height().to(look.height),
                    color.to(look.color),
                ]
                .map(|change| change.over(RESIZE_TIME).ease(ease))
            },
        ))
    }

    /// Shows or hides every bar, at once.
    fn show(&self, shown: bool) -> Animation {
        let opacity = if shown { 1.0 } else { 0.0 };
        all(self
            .bars
            .iter()
            .map(|bar| bar.rect.opacity().set(opacity)))
    }

    /// Slides the sorted bars into `order`, left to right.
    fn shuffle(&self, order: &[usize]) -> Animation {
        let n = self.len();
        all(order.iter().enumerate().map(|(slot, &value)| {
            self.bars[value]
                .rect
                .position()
                .to(FULL_ROW.base(slot, n))
                .over(SHUFFLE_TIME)
        }))
    }

    /// Flashes the sorted bars left to right in about [`SWEEP_TIME`]: once
    /// sorted, a climb up the scale. Each fade and note carries on after
    /// the next starts.
    fn sweep(&self, instrument: &Instrument) -> Animation {
        let n = self.len();
        let gap = (SWEEP_TIME / n as u32).min(SWEEP_GAP);
        let every = notes_every(gap);
        flow(
            gap,
            self.bars.iter().enumerate().map(|(value, bar)| {
                let flash = bar.flash(Duration::ZERO);
                if value % every == 0 {
                    let note = instrument
                        .note(bar_note(value, n))
                        .over(NOTE_TIME);
                    all([flash, note])
                } else {
                    flash
                }
            }),
        )
    }
}

/// Where a bar stands and how it looks.
#[derive(Clone, Copy)]
struct Look {
    x: f64,
    width: f64,
    height: f64,
    color: Color,
}

impl Look {
    /// Bar `value` in its own place in a sorted row of `n`.
    fn sorted(value: usize, n: usize) -> Self {
        Self {
            x: slot_x(value, n),
            width: bar_width(n),
            height: FULL_ROW.height(value, n),
            color: bar_color(value, n),
        }
    }

    /// Bar `value` of a sorted row of `fine` bars, drawn as its strip of
    /// the bar it falls within in a sorted row of `coarse` (no more) bars:
    /// that bar's height and colour, and an equal share of its width. The
    /// strips of one coarse bar cover it exactly.
    fn strip(value: usize, fine: usize, coarse: usize) -> Self {
        // The coarse bar whose slot holds this bar's centre.
        let parent = (2 * value + 1) * coarse / (2 * fine);
        // The first fine bar whose centre is in coarse bar `p`'s slot.
        let first = |p: usize| {
            (2 * p * fine).saturating_sub(coarse).div_ceil(2 * coarse)
        };
        let strips = first(parent + 1) - first(parent);
        let whole = Self::sorted(parent, coarse);
        let width = whole.width / strips as f64;
        let left = whole.x - whole.width / 2.0;
        let index = value - first(parent);
        Self {
            x: left + (index as f64 + 0.5) * width,
            width,
            ..whole
        }
    }
}

/// Turns the sorted row `from` into the sorted row `to` and shows the new
/// bar count in `count`. With more bars, each bar splits into strips that
/// ease apart into the new bars; with fewer, neighbouring bars ease
/// together into the bar they become. Either way, each part of the row
/// keeps its colour, and the rows swap where they look the same.
fn change_count(
    from: &Row,
    to: &Row,
    count: Handle<Text>,
) -> Animation {
    let (old, new) = (from.len(), to.len());
    let swap = all([
        from.show(false),
        to.show(true),
        count.set_content(format!("{new} bars")),
    ]);
    if new >= old {
        // `to` starts as strips of `from`'s bars.
        chain([swap, to.reshape(|value| Look::sorted(value, new))])
    } else {
        chain([
            from.reshape(|value| Look::strip(value, old, new)),
            swap,
        ])
    }
}

// ---------------------------------------------------------------------------
// Sorting
// ---------------------------------------------------------------------------

/// One beat: a comparison or read and the swap or move it decided, and
/// the notes of the bars it lit.
#[derive(Default)]
struct Beat {
    animations: Vec<Animation>,
    notes: Vec<u8>,
}

/// Part of a sort's animation: a run of beats, or something the beats
/// wait for, such as the buffer row opening.
enum Piece {
    Beats(Vec<Beat>),
    Step(Animation),
}

impl Piece {
    fn beats(&self) -> usize {
        match self {
            Piece::Beats(beats) => beats.len(),
            Piece::Step(_) => 0,
        }
    }
}

/// The values being sorted and the row that shows them. Sorts call its
/// [`Sorter`] methods, and each call animates what it does. Beats are
/// spaced once the sort is done and its number of beats is known.
struct Bars<'a> {
    instrument: &'a Instrument,
    row: &'a Row,
    /// The value in each main-row slot; `None` while it is in the buffer.
    /// A value is also its bar's index.
    main: Vec<Option<usize>>,
    /// The scratch buffer, as long as the main row and empty between sorts.
    buffer: Vec<Option<usize>>,
    /// Where each bar is.
    at: Vec<Loc>,
    /// Whether the buffer row is open, shrinking the main row.
    split: bool,
    /// The sort's animation so far: finished pieces, then its beats since.
    pieces: Vec<Piece>,
    beats: Vec<Beat>,
    /// The bars lit in the current beat, and whether it has its swap or
    /// move yet.
    lit: Vec<usize>,
    acted: bool,
}

impl<'a> Bars<'a> {
    /// Sorts `row`, whose bars stand in `order` (`order[slot]` is the value
    /// in that slot), playing notes on `instrument`.
    fn new(
        instrument: &'a Instrument,
        row: &'a Row,
        order: &[usize],
    ) -> Self {
        let mut at = vec![Main(0); order.len()];
        for (slot, &value) in order.iter().enumerate() {
            at[value] = Main(slot);
        }
        Self {
            instrument,
            row,
            main: order.iter().copied().map(Some).collect(),
            buffer: vec![None; order.len()],
            at,
            split: false,
            pieces: Vec::new(),
            beats: Vec::new(),
            lit: Vec::new(),
            acted: false,
        }
    }

    fn slot(&mut self, at: Loc) -> &mut Option<usize> {
        match at {
            Main(slot) => &mut self.main[slot],
            Buffer(slot) => &mut self.buffer[slot],
        }
    }

    /// The value at `at`.
    ///
    /// # Panics
    ///
    /// If `at` is empty because its value was moved away.
    #[track_caller]
    fn value(&mut self, at: Loc) -> usize {
        match *self.slot(at) {
            Some(value) => value,
            None => panic!("{at:?} is empty"),
        }
    }

    /// Starts a new beat.
    fn start_beat(&mut self) {
        self.beats.push(Beat::default());
        self.lit.clear();
        self.acted = false;
    }

    /// Adds a swap or move to the current beat, or starts one if it already
    /// has its swap or move.
    fn join_beat(&mut self) {
        if self.beats.is_empty() || self.acted {
            self.start_beat();
        }
        self.acted = true;
    }

    fn beat(&mut self) -> &mut Beat {
        self.beats.last_mut().expect("animations belong to a beat")
    }

    /// Animates `bar` to its place, over `duration`.
    fn moved_to_place(
        &self,
        bar: usize,
        duration: Duration,
    ) -> Animation {
        let (row, slot) = match self.at[bar] {
            Main(slot) if self.split => (MAIN_ROW, slot),
            Main(slot) => (FULL_ROW, slot),
            Buffer(slot) => (BUFFER_ROW, slot),
        };
        let n = self.len();
        let rect = self.row.bars[bar].rect;
        all([
            rect.position().to(row.base(slot, n)).over(duration),
            rect.height().to(row.height(bar, n)).over(duration),
        ])
    }

    /// Animates `bar` to its place in the current beat.
    fn place(&mut self, bar: usize) {
        let animation = self.moved_to_place(bar, MOVE_TIME);
        self.beat().animations.push(animation);
    }

    /// Lights the bar at `at`, if there is one, once per beat, and queues
    /// its note.
    fn light(&mut self, at: Loc) {
        let Some(bar) = *self.slot(at) else {
            return;
        };
        if self.lit.contains(&bar) {
            return;
        }
        self.lit.push(bar);
        let flash = self.row.bars[bar].flash(LIGHT_TIME);
        let note = bar_note(bar, self.len());
        let beat = self.beat();
        beat.animations.push(flash);
        beat.notes.push(note);
    }

    /// Ends the beats so far, so what follows waits for them.
    fn end_beats(&mut self) {
        if !self.beats.is_empty() {
            let beats = std::mem::take(&mut self.beats);
            self.pieces.push(Piece::Beats(beats));
        }
    }

    /// Opens or closes the buffer row below the main row.
    fn set_split(&mut self, split: bool) {
        self.end_beats();
        self.split = split;
        let moves = (0..self.len())
            .map(|bar| self.moved_to_place(bar, SPLIT_TIME));
        self.pieces.push(Piece::Step(all(moves)));
    }

    /// Whether the values are sorted and every bar is in its value's slot.
    fn is_sorted(&self) -> bool {
        self.main.iter().enumerate().all(|(slot, &value)| {
            value == Some(slot) && self.at[slot] == Main(slot)
        })
    }

    /// The animation of the sort just run, closing the buffer row if it
    /// opened. Beats are spaced so the sort takes about [`sort_time`], and
    /// never more than [`BEAT`] apart.
    fn finish(mut self) -> Animation {
        self.end_beats();
        if self.split {
            self.set_split(false);
        }
        let beats: usize = self.pieces.iter().map(Piece::beats).sum();
        let beat =
            (sort_time(self.len()) / beats.max(1) as u32).min(BEAT);
        // Counted over the whole sort, so the buffer row opening doesn't
        // restart it.
        let every = notes_every(beat);
        let mut index = 0;
        let instrument = self.instrument;
        let mut timed = |Beat {
                             mut animations,
                             notes,
                         }: Beat| {
            if index % every == 0 {
                animations.extend(notes.into_iter().map(|note| {
                    instrument.note(note).over(NOTE_TIME)
                }));
            }
            index += 1;
            // Beats come faster than fades and moves finish, so a beat
            // takes over a bar from where the last one left it: a bar lit
            // again mid-fade lights up from there, and a bar moved again
            // mid-slide turns towards its new place. Notes always ring out.
            all(animations).interrupt()
        };
        chain(self.pieces.into_iter().map(|piece| match piece {
            Piece::Step(animation) => animation,
            Piece::Beats(beats) => {
                flow(beat, beats.into_iter().map(&mut timed))
            }
        }))
    }
}

/// Sorts call these, and each call animates what it does.
impl Sorter for Bars<'_> {
    fn len(&self) -> usize {
        self.main.len()
    }

    /// Starts a beat that lights both bars.
    #[track_caller]
    fn less(&mut self, i: usize, j: usize) -> bool {
        self.start_beat();
        self.light(Main(i));
        self.light(Main(j));
        self.value(Main(i)) < self.value(Main(j))
    }

    /// Starts a beat that lights the bar.
    #[track_caller]
    fn read(&mut self, at: Loc) -> usize {
        self.start_beat();
        self.light(at);
        self.value(at)
    }

    /// The two bars slide to each other's slots.
    fn swap(&mut self, i: usize, j: usize) {
        if i == j {
            return;
        }
        self.main.swap(i, j);
        self.join_beat();
        for slot in [i, j] {
            let bar = self.main[slot].expect("swapped an empty slot");
            self.at[bar] = Main(slot);
            self.place(bar);
        }
    }

    /// The bar drops into the buffer row or rises back into the main row.
    /// The first move of a sort opens the buffer row.
    ///
    /// # Panics
    ///
    /// If `from` is empty or `to` isn't.
    #[track_caller]
    fn move_value(&mut self, from: Loc, to: Loc) {
        let value = self.value(from);
        if self.slot(to).is_some() {
            panic!("{to:?} is not empty");
        }
        *self.slot(from) = None;
        *self.slot(to) = Some(value);
        if !self.split {
            // The comparison or read that chose this move waits for the
            // row to open, so it lights and sounds with its move.
            let deciding =
                if self.acted { None } else { self.beats.pop() };
            self.set_split(true);
            self.beats.extend(deciding);
        }
        self.join_beat();
        self.at[value] = to;
        self.place(value);
        self.light(to);
    }
}

// ---------------------------------------------------------------------------
// The scene
// ---------------------------------------------------------------------------

/// Builds the scene, playing each lit bar's note on `instrument`.
pub fn build_animation(instrument: &Instrument) -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(Color::from_rgb8(12, 15, 23));
    // Every move uses these unless it says otherwise. Ease-out starts at
    // full speed: an interrupted slide restarts from rest, so with an
    // ease-in curve a bar that keeps moving would barely move until its
    // last beat, then rush the whole way.
    scene.defaults(MOVE_TIME, ease::cubic::ease_out);

    let title = scene.add(
        Text::new(SORTS[0].0.name)
            .position((-SPREAD / 2.0, 320.0))
            .font_size(28.0)
            .fill(WHITE),
    );
    let count = scene.add(
        Text::new(format!("{} bars", SORTS[0].1))
            .position((-SPREAD / 2.0, 288.0))
            .font_size(14.0)
            .fill(WHITE),
    );

    let mut rng = SplitMix64(SEED);
    let mut steps = Vec::new();
    let mut previous: Option<Row> = None;
    for &(algorithm, n) in SORTS {
        // A row with more bars than the last starts as strips of its
        // bars, to split apart from there.
        let row = match &previous {
            Some(last) if last.len() < n => Row::new(
                &mut scene,
                n,
                |value| Look::strip(value, n, last.len()),
                false,
            ),
            _ => Row::new(
                &mut scene,
                n,
                |value| Look::sorted(value, n),
                previous.is_none(),
            ),
        };
        steps.push(marker(algorithm.name));
        if let Some(previous) = &previous {
            steps.push(change_count(previous, &row, count));
        }

        // A bar's value is its rank: 0 is the shortest, `n - 1` the
        // tallest. `order[slot]` is the value in that slot, left to right.
        let mut order: Vec<usize> = (0..n).collect();
        rng.shuffle(&mut order);
        steps.push(title.set_content("Shuffling"));
        steps.push(row.shuffle(&order));

        steps.push(title.set_content(algorithm.name));
        steps.push(wait(PAUSE_BEFORE));
        let mut bars = Bars::new(instrument, &row, &order);
        (algorithm.sort)(&mut bars);
        debug_assert!(
            bars.is_sorted(),
            "{} left bars unsorted",
            algorithm.name
        );
        steps.push(bars.finish());
        steps.push(wait(ms(200)));
        steps.push(row.sweep(instrument));
        steps.push(wait(PAUSE_AFTER));
        previous = Some(row);
    }
    scene.compile(steps)
}

/// A soft sine: a quick attack, then it settles to 40% while held and
/// fades over 100 ms once released. Scaled down because many notes
/// overlap.
pub fn sine_instrument() -> Instrument {
    Instrument::synth(|hz| {
        VOLUME * (sine_hz(hz) * adsr_live(0.005, 0.05, 0.4, 0.1))
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    Window::new(
        "MotionGfx | Sorting, a bar count per algorithm",
        (1280.0, 720.0),
    )
    .audio()
    .run(build_animation(&sine_instrument()))?;
    Ok(())
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation(&sine_instrument()));
}
