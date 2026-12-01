//! The plugin's parameters: the knobs the host can see, save and automate.

use nice_plug::prelude::*;

#[derive(Params)]
pub struct EbbParams {
    /// How much of the duck to apply. 0 % leaves the audio alone, 100 % applies
    /// the full curve. The gain is `1 - mix * (1 - curve)`.
    ///
    /// The ID string is what FL Studio stores in saved projects. Never rename it.
    #[id = "mix"]
    pub mix: FloatParam,
}

impl Default for EbbParams {
    fn default() -> Self {
        Self {
            // Stored as 0.0..=1.0 and shown to the user as 0..100 %.
            mix: FloatParam::new("Mix", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_unit("%")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
        }
    }
}
