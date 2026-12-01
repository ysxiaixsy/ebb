//! Ebb's window: the top bar, the curve editor and the bottom bar, laid out
//! as in the approved mockup (`docs/design/mockup.html`).
//!
//! Every control sits at a fixed position, in logical pixels from the top-left
//! corner of its bar, copied from the mockup.

mod curve_view;
mod theme;
mod widgets;

use egui::{Align2, FontId, Pos2, Rect, Stroke, Vec2, vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::editor::dpi::LogicalSize;
use nice_plug_egui::{Frame, NiceEguiApp};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::params::{EbbParams, SyncMode};
use crate::presets::FACTORY_PRESETS;
use curve_view::CurveEditor;

/// The window's size at 100 % zoom.
pub const WINDOW_SIZE: LogicalSize<f32> =
    LogicalSize::new(theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT);

/// The labels of the Sync switch, left to right.
const SYNC_OPTIONS: [(SyncMode, &str); 3] = [
    (SyncMode::Host, "Host"),
    (SyncMode::Audio, "Audio"),
    (SyncMode::Midi, "MIDI"),
];

pub struct EbbEditor {
    params: Arc<EbbParams>,
    /// The audio thread's position in the cycle (0 to 1), as `f32` bits.
    /// Anything outside 0..1 (such as NaN) hides the playhead.
    playhead: Arc<AtomicU32>,
    /// Set while the window is open.
    gui_context: Option<GuiContext>,
    /// The interactive curve editor's state (selection, drags, menu).
    curve_editor: CurveEditor,
}

impl EbbEditor {
    pub fn new(params: Arc<EbbParams>, playhead: Arc<AtomicU32>) -> Self {
        Self {
            params,
            playhead,
            gui_context: None,
            curve_editor: CurveEditor::default(),
        }
    }
}

impl NiceEguiApp for EbbEditor {
    fn build(
        &mut self,
        _egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        self.gui_context = Some(nice_gui_ctx);
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.gui_context = None;
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut Frame) {
        let Some(gui_context) = self.gui_context.as_ref() else {
            return;
        };
        let setter = gui_context.param_setter();
        let params = &self.params;
        // A cheap handle to the same painter, so `ui` stays free for the
        // controls.
        let painter = ui.painter().clone();

        // The three bands of the window.
        let origin = ui.max_rect().min;
        let width = theme::WINDOW_WIDTH;
        let top_bar = Rect::from_min_size(origin, vec2(width, theme::TOP_BAR_HEIGHT));
        let editor = Rect::from_min_size(top_bar.left_bottom(), vec2(width, theme::EDITOR_HEIGHT));
        let bottom_bar =
            Rect::from_min_size(editor.left_bottom(), vec2(width, theme::BOTTOM_BAR_HEIGHT));

        painter.rect_filled(top_bar.union(bottom_bar), 0.0, theme::BG);
        painter.rect_filled(top_bar, 0.0, theme::PANEL);
        painter.rect_filled(bottom_bar, 0.0, theme::PANEL);
        let edge = Stroke::new(1.0, theme::BAR_EDGE);
        painter.hline(top_bar.x_range(), top_bar.bottom() - 0.5, edge);
        painter.hline(bottom_bar.x_range(), bottom_bar.top() + 0.5, edge);

        // ---- Top bar: logo, preset, sync mode ----
        widgets::logo(&painter, at(top_bar, 14.0, 7.5));
        let preset_name = FACTORY_PRESETS
            .get(params.preset.value() as usize)
            .map_or("", |preset| preset.name);
        widgets::preset_box(
            ui,
            place(top_bar, 182.0, 6.5, 180.0, theme::FIELD_HEIGHT),
            preset_name,
        );
        widgets::segmented(
            ui,
            place(top_bar, 466.0, 5.5, 164.0, 28.0),
            &params.mode,
            &setter,
            &SYNC_OPTIONS,
        );

        // ---- Curve editor ----
        // Edit a copy, and hand it back to the shared curve only when it
        // changed. The audio thread picks it up on its next block.
        let mut curve = params.curve.read().clone();
        let playhead = f32::from_bits(self.playhead.load(Ordering::Relaxed));
        let playhead = (0.0..1.0).contains(&playhead).then_some(playhead);
        if self
            .curve_editor
            .show(ui, editor, &mut curve, playhead, false)
        {
            params.curve.set(curve);
        }

        // ---- Bottom bar: Mix, Length, Offset, settings ----
        widgets::mix_knob(
            ui,
            place(bottom_bar, 14.0, 8.5, theme::KNOB_SIZE, theme::KNOB_SIZE),
            &params.mix,
            &setter,
        );
        painter.text(
            at(bottom_bar, 80.0, 36.5),
            Align2::LEFT_CENTER,
            "MIX",
            FontId::proportional(theme::MIX_LABEL_SIZE),
            theme::TEXT,
        );
        painter.vline(
            bottom_bar.left() + 119.5,
            bottom_bar.top() + 18.5..=bottom_bar.top() + 54.5,
            Stroke::new(1.0, theme::GRID),
        );

        widgets::caption(&painter, at(bottom_bar, 138.0, 15.5), "LENGTH");
        widgets::enum_field(
            ui,
            place(bottom_bar, 138.0, 31.5, 64.0, theme::FIELD_HEIGHT),
            &params.length,
            &setter,
        );

        widgets::caption(&painter, at(bottom_bar, 220.0, 15.5), "OFFSET");
        widgets::float_field(
            ui,
            place(bottom_bar, 220.0, 31.5, 70.0, theme::FIELD_HEIGHT),
            &params.offset,
            &setter,
        );

        // The Thresh field joins here in Audio mode once the audio trigger
        // exists.

        widgets::settings_button(ui, place(bottom_bar, 596.0, 21.5, 30.0, 30.0));
    }
}

/// The point `(x, y)` pixels from the top-left corner of `area`.
fn at(area: Rect, x: f32, y: f32) -> Pos2 {
    area.min + vec2(x, y)
}

/// A `width` x `height` rectangle whose top-left corner is `(x, y)` pixels
/// from the top-left corner of `area`.
fn place(area: Rect, x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_min_size(at(area, x, y), Vec2::new(width, height))
}
