//! The plugin's parameters: the knobs the host can see, save and automate.
//!
//! The `#[id = "..."]` strings are what FL Studio stores in saved projects.
//! Never rename them.

use nice_plug::params::persist::PersistentField;
use nice_plug::prelude::*;
use parking_lot::{RwLock, RwLockReadGuard};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::curve::Curve;
use crate::presets::FACTORY_PRESETS;

#[derive(Params)]
pub struct EbbParams {
    /// How much of the duck to apply. 0 % leaves the audio alone, 100 % applies
    /// the full curve. The gain is `1 - mix * (1 - curve)`.
    #[id = "mix"]
    pub mix: FloatParam,

    /// What restarts the cycle: the host's song position, a hit on the
    /// sidechain, or a MIDI note. Only host sync exists so far; the other two
    /// modes behave like host sync until their triggers are built.
    #[id = "mode"]
    pub mode: EnumParam<SyncMode>,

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

    /// Audio mode: how loud a hit must be to restart the curve, in dB.
    #[id = "threshold"]
    pub threshold: FloatParam,

    /// Audio and MIDI modes: the shortest time between two triggers, in
    /// milliseconds. Stops one kick's tail, or a flam, from triggering twice.
    #[id = "holdoff"]
    pub holdoff: FloatParam,

    /// Audio mode: listen to the sidechain input, or to the track's own input.
    #[id = "detect_src"]
    pub detect_src: EnumParam<DetectSource>,

    /// The pump curve. Saved with the project but not automatable.
    #[persist = "curve"]
    pub curve: SharedCurve,

    /// The name of the last preset loaded or saved, shown in the preset box.
    /// Saved with the project. Only the GUI and the host touch it, never the
    /// audio thread, so a plain lock is fine.
    #[persist = "preset_name"]
    pub preset_name: Arc<RwLock<PresetName>>,

    /// The window's zoom in percent (100, 150 or 200), set in the settings
    /// panel. Saved with the project. Only the GUI and the host touch it,
    /// never the audio thread. Read it with [`EbbParams::zoom`].
    #[persist = "zoom"]
    pub zoom: Arc<AtomicU32>,
}

impl EbbParams {
    /// The window's zoom. A saved value that is not one of the three choices
    /// opens at 100 %.
    pub fn zoom(&self) -> Zoom {
        Zoom::from_percent(self.zoom.load(Ordering::Relaxed))
    }

    pub fn set_zoom(&self, zoom: Zoom) {
        self.zoom.store(zoom.percent(), Ordering::Relaxed);
    }
}

/// How big the window is drawn: everything in it grows by the same factor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zoom {
    Percent100,
    Percent150,
    Percent200,
}

impl Zoom {
    /// In percent, as saved with the project.
    pub fn percent(self) -> u32 {
        match self {
            Zoom::Percent100 => 100,
            Zoom::Percent150 => 150,
            Zoom::Percent200 => 200,
        }
    }

    /// The choice saved as `percent`, or 100 % for anything else.
    pub fn from_percent(percent: u32) -> Self {
        match percent {
            150 => Zoom::Percent150,
            200 => Zoom::Percent200,
            _ => Zoom::Percent100,
        }
    }

    /// The factor egui scales the window by (1.0 at 100 %).
    pub fn factor(self) -> f32 {
        self.percent() as f32 / 100.0
    }
}

/// The preset name shown in the preset box.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetName {
    pub name: String,
    /// True once the curve was edited after loading or saving the preset. The
    /// box then shows a "*" after the name.
    pub modified: bool,
}

/// What restarts the pump cycle. Fixed `id`s, like [`Length`].
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMode {
    #[id = "host"]
    Host,
    #[id = "audio"]
    Audio,
    #[id = "midi"]
    #[name = "MIDI"]
    Midi,
}

