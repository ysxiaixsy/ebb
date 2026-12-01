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

    /// The gain at position `x` (0 to 1) in the cycle.
    pub fn eval(&self, x: f32) -> f32 {
        eval_points(&self.points, x)
    }
}

/// Snap step for x while snapping is on: 1/16 of the cycle.
pub const SNAP_X: f32 = 1.0 / 16.0;
/// Snap step for y while snapping is on.
pub const SNAP_Y: f32 = 0.05;

/// Rounds `x` to the nearest multiple of [`SNAP_X`], within 0..=1.
///
/// A NaN stays NaN, so an editing operation given the result still treats it
/// as "no change".
pub fn snap_x(x: f32) -> f32 {
    snap(x, SNAP_X)
}

/// Rounds `y` to the nearest multiple of [`SNAP_Y`], within 0..=1.
///
/// A NaN stays NaN, so an editing operation given the result still treats it
/// as "no change".
pub fn snap_y(y: f32) -> f32 {
    snap(y, SNAP_Y)
}

/// Rounds `value` to the nearest multiple of `step`, then clamps it to 0..=1.
/// Clamping after rounding also catches float error, such as 20 steps of
/// 0.05 landing a hair above 1.
fn snap(value: f32, step: f32) -> f32 {
    ((value / step).round() * step).clamp(0.0, 1.0)
}

/// Editing operations. Each one keeps the curve valid (see
/// [`Curve::normalize`]) without reordering its points, so a point's index
/// stays the same while it is dragged.
impl Curve {
    /// Moves point `index` towards (`x`, `y`).
    ///
    /// `y` is clamped to 0..=1. `x` is clamped so the point stays at least
    /// [`MIN_GAP`] away from both neighbours. The first and last points keep
    /// their x (0 and 1) and only move in y. Does nothing for an index out of
    /// range.
    ///
    /// A NaN `x` or `y` leaves that coordinate as it is.
    pub fn move_point(&mut self, index: usize, x: f32, y: f32) {
        let len = self.points.len();
        if index >= len {
            return;
        }
        if !y.is_nan() {
            self.points[index].y = y.clamp(0.0, 1.0);
        }
        let is_endpoint = index == 0 || index == len - 1;
        if is_endpoint || x.is_nan() {
            return;
        }
        let prev = self.points[index - 1].x;
        let next = self.points[index + 1].x;
        if let Some(x) = clamp_between(x, prev, next) {
            self.points[index].x = x;
        }
    }

    /// Adds a point at (`x`, `y`) and returns its index.
    ///
    /// The new point splits the segment it lands on: its own segment (to the
    /// next point) takes the split segment's mode and tension, and the point
    /// before it keeps its own. Returns `None` and changes nothing if the curve
    /// already has [`MAX_POINTS`] points, or if `x` is closer than [`MIN_GAP`]
    /// to an existing point.
    ///
    /// `y` is clamped to 0..=1. A NaN `x` adds nothing; a NaN `y` puts the
    /// point on the curve as it is at `x`, so the shape does not change.
    pub fn insert_point(&mut self, x: f32, y: f32) -> Option<usize> {
        if x.is_nan() || self.points.len() >= MAX_POINTS {
            return None;
        }
        let x = x.clamp(0.0, 1.0);
        // The first point after `x`. Point 0 sits at x = 0 <= x, so this is
        // at least 1 on a valid curve.
        let index = self.points.partition_point(|p| p.x <= x);
        if index == 0 || index >= self.points.len() {
            return None;
        }
        let before = self.points[index - 1];
        let after = self.points[index];
        if !far_enough(before.x, x) || !far_enough(x, after.x) {
            return None;
        }
        let y = if y.is_nan() { self.eval(x) } else { y };
        self.points.insert(
            index,
            Point {
                x,
                y: y.clamp(0.0, 1.0),
                tension: before.tension,
                mode: before.mode,
            },
        );
        Some(index)
    }

    /// Removes point `index` and returns true. The first and last points
    /// cannot be removed: returns false for them, and for an index out of
    /// range.
    pub fn delete_point(&mut self, index: usize) -> bool {
        if !self.is_inner(index) {
            return false;
        }
        self.points.remove(index);
        true
    }

    /// Sets the tension of the segment after point `index`, clamped to
    /// -1..=1. Does nothing for the last point or an index out of range.
    ///
    /// A NaN `tension` changes nothing.
    pub fn set_tension(&mut self, index: usize, tension: f32) {
        if tension.is_nan() || !self.has_segment_after(index) {
            return;
        }
        self.points[index].tension = tension.clamp(-1.0, 1.0);
    }

