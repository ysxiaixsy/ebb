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
