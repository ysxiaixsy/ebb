//! Where we are in the pump cycle.
//!
//! This module is plain Rust with no plugin framework code, so it can be unit
//! tested without a host.
//!
//! In host sync the position comes straight from the host's song position,
//! recomputed every block. Nothing is accumulated, so when FL Studio loops or
//! jumps, the pump follows on its own. While the host is stopped, the clock
//! keeps counting by itself so you can still hear the effect.

/// Tempo used when the host does not report one.
pub const FALLBACK_TEMPO: f64 = 120.0;

/// The free-running position wraps at this many beats. It is a multiple of
/// every cycle length (1/16 note up to 4 bars), so wrapping never moves the
/// phase. It only stops the number from growing forever.
const FREE_RUN_WRAP_BEATS: f64 = 64.0;

/// What the host tells us about playback, once per block.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HostTransport {
    /// Whether the host is playing.
    pub playing: bool,
    /// Tempo in beats (quarter notes) per minute, if the host reports it.
    pub tempo: Option<f64>,
    /// Song position at the start of the block, in quarter notes.
    pub pos_beats: Option<f64>,
}

/// Follows the host's song position, or runs by itself while the host is
/// stopped.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostClock {
    /// Our own position in beats, used while the host is stopped.
    free_beats: f64,
}

/// The position of every sample in one block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockPosition {
    /// Position of the block's first sample, in beats.
    start_beats: f64,
    /// How far one sample moves, in beats.
    beats_per_sample: f64,
}

impl HostClock {
    /// Starts the free-running position at zero again.
    pub fn reset(&mut self) {
        self.free_beats = 0.0;
    }

    /// Works out where this block starts and how fast it moves.
    ///
    /// Call once at the start of every block.
    pub fn begin_block(
        &mut self,
        transport: HostTransport,
        sample_rate: f32,
        num_samples: usize,
    ) -> BlockPosition {
        let tempo = transport
            .tempo
            .filter(|tempo| tempo.is_finite() && *tempo > 0.0)
            .unwrap_or(FALLBACK_TEMPO);
        let beats_per_sample = tempo / 60.0 / f64::from(sample_rate);

        let start_beats = match (transport.playing, transport.pos_beats) {
            (true, Some(pos_beats)) => pos_beats,
            _ => self.free_beats,
        };

        // Free-running picks up wherever this block ends. If the host stops,
        // the pump carries on from the same spot instead of jumping.
        let end_beats = start_beats + beats_per_sample * num_samples as f64;
        self.free_beats = end_beats.rem_euclid(FREE_RUN_WRAP_BEATS);

        BlockPosition {
            start_beats,
            beats_per_sample,
        }
    }
}

impl BlockPosition {
    /// The phase of sample `n` of the block, in `0.0..1.0`.
    ///
    /// `cycle_beats` is the cycle length in quarter notes. `offset` slides the
    /// curve in time, as a fraction of the cycle: positive is later.
    pub fn phase(&self, n: usize, cycle_beats: f64, offset: f64) -> f32 {
        let beats = self.start_beats + self.beats_per_sample * n as f64;
        let phase = (beats / cycle_beats - offset).rem_euclid(1.0) as f32;

        // Rounding can land exactly on 1.0, which is the start of the next
        // cycle.
        if phase >= 1.0 { 0.0 } else { phase }
    }
}

/// What the trigger clock says to play on one sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TriggerState {
    /// No curve is running: before the first trigger, or after the curve
    /// played through once. Play the curve's end value (normally full volume).
    Idle,
    /// A trigger arrived and a positive offset delays the curve: keep the gain
    /// where it is.
    Waiting,
    /// The curve is running: play it at this phase (0 to 1).
    Playing(f32),
}

