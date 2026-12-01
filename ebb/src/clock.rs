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
}
