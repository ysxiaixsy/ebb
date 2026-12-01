//! The plugin's parameters: the knobs the host can see, save and automate.
//!
//! The `#[id = "..."]` strings are what FL Studio stores in saved projects.
//! Never rename them.

use nice_plug::prelude::*;
use parking_lot::RwLock;
use std::sync::Arc;

use crate::curve::Curve;
use crate::presets::FACTORY_PRESETS;

#[derive(Params)]
pub struct EbbParams {
    /// How much of the duck to apply. 0 % leaves the audio alone, 100 % applies
    /// the full curve. The gain is `1 - mix * (1 - curve)`.
    #[id = "mix"]
    pub mix: FloatParam,

    /// How long one pump cycle lasts, in note values.
    #[id = "length"]
    pub length: EnumParam<Length>,

    /// Slides the curve in time, as a fraction of the cycle (-0.5 to 0.5).
    /// Positive moves it later.
    #[id = "offset"]
    pub offset: FloatParam,

    /// Smoothing time on the gain, in milliseconds. Stops clicks when the
    /// curve jumps. 0 turns it off.
    #[id = "smooth"]
    pub smooth: FloatParam,

    /// Temporary: picks a factory preset until the editor has a preset menu.
    /// Changing it replaces the curve with that preset.
    #[id = "preset_temp"]
    pub preset: IntParam,

    /// The pump curve. Saved with the project but not automatable.
    ///
    /// The GUI changes it under a short write lock. The audio thread only ever
    /// calls `try_read()`, which never waits: if the lock is busy, it keeps
    /// playing the previous curve for one more block.
    #[persist = "curve"]
    pub curve: Arc<RwLock<Curve>>,
}

/// Cycle lengths as note values. 1/4 is one beat.
///
/// Each variant has a fixed `id` so saved projects still load if the list
/// order ever changes.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Length {
    #[id = "1_16"]
    #[name = "1/16"]
    Sixteenth,
    #[id = "1_8"]
    #[name = "1/8"]
    Eighth,
    #[id = "1_4"]
    #[name = "1/4"]
    Quarter,
    #[id = "1_2"]
    #[name = "1/2"]
    Half,
    #[id = "1_1"]
    #[name = "1/1"]
    Whole,
    #[id = "2_1"]
    #[name = "2/1"]
    TwoWhole,
    #[id = "4_1"]
    #[name = "4/1"]
    FourWhole,
}

impl Length {
    /// The cycle length in quarter notes (beats).
    pub fn beats(self) -> f64 {
        match self {
            Length::Sixteenth => 0.25,
            Length::Eighth => 0.5,
            Length::Quarter => 1.0,
            Length::Half => 2.0,
            Length::Whole => 4.0,
            Length::TwoWhole => 8.0,
            Length::FourWhole => 16.0,
        }
    }
}

impl Default for EbbParams {
    fn default() -> Self {
        Self {
            // Stored as 0.0..=1.0 and shown to the user as 0..100 %.
            mix: FloatParam::new("Mix", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_unit("%")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),

            length: EnumParam::new("Length", Length::Quarter),

            // Stored as -0.5..=0.5 of the cycle and shown as -50..50 %.
            offset: FloatParam::new(
                "Offset",
                0.0,
                FloatRange::Linear {
                    min: -0.5,
                    max: 0.5,
                },
            )
            .with_unit("%")
            .with_value_to_string(formatters::v2s_f32_percentage(0))
            .with_string_to_value(formatters::s2v_f32_percentage()),

            smooth: FloatParam::new("Smoothing", 0.5, FloatRange::Linear { min: 0.0, max: 5.0 })
                .with_unit(" ms")
                .with_step_size(0.1)
                .with_value_to_string(formatters::v2s_f32_rounded(1)),

            // Shows the preset's name instead of its number.
            preset: IntParam::new(
                "Preset (temporary)",
                0,
                IntRange::Linear {
                    min: 0,
                    max: FACTORY_PRESETS.len() as i32 - 1,
                },
            )
            .with_value_to_string(Arc::new(|index| {
                FACTORY_PRESETS
                    .get(index as usize)
                    .map_or_else(String::new, |preset| preset.name.to_string())
            }))
            .with_string_to_value(Arc::new(|text| {
                FACTORY_PRESETS
                    .iter()
                    .position(|preset| preset.name.eq_ignore_ascii_case(text.trim()))
                    .map(|index| index as i32)
            })),

            // A new instance starts with the first factory preset, Classic Pump.
            curve: Arc::new(RwLock::new(FACTORY_PRESETS[0].curve())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_map_to_the_right_number_of_beats() {
        let expected = [
            (Length::Sixteenth, 0.25),
            (Length::Eighth, 0.5),
            (Length::Quarter, 1.0),
            (Length::Half, 2.0),
            (Length::Whole, 4.0),
            (Length::TwoWhole, 8.0),
            (Length::FourWhole, 16.0),
        ];
        for (length, beats) in expected {
            assert_eq!(length.beats(), beats, "{length:?}");
        }
    }

    #[test]
    fn default_settings_pump_once_per_beat_with_no_offset() {
        let params = EbbParams::default();
        assert_eq!(params.mix.value(), 1.0);
        assert_eq!(params.length.value(), Length::Quarter);
        assert_eq!(params.offset.value(), 0.0);
        assert_eq!(params.smooth.value(), 0.5);
    }

    #[test]
    fn a_new_instance_starts_with_classic_pump() {
        let params = EbbParams::default();
        assert_eq!(params.preset.value(), 0);
        assert_eq!(*params.curve.read(), FACTORY_PRESETS[0].curve());
    }

    #[test]
    fn the_preset_parameter_shows_and_accepts_preset_names() {
        let params = EbbParams::default();
        for (index, preset) in FACTORY_PRESETS.iter().enumerate() {
            let normalized = params.preset.preview_normalized(index as i32);
            assert_eq!(
                params.preset.normalized_value_to_string(normalized, false),
                preset.name
            );
            assert_eq!(
                params.preset.string_to_normalized_value(preset.name),
                Some(normalized)
            );
        }
        // Typed names are matched without caring about case or spaces.
        let gate = params.preset.string_to_normalized_value("  gate ");
        assert_eq!(gate.map(|n| params.preset.preview_plain(n)), Some(4));
    }
}
