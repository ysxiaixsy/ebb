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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::{classic_pump, eval_points};

    /// Number of evenly spaced x values the range checks sample.
    const SAMPLES: usize = 1000;

    fn preset(name: &str) -> &'static FactoryPreset {
        FACTORY_PRESETS
            .iter()
            .find(|p| p.name == name)
            .unwrap_or_else(|| panic!("no preset named {name}"))
    }

    fn gain(name: &str, x: f32) -> f32 {
        eval_points(preset(name).points, x)
    }

    #[test]
    fn there_are_eight_presets_in_order_with_unique_names() {
        let names: Vec<&str> = FACTORY_PRESETS.iter().map(|p| p.name).collect();
        assert_eq!(
            names,
            [
                "Classic Pump",
                "Hard Cut",
                "Soft Swell",
                "Long Breath",
                "Gate",
                "Double Pump",
                "Reverse",
                "Flat",
            ]
        );
        for (i, name) in names.iter().enumerate() {
            assert!(!name.trim().is_empty(), "preset {i} has no name");
            assert!(!names[..i].contains(name), "{name} appears twice");
        }
    }

    #[test]
    fn every_preset_is_already_valid() {
        for p in FACTORY_PRESETS {
            assert_eq!(
                Curve::from_points(p.points).points,
                p.points,
                "normalize changed {}",
                p.name
            );
        }
    }

    #[test]
    fn classic_pump_sounds_like_the_old_hard_coded_curve() {
        for i in 0..=SAMPLES {
            let x = i as f32 / SAMPLES as f32;
            let preset = gain("Classic Pump", x);
            let old = classic_pump(x);
            assert!(
                (preset - old).abs() < 1e-6,
                "at x = {x}: preset {preset}, old curve {old}"
            );
        }
    }

    #[test]
    fn every_preset_stays_between_silence_and_full_volume() {
        for p in FACTORY_PRESETS {
            for i in 0..=SAMPLES {
                let x = i as f32 / SAMPLES as f32;
                let g = eval_points(p.points, x);
                assert!((0.0..=1.0).contains(&g), "{} at x = {x}: {g}", p.name);
            }
        }
    }

    #[test]
    fn flat_is_full_volume_everywhere() {
        for i in 0..=SAMPLES {
            let x = i as f32 / SAMPLES as f32;
            assert_eq!(gain("Flat", x), 1.0, "at x = {x}");
        }
    }

    #[test]
    fn gate_is_open_for_the_first_half_and_shut_for_the_second() {
        for x in [0.0, 0.1, 0.25, 0.4, 0.499] {
            assert_eq!(gain("Gate", x), 1.0, "at x = {x}");
        }
        for x in [0.501, 0.6, 0.75, 0.9, 0.999, 1.0] {
            assert_eq!(gain("Gate", x), 0.0, "at x = {x}");
        }
    }

    #[test]
    fn hard_cut_is_silent_for_a_quarter_then_comes_right_back() {
        for x in [0.0, 0.1, 0.2, 0.249] {
            assert_eq!(gain("Hard Cut", x), 0.0, "at x = {x}");
        }
        for x in [0.3, 0.5, 0.75, 1.0] {
            assert_eq!(gain("Hard Cut", x), 1.0, "at x = {x}");
        }
    }

    #[test]
    fn double_pump_dips_twice_per_cycle() {
        let mut dips = 0;
        let mut in_dip = false;
        for i in 0..SAMPLES {
            let x = i as f32 / SAMPLES as f32;
            let low = gain("Double Pump", x) < 0.5;
            if low && !in_dip {
                dips += 1;
            }
            in_dip = low;
        }
        assert_eq!(dips, 2);
        // Both dips reach silence, one on the beat and one halfway through.
        assert_eq!(gain("Double Pump", 0.0), 0.0);
        assert_eq!(gain("Double Pump", 0.5), 0.0);
    }

    #[test]
    fn reverse_starts_quiet_and_peaks_just_before_the_next_beat() {
        assert!(gain("Reverse", 0.0) < 0.1);
        assert!(gain("Reverse", 0.99) > 0.95);
        assert_eq!(gain("Reverse", 1.0), 1.0);
    }

    #[test]
    fn soft_swell_dips_only_part_way() {
        assert_eq!(gain("Soft Swell", 0.0), 0.6);
        assert_eq!(gain("Soft Swell", 0.75), 1.0);
    }

    #[test]
    fn long_breath_rises_over_almost_the_whole_cycle() {
        assert_eq!(gain("Long Breath", 0.0), 0.0);
        assert!(gain("Long Breath", 0.5) < 0.6);
        assert_eq!(gain("Long Breath", 0.9), 1.0);
    }
}