/// The cycle position in the trigger modes (Audio and MIDI): a trigger starts
/// the curve, which plays through once and then stops.
///
/// Rules (from the product spec):
/// - A trigger only counts if at least `holdoff` samples passed since the last
///   one that counted. The first trigger always counts.
/// - Offset `o` (a fraction of the cycle, -0.5 to 0.5): if `o > 0`, wait
///   `o * cycle_samples` samples after the trigger, then start at phase 0; if
///   `o < 0`, start at once at phase `-o` (the start of the curve is skipped);
///   if `o == 0`, start at once at phase 0.
/// - A trigger during the wait cancels the wait and starts a new one.
/// - While playing, the phase moves `1 / cycle_samples` per sample. When it
///   reaches 1 the curve stops (Idle). The curve does not loop.
#[derive(Clone, Copy, Debug, Default)]
pub struct TriggerClock {
    /// Where the curve is.
    run: Run,
    /// Samples since the last trigger that counted. `None` until the first
    /// one, so the first trigger always counts.
    since_trigger: Option<u64>,
}

/// The inner state of [`TriggerClock`].
#[derive(Clone, Copy, Debug, Default)]
enum Run {
    /// No curve is running.
    #[default]
    Idle,
    /// A positive offset delays the curve: this many more samples to wait.
    Waiting { remaining: u64 },
    /// The curve is running. The phase is `base + elapsed / cycle`. Counting
    /// samples instead of adding up small steps keeps the end exact. When the
    /// cycle length changes (a tempo change), `base` takes the phase reached
    /// so far and the count starts again.
    Playing { base: f64, elapsed: u64, cycle: f64 },
}

/// The largest `f32` below 1. A phase close to 1 can round up to 1.0 when
/// it becomes an `f32`; it is held here instead.
const LAST_PHASE: f32 = 1.0 - f32::EPSILON / 2.0;

impl TriggerClock {
    /// Back to Idle, as if no trigger ever came.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// A trigger on the current sample. Call it before [`TriggerClock::tick`]
    /// for that sample. `holdoff` is the minimum distance to the previous
    /// counted trigger, in samples.
    pub fn trigger(&mut self, holdoff: u32, offset: f64, cycle_samples: f64) {
        if let Some(since) = self.since_trigger
            && since < u64::from(holdoff)
        {
            return;
        }
        self.since_trigger = Some(0);

        let cycle = sane_cycle(cycle_samples);
        let offset = if offset.is_nan() {
            0.0
        } else {
            offset.clamp(-0.5, 0.5)
        };

        self.run = if offset > 0.0 {
            // A float-to-integer `as` saturates, it never panics.
            Run::Waiting {
                remaining: (offset * cycle).round() as u64,
            }
        } else {
            Run::Playing {
                base: if offset < 0.0 { -offset } else { 0.0 },
                elapsed: 0,
                cycle,
            }
        };
    }

    /// What to play on the current sample; then moves on to the next sample.
    /// Call it exactly once per sample. A trigger on this sample (via
    /// [`TriggerClock::trigger`]) plays phase 0 (or the skipped-to phase) on
    /// this very sample.
    pub fn tick(&mut self, cycle_samples: f64) -> TriggerState {
        self.since_trigger = self.since_trigger.map(|since| since.saturating_add(1));

        let cycle = sane_cycle(cycle_samples);

        if let Run::Waiting { remaining } = self.run {
            if remaining > 0 {
                self.run = Run::Waiting {
                    remaining: remaining - 1,
                };
                return TriggerState::Waiting;
            }
            // The wait is over: the curve starts on this sample.
            self.run = Run::Playing {
                base: 0.0,
                elapsed: 0,
                cycle,
            };
        }

        match self.run {
            Run::Idle | Run::Waiting { .. } => TriggerState::Idle,
            Run::Playing {
                mut base,
                mut elapsed,
                cycle: old_cycle,
            } => {
                if cycle != old_cycle {
                    base += elapsed as f64 / old_cycle;
                    elapsed = 0;
                }
                let phase = base + elapsed as f64 / cycle;

                if phase.is_nan() || phase >= 1.0 {
                    self.run = Run::Idle;
                    return TriggerState::Idle;
                }

                self.run = Run::Playing {
                    base,
                    elapsed: elapsed.saturating_add(1),
                    cycle,
                };
                TriggerState::Playing((phase as f32).clamp(0.0, LAST_PHASE))
            }
        }
    }
}

