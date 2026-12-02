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

/// How far below the threshold the envelope must fall before the detector can
/// fire again. The code uses it as [`REARM_RATIO`]; a test checks they agree.
#[cfg(test)]
pub const REARM_DB: f32 = 6.0;

/// `10^(-REARM_DB / 20)`: the re-arm level as a fraction of the threshold.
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

    /// The current envelope, as a linear gain. Only tests read it so far.
    #[cfg(test)]
    pub fn envelope(&self) -> f32 {
        self.envelope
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

/// Below this level (-60 dBFS) a sample counts as silence.
pub const SILENCE_LEVEL: f32 = 0.001;

/// How long a signal must stay silent before it counts as missing.
pub const SILENCE_SECONDS: f32 = 3.0;

/// Tells whether a signal is arriving at all, for the "No sidechain signal"
/// notice. It counts as missing until the first non-silent sample, and again
/// after [`SILENCE_SECONDS`] of silence.
#[derive(Clone, Copy, Debug)]
pub struct SignalPresence {
    /// Samples since the last non-silent one, capped at `limit`.
    silent_samples: u64,
    /// [`SILENCE_SECONDS`] in samples.
    limit: u64,
}

impl SignalPresence {
    /// Missing, at 44.1 kHz until `set_sample_rate`.
    pub fn new() -> Self {
        let limit = silence_limit(DEFAULT_SAMPLE_RATE);
        Self {
            silent_samples: limit,
            limit,
        }
    }

    /// Sets how many samples make up [`SILENCE_SECONDS`]. Ignores a rate that
    /// is not a positive, finite number.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        if sample_rate.is_finite() && sample_rate > 0.0 {
            // Keep the state: a missing signal stays missing, and a present
            // one keeps its silence count (capped).
            let was_missing = !self.is_present();
            self.limit = silence_limit(sample_rate);
            self.silent_samples = if was_missing {
                self.limit
            } else {
                self.silent_samples.min(self.limit)
            };
        }
    }

    /// Back to missing.
    pub fn reset(&mut self) {
        self.silent_samples = self.limit;
    }

    /// Feeds one sample's level (linear, for stereo the larger of |L| and
    /// |R|). Real-time safe.
    pub fn process(&mut self, level: f32) {
        if level.is_finite() && level > SILENCE_LEVEL {
            self.silent_samples = 0;
        } else if self.silent_samples < self.limit {
            self.silent_samples += 1;
        }
    }

    /// True while a signal is arriving.
    pub fn is_present(&self) -> bool {
        self.silent_samples < self.limit
    }
}

impl Default for SignalPresence {
    fn default() -> Self {
        Self::new()
    }
}

