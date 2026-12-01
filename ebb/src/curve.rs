//! The gain curve: how loud the audio is at each point of the cycle.
//!
//! This module is plain Rust with no plugin framework code, so it can be unit
//! tested without a host.
//!
//! For now there is one hard-coded curve, Classic Pump. The drawable curve
//! replaces it later.

/// How strongly tension bends a segment. To be tuned by ear against FL
/// Studio's automation clips.
pub const TENSION_STRENGTH: f32 = 3.0;

/// Where Classic Pump is back at full volume, as a fraction of the cycle.
const CLASSIC_PUMP_RETURN: f32 = 0.6;

/// Tension of Classic Pump's way back up: a slow start, then faster.
const CLASSIC_PUMP_TENSION: f32 = 0.3;

/// Bends a straight ramp from 0 to 1.
///
/// `t` goes from 0 to 1 along the segment, and `tension` from -1 to 1.
/// Tension 0 gives a straight line. Above 0 the ramp starts slow and ends fast,
/// below 0 it starts fast and ends slow.
pub fn shape(t: f32, tension: f32) -> f32 {
    t.powf(2f32.powf(TENSION_STRENGTH * tension))
}

/// Classic Pump: silent at the start of the cycle, then a curve back up to full
/// volume by 60 % of the cycle.
///
/// `phase` is the position in the cycle, from 0 to 1. Returns the gain, from
/// 0 to 1.
pub fn classic_pump(phase: f32) -> f32 {
    if phase >= CLASSIC_PUMP_RETURN {
        1.0
    } else {
        shape(phase / CLASSIC_PUMP_RETURN, CLASSIC_PUMP_TENSION)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TENSIONS: [f32; 5] = [-1.0, -0.5, 0.0, 0.5, 1.0];

    #[test]
    fn shape_keeps_the_endpoints_for_any_tension() {
        for tension in TENSIONS {
            assert_eq!(shape(0.0, tension), 0.0, "start, tension {tension}");
            assert_eq!(shape(1.0, tension), 1.0, "end, tension {tension}");
        }
    }

    #[test]
    fn zero_tension_is_a_straight_line() {
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            assert!((shape(t, 0.0) - t).abs() < 1e-6);
        }
    }

    #[test]
    fn positive_tension_starts_slow_and_negative_starts_fast() {
        assert!(shape(0.5, 0.5) < 0.5);
        assert!(shape(0.5, -0.5) > 0.5);
    }

    #[test]
    fn classic_pump_drops_to_silence_and_returns_by_sixty_percent() {
        assert_eq!(classic_pump(0.0), 0.0);
        assert_eq!(classic_pump(0.6), 1.0);
        assert_eq!(classic_pump(0.99), 1.0);
    }

    #[test]
    fn classic_pump_only_rises_and_stays_in_range() {
        let mut previous = 0.0;
        for i in 0..1000 {
            let gain = classic_pump(i as f32 / 1000.0);
            assert!((0.0..=1.0).contains(&gain), "gain {gain} out of range");
            assert!(gain >= previous, "gain fell at step {i}");
            previous = gain;
        }
    }
}