/// Where Audio mode listens for hits. Fixed `id`s, like [`Length`].
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectSource {
    /// The aux input: route a kick into Ebb's sidechain.
    #[id = "sidechain"]
    Sidechain,
    /// The track's own input, before Ebb changes it (for a drum bus).
    #[id = "self"]
    #[name = "Self"]
    OwnInput,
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

            mode: EnumParam::new("Sync", SyncMode::Host),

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
            .with_value_to_string(Arc::new(offset_to_string))
            .with_string_to_value(formatters::s2v_f32_percentage()),

            smooth: FloatParam::new("Smoothing", 0.5, FloatRange::Linear { min: 0.0, max: 5.0 })
                .with_unit(" ms")
                .with_step_size(0.1)
                .with_value_to_string(formatters::v2s_f32_rounded(1)),

            threshold: FloatParam::new(
                "Threshold",
                -18.0,
                FloatRange::Linear {
                    min: -60.0,
                    max: 0.0,
                },
            )
            .with_unit(" dB")
            .with_step_size(0.1)
            .with_value_to_string(formatters::v2s_f32_rounded(1)),

            holdoff: FloatParam::new(
                "Retrigger",
                60.0,
                FloatRange::Linear {
                    min: 10.0,
                    max: 500.0,
                },
            )
            .with_unit(" ms")
            .with_step_size(1.0)
            .with_value_to_string(formatters::v2s_f32_rounded(0)),

            detect_src: EnumParam::new("Detect", DetectSource::Sidechain),

            // A new instance starts with the first factory preset, Classic Pump.
            curve: SharedCurve::new(FACTORY_PRESETS[0].curve()),
            preset_name: Arc::new(RwLock::new(PresetName {
                name: FACTORY_PRESETS[0].name.to_string(),
                modified: false,
            })),
            zoom: Arc::new(AtomicU32::new(Zoom::Percent100.percent())),
        }
    }
}

/// Shows the offset as a whole percentage. A value just below zero rounds to
/// -0, and adding 0.0 turns that into 0, so it never reads "-0".
fn offset_to_string(value: f32) -> String {
    let percent = (value * 100.0).round() + 0.0;
    format!("{percent:.0}")
}

/// The curve, shared between the audio thread and everything that changes it
/// (the editor, background tasks, FL Studio restoring a project).
///
/// A plain `RwLock` is not enough here. When a writer finds the lock taken, it
/// goes to sleep ("parks"). The audio thread then has to wake it when it
/// releases its read lock, and waking a thread can take a lock and allocate
/// memory inside parking_lot, which the audio thread must never do.
///
/// So writers here never sleep: they retry and yield instead. The audio thread
/// only calls [`SharedCurve::try_read`], which never waits, and releasing its
/// lock is then always a single atomic step.
#[derive(Clone)]
pub struct SharedCurve(Arc<RwLock<Curve>>);

impl SharedCurve {
    pub fn new(curve: Curve) -> Self {
        Self(Arc::new(RwLock::new(curve)))
    }

    /// For the audio thread: returns `None` at once if a writer holds the
    /// lock. Keep the guard only long enough to copy the points.
    pub fn try_read(&self) -> Option<RwLockReadGuard<'_, Curve>> {
        self.0.try_read()
    }

    /// For any thread except the audio thread.
    pub fn read(&self) -> RwLockReadGuard<'_, Curve> {
        self.0.read()
    }

    /// Replaces the curve. Never call this on the audio thread.
    ///
    /// Retries until the lock is free, yielding in between, instead of going
    /// to sleep on it (see the type's documentation for why).
    pub fn set(&self, curve: Curve) {
        let mut guard = loop {
            if let Some(guard) = self.0.try_write() {
                break guard;
            }
            std::thread::yield_now();
        };
        *guard = curve;
    }
}

/// Lets `#[persist]` save and restore the curve. Restoring goes through
/// [`SharedCurve::set`], so it never sleeps on the lock either.
impl<'a> PersistentField<'a, Curve> for SharedCurve {
    fn set(&self, new_value: Curve) {
        SharedCurve::set(self, new_value);
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&Curve) -> R,
    {
        f(&self.read())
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
        assert_eq!(*params.curve.read(), FACTORY_PRESETS[0].curve());
        let name = params.preset_name.read();
        assert_eq!(name.name, "Classic Pump");
        assert!(!name.modified);
    }

