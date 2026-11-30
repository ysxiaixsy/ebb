//! Ebb: a sidechain ducking plugin where you draw the pump curve.

use nice_plug::prelude::*;
use std::sync::Arc;

mod params;

use params::EbbParams;

pub struct Ebb {
    params: Arc<EbbParams>,
}

impl Default for Ebb {
    fn default() -> Self {
        Self {
            params: Arc::new(EbbParams::default()),
        }
    }
}

impl Plugin for Ebb {
    const NAME: &'static str = "Ebb";
    const VENDOR: &'static str = "JP Salomeo";
    const URL: &'static str = "https://github.com/ysxiaixsy/ebb";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // The first layout is the default. Both have one stereo aux input: that is
    // the sidechain the kick gets routed into.
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames {
                aux_inputs: &["Sidechain"],
                ..PortNames::const_default()
            },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames {
                aux_inputs: &["Sidechain"],
                ..PortNames::const_default()
            },
            ..AudioIOLayout::const_default()
        },
    ];

    // Note on/off events, for the MIDI trigger mode.
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type Editor = ();
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        // M0 passes the audio through untouched. The gain law is
        // `1 - mix * (1 - curve)`, and until M1 there is no curve (it is
        // always 1), so the gain is 1 whatever Mix is set to.
        let _ = buffer;

        ProcessStatus::Normal
    }
}

impl ClapPlugin for Ebb {
    // Never change this: FL Studio projects store it.
    const CLAP_ID: &'static str = "io.github.ysxiaixsy.ebb";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Sidechain ducking with a pump curve you draw");
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for Ebb {
    // Never change this after the first release.
    const VST3_CLASS_ID: [u8; 16] = *b"EbbSidechainJP01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(Ebb);
nice_export_vst3!(Ebb);
