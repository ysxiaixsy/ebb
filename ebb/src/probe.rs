//! Temporary M0 routing probe.
//!
//! This answers one question before any real DSP exists: does FL Studio send
//! sidechain audio and MIDI notes into Ebb? The audio thread writes what it sees
//! into atomics, and a small text window shows them. The real GUI replaces this
//! module in milestone M3.

use egui::{Margin, ProgressBar};
use nice_plug::util;
use nice_plug_egui::{Frame, NiceEguiApp};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// Stored in `last_note` before the first note-on arrives.
pub const NO_NOTE: u32 = u32::MAX;

/// Values the audio thread publishes for the probe window.
///
/// Everything is an atomic so the audio thread never waits on a lock.
/// `aux_peak` holds an `f32` as its raw bits, because the standard library has
/// no atomic float.
pub struct ProbeState {
    /// Decaying peak level of the sidechain input, as linear gain (f32 bits).
    pub aux_peak: AtomicU32,
    /// Channel count of the sidechain buffer the host gave us. 0 = no buffer.
    pub aux_channels: AtomicU32,
    /// Number of note-on events received since the plugin was loaded.
    pub note_ons: AtomicU32,
    /// Key number of the last note-on, or [`NO_NOTE`].
    pub last_note: AtomicU32,
    /// MIDI channel (0-15) of the last note-on.
    pub last_channel: AtomicU32,
    /// Number of `process()` calls, to show audio is running at all.
    pub blocks: AtomicU32,
}

impl Default for ProbeState {
    fn default() -> Self {
        Self {
            aux_peak: AtomicU32::new(0.0f32.to_bits()),
            aux_channels: AtomicU32::new(0),
            note_ons: AtomicU32::new(0),
            last_note: AtomicU32::new(NO_NOTE),
            last_channel: AtomicU32::new(0),
            blocks: AtomicU32::new(0),
        }
    }
}

/// The text-only probe window.
pub struct ProbeEditor {
    probe: Arc<ProbeState>,
}

impl ProbeEditor {
    pub fn new(probe: Arc<ProbeState>) -> Self {
        Self { probe }
    }
}

impl NiceEguiApp for ProbeEditor {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut Frame) {
        let p = &self.probe;
        let aux_channels = p.aux_channels.load(Ordering::Relaxed);
        let aux_peak = f32::from_bits(p.aux_peak.load(Ordering::Relaxed));
        let note_ons = p.note_ons.load(Ordering::Relaxed);
        let last_note = p.last_note.load(Ordering::Relaxed);
        let last_channel = p.last_channel.load(Ordering::Relaxed);
        let blocks = p.blocks.load(Ordering::Relaxed);

        egui::Frame::new()
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.heading("Ebb routing probe");
                ui.add_space(8.0);

                ui.label(format!("Audio blocks processed: {blocks}"));
                ui.add_space(8.0);

                ui.strong("Sidechain (aux input)");
                if aux_channels == 0 {
                    ui.label("Missing: the host gave no aux buffer");
                } else {
                    let db = util::gain_to_db(aux_peak);
                    let text = if aux_peak > util::MINUS_INFINITY_GAIN {
                        format!("{db:.1} dBFS ({aux_channels} ch)")
                    } else {
                        format!("-inf dBFS ({aux_channels} ch)")
                    };
                    // Map -60..0 dBFS onto the bar.
                    let fill = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
                    ui.add(ProgressBar::new(fill).text(text));
                }
                ui.add_space(8.0);

                ui.strong("MIDI");
                ui.label(format!("Note-ons received: {note_ons}"));
                if last_note == NO_NOTE {
                    ui.label("Last note: none yet");
                } else {
                    // Show channels as 1-16, like FL does.
                    ui.label(format!(
                        "Last note: {last_note} on channel {}",
                        last_channel + 1
                    ));
                }
            });
    }
}