    #[test]
    fn offset_reads_as_a_whole_percentage_and_never_minus_zero() {
        assert_eq!(offset_to_string(0.0), "0");
        assert_eq!(offset_to_string(-0.003), "0");
        assert_eq!(offset_to_string(-0.0), "0");
        assert_eq!(offset_to_string(0.25), "25");
        assert_eq!(offset_to_string(-0.5), "-50");
        assert_eq!(offset_to_string(0.126), "13");
    }

    #[test]
    fn shared_curve_clones_see_the_same_curve() {
        let shared = SharedCurve::new(FACTORY_PRESETS[0].curve());
        let other = shared.clone();
        other.set(FACTORY_PRESETS[4].curve());
        assert_eq!(*shared.read(), FACTORY_PRESETS[4].curve());
        assert_eq!(*shared.try_read().unwrap(), FACTORY_PRESETS[4].curve());
    }

    #[test]
    fn saving_and_restoring_the_curve_round_trips() {
        let saved = SharedCurve::new(FACTORY_PRESETS[5].curve());
        let restored = SharedCurve::new(FACTORY_PRESETS[0].curve());

        // What `#[persist]` does when FL saves and then reopens a project.
        let json = PersistentField::map(&saved, |curve| serde_json::to_string(curve).unwrap());
        PersistentField::set(&restored, serde_json::from_str::<Curve>(&json).unwrap());

        assert_eq!(*restored.read(), FACTORY_PRESETS[5].curve());
    }

    #[test]
    fn a_new_instance_opens_at_100_percent() {
        assert_eq!(EbbParams::default().zoom(), Zoom::Percent100);
    }

    #[test]
    fn each_zoom_maps_to_its_percent_and_factor() {
        let expected = [
            (Zoom::Percent100, 100, 1.0),
            (Zoom::Percent150, 150, 1.5),
            (Zoom::Percent200, 200, 2.0),
        ];
        for (zoom, percent, factor) in expected {
            assert_eq!(zoom.percent(), percent, "{zoom:?}");
            assert_eq!(zoom.factor(), factor, "{zoom:?}");
            assert_eq!(Zoom::from_percent(percent), zoom);
        }
    }

    #[test]
    fn an_unknown_saved_zoom_opens_at_100_percent() {
        for percent in [0, 99, 125, 175, 300, u32::MAX] {
            assert_eq!(Zoom::from_percent(percent), Zoom::Percent100, "{percent}");
        }
    }

    #[test]
    fn saving_and_restoring_the_zoom_round_trips() {
        let saved = EbbParams::default();
        saved.set_zoom(Zoom::Percent150);
        let restored = EbbParams::default();

        // What `#[persist]` does when FL saves and then reopens a project.
        let json = PersistentField::map(&saved.zoom, |percent| {
            serde_json::to_string(percent).unwrap()
        });
        assert_eq!(json, "150");
        PersistentField::set(&restored.zoom, serde_json::from_str::<u32>(&json).unwrap());

        assert_eq!(restored.zoom(), Zoom::Percent150);
    }

    #[test]
    fn a_writer_waits_for_a_reader_and_then_gets_in() {
        let shared = SharedCurve::new(FACTORY_PRESETS[0].curve());
        let reader = shared.try_read().unwrap();

        let writer = {
            let shared = shared.clone();
            std::thread::spawn(move || shared.set(FACTORY_PRESETS[7].curve()))
        };
        // While the reader holds the lock, the writer cannot get in.
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(!writer.is_finished());
        assert_eq!(*reader, FACTORY_PRESETS[0].curve());

        drop(reader);
        writer.join().unwrap();
        assert_eq!(*shared.read(), FACTORY_PRESETS[7].curve());
    }
}