/// The length of one cycle in samples, for the trigger modes. `tempo` falls
/// back to [`FALLBACK_TEMPO`] like in host sync. Never less than 1.
pub fn cycle_samples(cycle_beats: f64, tempo: Option<f64>, sample_rate: f32) -> f64 {
    let tempo = tempo
        .filter(|tempo| tempo.is_finite() && *tempo > 0.0)
        .unwrap_or(FALLBACK_TEMPO);
    sane_cycle(cycle_beats * 60.0 / tempo * f64::from(sample_rate))
}

/// A usable cycle length: finite and at least one sample. Anything else
/// (NaN, infinite, zero, negative, below 1) becomes 1.
fn sane_cycle(cycle_samples: f64) -> f64 {
    if cycle_samples.is_finite() && cycle_samples >= 1.0 {
        cycle_samples
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn playing_at(pos_beats: f64, tempo: f64) -> HostTransport {
        HostTransport {
            playing: true,
            tempo: Some(tempo),
            pos_beats: Some(pos_beats),
        }
    }

    fn stopped(tempo: Option<f64>) -> HostTransport {
        HostTransport {
            playing: false,
            tempo,
            pos_beats: Some(42.0),
        }
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn phase_follows_the_song_position() {
        let mut clock = HostClock::default();
        for (pos, expected) in [(0.0, 0.0), (0.5, 0.5), (3.25, 0.25), (17.75, 0.75)] {
            let block = clock.begin_block(playing_at(pos, 128.0), SR, 512);
            assert_close(block.phase(0, 1.0, 0.0), expected);
        }
    }

    #[test]
    fn phase_moves_forward_sample_by_sample() {
        let mut clock = HostClock::default();
        // 120 BPM is 2 beats per second: 24 000 samples per beat at 48 kHz.
        let block = clock.begin_block(playing_at(0.0, 120.0), SR, 48_000);
        assert_close(block.phase(6_000, 1.0, 0.0), 0.25);
        assert_close(block.phase(12_000, 1.0, 0.0), 0.5);
        // Two beats into a four-beat cycle is half way.
        assert_close(block.phase(48_000, 4.0, 0.0), 0.5);
    }

    #[test]
    fn phase_wraps_at_the_cycle_boundary() {
        let mut clock = HostClock::default();
        // Start just before beat 1. The block crosses into the next cycle.
        let block = clock.begin_block(playing_at(0.99, 120.0), SR, 512);
        let before = block.phase(0, 1.0, 0.0);
        let after = block.phase(480, 1.0, 0.0); // 480 samples = 0.02 beats

        assert_close(before, 0.99);
        assert_close(after, 0.01);
    }

    #[test]
    fn phase_stays_below_one() {
        let mut clock = HostClock::default();
        let block = clock.begin_block(playing_at(-1e-17, 120.0), SR, 512);
        for n in 0..512 {
            let phase = block.phase(n, 1.0, 0.0);
            assert!((0.0..1.0).contains(&phase), "phase {phase} at sample {n}");
        }
    }

    #[test]
    fn a_loop_jump_lands_on_the_right_phase() {
        let mut clock = HostClock::default();
        // Playing near the end of an 8-beat loop...
        let before_jump = clock.begin_block(playing_at(7.75, 128.0), SR, 512);
        assert_close(before_jump.phase(0, 1.0, 0.0), 0.75);
        // ...then FL jumps back to the loop start. Nothing carries over.
        let after_jump = clock.begin_block(playing_at(0.0, 128.0), SR, 512);
        assert_close(after_jump.phase(0, 1.0, 0.0), 0.0);
    }

    #[test]
    fn a_loop_jump_with_a_long_cycle_follows_the_song_position() {
        let mut clock = HostClock::default();
        // A 4-bar (16-beat) cycle inside a loop from beat 4 to beat 12. The
        // loop is shorter than the cycle, so the jump lands mid-cycle.
        let before_jump = clock.begin_block(playing_at(11.75, 128.0), SR, 512);
        assert_close(before_jump.phase(0, 16.0, 0.0), 11.75 / 16.0);

        let after_jump = clock.begin_block(playing_at(4.0, 128.0), SR, 512);
        assert_close(after_jump.phase(0, 16.0, 0.0), 0.25);
    }

    #[test]
    fn phase_wraps_inside_a_block_with_an_offset() {
        let mut clock = HostClock::default();
        // With a quarter-cycle offset, the new cycle starts at beat 0.25.
        // The block starts at beat 0.2 and crosses it.
        let block = clock.begin_block(playing_at(0.2, 120.0), SR, 4_800);
        assert_close(block.phase(0, 1.0, 0.25), 0.95);
        // 2 400 samples at 120 BPM and 48 kHz is 0.1 beats: now at beat 0.3.
        assert_close(block.phase(2_400, 1.0, 0.25), 0.05);
    }

    #[test]
    fn positive_offset_moves_the_curve_later() {
        let mut clock = HostClock::default();
        // With a quarter-cycle offset, the cycle starts a quarter beat late.
        let block = clock.begin_block(playing_at(0.25, 120.0), SR, 512);
        assert_close(block.phase(0, 1.0, 0.25), 0.0);

        let block = clock.begin_block(playing_at(0.1, 120.0), SR, 512);
        assert_close(block.phase(0, 1.0, 0.25), 0.85);
    }

    #[test]
    fn negative_offset_moves_the_curve_earlier() {
        let mut clock = HostClock::default();
        let block = clock.begin_block(playing_at(0.0, 120.0), SR, 512);
        assert_close(block.phase(0, 1.0, -0.25), 0.25);
    }

    #[test]
    fn a_negative_song_position_still_gives_a_valid_phase() {
        let mut clock = HostClock::default();
        let block = clock.begin_block(playing_at(-0.25, 120.0), SR, 512);
        assert_close(block.phase(0, 1.0, 0.0), 0.75);
    }

    #[test]
    fn stopped_host_free_runs_from_block_to_block() {
        let mut clock = HostClock::default();
        let first = clock.begin_block(stopped(Some(120.0)), SR, 6_000);
        let second = clock.begin_block(stopped(Some(120.0)), SR, 6_000);

        // The song position is ignored while stopped.
        assert_close(first.phase(0, 1.0, 0.0), 0.0);
        // 6 000 samples at 120 BPM and 48 kHz is a quarter beat.
        assert_close(second.phase(0, 1.0, 0.0), 0.25);
    }

    #[test]
    fn stopping_carries_on_from_the_same_spot() {
        let mut clock = HostClock::default();
        let playing = clock.begin_block(playing_at(10.5, 120.0), SR, 512);
        let stopped = clock.begin_block(stopped(Some(120.0)), SR, 512);

        assert_close(stopped.phase(0, 1.0, 0.0), playing.phase(512, 1.0, 0.0));
    }

    #[test]
    fn free_run_wrap_keeps_the_phase_of_the_longest_cycle() {
        let mut clock = HostClock::default();
        // Play past the free-run wrap point, then stop. A 16-beat cycle must
        // carry on from the same phase.
        let playing = clock.begin_block(playing_at(63.9, 120.0), SR, 4_800);
        let stopped = clock.begin_block(stopped(Some(120.0)), SR, 512);

        assert_close(stopped.phase(0, 16.0, 0.0), playing.phase(4_800, 16.0, 0.0));
    }

    #[test]
    fn missing_or_broken_tempo_falls_back_to_120_bpm() {
        for tempo in [None, Some(0.0), Some(-10.0), Some(f64::NAN)] {
            let mut clock = HostClock::default();
            let block = clock.begin_block(stopped(tempo), SR, 512);
            // 12 000 samples at 120 BPM and 48 kHz is half a beat.
            assert_close(block.phase(12_000, 1.0, 0.0), 0.5);
        }
    }

    #[test]
    fn reset_starts_free_running_from_zero() {
        let mut clock = HostClock::default();
        clock.begin_block(stopped(Some(120.0)), SR, 6_000);
        clock.reset();
        let block = clock.begin_block(stopped(Some(120.0)), SR, 512);
        assert_close(block.phase(0, 1.0, 0.0), 0.0);
    }

    /// Ticks `n` samples and returns the last state.
    fn tick_n(clock: &mut TriggerClock, n: usize, cycle: f64) -> TriggerState {
        let mut state = TriggerState::Idle;
        for _ in 0..n {
            state = clock.tick(cycle);
        }
        state
    }

    fn assert_playing(state: TriggerState, expected: f32) {
        match state {
            TriggerState::Playing(phase) => assert_close(phase, expected),
            other => panic!("expected Playing({expected}), got {other:?}"),
        }
    }

    #[test]
    fn trigger_clock_is_idle_before_any_trigger() {
        let mut clock = TriggerClock::default();
        for _ in 0..1_000 {
            assert_eq!(clock.tick(100.0), TriggerState::Idle);
        }
    }

    #[test]
    fn a_trigger_plays_from_zero_on_the_same_sample() {
        let mut clock = TriggerClock::default();
        clock.trigger(0, 0.0, 100.0);
        assert_eq!(clock.tick(100.0), TriggerState::Playing(0.0));
        // Samples 1 to 49 move on; sample 50 is half way.
        tick_n(&mut clock, 49, 100.0);
        assert_playing(clock.tick(100.0), 0.5);
    }

    #[test]
    fn the_curve_plays_once_and_stops() {
        let mut clock = TriggerClock::default();
        clock.trigger(0, 0.0, 100.0);
        for n in 0..100 {
            match clock.tick(100.0) {
                TriggerState::Playing(phase) => {
                    assert!((0.0..1.0).contains(&phase), "phase {phase} at {n}");
                    assert_close(phase, n as f32 / 100.0);
                }
                other => panic!("expected Playing at sample {n}, got {other:?}"),
            }
        }
        // Exactly 100 samples played: the curve does not loop.
        for _ in 0..500 {
            assert_eq!(clock.tick(100.0), TriggerState::Idle);
        }
    }

    #[test]
    fn a_long_odd_cycle_still_ends_after_exactly_its_length() {
        let cycle = cycle_samples(16.0, Some(97.0), 44_100.0);
        let whole = cycle.ceil() as usize;
        let mut clock = TriggerClock::default();
        clock.trigger(0, 0.0, cycle);
        for n in 0..whole {
            let state = clock.tick(cycle);
            assert!(
                matches!(state, TriggerState::Playing(p) if (0.0..1.0).contains(&p)),
                "sample {n}: {state:?}"
            );
        }
        assert_eq!(clock.tick(cycle), TriggerState::Idle);
    }

    #[test]
    fn holdoff_ignores_a_trigger_too_soon() {
        let mut clock = TriggerClock::default();
        clock.trigger(100, 0.0, 1_000.0);
        tick_n(&mut clock, 99, 1_000.0);
        // 99 samples after the first trigger: too soon, the curve carries on.
        clock.trigger(100, 0.0, 1_000.0);
        assert_playing(clock.tick(1_000.0), 0.099);
    }

    #[test]
    fn holdoff_accepts_a_trigger_once_enough_samples_passed() {
        let mut clock = TriggerClock::default();
        clock.trigger(100, 0.0, 1_000.0);
        tick_n(&mut clock, 100, 1_000.0);
        clock.trigger(100, 0.0, 1_000.0);
        assert_eq!(clock.tick(1_000.0), TriggerState::Playing(0.0));
    }

    #[test]
    fn an_ignored_trigger_does_not_restart_the_holdoff() {
        let mut clock = TriggerClock::default();
        clock.trigger(100, 0.0, 1_000.0);
        tick_n(&mut clock, 50, 1_000.0);
        clock.trigger(100, 0.0, 1_000.0); // ignored
        tick_n(&mut clock, 50, 1_000.0);
        // 100 samples after the counted one: this trigger counts.
        clock.trigger(100, 0.0, 1_000.0);
        assert_eq!(clock.tick(1_000.0), TriggerState::Playing(0.0));
    }

    #[test]
    fn a_retrigger_mid_curve_restarts_at_zero() {
        let mut clock = TriggerClock::default();
        clock.trigger(0, 0.0, 100.0);
        tick_n(&mut clock, 60, 100.0);
        clock.trigger(0, 0.0, 100.0);
        assert_eq!(clock.tick(100.0), TriggerState::Playing(0.0));
        // And it plays a full cycle again from there.
        assert_playing(tick_n(&mut clock, 99, 100.0), 0.99);
        assert_eq!(clock.tick(100.0), TriggerState::Idle);
    }

    #[test]
    fn positive_offset_waits_then_plays_from_zero() {
        let mut clock = TriggerClock::default();
        // A quarter of a 100-sample cycle: wait 25 samples.
        clock.trigger(0, 0.25, 100.0);
        for n in 0..25 {
            assert_eq!(clock.tick(100.0), TriggerState::Waiting, "sample {n}");
        }
        assert_eq!(clock.tick(100.0), TriggerState::Playing(0.0));
        assert_playing(tick_n(&mut clock, 99, 100.0), 0.99);
        assert_eq!(clock.tick(100.0), TriggerState::Idle);
    }

    #[test]
    fn positive_offset_rounds_the_wait_to_whole_samples() {
        let mut clock = TriggerClock::default();
        // 0.1 * 33 = 3.3, rounded to 3 samples.
        clock.trigger(0, 0.1, 33.0);
        assert_eq!(tick_n(&mut clock, 3, 33.0), TriggerState::Waiting);
        assert_eq!(clock.tick(33.0), TriggerState::Playing(0.0));
    }

    #[test]
    fn negative_offset_starts_at_once_part_way_in() {
        let mut clock = TriggerClock::default();
        clock.trigger(0, -0.25, 100.0);
        assert_playing(clock.tick(100.0), 0.25);
        // The skipped start shortens the curve: 75 samples in all.
        assert_playing(tick_n(&mut clock, 74, 100.0), 0.99);
        assert_eq!(clock.tick(100.0), TriggerState::Idle);
    }

    #[test]
    fn offset_is_clamped_to_half_a_cycle() {
        let mut clock = TriggerClock::default();
        clock.trigger(0, -3.0, 100.0);
        assert_playing(clock.tick(100.0), 0.5);

        let mut clock = TriggerClock::default();
        clock.trigger(0, 3.0, 100.0);
        assert_eq!(tick_n(&mut clock, 50, 100.0), TriggerState::Waiting);
        assert_eq!(clock.tick(100.0), TriggerState::Playing(0.0));
    }

    #[test]
    fn a_trigger_during_the_wait_restarts_the_wait() {
        let mut clock = TriggerClock::default();
        clock.trigger(0, 0.25, 100.0);
        tick_n(&mut clock, 20, 100.0);
        clock.trigger(0, 0.25, 100.0);
        // A fresh 25-sample wait, not the 5 left over from the first one.
        assert_eq!(tick_n(&mut clock, 25, 100.0), TriggerState::Waiting);
        assert_eq!(clock.tick(100.0), TriggerState::Playing(0.0));
    }

    #[test]
    fn a_trigger_too_soon_during_the_wait_is_ignored() {
        let mut clock = TriggerClock::default();
        clock.trigger(100, 0.25, 100.0);
        tick_n(&mut clock, 20, 100.0);
        clock.trigger(100, 0.25, 100.0);
        assert_eq!(tick_n(&mut clock, 5, 100.0), TriggerState::Waiting);
        assert_eq!(clock.tick(100.0), TriggerState::Playing(0.0));
    }

    #[test]
    fn trigger_clock_reset_goes_back_to_idle_and_forgets_the_holdoff() {
        let mut clock = TriggerClock::default();
        clock.trigger(1_000, 0.0, 100.0);
        tick_n(&mut clock, 10, 100.0);
        clock.reset();
        assert_eq!(clock.tick(100.0), TriggerState::Idle);
        // The holdoff starts over: the next trigger is a first one.
        clock.trigger(1_000, 0.0, 100.0);
        assert_eq!(clock.tick(100.0), TriggerState::Playing(0.0));
    }

    #[test]
    fn cycle_samples_follows_tempo_and_note_length() {
        // 120 BPM at 48 kHz: 24 000 samples per beat.
        assert_eq!(cycle_samples(1.0, Some(120.0), SR), 24_000.0);
        assert_eq!(cycle_samples(4.0, Some(120.0), SR), 96_000.0);
        // 128 BPM: 22 500 samples per beat.
        assert_eq!(cycle_samples(1.0, Some(128.0), SR), 22_500.0);
        assert_eq!(cycle_samples(4.0, Some(128.0), SR), 90_000.0);
    }

    #[test]
    fn cycle_samples_falls_back_to_120_bpm() {
        for tempo in [
            None,
            Some(0.0),
            Some(-10.0),
            Some(f64::NAN),
            Some(f64::INFINITY),
        ] {
            assert_eq!(cycle_samples(1.0, tempo, SR), 24_000.0, "tempo {tempo:?}");
        }
    }

    #[test]
    fn cycle_samples_is_never_below_one_or_broken() {
        let cases = [
            (0.0, Some(120.0), SR),
            (-1.0, Some(120.0), SR),
            (f64::NAN, Some(120.0), SR),
            (f64::INFINITY, Some(120.0), SR),
            (1e-9, Some(120.0), SR),
            (1.0, Some(1e-300), SR),
            (1.0, Some(120.0), 0.0),
            (1.0, Some(120.0), f32::NAN),
            (1.0, Some(120.0), f32::INFINITY),
        ];
        for (beats, tempo, rate) in cases {
            let samples = cycle_samples(beats, tempo, rate);
            assert!(
                samples.is_finite() && samples >= 1.0,
                "{beats}, {tempo:?}, {rate}: {samples}"
            );
        }
    }

    #[test]
    fn trigger_clock_survives_broken_inputs() {
        let weird = [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            0.0,
            -5.0,
            0.5,
            1e300,
            -1e300,
        ];
        for &cycle in &weird {
            for &offset in &weird {
                let mut clock = TriggerClock::default();
                clock.trigger(0, offset, cycle);
                for n in 0..10 {
                    if n == 4 {
                        clock.trigger(u32::MAX, offset, cycle);
                    }
                    if let TriggerState::Playing(phase) = clock.tick(cycle) {
                        assert!(
                            (0.0..1.0).contains(&phase),
                            "cycle {cycle}, offset {offset}: phase {phase}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_broken_cycle_plays_a_one_sample_curve() {
        for cycle in [f64::NAN, 0.0, -1.0, f64::INFINITY] {
            let mut clock = TriggerClock::default();
            clock.trigger(0, f64::NAN, cycle);
            assert_eq!(clock.tick(cycle), TriggerState::Playing(0.0));
            assert_eq!(clock.tick(cycle), TriggerState::Idle);
        }
    }

    #[test]
    fn a_tempo_change_mid_curve_keeps_the_phase_reached() {
        let mut clock = TriggerClock::default();
        clock.trigger(0, 0.0, 100.0);
        tick_n(&mut clock, 50, 100.0);
        // Half way, the cycle doubles: the phase carries on from 0.5, slower.
        assert_playing(clock.tick(200.0), 0.5);
        assert_playing(tick_n(&mut clock, 50, 200.0), 0.75);
        assert_eq!(tick_n(&mut clock, 50, 200.0), TriggerState::Idle);
    }

    #[test]
    fn a_phase_that_rounds_to_one_stays_below_one() {
        let mut clock = TriggerClock::default();
        // The last sample of a huge cycle is 1 - 1e-12: an f32 rounds it to 1.
        let cycle = 1e12;
        clock.run = Run::Playing {
            base: 0.0,
            elapsed: 1e12 as u64 - 1,
            cycle,
        };
        match clock.tick(cycle) {
            TriggerState::Playing(phase) => assert!(phase < 1.0, "phase {phase}"),
            other => panic!("expected Playing, got {other:?}"),
        }
        assert_eq!(clock.tick(cycle), TriggerState::Idle);
    }
}
