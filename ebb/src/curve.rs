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
