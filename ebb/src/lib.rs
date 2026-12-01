//! Ebb: a sidechain ducking plugin where you draw the pump curve.

use nice_plug::prelude::*;
use nice_plug_egui::{
    EguiEditor, EguiEditorState, EguiNiceSettings, RepaintNotifier, create_egui_editor,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

mod clock;
mod curve;
mod editor;
mod params;
mod presets;
mod smoother;

use clock::{HostClock, HostTransport};
use curve::{CurveSnapshot, MAX_POINTS, Point};
use editor::EbbEditor;
use params::EbbParams;
use presets::FACTORY_PRESETS;
use smoother::OnePole;

/// Work the audio thread hands to FL Studio's main thread, because it needs a
/// lock or new memory, which the audio thread must never use.
pub enum EbbTask {
    /// Replace the curve with the preset in [`PresetRequest::index`].
    LoadRequestedPreset,
}

/// The factory preset the audio thread wants loaded, shared with the task
/// that loads it.
///
/// The audio thread only posts a task when none is waiting, and the task loads
/// whatever preset is newest when it runs. Moving the preset parameter a
/// thousand times a second still queues only a few tasks, and the last choice
/// always wins.
#[derive(Default)]
struct PresetRequest {
    index: AtomicUsize,
    task_waiting: AtomicBool,
}

pub struct Ebb {
    params: Arc<EbbParams>,
    /// The temporary preset parameter's value in the last block, to notice
    /// when it changes. `None` until the first block.
    last_preset: Option<i32>,
    preset_request: Arc<PresetRequest>,

    /// Sample rate from the host, set in `activate()`.
    sample_rate: f32,
    /// Position in the pump cycle.
    clock: HostClock,
    /// The audio thread's own copy of the curve, with its lookup table.
    curve: CurveSnapshot,
    /// Smooths the gain so the drop at the start of each cycle does not
    /// click.
    gain_smoother: OnePole,

    editor_state: Arc<EguiEditorState>,
    /// Lets the audio thread ask the GUI to redraw. Safe to call from
    /// `process()`: it only sets an atomic flag.
    repaint_notifier: RepaintNotifier,
    /// The position in the cycle at the end of the last block (0 to 1, as
    /// `f32` bits), for the window's playhead.
    playhead: Arc<AtomicU32>,
}

impl Default for Ebb {
    fn default() -> Self {
        Self {
            params: Arc::new(EbbParams::default()),
            last_preset: None,
            preset_request: Arc::default(),
            sample_rate: 44100.0,
            clock: HostClock::default(),
            curve: CurveSnapshot::new(),
            gain_smoother: OnePole::new(1.0),
            editor_state: EguiEditorState::from_size(editor::WINDOW_SIZE, 1.0),
            repaint_notifier: RepaintNotifier::new(),
            playhead: Arc::new(AtomicU32::new(f32::NAN.to_bits())),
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

    type Editor = EguiEditor<EbbEditor>;
    type SysExMessage = ();
    type BackgroundTask = EbbTask;

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn task_executor(&mut self) -> TaskExecutor<Self> {
        let curve = self.params.curve.clone();
        let request = self.preset_request.clone();
        // Runs on FL Studio's main thread, where waiting for the lock and
        // allocating the new curve are fine.
        Box::new(move |task| match task {
            EbbTask::LoadRequestedPreset => {
                // Clear the flag before reading the index: a change that
                // lands after this point posts a new task, so it is never
                // lost.
                request.task_waiting.store(false, Ordering::Release);
                let index = request.index.load(Ordering::Acquire);
                if let Some(preset) = FACTORY_PRESETS.get(index) {
                    curve.set(preset.curve());
                }
            }
        })
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        create_egui_editor(
            self.editor_state.clone(),
            self.repaint_notifier.clone(),
            EguiNiceSettings::new(),
            EbbEditor::new(self.params.clone(), self.playhead.clone()),
        )
    }

    fn activate(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        true
    }

    fn reset(&mut self) {
        self.clock.reset();
        self.gain_smoother.reset(1.0);
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        // Pick up a changed curve (an edit, a preset, or FL restoring a
        // project). `try_read` never waits: if the lock is busy, the old
        // curve plays for one more block. Only the points are copied while
        // the lock is held; the lookup table is rebuilt after releasing it,
        // so a writer never waits on us for long.
        let mut points = [Point::new(0.0, 0.0); MAX_POINTS];
        let copied = self.params.curve.try_read().map(|curve| {
            let len = curve.points.len().min(MAX_POINTS);
            points[..len].copy_from_slice(&curve.points[..len]);
            len
        });
        if let Some(len) = copied {
            self.curve.update(&points[..len]);
        }

        // When the temporary preset parameter changes, ask the main thread to
        // load that preset. The first block only notes the value: after FL
        // reopens a project, the curve must come from the saved state, not
        // from the parameter loading its preset again.
        let preset = self.params.preset.value();
        if self.last_preset.is_some_and(|last| last != preset) {
            let request = &self.preset_request;
            request.index.store(preset as usize, Ordering::Release);
            if !request.task_waiting.swap(true, Ordering::AcqRel) {
                context.execute_gui(EbbTask::LoadRequestedPreset);
            }
        }
        self.last_preset = Some(preset);

        let transport = context.transport();
        let host = HostTransport {
            playing: transport.playing,
            tempo: transport.tempo,
            pos_beats: transport.pos_beats(),
        };
        let position = self
            .clock
            .begin_block(host, self.sample_rate, buffer.samples());
        let mix = self.params.mix.value();
        let cycle_beats = self.params.length.value().beats();
        let offset = f64::from(self.params.offset.value());
        self.gain_smoother
            .set_time(self.params.smooth.value(), self.sample_rate);

        let mut phase = f32::NAN;
        for (n, channel_samples) in buffer.iter_samples().enumerate() {
            phase = position.phase(n, cycle_beats, offset);
            // Mix blends between no duck (gain 1) and the full curve.
            let target = 1.0 - mix * (1.0 - self.curve.gain(phase));
            let gain = self.gain_smoother.next(target);

            for sample in channel_samples {
                *sample *= gain;
            }
        }

        // Show where the cycle is in the window. An empty block leaves the
        // last value in place.
        if !phase.is_nan() {
            self.playhead.store(phase.to_bits(), Ordering::Relaxed);
        }
        if self.editor_state.is_open() {
            self.repaint_notifier.request_repaint();
        }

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
