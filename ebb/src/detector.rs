//! The audio trigger: notices when a hit (usually a kick) arrives.
//!
//! This module is plain Rust with no plugin framework code, so it can be unit
//! tested without a host.
//!
//! It follows the loudness of the incoming signal with an envelope: it jumps
//! up at once on a loud sample and falls back over about 10 ms. A hit is the
//! moment the envelope rises above the threshold. After that, the detector
//! waits until the envelope falls 6 dB below the threshold before it can fire
//! again, so one kick, with its ringing tail, gives exactly one trigger.

/// How fast the envelope falls back, as a time constant.
pub const RELEASE_MS: f32 = 10.0;

/// `10^(-6 / 20)`: the re-arm level (6 dB down) as a fraction of the threshold.
/// Written out because `powf` cannot run in a constant. A test checks it.
const REARM_RATIO: f32 = 0.501_187_2;

/// Below this the envelope snaps to 0, so it never lingers as a denormal
/// number (which is very slow for the CPU to compute with).
const ENVELOPE_FLOOR: f32 = 1e-9;

/// Sample rate used until the host tells us the real one.
const DEFAULT_SAMPLE_RATE: f32 = 44_100.0;

/// Follows a signal's loudness and reports when a hit starts.
#[derive(Clone, Copy, Debug)]
pub struct Detector {
    envelope: f32,
    armed: bool,
    /// Fraction of the envelope kept per sample while it falls.
    release_coef: f32,
}

impl Detector {
    /// A detector at rest, armed, for 44.1 kHz until `set_sample_rate`.
    pub fn new() -> Self {
        Self {
            envelope: 0.0,
            armed: true,
            release_coef: release_coef(DEFAULT_SAMPLE_RATE),
        }
    }

    /// Sets the release speed for this sample rate. A rate that is not a
    /// positive, finite number is ignored.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        if sample_rate.is_finite() && sample_rate > 0.0 {
            self.release_coef = release_coef(sample_rate);
        }
    }

    /// Back to rest: envelope 0, armed.
    pub fn reset(&mut self) {
        self.envelope = 0.0;
        self.armed = true;
    }

    /// Feeds one sample. `level` is the sample's loudness as a linear gain
    /// (for stereo, the larger of |L| and |R|). `threshold` is a linear gain
    /// too. Returns true on the sample where a hit starts.
    ///
    /// A level that is NaN, infinite or negative counts as silence. A
    /// threshold that is NaN, zero or negative never fires.
    ///
    /// Real-time safe: no allocation, never panics.
    pub fn process(&mut self, level: f32, threshold: f32) -> bool {
        let level = if level.is_finite() && level > 0.0 {
            level
        } else {
            0.0
        };

        // Instant attack, exponential release, but never below the level of
        // the sample we are looking at.
        self.envelope = if level > self.envelope {
            level
        } else {
            (self.envelope * self.release_coef).max(level)
        };
        if self.envelope < ENVELOPE_FLOOR {
            self.envelope = 0.0;
        }

        // No usable threshold: follow the signal but never fire.
        if threshold.is_nan() || threshold <= 0.0 {
            return false;
        }

        if self.armed {
            if self.envelope > threshold {
                self.armed = false;
                return true;
            }
        } else if self.envelope < threshold * REARM_RATIO {
            self.armed = true;
        }
        false
    }
}

impl Default for Detector {
    fn default() -> Self {
        Self::new()
    }
}

/// Per-sample release factor for a `RELEASE_MS` time constant: after
/// `RELEASE_MS` of silence the envelope is down to 1/e of where it was.
fn release_coef(sample_rate: f32) -> f32 {
    (-1.0 / (RELEASE_MS * 0.001 * sample_rate)).exp()
}
