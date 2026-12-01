//! Factory presets: curves built into the plugin.

use crate::curve::{Curve, Point, SegMode};

/// One factory preset.
pub struct FactoryPreset {
    /// Name shown to the user.
    pub name: &'static str,
    /// The curve's points, already valid (see `Curve::normalize`).
    pub points: &'static [Point],
}

/// A point whose segment to the next point bends with `tension`.
const fn bent(x: f32, y: f32, tension: f32) -> Point {
    Point {
        x,
        y,
        tension,
        mode: SegMode::Curve,
    }
}

/// A point whose segment to the next point stays flat at `y`, then jumps.
const fn hold(x: f32, y: f32) -> Point {
    Point {
        x,
        y,
        tension: 0.0,
        mode: SegMode::Hold,
    }
}

/// Silent on the beat, then a curve back up to full volume by 60 % of the
/// cycle. Same sound as the curve the plugin used before presets existed.
const CLASSIC_PUMP: [Point; 3] = [
    bent(0.0, 0.0, 0.3),
    Point::new(0.6, 1.0),
    Point::new(1.0, 1.0),
];

/// Silent for the first quarter of the cycle, then a very quick rise back to
/// full volume.
const HARD_CUT: [Point; 4] = [
    hold(0.0, 0.0),
    Point::new(0.25, 0.0),
    Point::new(0.27, 1.0),
    Point::new(1.0, 1.0),
];

/// A gentle dip to 60 % on the beat that eases back to full volume over most of
/// the cycle.
const SOFT_SWELL: [Point; 3] = [
    bent(0.0, 0.6, 0.2),
    Point::new(0.75, 1.0),
    Point::new(1.0, 1.0),
];

/// Silent on the beat, then a long, slow rise that only reaches full volume
/// near the end of the cycle.
const LONG_BREATH: [Point; 3] = [
    bent(0.0, 0.0, 0.15),
    Point::new(0.9, 1.0),
    Point::new(1.0, 1.0),
];

/// Full volume for the first half of the cycle, silent for the second half.
const GATE: [Point; 3] = [hold(0.0, 1.0), hold(0.5, 0.0), Point::new(1.0, 0.0)];

/// Two Classic Pumps squeezed into one cycle: a dip on the beat and another
/// halfway through.
const DOUBLE_PUMP: [Point; 5] = [
    bent(0.0, 0.0, 0.3),
    hold(0.3, 1.0),
    bent(0.5, 0.0, 0.3),
    Point::new(0.8, 1.0),
    Point::new(1.0, 1.0),
];

/// Starts quiet and swells up faster and faster to full volume right at the
/// end of the cycle, then drops on the next beat, like a reversed sound.
const REVERSE: [Point; 2] = [bent(0.0, 0.0, 0.6), Point::new(1.0, 1.0)];

/// Full volume everywhere: no ducking.
const FLAT: [Point; 2] = [Point::new(0.0, 1.0), Point::new(1.0, 1.0)];

/// All factory presets, in the order they appear in the list.
pub const FACTORY_PRESETS: &[FactoryPreset] = &[
    FactoryPreset {
        name: "Classic Pump",
        points: &CLASSIC_PUMP,
    },
    FactoryPreset {
        name: "Hard Cut",
        points: &HARD_CUT,
    },
    FactoryPreset {
        name: "Soft Swell",
        points: &SOFT_SWELL,
    },
    FactoryPreset {
        name: "Long Breath",
        points: &LONG_BREATH,
    },
    FactoryPreset {
        name: "Gate",
        points: &GATE,
    },
    FactoryPreset {
        name: "Double Pump",
        points: &DOUBLE_PUMP,
    },
    FactoryPreset {
        name: "Reverse",
        points: &REVERSE,
    },
    FactoryPreset {
        name: "Flat",
        points: &FLAT,
    },
];

impl FactoryPreset {
    /// The preset as an editable curve.
    pub fn curve(&self) -> Curve {
        Curve::from_points(self.points)
    }
}
