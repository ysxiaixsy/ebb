//! The gain curve: how loud the audio is at each point of the cycle.
//!
//! This module is plain Rust with no plugin framework code, so it can be unit
//! tested without a host.
//!
//! A curve is a list of points from x = 0 to x = 1. Between two points, the
//! segment either bends from one y to the next (Curve mode, shaped by the
//! left point's tension) or stays flat at the left point's y (Hold mode).
//!
//! The audio thread never reads the [`Curve`] itself. It keeps its own
//! fixed-size copy in a [`CurveSnapshot`], with a lookup table built from it,
//! so it never allocates.

use serde::{Deserialize, Serialize};

/// How strongly tension bends a segment. To be tuned by ear against FL
/// Studio's automation clips.
pub const TENSION_STRENGTH: f32 = 3.0;

/// Most points a curve can have.
pub const MAX_POINTS: usize = 64;

/// Smallest allowed gap between two points' x values.
pub const MIN_GAP: f32 = 1e-4;

/// Number of steps in the lookup table. The table holds one more entry, the
/// value at x = 1, so reads can interpolate up to the end.
pub const LUT_SIZE: usize = 2048;

/// A lookup table: the curve sampled at `LUT_SIZE + 1` evenly spaced x values.
pub type Lut = [f32; LUT_SIZE + 1];

/// How the segment from a point to the next one is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SegMode {
    /// Bends from this point's y to the next point's y, shaped by tension.
    Curve,
    /// Stays at this point's y until the next point, then jumps.
    Hold,
}

/// One point of the curve.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// Position in the cycle, 0 to 1.
    pub x: f32,
    /// Gain, 0 (silent) to 1 (full volume).
    pub y: f32,
    /// Shapes the segment from this point to the next, -1 to 1. 0 is straight.
    pub tension: f32,
    /// Shape of the segment from this point to the next.
    pub mode: SegMode,
}

/// The user's curve, as edited and saved.
///
/// Loading a curve (from a saved project or a preset file) always normalizes
/// it, so a damaged or hand-edited file still gives a valid curve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "CurveData")]
pub struct Curve {
    pub points: Vec<Point>,
}

/// A curve exactly as it was stored, before it is normalized.
#[derive(Deserialize)]
struct CurveData {
    points: Vec<Point>,
}

impl From<CurveData> for Curve {
    fn from(data: CurveData) -> Self {
        let mut curve = Curve {
            points: data.points,
        };
        curve.normalize();
        curve
    }
}

impl Point {
    /// A point with a straight (Curve mode, zero tension) segment after it.
    pub const fn new(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            tension: 0.0,
            mode: SegMode::Curve,
        }
    }
}

impl Curve {
    /// Builds a curve from points and makes it valid with [`Curve::normalize`].
    pub fn from_points(points: &[Point]) -> Self {
        let mut curve = Self {
            points: points.to_vec(),
        };
        curve.normalize();
        curve
    }

    /// A flat curve at full volume: no ducking.
    pub fn flat() -> Self {
        Self {
            points: FLAT_POINTS.to_vec(),
        }
    }

