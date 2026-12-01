//! Smoothing for the gain, so sudden jumps do not click.
//!
//! This module is plain Rust with no plugin framework code, so it can be unit
//! tested without a host.

/// A one-pole low-pass filter: each sample moves a fixed fraction of the way
/// towards the target. After one time constant it has covered about 63 % of a
/// jump.
#[derive(Clone, Copy, Debug)]
pub struct OnePole {
    value: f32,
    /// Fraction of the remaining distance covered per sample. 1.0 means no
    /// smoothing.
    coef: f32,
}

impl OnePole {
    /// A smoother that starts at `value`, with smoothing off.
    pub fn new(value: f32) -> Self {
        Self { value, coef: 1.0 }
    }

    /// Sets the time constant in milliseconds. 0 turns smoothing off.
    pub fn set_time(&mut self, time_ms: f32, sample_rate: f32) {
        let time_samples = time_ms * 0.001 * sample_rate;
        self.coef = if time_samples > 0.0 {
            1.0 - (-1.0 / time_samples).exp()
        } else {
            1.0
        };
    }

    /// Jumps straight to `value`.
    pub fn reset(&mut self, value: f32) {
        self.value = value;
    }

    /// Moves one sample towards `target` and returns the new value.
    pub fn next(&mut self, target: f32) -> f32 {
        if self.coef >= 1.0 {
            self.value = target;
        } else {
            self.value += (target - self.value) * self.coef;
        }
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_smoothing_off_it_jumps_straight_to_the_target() {
        let mut smoother = OnePole::new(1.0);
        smoother.set_time(0.0, 48_000.0);
        assert_eq!(smoother.next(0.0), 0.0);
        assert_eq!(smoother.next(0.7), 0.7);
    }

    #[test]
    fn covers_63_percent_of_a_jump_in_one_time_constant() {
        let mut smoother = OnePole::new(0.0);
        // 1 ms at 48 kHz is 48 samples.
        smoother.set_time(1.0, 48_000.0);
        let mut value = 0.0;
        for _ in 0..48 {
            value = smoother.next(1.0);
        }
        assert!((value - 0.632).abs() < 0.01, "got {value}");
    }

    #[test]
    fn approaches_the_target_without_overshooting() {
        let mut smoother = OnePole::new(1.0);
        smoother.set_time(0.5, 48_000.0);
        let mut previous = 1.0;
        for _ in 0..1000 {
            let value = smoother.next(0.0);
            assert!(value <= previous && value >= 0.0);
            previous = value;
        }
        assert!(previous < 1e-6);
    }

    #[test]
    fn reset_jumps_to_the_new_value() {
        let mut smoother = OnePole::new(0.0);
        smoother.set_time(5.0, 48_000.0);
        smoother.reset(1.0);
        assert!(smoother.next(1.0) == 1.0);
    }
}