    /// Sets the mode of the segment after point `index`. Does nothing for the
    /// last point or an index out of range.
    pub fn set_mode(&mut self, index: usize, mode: SegMode) {
        if self.has_segment_after(index) {
            self.points[index].mode = mode;
        }
    }

    /// Whether point `index` exists and is neither the first nor the last.
    fn is_inner(&self, index: usize) -> bool {
        index > 0 && self.has_segment_after(index)
    }

    /// Whether point `index` exists and is not the last, so a segment starts
    /// at it.
    fn has_segment_after(&self, index: usize) -> bool {
        index < self.points.len().saturating_sub(1)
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

/// Clamps `x` so it is at least [`MIN_GAP`] past `prev` and before `next`,
/// as [`far_enough`] measures it. Returns `None` if there is no such room.
///
/// `prev + MIN_GAP` can round so that subtracting `prev` again gives a hair
/// less than [`MIN_GAP`], so each bound is nudged by the smallest float step
/// until it passes the same check `normalize` uses.
fn clamp_between(x: f32, prev: f32, next: f32) -> Option<f32> {
    // Guards the loops below, which only end for finite bounds.
    if !prev.is_finite() || !next.is_finite() {
        return None;
    }
    let mut low = prev + MIN_GAP;
    while !far_enough(prev, low) {
        low = low.next_up();
    }
    let mut high = next - MIN_GAP;
    while !far_enough(high, next) {
        high = high.next_down();
    }
    (low <= high).then(|| x.clamp(low, high))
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

    /// A point with the given tension and segment mode.
    fn pt(x: f32, y: f32, tension: f32, mode: SegMode) -> Point {
        Point {
            x,
            y,
            tension,
            mode,
        }
    }

    /// Checks every rule `normalize` promises.
    fn assert_valid(points: &[Point]) {
        assert!(points.len() >= 2, "too few points: {}", points.len());
        assert!(
            points.len() <= MAX_POINTS,
            "too many points: {}",
            points.len()
        );
        assert_eq!(points[0].x, 0.0, "first x");
        assert!(points[0].x.is_sign_positive(), "first x is -0.0");
        assert_eq!(points[points.len() - 1].x, 1.0, "last x");
        for pair in points.windows(2) {
            assert!(
                far_enough(pair[0].x, pair[1].x),
                "gap too small: {} then {}",
                pair[0].x,
                pair[1].x
            );
        }
        for p in points {
            assert!((0.0..=1.0).contains(&p.y), "y {} out of range", p.y);
            assert!(
                (-1.0..=1.0).contains(&p.tension),
                "tension {} out of range",
                p.tension
            );
        }
    }

    /// Normalizes `points`, checks the result is valid and that normalizing
    /// it again changes nothing, then returns it.
    fn normalized(points: &[Point]) -> Vec<Point> {
        let curve = Curve::from_points(points);
        assert_valid(&curve.points);
        let mut again = curve.clone();
        again.normalize();
        assert_eq!(again, curve, "normalize is not idempotent");
        curve.points
    }

    /// A tiny deterministic random number generator (xorshift32), so the tests
    /// need no extra crate and always see the same numbers.
    struct XorShift(u32);

    impl XorShift {
        /// A number in 0..1.
        fn next_unit(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            (self.0 >> 8) as f32 / (1u32 << 24) as f32
        }
    }

    /// Curves with steep tensions, Hold segments and several points.
    fn test_curves() -> Vec<Curve> {
        vec![
            Curve::flat(),
            Curve::from_points(&[
                pt(0.0, 0.0, 1.0, SegMode::Curve),
                pt(0.25, 1.0, -1.0, SegMode::Curve),
                pt(0.5, 0.2, 0.8, SegMode::Curve),
                pt(0.75, 0.9, -0.7, SegMode::Curve),
                pt(1.0, 0.0, 0.0, SegMode::Curve),
            ]),
            Curve::from_points(&[
                pt(0.0, 0.0, 0.0, SegMode::Hold),
                pt(0.1, 0.5, 0.6, SegMode::Curve),
                pt(0.33, 1.0, 0.0, SegMode::Hold),
                pt(0.6, 0.3, -0.4, SegMode::Curve),
                pt(1.0, 1.0, 0.0, SegMode::Curve),
            ]),
            Curve::from_points(
                &(0..=16)
                    .map(|i| {
                        let mode = if i % 3 == 0 {
                            SegMode::Hold
                        } else {
                            SegMode::Curve
                        };
                        let tension = if i % 2 == 0 { 1.0 } else { -0.9 };
                        pt(i as f32 / 16.0, (i % 4) as f32 / 3.0, tension, mode)
                    })
                    .collect::<Vec<_>>(),
            ),
        ]
    }

    #[test]
    fn flat_is_two_points_at_full_volume() {
        let flat = Curve::flat();
        assert_eq!(
            flat.points,
            vec![Point::new(0.0, 1.0), Point::new(1.0, 1.0)]
        );
        assert_eq!(flat.points[0].mode, SegMode::Curve);
        assert_eq!(flat.points[0].tension, 0.0);
        assert_eq!(flat.eval(0.5), 1.0);
    }

    #[test]
    fn eval_hits_the_endpoints_exactly() {
        for curve in test_curves() {
            let first = curve.points[0].y;
            let last = curve.points[curve.points.len() - 1].y;
            assert_eq!(curve.eval(0.0), first);
            assert_eq!(curve.eval(1.0), last);
            // Outside the cycle sticks to the ends.
            assert_eq!(curve.eval(-0.5), first);
            assert_eq!(curve.eval(f32::NAN), first);
            assert_eq!(curve.eval(1.5), last);
        }
    }

    #[test]
    fn eval_hits_every_point_exactly() {
        for curve in test_curves() {
            for p in &curve.points {
                assert_eq!(curve.eval(p.x), p.y, "at x = {}", p.x);
            }
        }
    }

    #[test]
    fn zero_tension_is_linear_between_two_points() {
        let curve = Curve::from_points(&[
            Point::new(0.0, 1.0),
            Point::new(0.5, 0.2),
            Point::new(1.0, 0.6),
        ]);
        for i in 0..=100 {
            let x = i as f32 / 100.0;
            let expected = if x < 0.5 {
                1.0 - 0.8 * (x / 0.5)
            } else {
                0.2 + 0.4 * ((x - 0.5) / 0.5)
            };
            assert!((curve.eval(x) - expected).abs() < 1e-6, "at x = {x}");
        }
    }

    #[test]
    fn tension_bends_the_segment() {
        let slow = Curve::from_points(&[pt(0.0, 0.0, 0.5, SegMode::Curve), Point::new(1.0, 1.0)]);
        let fast = Curve::from_points(&[pt(0.0, 0.0, -0.5, SegMode::Curve), Point::new(1.0, 1.0)]);
        assert!(slow.eval(0.5) < 0.5);
        assert!(fast.eval(0.5) > 0.5);
    }

    #[test]
    fn hold_keeps_the_left_y_then_jumps_at_the_next_point() {
        let curve = Curve::from_points(&[
            pt(0.0, 0.2, 1.0, SegMode::Hold),
            pt(0.5, 0.9, 0.0, SegMode::Curve),
            Point::new(1.0, 0.9),
        ]);
        for i in 0..50 {
            let x = i as f32 / 100.0;
            assert_eq!(curve.eval(x), 0.2, "at x = {x}");
        }
        assert_eq!(curve.eval(0.4999), 0.2);
        assert_eq!(curve.eval(0.5), 0.9);
    }

    #[test]
    fn normalize_leaves_a_valid_curve_unchanged() {
        for curve in test_curves() {
            let mut copy = curve.clone();
            copy.normalize();
            assert_eq!(copy, curve);
        }
    }

    #[test]
    fn normalize_sorts_unsorted_points() {
        let points = normalized(&[
            Point::new(1.0, 0.5),
            Point::new(0.3, 0.1),
            Point::new(0.0, 0.0),
            Point::new(0.7, 0.9),
        ]);
        let xs: Vec<f32> = points.iter().map(|p| p.x).collect();
        assert_eq!(xs, vec![0.0, 0.3, 0.7, 1.0]);
        assert_eq!(points[1].y, 0.1);
    }

    #[test]
    fn normalize_clamps_y_and_tension() {
        let points = normalized(&[
            pt(0.0, -0.5, -3.0, SegMode::Curve),
            pt(0.5, 2.0, 7.0, SegMode::Curve),
            pt(1.0, f32::INFINITY, f32::NEG_INFINITY, SegMode::Curve),
        ]);
        assert_eq!(points[0].y, 0.0);
        assert_eq!(points[0].tension, -1.0);
        assert_eq!(points[1].y, 1.0);
        assert_eq!(points[1].tension, 1.0);
        assert_eq!(points[2].y, 1.0);
        assert_eq!(points[2].tension, -1.0);
    }

    #[test]
    fn normalize_clamps_x_into_the_cycle() {
        let points = normalized(&[
            Point::new(-2.0, 0.3),
            Point::new(0.5, 0.5),
            Point::new(4.0, 0.7),
        ]);
        assert_eq!(
            points,
            vec![
                Point::new(0.0, 0.3),
                Point::new(0.5, 0.5),
                Point::new(1.0, 0.7)
            ]
        );
    }

    #[test]
    fn normalize_adds_missing_endpoints_without_moving_points() {
        let points = normalized(&[pt(0.2, 0.4, 0.5, SegMode::Hold), Point::new(0.8, 0.6)]);
        assert_eq!(
            points,
            vec![
                Point::new(0.0, 0.4),
                pt(0.2, 0.4, 0.5, SegMode::Hold),
                Point::new(0.8, 0.6),
                Point::new(1.0, 0.6),
            ]
        );
    }

    #[test]
    fn normalize_turns_minus_zero_into_zero() {
        let points = normalized(&[Point::new(-0.0, 0.5), Point::new(1.0, 0.5)]);
        assert!(points[0].x.is_sign_positive());
    }

    #[test]
    fn normalize_drops_points_that_are_too_close() {
        let points = normalized(&[
            Point::new(0.0, 0.0),
            Point::new(0.00005, 0.9),
            Point::new(0.5, 0.1),
            Point::new(0.5, 0.2),
            Point::new(0.50001, 0.3),
            Point::new(0.99995, 0.4),
            Point::new(1.0, 0.5),
        ]);
        assert_eq!(
            points,
            vec![
                Point::new(0.0, 0.0),
                Point::new(0.5, 0.1),
                Point::new(1.0, 0.5)
            ]
        );
    }

    #[test]
    fn normalize_keeps_the_last_of_several_points_at_one() {
        let points = normalized(&[
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.3),
            Point::new(1.0, 0.8),
        ]);
        assert_eq!(points, vec![Point::new(0.0, 0.0), Point::new(1.0, 0.8)]);
    }

    #[test]
    fn normalize_caps_the_number_of_points() {
        let many: Vec<Point> = (0..=100)
            .map(|i| Point::new(i as f32 / 100.0, (i % 2) as f32))
            .collect();
        let points = normalized(&many);
        assert_eq!(points.len(), MAX_POINTS);
        assert_eq!(points[..MAX_POINTS - 1], many[..MAX_POINTS - 1]);
        assert_eq!(points[MAX_POINTS - 1], many[100]);
    }

    #[test]
    fn normalize_fills_in_when_there_are_too_few_points() {
        assert_eq!(normalized(&[]), Curve::flat().points);
        assert_eq!(
            normalized(&[Point::new(0.5, 0.3)]),
            vec![
                Point::new(0.0, 0.3),
                Point::new(0.5, 0.3),
                Point::new(1.0, 0.3)
            ]
        );
        assert_eq!(
            normalized(&[Point::new(0.0, 0.3)]),
            vec![Point::new(0.0, 0.3), Point::new(1.0, 0.3)]
        );
        assert_eq!(
            normalized(&[Point::new(1.0, 0.3)]),
            vec![Point::new(0.0, 0.3), Point::new(1.0, 0.3)]
        );
    }

    #[test]
    fn normalize_replaces_nan_values() {
        let points = normalized(&[
            pt(0.0, f32::NAN, f32::NAN, SegMode::Curve),
            Point::new(f32::NAN, 0.2),
            pt(1.0, 0.4, 0.5, SegMode::Curve),
        ]);
        assert_eq!(
            points,
            vec![Point::new(0.0, 1.0), pt(1.0, 0.4, 0.5, SegMode::Curve)]
        );
        // Nothing but NaN positions: falls back to the flat curve.
        assert_eq!(
            normalized(&[Point::new(f32::NAN, 0.1), Point::new(f32::NAN, 0.2)]),
            Curve::flat().points
        );
    }

    #[test]
    fn normalize_survives_random_garbage() {
        let mut rng = XorShift(0x1234_5678);
        for round in 0..200 {
            let len = (rng.next_unit() * 80.0) as usize;
            let points: Vec<Point> = (0..len)
                .map(|_| {
                    let mode = if rng.next_unit() < 0.5 {
                        SegMode::Curve
                    } else {
                        SegMode::Hold
                    };
                    pt(
                        rng.next_unit() * 1.4 - 0.2,
                        rng.next_unit() * 1.4 - 0.2,
                        rng.next_unit() * 3.0 - 1.5,
                        mode,
                    )
                })
                .collect();
            let points = normalized(&points);
            assert!(points.len() >= 2, "round {round}");
        }
    }

    #[test]
    fn curve_round_trips_through_json() {
        let curve = Curve::from_points(&[
            pt(0.0, 0.0, 0.25, SegMode::Curve),
            pt(0.4, 0.5, -0.75, SegMode::Hold),
            Point::new(1.0, 1.0),
        ]);
        let json = serde_json::to_string(&curve).unwrap();
        assert!(json.contains(r#""mode":"Curve""#), "{json}");
        assert!(json.contains(r#""mode":"Hold""#), "{json}");
        let back: Curve = serde_json::from_str(&json).unwrap();
        assert_eq!(back, curve);
    }

    #[test]
    fn loading_a_damaged_curve_repairs_it() {
        // Unsorted, out of range, and missing both endpoints, as a corrupted
        // or hand-edited project might store it.
        let json = r#"{"points":[
            {"x":0.7,"y":1.5,"tension":0.0,"mode":"Curve"},
            {"x":0.2,"y":-0.3,"tension":4.0,"mode":"Hold"}
        ]}"#;
        let loaded: Curve = serde_json::from_str(json).unwrap();

        let mut expected = loaded.clone();
        expected.normalize();
        assert_eq!(loaded, expected, "loading did not normalize");
        assert_eq!(loaded.points.first().unwrap().x, 0.0);
        assert_eq!(loaded.points.last().unwrap().x, 1.0);
        assert!(loaded.points.windows(2).all(|w| w[0].x < w[1].x));
        assert!(loaded.points.iter().all(|p| (0.0..=1.0).contains(&p.y)));
        assert!(
            loaded
                .points
                .iter()
                .all(|p| (-1.0..=1.0).contains(&p.tension))
        );
    }

    #[test]
    fn lut_entries_are_the_curve_at_each_step() {
        let mut lut = [0.0; LUT_SIZE + 1];
        for curve in test_curves() {
            build_lut(&curve.points, &mut lut);
            for (i, &entry) in lut.iter().enumerate() {
                let x = i as f32 / LUT_SIZE as f32;
                assert_eq!(entry, curve.eval(x), "entry {i}");
                assert_eq!(read_lut(&lut, x), entry, "read at entry {i}");
            }
        }
    }

    // The LUT draws straight lines between its entries, so it can only follow
    // the curve closely where the curve is smooth. Near a point it cannot:
    // a Hold segment jumps there, a Curve point can be a sharp corner, and a
    // negative-tension segment starts with an infinitely steep slope
    // (t^p with p < 1), which a straight line cannot follow for the first few
    // steps (about 10 steps at tension -1 on a quarter-cycle segment). So this
    // test skips x values within `MARGIN` of any point, and checks that more
    // than half of the samples were still compared. Inside that margin the LUT
    // is still a blend of two exact entries (see the test above), so it never
    // leaves the curve's range.
    #[test]
    fn lut_matches_eval_away_from_the_points() {
        const SAMPLES: usize = 10_000;
        const MARGIN: f32 = 16.0 / LUT_SIZE as f32;
        let mut lut = [0.0; LUT_SIZE + 1];
        let mut rng = XorShift(0x9E37_79B9);
        for (n, curve) in test_curves().iter().enumerate() {
            build_lut(&curve.points, &mut lut);
            let mut compared = 0;
            for _ in 0..SAMPLES {
                let x = rng.next_unit();
                if curve.points.iter().any(|p| (x - p.x).abs() < MARGIN) {
                    continue;
                }
                compared += 1;
                let error = (read_lut(&lut, x) - curve.eval(x)).abs();
                assert!(error < 1e-4, "curve {n}, x = {x}, error {error}");
            }
            assert!(
                compared > SAMPLES / 2,
                "curve {n}: only {compared} samples compared"
            );
        }
    }

    #[test]
    fn read_lut_clamps_outside_the_cycle() {
        let curve = Curve::from_points(&[Point::new(0.0, 0.25), Point::new(1.0, 0.75)]);
        let mut lut = [0.0; LUT_SIZE + 1];
        build_lut(&curve.points, &mut lut);
        assert_eq!(read_lut(&lut, -1.0), 0.25);
        assert_eq!(read_lut(&lut, f32::NEG_INFINITY), 0.25);
        assert_eq!(read_lut(&lut, f32::NAN), 0.25);
        assert_eq!(read_lut(&lut, 1.0), 0.75);
        assert_eq!(read_lut(&lut, 2.0), 0.75);
        assert_eq!(read_lut(&lut, f32::INFINITY), 0.75);
    }

    #[test]
    fn snapshot_starts_flat() {
        let snapshot = CurveSnapshot::new();
        assert_eq!(snapshot.points(), Curve::flat().points.as_slice());
        for i in 0..=10 {
            assert_eq!(snapshot.gain(i as f32 / 10.0), 1.0);
        }
    }

    #[test]
    fn snapshot_updates_only_when_the_points_change() {
        let mut snapshot = CurveSnapshot::new();
        assert!(!snapshot.update(&Curve::flat().points));

        let dip = Curve::from_points(&[
            Point::new(0.0, 0.0),
            Point::new(0.5, 1.0),
            Point::new(1.0, 1.0),
        ]);
        assert!(snapshot.update(&dip.points));
        assert_eq!(snapshot.points(), dip.points.as_slice());
        assert_eq!(snapshot.gain(0.0), 0.0);
        assert!((snapshot.gain(0.25) - 0.5).abs() < 1e-4);
        assert_eq!(snapshot.gain(0.75), 1.0);

        // Same points again: nothing to do.
        assert!(!snapshot.update(&dip.points.clone()));

        // One value changed.
        let mut moved = dip.clone();
        moved.points[1].y = 0.5;
        assert!(snapshot.update(&moved.points));
        assert!((snapshot.gain(0.25) - 0.25).abs() < 1e-4);
    }

    #[test]
    fn snapshot_ignores_points_past_the_limit() {
        let many: Vec<Point> = (0..MAX_POINTS + 10)
            .map(|i| Point::new(i as f32 / 100.0, 0.5))
            .collect();
        let mut snapshot = CurveSnapshot::new();
        assert!(snapshot.update(&many));
        assert_eq!(snapshot.points(), &many[..MAX_POINTS]);
        assert!(!snapshot.update(&many));
    }

    #[test]
    fn snap_x_rounds_to_sixteenths() {
        assert_eq!(snap_x(0.03), 0.0);
        assert_eq!(snap_x(0.04), 0.0625);
        assert_eq!(snap_x(0.5), 0.5);
        assert_eq!(snap_x(0.3), 0.3125);
        assert_eq!(snap_x(0.97), 1.0);
        assert_eq!(snap_x(-0.2), 0.0);
        assert_eq!(snap_x(1.7), 1.0);
        assert_eq!(snap_x(f32::INFINITY), 1.0);
        assert!(snap_x(f32::NAN).is_nan());
    }

    #[test]
    fn snap_y_rounds_to_steps_of_five_percent() {
        assert_eq!(snap_y(0.024), 0.0);
        assert_eq!(snap_y(0.026), SNAP_Y);
        assert_eq!(snap_y(0.999), 1.0);
        assert_eq!(snap_y(1.0), 1.0);
        assert_eq!(snap_y(-0.3), 0.0);
        assert_eq!(snap_y(f32::NEG_INFINITY), 0.0);
        assert!(snap_y(f32::NAN).is_nan());
        assert!((snap_y(0.51) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn snapping_never_leaves_the_cycle() {
        for i in 0..=1000 {
            let v = i as f32 / 1000.0;
            assert!((0.0..=1.0).contains(&snap_x(v)), "snap_x({v})");
            assert!((0.0..=1.0).contains(&snap_y(v)), "snap_y({v})");
        }
    }

    /// Three points: 0, 0.5 and 1, with a Hold segment from the middle one.
    fn three_points() -> Curve {
        Curve::from_points(&[
            pt(0.0, 0.0, 0.2, SegMode::Curve),
            pt(0.5, 0.5, -0.4, SegMode::Hold),
            pt(1.0, 1.0, 0.0, SegMode::Curve),
        ])
    }

    #[test]
    fn move_point_moves_an_inner_point() {
        let mut curve = three_points();
        curve.move_point(1, 0.3, 0.8);
        assert_eq!(curve.points[1], pt(0.3, 0.8, -0.4, SegMode::Hold));
        assert_valid(&curve.points);
    }

    #[test]
    fn move_point_keeps_the_endpoints_x() {
        let mut curve = three_points();
        curve.move_point(0, 0.4, 0.6);
        curve.move_point(2, 0.6, 0.1);
        assert_eq!(curve.points[0].x, 0.0);
        assert_eq!(curve.points[0].y, 0.6);
        assert_eq!(curve.points[2].x, 1.0);
        assert_eq!(curve.points[2].y, 0.1);
        assert_valid(&curve.points);
    }

    #[test]
    fn move_point_stops_short_of_the_neighbours() {
        let mut curve = three_points();
        curve.move_point(1, -5.0, 0.5);
        assert!(far_enough(0.0, curve.points[1].x));
        assert!(curve.points[1].x < 2.0 * MIN_GAP);
        curve.move_point(1, 5.0, 0.5);
        assert!(far_enough(curve.points[1].x, 1.0));
        assert!(curve.points[1].x > 1.0 - 2.0 * MIN_GAP);
        assert_valid(&curve.points);
    }

    #[test]
    fn move_point_respects_the_gap_whatever_the_rounding() {
        // `prev + MIN_GAP` can round below the gap `normalize` checks for.
        // Pressing against every neighbour position must still stay valid.
        for i in 1..1000 {
            let prev = i as f32 / 1000.0 * 0.5;
            let mut curve = Curve::from_points(&[
                Point::new(0.0, 0.0),
                Point::new(prev, 0.5),
                Point::new(prev + 0.25, 0.5),
                Point::new(1.0, 1.0),
            ]);
            curve.move_point(2, 0.0, f32::NAN);
            assert_valid(&curve.points);
            curve.move_point(1, 1.0, f32::NAN);
            assert_valid(&curve.points);
        }
    }

    #[test]
    fn move_point_clamps_y() {
        let mut curve = three_points();
        curve.move_point(1, 0.5, 3.0);
        assert_eq!(curve.points[1].y, 1.0);
        curve.move_point(1, 0.5, -3.0);
        assert_eq!(curve.points[1].y, 0.0);
    }

    #[test]
    fn move_point_treats_nan_as_no_change() {
        let mut curve = three_points();
        curve.move_point(1, f32::NAN, 0.7);
        assert_eq!(curve.points[1].x, 0.5);
        assert_eq!(curve.points[1].y, 0.7);
        curve.move_point(1, 0.4, f32::NAN);
        assert_eq!(curve.points[1].x, 0.4);
        assert_eq!(curve.points[1].y, 0.7);
    }

    #[test]
    fn move_point_ignores_an_index_out_of_range() {
        let mut curve = three_points();
        curve.move_point(3, 0.5, 0.5);
        curve.move_point(usize::MAX, 0.5, 0.5);
        assert_eq!(curve, three_points());
    }

    #[test]
    fn insert_point_splits_a_segment() {
        let mut curve = three_points();
        assert_eq!(curve.insert_point(0.75, 0.2), Some(2));
        assert_eq!(curve.points.len(), 4);
        // Takes the split segment's shape; the point before keeps its own.
        assert_eq!(curve.points[2], pt(0.75, 0.2, -0.4, SegMode::Hold));
        assert_eq!(curve.points[1], pt(0.5, 0.5, -0.4, SegMode::Hold));
        assert_eq!(curve.insert_point(0.25, 0.9), Some(1));
        assert_eq!(curve.points[1], pt(0.25, 0.9, 0.2, SegMode::Curve));
        assert_valid(&curve.points);
    }

    #[test]
    fn insert_point_clamps_y() {
        let mut curve = three_points();
        let index = curve.insert_point(0.25, 4.0).unwrap();
        assert_eq!(curve.points[index].y, 1.0);
        let index = curve.insert_point(0.75, -4.0).unwrap();
        assert_eq!(curve.points[index].y, 0.0);
    }

    #[test]
    fn insert_point_with_nan_y_lands_on_the_curve() {
        let mut curve = three_points();
        let before = curve.eval(0.25);
        let index = curve.insert_point(0.25, f32::NAN).unwrap();
        assert_eq!(curve.points[index].y, before);
        assert_valid(&curve.points);
    }

    #[test]
    fn insert_point_refuses_too_close_to_a_point() {
        let mut curve = three_points();
        for x in [
            0.0,
            MIN_GAP / 2.0,
            0.5 - MIN_GAP / 2.0,
            0.5,
            0.5 + MIN_GAP / 2.0,
            1.0 - MIN_GAP / 2.0,
            1.0,
            -1.0,
            2.0,
            f32::NAN,
        ] {
            assert_eq!(curve.insert_point(x, 0.5), None, "x = {x}");
            assert_eq!(curve, three_points(), "x = {x}");
        }
    }

    #[test]
    fn insert_point_refuses_past_the_limit() {
        let mut curve = Curve::flat();
        let mut added = 0;
        for i in 1..MAX_POINTS - 1 {
            assert!(curve.insert_point(i as f32 / 100.0, 0.5).is_some());
            added += 1;
        }
        assert_eq!(added, MAX_POINTS - 2);
        assert_eq!(curve.points.len(), MAX_POINTS);
        let full = curve.clone();
        assert_eq!(curve.insert_point(0.9, 0.5), None);
        assert_eq!(curve, full);
        assert_valid(&curve.points);
    }

    #[test]
    fn delete_point_removes_an_inner_point() {
        let mut curve = three_points();
        assert!(curve.delete_point(1));
        assert_eq!(
            curve.points,
            vec![
                pt(0.0, 0.0, 0.2, SegMode::Curve),
                pt(1.0, 1.0, 0.0, SegMode::Curve)
            ]
        );
    }

    #[test]
    fn delete_point_refuses_the_endpoints_and_bad_indices() {
        let mut curve = three_points();
        for index in [0, 2, 3, usize::MAX] {
            assert!(!curve.delete_point(index), "index {index}");
        }
        assert_eq!(curve, three_points());
        let mut flat = Curve::flat();
        assert!(!flat.delete_point(0));
        assert!(!flat.delete_point(1));
        assert_eq!(flat, Curve::flat());
    }

    #[test]
    fn set_tension_sets_and_clamps() {
        let mut curve = three_points();
        curve.set_tension(0, 0.7);
        assert_eq!(curve.points[0].tension, 0.7);
        curve.set_tension(1, 5.0);
        assert_eq!(curve.points[1].tension, 1.0);
        curve.set_tension(1, f32::NEG_INFINITY);
        assert_eq!(curve.points[1].tension, -1.0);
        curve.set_tension(1, f32::NAN);
        assert_eq!(curve.points[1].tension, -1.0);
    }

    #[test]
    fn set_tension_ignores_the_last_point_and_bad_indices() {
        let mut curve = three_points();
        for index in [2, 3, usize::MAX] {
            curve.set_tension(index, 0.9);
        }
        assert_eq!(curve, three_points());
    }

    #[test]
    fn set_mode_sets_the_segment_mode() {
        let mut curve = three_points();
        curve.set_mode(0, SegMode::Hold);
        curve.set_mode(1, SegMode::Curve);
        assert_eq!(curve.points[0].mode, SegMode::Hold);
        assert_eq!(curve.points[1].mode, SegMode::Curve);
    }

    #[test]
    fn set_mode_ignores_the_last_point_and_bad_indices() {
        let mut curve = three_points();
        for index in [2, 3, usize::MAX] {
            curve.set_mode(index, SegMode::Hold);
        }
        assert_eq!(curve, three_points());
    }

    /// A random value for an editing operation: mostly in range, sometimes a
    /// little outside, sometimes NaN.
    fn random_value(rng: &mut XorShift) -> f32 {
        let roll = rng.next_unit();
        if roll < 0.03 {
            f32::NAN
        } else if roll < 0.1 {
            rng.next_unit() * 4.0 - 2.0
        } else {
            rng.next_unit()
        }
    }

    /// A random index: usually a real point, sometimes past the end.
    fn random_index(rng: &mut XorShift, len: usize) -> usize {
        (rng.next_unit() * (len + 2) as f32) as usize
    }

    /// `points` without the point at `index`.
    fn without(points: &[Point], index: usize) -> Vec<Point> {
        let mut rest = points.to_vec();
        rest.remove(index);
        rest
    }

    #[test]
    fn random_edits_keep_the_curve_valid_and_in_order() {
        let mut rng = XorShift(0xC0FF_EE11);
        for (n, start) in test_curves().into_iter().enumerate() {
            let mut curve = start;
            for step in 0..3000 {
                let before = curve.points.clone();
                let len = before.len();
                let index = random_index(&mut rng, len);
                let op = rng.next_unit();
                if op < 0.4 {
                    let (x, y) = (random_value(&mut rng), random_value(&mut rng));
                    curve.move_point(index, x, y);
                    // Every other point is untouched, so the order holds.
                    if index < len {
                        assert_eq!(
                            without(&curve.points, index),
                            without(&before, index),
                            "curve {n}, step {step}: move changed another point"
                        );
                    } else {
                        assert_eq!(curve.points, before);
                    }
                } else if op < 0.7 {
                    // Sometimes right next to an existing point.
                    let x = if rng.next_unit() < 0.2 {
                        before[index.min(len - 1)].x + (rng.next_unit() - 0.5) * 4.0 * MIN_GAP
                    } else {
                        random_value(&mut rng)
                    };
                    match curve.insert_point(x, random_value(&mut rng)) {
                        Some(at) => assert_eq!(
                            without(&curve.points, at),
                            before,
                            "curve {n}, step {step}: insert moved a point"
                        ),
                        None => assert_eq!(curve.points, before),
                    }
                } else if op < 0.85 {
                    if curve.delete_point(index) {
                        assert_eq!(curve.points, without(&before, index));
                    } else {
                        assert_eq!(curve.points, before);
                    }
                } else if op < 0.95 {
                    curve.set_tension(index, random_value(&mut rng) * 3.0 - 1.5);
                    assert_eq!(curve.points.len(), len);
                } else {
                    let mode = if rng.next_unit() < 0.5 {
                        SegMode::Curve
                    } else {
                        SegMode::Hold
                    };
                    curve.set_mode(index, mode);
                    assert_eq!(curve.points.len(), len);
                }

                assert_valid(&curve.points);
                let mut again = curve.clone();
                again.normalize();
                assert_eq!(again, curve, "curve {n}, step {step}: not valid");
            }
        }
    }
}