    /// Makes the curve valid. Call after every edit and every load.
    ///
    /// Afterwards:
    /// - there are between 2 and [`MAX_POINTS`] points,
    /// - they are sorted by x, and each x is at least [`MIN_GAP`] past the
    ///   previous one,
    /// - the first point is at x = 0 and the last at x = 1,
    /// - every y is in 0..=1 and every tension in -1..=1,
    /// - NaN values are replaced with something valid.
    ///
    /// How it gets there, step by step:
    /// 1. A point whose x is NaN is dropped, since it has no place in the
    ///    cycle. A NaN y becomes 1 (full volume, no ducking) and a NaN tension
    ///    becomes 0 (straight). Then x and y are clamped to 0..=1 and tension
    ///    to -1..=1 (infinities clamp to the nearest end).
    /// 2. If no point is left, the curve becomes [`Curve::flat`].
    /// 3. The points are sorted by x. Points with the same x keep their order.
    /// 4. Missing endpoints are added rather than moving the user's points: if
    ///    the first point is past x = 0, a point is inserted at x = 0 with the
    ///    same y, and if the last point is before x = 1, a point is added at
    ///    x = 1 with the last y. The curve's shape does not change; the new
    ///    pieces are flat. So a single point becomes a flat line at its y.
    /// 5. Points closer than [`MIN_GAP`] to the previous kept point are
    ///    dropped, so the earlier one wins. The point at x = 1 always stays, so
    ///    any point closer than [`MIN_GAP`] to it is dropped instead.
    /// 6. If more than [`MAX_POINTS`] points are left, the ones at the end are
    ///    dropped, except the last point at x = 1.
    ///
    /// Normalizing a valid curve changes nothing.
    pub fn normalize(&mut self) {
        let points = &mut self.points;

        // 1. Drop NaN positions, then repair and clamp the other fields.
        points.retain(|p| !p.x.is_nan());
        for p in points.iter_mut() {
            p.x = p.x.clamp(0.0, 1.0);
            p.y = if p.y.is_nan() {
                1.0
            } else {
                p.y.clamp(0.0, 1.0)
            };
            p.tension = if p.tension.is_nan() {
                0.0
            } else {
                p.tension.clamp(-1.0, 1.0)
            };
        }

        // 2. Nothing usable left.
        if points.is_empty() {
            *self = Self::flat();
            return;
        }

        // 3. Sort by position. `sort_by` is stable.
        points.sort_by(|a, b| a.x.total_cmp(&b.x));

        // 4. Make sure the curve starts at 0 and ends at 1.
        let first = points[0];
        if first.x > 0.0 {
            points.insert(0, Point::new(0.0, first.y));
        }
        // Also turns a -0.0 into 0.0.
        points[0].x = 0.0;
        let last = points[points.len() - 1];
        if last.x < 1.0 {
            points.push(Point::new(1.0, last.y));
        }

        // 5. Drop points too close to the previous kept one or to the end.
        let end = points[points.len() - 1];
        let mut kept = 1;
        for i in 1..points.len() - 1 {
            let p = points[i];
            if far_enough(points[kept - 1].x, p.x) && far_enough(p.x, end.x) {
                points[kept] = p;
                kept += 1;
            }
        }
        points.truncate(kept);
        points.push(end);

        // 6. Too many points: drop from the end, keeping the point at x = 1.
        if points.len() > MAX_POINTS {
            points.truncate(MAX_POINTS - 1);
            points.push(end);
        }
    }
}

/// The gain at position `x` (0 to 1) of a curve given as a valid point list
/// (see [`Curve::normalize`]).
///
/// Finds the segment with a binary search. In Hold mode returns the left
/// point's y. In Curve mode bends from the left y to the right y with
/// [`shape`], using the left point's tension. At x = 1 returns the last y.
pub fn eval_points(points: &[Point], x: f32) -> f32 {
    // Guards for lists that are not valid, so this can never panic.
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return 1.0;
    };
    if x.is_nan() || x <= first.x {
        return first.y;
    }
    if x >= last.x {
        return last.y;
    }

    // Here first.x < x < last.x, so the search lands between 1 and len - 1.
    let next = points
        .partition_point(|p| p.x <= x)
        .clamp(1, points.len() - 1);
    let a = points[next - 1];
    let b = points[next];
    match a.mode {
        SegMode::Hold => a.y,
        SegMode::Curve => {
            let width = b.x - a.x;
            let t = if width > 0.0 {
                ((x - a.x) / width).clamp(0.0, 1.0)
            } else {
                0.0
            };
            a.y + (b.y - a.y) * shape(t, a.tension)
        }
    }
}

/// Fills `lut` with the curve sampled at `i / LUT_SIZE` for every `i`.
/// Does not allocate.
pub fn build_lut(points: &[Point], lut: &mut Lut) {
    for (i, entry) in lut.iter_mut().enumerate() {
        *entry = eval_points(points, i as f32 / LUT_SIZE as f32);
    }
}

