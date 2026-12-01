//! Every colour and size of the window, in one place (the "Tide" look).
//!
//! The values come from the approved mockup (`docs/design/mockup.html`) and
//! the Figma file. Change them here, and only here.

use egui::Color32;

// ---- Tide colours ----

/// Window background (deep navy).
pub const BG: Color32 = Color32::from_rgb(0x0B, 0x16, 0x22);
/// Top and bottom bars.
pub const PANEL: Color32 = Color32::from_rgb(0x12, 0x20, 0x2E);
/// Grid lines, field borders.
pub const GRID: Color32 = Color32::from_rgb(0x1E, 0x32, 0x42);
/// The curve line and active controls (seafoam).
pub const CURVE: Color32 = Color32::from_rgb(0x4F, 0xD1, 0xC5);
/// The area under the curve ("water"): `CURVE` at 15 %.
pub const CURVE_FILL: Color32 = Color32::from_rgba_unmultiplied_const(0x4F, 0xD1, 0xC5, 38);
/// Curve point handles.
pub const HANDLE: Color32 = Color32::from_rgb(0xE6, 0xF1, 0xF5);
/// Selected point, playhead (warm sand).
pub const ACCENT: Color32 = Color32::from_rgb(0xF6, 0xAD, 0x55);
/// Labels.
pub const TEXT: Color32 = Color32::from_rgb(0x9F, 0xB3, 0xC8);
/// Values, wordmark.
pub const TEXT_STRONG: Color32 = Color32::from_rgb(0xE6, 0xF1, 0xF5);

// ---- Derived colours ----

/// Vertical line at each quarter of the cycle.
pub const BEAT_LINE: Color32 = GRID;
/// Vertical lines between beat lines: `GRID` at 45 %.
pub const SUB_LINE: Color32 = Color32::from_rgba_unmultiplied_const(0x1E, 0x32, 0x42, 115);
/// Horizontal gain lines: `GRID` at 50 %.
pub const GAIN_LINE: Color32 = Color32::from_rgba_unmultiplied_const(0x1E, 0x32, 0x42, 128);
/// Line between the bars and the curve editor.
pub const BAR_EDGE: Color32 = GRID;
/// "No sidechain signal" notice background: `ACCENT` at 14 %.
/// Unused until the notice exists (it comes with the audio trigger).
#[allow(dead_code)]
pub const NOTICE_FILL: Color32 = Color32::from_rgba_unmultiplied_const(0xF6, 0xAD, 0x55, 36);
/// Notice outline: `ACCENT` at 60 %.
#[allow(dead_code)]
pub const NOTICE_BORDER: Color32 = Color32::from_rgba_unmultiplied_const(0xF6, 0xAD, 0x55, 153);
/// Right-click menu shadow: black at 40 %.
pub const MENU_SHADOW: Color32 = Color32::from_black_alpha(102);

// ---- Window layout (logical px) ----

pub const WINDOW_WIDTH: f32 = 640.0;
pub const WINDOW_HEIGHT: f32 = 400.0;
pub const TOP_BAR_HEIGHT: f32 = 40.0;
pub const BOTTOM_BAR_HEIGHT: f32 = 72.0;
/// The curve editor fills the space between the bars.
pub const EDITOR_HEIGHT: f32 = WINDOW_HEIGHT - TOP_BAR_HEIGHT - BOTTOM_BAR_HEIGHT;

/// Height of text fields and the preset box.
pub const FIELD_HEIGHT: f32 = 26.0;
/// Corner radius of fields and the preset box.
pub const FIELD_RADIUS: u8 = 6;
/// Diameter of the Mix knob.
pub const KNOB_SIZE: f32 = 56.0;
/// Size of the logo mark in the top bar.
pub const MARK_SIZE: f32 = 24.0;

// ---- Text sizes (egui's default font) ----

/// The "ebb" wordmark next to the mark.
pub const WORDMARK_SIZE: f32 = 19.0;
/// Values in fields, the preset name, the knob's value.
pub const VALUE_SIZE: f32 = 12.0;
/// Segmented control labels (Host / Audio / MIDI).
pub const SEGMENT_SIZE: f32 = 11.0;
/// The "MIX" label.
pub const MIX_LABEL_SIZE: f32 = 10.0;
/// Small caps captions above fields ("LENGTH", "OFFSET").
pub const CAPTION_SIZE: f32 = 9.0;
/// Axis labels in the curve editor (monospace).
pub const AXIS_SIZE: f32 = 10.0;
