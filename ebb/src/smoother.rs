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