/// Reads the lookup table at `x` (0 to 1), interpolating between the two
/// nearest entries. Values outside 0..=1 are clamped.
pub fn read_lut(lut: &Lut, x: f32) -> f32 {
    let x = if x.is_nan() { 0.0 } else { x.clamp(0.0, 1.0) };
    let pos = x * LUT_SIZE as f32;
    // `pos` is not negative, so the cast rounds down.
    let index = pos as usize;
    if index >= LUT_SIZE {
        return lut[LUT_SIZE];
    }
    let frac = pos - index as f32;
    lut[index] + (lut[index + 1] - lut[index]) * frac
}

/// The audio thread's own copy of the curve: fixed size, so updating it never
/// allocates.
#[derive(Clone)]
pub struct CurveSnapshot {
    points: [Point; MAX_POINTS],
    len: usize,
    lut: Lut,
}

impl CurveSnapshot {
    /// A snapshot of the flat curve (no ducking).
    pub fn new() -> Self {
        let mut points = [FLAT_POINTS[0]; MAX_POINTS];
        points[..FLAT_POINTS.len()].copy_from_slice(&FLAT_POINTS);
        let mut lut = [0.0; LUT_SIZE + 1];
        build_lut(&FLAT_POINTS, &mut lut);
        Self {
            points,
            len: FLAT_POINTS.len(),
            lut,
        }
    }

    /// The points this snapshot was built from.
    pub fn points(&self) -> &[Point] {
        &self.points[..self.len]
    }

    /// If `points` differ from this snapshot, copies them and rebuilds the
    /// lookup table, then returns true. Returns false and does nothing if they
    /// are the same. Never allocates. `points` must already be valid; extra
    /// points past [`MAX_POINTS`] are ignored.
    pub fn update(&mut self, points: &[Point]) -> bool {
        let points = &points[..points.len().min(MAX_POINTS)];
        if points == self.points() {
            return false;
        }
        self.points[..points.len()].copy_from_slice(points);
        self.len = points.len();
        build_lut(points, &mut self.lut);
        true
    }

    /// The gain at position `phase` (0 to 1) in the cycle, from the lookup
    /// table.
    pub fn gain(&self, phase: f32) -> f32 {
        read_lut(&self.lut, phase)
    }
}

impl Default for CurveSnapshot {
    fn default() -> Self {
        Self::new()
    }
}

/// The flat curve's points: full volume from start to end.
const FLAT_POINTS: [Point; 2] = [Point::new(0.0, 1.0), Point::new(1.0, 1.0)];

/// Whether `b` is at least [`MIN_GAP`] past `a`.
fn far_enough(a: f32, b: f32) -> bool {
    b - a >= MIN_GAP
}

/// Where Classic Pump is back at full volume, as a fraction of the cycle.
#[cfg(test)]
const CLASSIC_PUMP_RETURN: f32 = 0.6;

/// Tension of Classic Pump's way back up: a slow start, then faster.
#[cfg(test)]
const CLASSIC_PUMP_TENSION: f32 = 0.3;

/// Bends a straight ramp from 0 to 1.
///
/// `t` goes from 0 to 1 along the segment, and `tension` from -1 to 1.
/// Tension 0 gives a straight line. Above 0 the ramp starts slow and ends fast,
/// below 0 it starts fast and ends slow.
pub fn shape(t: f32, tension: f32) -> f32 {
    t.powf(2f32.powf(TENSION_STRENGTH * tension))
}

/// Classic Pump as a formula: silent at the start of the cycle, then a curve
/// back up to full volume by 60 % of the cycle.
///
/// This was the plugin's only curve before presets existed. Tests keep it to
/// check that the Classic Pump preset still sounds exactly the same.
///
/// `phase` is the position in the cycle, from 0 to 1. Returns the gain, from
/// 0 to 1.
#[cfg(test)]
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
