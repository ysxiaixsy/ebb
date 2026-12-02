//! Ebb: a sidechain ducking plugin where you draw the pump curve.

use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, EguiNiceSettings, RepaintNotifier, create_egui_editor};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

mod clock;
mod curve;
mod detector;
mod editor;
mod params;
mod presets;
mod smoother;

use clock::{HostClock, HostTransport, TriggerClock, TriggerState};
use curve::{CurveSnapshot, MAX_POINTS, Point};
use detector::{Detector, SignalPresence};
use editor::{EbbEditor, ZoomedEditor};
use params::{DetectSource, EbbParams, SyncMode};
use smoother::OnePole;

pub struct Ebb {
    params: Arc<EbbParams>,

    /// Sample rate from the host, set in `activate()`.
    sample_rate: f32,
    /// Position in the pump cycle in Host mode.
    clock: HostClock,
    /// Position in the pump cycle in Audio and MIDI mode.
    trigger_clock: TriggerClock,
    /// Notices hits on the sidechain (or the track's own input) in Audio mode.
    detector: Detector,
    /// Whether anything arrives on the sidechain, in Audio mode with Detect
    /// set to Sidechain.
    sidechain_presence: SignalPresence,
    /// The Sync mode in the last block, to start the trigger modes fresh when
    /// the mode changes.
    last_mode: SyncMode,
    /// The curve's gain on the last sample. While a positive offset delays a
    /// triggered curve, the gain holds this value.
    held_gain: f32,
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
    /// Shared with the window: false shows "No sidechain signal".
    sidechain_present: Arc<AtomicBool>,
}

impl Default for Ebb {
    fn default() -> Self {
        Self {
            params: Arc::new(EbbParams::default()),
            sample_rate: 44100.0,
            clock: HostClock::default(),
            trigger_clock: TriggerClock::default(),
            detector: Detector::new(),
            sidechain_presence: SignalPresence::new(),
            last_mode: SyncMode::Host,
            held_gain: 1.0,
            curve: CurveSnapshot::new(),
            gain_smoother: OnePole::new(1.0),
            editor_state: EguiEditorState::from_size(editor::WINDOW_SIZE, 1.0),
            repaint_notifier: RepaintNotifier::new(),
            playhead: Arc::new(AtomicU32::new(f32::NAN.to_bits())),
            sidechain_present: Arc::new(AtomicBool::new(false)),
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

    type Editor = ZoomedEditor;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    // The host asks for this once, right after creating the plugin and before
    // it restores a project, so the editor reads the saved zoom later: when
    // the host asks for the window's size and when the window opens.
    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        // The display's own scale: the window writes it, the wrapper reads it
        // to tell the host the zoomed size.
        let display_scale = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let inner = create_egui_editor(
            self.editor_state.clone(),
            self.repaint_notifier.clone(),
            // Not resizable by dragging: the zoom in the settings panel sets
            // the size.
            EguiNiceSettings::new(),
            EbbEditor::new(
                self.params.clone(),
                self.playhead.clone(),
                self.sidechain_present.clone(),
                display_scale.clone(),
            ),
        )?;
        Some(ZoomedEditor::new(
            inner,
            self.params.clone(),
            self.editor_state.clone(),
            display_scale,
        ))
    }

    fn activate(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.detector.set_sample_rate(self.sample_rate);
        self.sidechain_presence.set_sample_rate(self.sample_rate);
        true
    }

    fn reset(&mut self) {
        self.clock.reset();
        self.trigger_clock.reset();
        self.detector.reset();
        self.sidechain_presence.reset();
        self.held_gain = 1.0;
        self.gain_smoother.reset(1.0);
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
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

        let transport = context.transport();
        let tempo = transport.tempo;
        let host = HostTransport {
            playing: transport.playing,
            tempo,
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

        // The trigger modes start fresh whenever the Sync mode changes.
        let mode = self.params.mode.value();
        if mode != self.last_mode {
            self.trigger_clock.reset();
            self.detector.reset();
            self.last_mode = mode;
        }
        let cycle_samples = clock::cycle_samples(cycle_beats, tempo, self.sample_rate);
        let holdoff = (self.params.holdoff.value() * 0.001 * self.sample_rate).max(0.0) as u32;
        let threshold = util::db_to_gain(self.params.threshold.value());
        let detect_src = self.params.detect_src.value();
        // The sidechain's channels, if the host connected one.
        let sidechain = aux.inputs.first().map(|input| input.as_slice_immutable());
        // MIDI notes arrive in time order; each one is handled on its own
        // sample.
        let mut next_event = if mode == SyncMode::Midi {
            context.next_event()
        } else {
            None
        };

        // The phase shown in the window for the last sample: NaN hides the
        // playhead (trigger modes between hits).
        let mut shown_phase = f32::NAN;
        for (n, mut channel_samples) in buffer.iter_samples().enumerate() {
            let curve_gain = if mode == SyncMode::Host {
                let phase = position.phase(n, cycle_beats, offset);
                shown_phase = phase;
                self.curve.gain(phase)
            } else {
                let hit = match mode {
                    SyncMode::Audio => {
                        // Loudness of this sample: the larger of |L| and |R|.
                        let level = match detect_src {
                            DetectSource::Sidechain => {
                                let level = sidechain.map_or(0.0, |channels| {
                                    channels
                                        .iter()
                                        .map(|channel| channel.get(n).map_or(0.0, |s| s.abs()))
                                        .fold(0.0, f32::max)
                                });
                                self.sidechain_presence.process(level);
                                level
                            }
                            // The track's own input, before Ebb changes it.
                            DetectSource::OwnInput => channel_samples
                                .iter_mut()
                                .map(|s| s.abs())
                                .fold(0.0, f32::max),
                        };
                        self.detector.process(level, threshold)
                    }
                    _ => {
                        let mut hit = false;
                        while let Some(event) = next_event {
                            if event.timing() as usize > n {
                                break;
                            }
                            hit |= matches!(event, NoteEvent::NoteOn { .. });
                            next_event = context.next_event();
                        }
                        hit
                    }
                };
                if hit {
                    self.trigger_clock.trigger(holdoff, offset, cycle_samples);
                }
                match self.trigger_clock.tick(cycle_samples) {
                    TriggerState::Idle => {
                        shown_phase = f32::NAN;
                        self.curve.gain(1.0)
                    }
                    TriggerState::Waiting => {
                        shown_phase = f32::NAN;
                        self.held_gain
                    }
                    TriggerState::Playing(phase) => {
                        shown_phase = phase;
                        self.curve.gain(phase)
                    }
                }
            };
            self.held_gain = curve_gain;

            // Mix blends between no duck (gain 1) and the full curve.
            let target = 1.0 - mix * (1.0 - curve_gain);
            let gain = self.gain_smoother.next(target);
            for sample in channel_samples.iter_mut() {
                *sample *= gain;
            }
        }

        // Show where the cycle is in the window. An empty block leaves the
        // last value in place.
        if buffer.samples() > 0 {
            self.playhead
                .store(shown_phase.to_bits(), Ordering::Relaxed);
        }
        self.sidechain_present
            .store(self.sidechain_presence.is_present(), Ordering::Relaxed);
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