/// [`SILENCE_SECONDS`] at `sample_rate`, in samples (at least 1).
fn silence_limit(sample_rate: f32) -> u64 {
    ((SILENCE_SECONDS * sample_rate) as u64).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn db_to_gain(db: f32) -> f32 {
        10.0_f32.powf(db / 20.0)
    }

    fn detector() -> Detector {
        let mut d = Detector::new();
        d.set_sample_rate(SR);
        d
    }

    /// Feeds a run of samples and returns the indices that fired.
    fn run(d: &mut Detector, levels: impl IntoIterator<Item = f32>, threshold: f32) -> Vec<usize> {
        levels
            .into_iter()
            .enumerate()
            .filter_map(|(i, l)| d.process(l, threshold).then_some(i))
            .collect()
    }

    /// Feeds `n` samples at a constant level; returns how many fired.
    fn hold(d: &mut Detector, level: f32, n: usize, threshold: f32) -> usize {
        (0..n).filter(|_| d.process(level, threshold)).count()
    }

    #[test]
    fn rearm_ratio_matches_rearm_db() {
        assert!((REARM_RATIO - db_to_gain(-REARM_DB)).abs() < 1e-6);
    }

    #[test]
    fn kick_every_500_ms_triggers_once_per_hit_at_its_start() {
        let period = (0.5 * SR) as usize;
        let burst = (0.2 * SR) as usize;
        let hits = 10;
        let signal: Vec<f32> = (0..period * hits)
            .map(|i| {
                let n = i % period;
                if n >= burst {
                    return 0.0;
                }
                let t = n as f32 / SR;
                let x = 0.9 * (-t / 0.080).exp() * (2.0 * std::f32::consts::PI * 60.0 * t).sin();
                x.abs()
            })
            .collect();

        let mut d = detector();
        let fired = run(&mut d, signal, db_to_gain(-18.0));

        assert_eq!(fired.len(), hits, "fired at {fired:?}");
        let max_delay = (0.003 * SR) as usize;
        for (k, &i) in fired.iter().enumerate() {
            let start = k * period;
            assert!(
                i >= start && i - start <= max_delay,
                "hit {k} fired at {i}, burst starts at {start}"
            );
        }
    }

    #[test]
    fn noise_below_the_threshold_never_triggers() {
        let peak = db_to_gain(-30.0);
        let mut state: u32 = 0x1234_5678;
        let noise = (0..(2.0 * SR) as usize).map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let uniform = (state >> 8) as f32 / (1u32 << 24) as f32; // 0..1
            (uniform * 2.0 - 1.0).abs() * peak
        });

        let mut d = detector();
        assert!(run(&mut d, noise, db_to_gain(-18.0)).is_empty());
    }

    #[test]
    fn hovering_around_the_threshold_triggers_once() {
        let threshold = 0.5;
        let mut d = detector();
        let mut fired = 0;
        for _ in 0..50 {
            fired += hold(&mut d, 0.55, 200, threshold);
            fired += hold(&mut d, 0.45, 200, threshold);
        }
        assert_eq!(fired, 1);
    }

    #[test]
    fn rearms_only_after_falling_6_db_below_the_threshold() {
        let threshold = 0.5;
        let mut d = detector();
        assert_eq!(hold(&mut d, 0.8, 10, threshold), 1);

        // Settles just above the re-arm level: still disarmed.
        hold(&mut d, threshold * REARM_RATIO * 1.02, 4_800, threshold);
        assert_eq!(hold(&mut d, 0.8, 10, threshold), 0);

        // Settles just below it: armed again, so the next hit fires.
        hold(&mut d, threshold * REARM_RATIO * 0.98, 4_800, threshold);
        assert_eq!(hold(&mut d, 0.8, 10, threshold), 1);

        // And after silence too.
        hold(&mut d, 0.0, 4_800, threshold);
        assert_eq!(hold(&mut d, 0.8, 10, threshold), 1);
    }

    #[test]
    fn envelope_falls_to_1_over_e_after_10_ms() {
        let mut d = detector();
        d.process(1.0, 0.5);
        assert_eq!(d.envelope(), 1.0);
        hold(&mut d, 0.0, (RELEASE_MS * 0.001 * SR) as usize, 0.5);
        let expected = (-1.0_f32).exp();
        assert!(
            (d.envelope() - expected).abs() < 1e-3,
            "envelope {} after 10 ms",
            d.envelope()
        );
    }

    #[test]
    fn default_sample_rate_is_44_1_khz_and_bad_rates_are_ignored() {
        let mut d = Detector::default();
        d.set_sample_rate(f32::NAN);
        d.set_sample_rate(0.0);
        d.set_sample_rate(-48_000.0);
        d.set_sample_rate(f32::INFINITY);
        d.process(1.0, 0.5);
        hold(&mut d, 0.0, 441, 0.5);
        assert!((d.envelope() - (-1.0_f32).exp()).abs() < 1e-3);
    }

    #[test]
    fn reset_zeroes_the_envelope_and_rearms() {
        let mut d = detector();
        assert!(d.process(0.9, 0.5));
        assert!(d.envelope() > 0.0);
        d.reset();
        assert_eq!(d.envelope(), 0.0);
        assert!(d.process(0.9, 0.5), "armed again after reset");
    }

    #[test]
    fn bad_input_never_panics_or_poisons_the_envelope() {
        let levels = [
            f32::NAN,
            -1.0,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::MAX,
            f32::MIN_POSITIVE / 2.0,
            -0.0,
            0.9,
        ];
        let thresholds = [f32::NAN, 0.0, -0.5, f32::INFINITY, f32::MAX, 0.5];
        let mut d = detector();
        for &t in &thresholds {
            for &l in &levels {
                for _ in 0..100 {
                    d.process(l, t);
                    let e = d.envelope();
                    assert!(e.is_finite() && e >= 0.0, "envelope {e} after {l}, {t}");
                }
            }
        }
    }

    #[test]
    fn bad_input_counts_as_silence() {
        let mut d = detector();
        for l in [f32::NAN, -1.0, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(!d.process(l, 0.5));
            assert_eq!(d.envelope(), 0.0);
        }
    }

    #[test]
    fn a_non_positive_or_nan_threshold_never_triggers() {
        for t in [0.0, -0.0, -0.5, f32::NAN] {
            let mut d = detector();
            assert_eq!(hold(&mut d, 0.0, 100, t), 0, "silence at {t}");
            assert_eq!(hold(&mut d, 0.9, 100, t), 0, "loud at {t}");
        }
    }

    #[test]
    fn envelope_reaches_exactly_zero_in_silence() {
        let mut d = detector();
        d.process(1.0, 0.5);
        for _ in 0..SR as usize {
            d.process(0.0, 0.5);
            let e = d.envelope();
            assert!(
                e == 0.0 || e >= ENVELOPE_FLOOR,
                "envelope {e} near denormal"
            );
        }
        assert_eq!(d.envelope(), 0.0);
    }

    // ---- SignalPresence ----

    /// One second of samples at the test rate.
    fn seconds(secs: f32) -> usize {
        (secs * SR) as usize
    }

    #[test]
    fn presence_starts_missing_until_a_signal_arrives() {
        let mut presence = SignalPresence::new();
        presence.set_sample_rate(SR);
        assert!(!presence.is_present());
        presence.process(0.5);
        assert!(presence.is_present());
    }

    #[test]
    fn presence_survives_gaps_shorter_than_three_seconds() {
        let mut presence = SignalPresence::new();
        presence.set_sample_rate(SR);
        presence.process(0.5);
        for _ in 0..seconds(2.9) {
            presence.process(0.0);
        }
        assert!(presence.is_present());
    }

    #[test]
    fn presence_goes_missing_after_three_seconds_of_silence() {
        let mut presence = SignalPresence::new();
        presence.set_sample_rate(SR);
        presence.process(0.5);
        for _ in 0..seconds(3.0) {
            presence.process(0.0);
        }
        assert!(!presence.is_present());
        // A new hit brings it back at once.
        presence.process(0.2);
        assert!(presence.is_present());
    }

    #[test]
    fn levels_at_or_below_minus_60_db_count_as_silence() {
        let mut presence = SignalPresence::new();
        presence.set_sample_rate(SR);
        presence.process(SILENCE_LEVEL);
        presence.process(0.0005);
        assert!(!presence.is_present());
        presence.process(0.0011);
        assert!(presence.is_present());
    }

    #[test]
    fn presence_ignores_broken_levels_and_rates() {
        let mut presence = SignalPresence::new();
        presence.set_sample_rate(f32::NAN);
        presence.set_sample_rate(-1.0);
        for level in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
            presence.process(level);
            assert!(!presence.is_present(), "level {level}");
        }
        presence.reset();
        assert!(!presence.is_present());
    }
}
