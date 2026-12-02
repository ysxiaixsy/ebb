//! Ebb's window: the top bar, the curve editor and the bottom bar, laid out
//! as in the approved mockup (`docs/design/mockup.html`).
//!
//! Every control sits at a fixed position, in logical pixels from the top-left
//! corner of its bar, copied from the mockup.

mod curve_view;
mod history;
mod theme;
mod widgets;

use egui::{Align2, FontId, Key, KeyboardShortcut, Modifiers, Pos2, Rect, Stroke, Vec2, vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::editor::dpi::{LogicalSize, NativeSize};
use nice_plug::editor::{HostMethods, SpawnedEditor};
use nice_plug::prelude::{Editor, ParentWindowHandle, ResizeHint, TrackInfo};
use nice_plug_egui::{EguiEditor, EguiEditorHandle, EguiEditorState, Frame, NiceEguiApp};
use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::curve::Curve;
use crate::params::{DetectSource, EbbParams, PresetName, SyncMode, Zoom};
use crate::presets::{self, FACTORY_PRESETS, UserPreset};
use curve_view::CurveEditor;
use history::History;
use widgets::PresetAction;

/// The window's size at 100 % zoom. The layout below is always in these
/// units: egui's zoom factor scales all of it.
pub const WINDOW_SIZE: LogicalSize<f32> =
    LogicalSize::new(theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT);

/// Ebb's editor as the host sees it: nice-plug-egui's editor, except that it
/// tells the host the window's size with the zoom applied.
///
/// nice-plug-egui 0.6 creates the window at its size times its zoom, but
/// reports the size without the zoom. The host would then make room for a
/// 100 % window and cut off a 150 % or 200 % one.
///
/// The size reported is the zoom chosen in the settings panel. When it
/// differs from the window's current zoom (a project was just loaded), the
/// window grows or shrinks to it on its first frame and asks the host for
/// the new size.
pub struct ZoomedEditor {
    inner: EguiEditor<EbbEditor>,
    params: Arc<EbbParams>,
    /// The same state the inner editor uses, for the display's scale before
    /// the window has drawn its first frame.
    state: Arc<EguiEditorState>,
    /// The display's own scale (for example 1.25 for 125 % Windows scaling),
    /// as `f32` bits, written by the window every frame. 0 until then.
    display_scale: Arc<AtomicU32>,
}

impl ZoomedEditor {
    pub fn new(
        inner: EguiEditor<EbbEditor>,
        params: Arc<EbbParams>,
        state: Arc<EguiEditorState>,
        display_scale: Arc<AtomicU32>,
    ) -> Self {
        Self {
            inner,
            params,
            state,
            display_scale,
        }
    }
}

impl Editor for ZoomedEditor {
    type Handle = EguiEditorHandle;

    fn spawn(
        &self,
        parent: Option<ParentWindowHandle>,
        wait_for_parent: bool,
        fallback_scale_factor: Option<f64>,
        gui_context: GuiContext,
        host: Option<HostMethods>,
    ) -> Result<SpawnedEditor<Self::Handle>, Box<dyn Error>> {
        self.inner.spawn(
            parent,
            wait_for_parent,
            fallback_scale_factor,
            gui_context,
            host,
        )
    }

    fn size(&self) -> NativeSize<u32> {
        // Start from the fixed 640 x 400 every time, times the zoom, times the
        // display's own scale. That scale must not include the zoom: the
        // window's stored scale does (baseview reports display x zoom, which
        // is what made the window grow twice), egui's native pixels per point
        // does not. The window records the latter every frame; before its
        // first frame, take the zoom back out of the stored scale.
        let known = f32::from_bits(self.display_scale.load(Ordering::Relaxed));
        let scale = if known.is_finite() && known > 0.0 {
            known
        } else {
            unzoomed_scale(
                self.inner.size(),
                self.state.logical_size(),
                self.state.user_scale_factor(),
            )
        };
        zoomed_native_size(self.params.zoom(), scale)
    }

    fn resize_hint(&self) -> ResizeHint {
        self.inner.resize_hint()
    }

    fn track_info_updated(&self, info: TrackInfo) {
        self.inner.track_info_updated(info);
    }

    unsafe fn assume_standalone_in_process(&self) {
        // Safety: the caller upholds the same rules as for the inner editor.
        unsafe { self.inner.assume_standalone_in_process() }
    }
}

/// The display's own scale, from the window's stored size measured in native
/// and logical pixels, with the zoom `zoom` it was stored at taken back out.
/// 1.0 if the size is not known yet.
fn unzoomed_scale(native: NativeSize<u32>, logical: LogicalSize<f32>, zoom: f32) -> f32 {
    if native.width > 0 && logical.width > 0.0 && zoom > 0.0 {
        native.width as f32 / logical.width / zoom
    } else {
        1.0
    }
}

/// The window's size in the display's pixels: 640 x 400 at `zoom`, on a
/// display that scales by `display_scale`.
fn zoomed_native_size(zoom: Zoom, display_scale: f32) -> NativeSize<u32> {
    let scale = |logical: f32| (logical * zoom.factor() * display_scale).round() as u32;
    NativeSize {
        width: scale(WINDOW_SIZE.width),
        height: scale(WINDOW_SIZE.height),
    }
}

/// Makes egui draw at `zoom`. egui applies it on the next frame; the window
/// (nice-plug-egui's egui-baseview) then resizes itself to match and asks the
/// host for the new size.
fn apply_zoom(ctx: &egui::Context, zoom: Zoom) {
    if ctx.zoom_factor() != zoom.factor() {
        ctx.set_zoom_factor(zoom.factor());
    }
}

/// Undo: Ctrl+Z.
const UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
/// Redo: Ctrl+Y, or Ctrl+Shift+Z.
const REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
const REDO_SHIFT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);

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
    /// False while nothing arrives on the sidechain (from the audio thread).
    sidechain_present: Arc<AtomicBool>,
    /// The display's own scale, shared with the [`ZoomedEditor`] (see there).
    display_scale: Arc<AtomicU32>,
    /// Set while the window is open.
    gui_context: Option<GuiContext>,
    /// The interactive curve editor's state (selection, drags, menu).
    curve_editor: CurveEditor,
    /// Whether moved and added points snap to the grid. Set in the settings
    /// panel; kept while the plugin is loaded.
    snap: bool,
    /// The user presets on disk, read when the window opens and after saving.
    user_presets: Vec<UserPreset>,
    /// Earlier and later versions of the curve, for undo and redo.
    history: History<Curve>,
    /// True from the first change of an edit until the mouse lets go, so a
    /// whole drag is one undo step.
    edit_in_progress: bool,
}

impl EbbEditor {
    pub fn new(
        params: Arc<EbbParams>,
        playhead: Arc<AtomicU32>,
        sidechain_present: Arc<AtomicBool>,
        display_scale: Arc<AtomicU32>,
    ) -> Self {
        Self {
            params,
            playhead,
            sidechain_present,
            display_scale,
            gui_context: None,
            curve_editor: CurveEditor::default(),
            snap: false,
            user_presets: Vec::new(),
            history: History::new(),
            edit_in_progress: false,
        }
    }

    /// Replaces the curve with `curve` as an undoable step, as a preset load
    /// does.
    fn replace_curve(&mut self, curve: Curve) {
        let before = self.params.curve.read().clone();
        self.history.record(before);
        self.params.curve.set(curve);
        self.curve_editor.clear_selection();
    }

    /// Ctrl+Z and Ctrl+Y (or Ctrl+Shift+Z). Not while a text field has the
    /// keyboard, where they belong to the text.
    fn handle_undo_keys(&mut self, ui: &egui::Ui) {
        if ui.ctx().text_edit_focused() {
            return;
        }
        // Check Ctrl+Shift+Z before Ctrl+Z: egui's shortcut matching ignores
        // an extra Shift.
        let (undo, redo) = ui.input_mut(|input| {
            let redo = input.consume_shortcut(&REDO_SHIFT) || input.consume_shortcut(&REDO);
            let undo = !redo && input.consume_shortcut(&UNDO);
            (undo, redo)
        });
        if !undo && !redo {
            return;
        }
        let current = self.params.curve.read().clone();
        let other = if undo {
            self.history.undo(current)
        } else {
            self.history.redo(current)
        };
        if let Some(curve) = other {
            self.params.curve.set(curve);
            self.params.preset_name.write().modified = true;
            self.curve_editor.clear_selection();
        }
    }

    /// Reads the user presets folder again.
    fn refresh_user_presets(&mut self) {
        self.user_presets = presets::user_presets_dir()
            .map(|dir| presets::list_user_presets(&dir))
            .unwrap_or_default();
    }

    /// Carries out what the user picked in the preset menu. Runs on the GUI
    /// thread, where file access and locks are fine.
    fn apply_preset_action(&mut self, action: PresetAction) {
        match action {
            PresetAction::Factory(index) => {
                if let Some(preset) = FACTORY_PRESETS.get(index) {
                    self.replace_curve(preset.curve());
                    set_preset_name(&self.params, preset.name);
                }
            }
            PresetAction::User(index) => {
                if let Some(path) = self.user_presets.get(index).map(|p| p.path.clone()) {
                    match presets::load_user_preset(&path) {
                        Ok((name, curve)) => {
                            self.replace_curve(curve);
                            set_preset_name(&self.params, &name);
                        }
                        // The file changed or vanished since the list was
                        // read: show the folder as it is now.
                        Err(_) => self.refresh_user_presets(),
                    }
                }
            }
            PresetAction::SaveAs(name) => {
                if let Some(dir) = presets::user_presets_dir() {
                    let curve = self.params.curve.read().clone();
                    if presets::save_user_preset(&dir, &name, &curve).is_ok() {
                        set_preset_name(&self.params, &name);
                    }
                }
                self.refresh_user_presets();
            }
            PresetAction::OpenFolder => {
                if let Some(dir) = presets::user_presets_dir()
                    && std::fs::create_dir_all(&dir).is_ok()
                {
                    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                }
            }
        }
    }
}

/// Shows `name` in the preset box, without the "*".
fn set_preset_name(params: &EbbParams, name: &str) {
    *params.preset_name.write() = PresetName {
        name: name.to_string(),
        modified: false,
    };
}

impl NiceEguiApp for EbbEditor {
    fn build(
        &mut self,
        egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        // Open at the zoom saved with the project.
        apply_zoom(&egui_ctx, self.params.zoom());
        self.gui_context = Some(nice_gui_ctx);
        self.refresh_user_presets();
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
        let preset_name = params.preset_name.read().clone();
        let preset_action = widgets::preset_menu(
            ui,
            place(top_bar, 182.0, 6.5, 180.0, theme::FIELD_HEIGHT),
            &preset_name.name,
            preset_name.modified,
            FACTORY_PRESETS,
            &self.user_presets,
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
        // changed. The audio thread picks it up on its next block. The curve
        // as it was before the first change of an edit goes into the undo
        // history, so a whole drag is one undo step.
        let before = params.curve.read().clone();
        let mut curve = before.clone();
        let playhead = f32::from_bits(self.playhead.load(Ordering::Relaxed));
        let playhead = (0.0..1.0).contains(&playhead).then_some(playhead);
        if self
            .curve_editor
            .show(ui, editor, &mut curve, playhead, self.snap)
        {
            if !self.edit_in_progress {
                self.history.record(before);
                self.edit_in_progress = true;
            }
            params.curve.set(curve);
            params.preset_name.write().modified = true;
        }
        if !self.curve_editor.is_dragging() {
            self.edit_in_progress = false;
        }

        // Audio mode listening to the sidechain, but nothing arrives: say so,
        // so the user checks the routing instead of wondering.
        if params.mode.value() == SyncMode::Audio
            && params.detect_src.value() == DetectSource::Sidechain
            && !self.sidechain_present.load(Ordering::Relaxed)
        {
            widgets::sidechain_notice(&painter, place(editor, 370.0, 221.0, 252.0, 25.0));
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

        // Audio mode only: how loud a hit must be.
        if params.mode.value() == SyncMode::Audio {
            widgets::caption(&painter, at(bottom_bar, 308.0, 15.5), "THRESH");
            widgets::float_field(
                ui,
                place(bottom_bar, 308.0, 31.5, 70.0, theme::FIELD_HEIGHT),
                &params.threshold,
                &setter,
            );
        }

        let mut zoom = params.zoom();
        widgets::settings(
            ui,
            place(bottom_bar, 596.0, 21.5, 30.0, 30.0),
            &mut self.snap,
            &mut zoom,
            params,
            &setter,
        );
        if zoom != params.zoom() {
            params.set_zoom(zoom);
        }
        // Every frame, so a zoom restored with a project applies too.
        apply_zoom(ui.ctx(), zoom);

        if let Some(action) = preset_action {
            self.apply_preset_action(action);
        }
        self.handle_undo_keys(ui);

        // egui's native pixels per point is the display's own scale, without
        // the zoom. The window size reported to the host is built from it.
        if let Some(scale) = ui.ctx().native_pixels_per_point() {
            self.display_scale.store(scale.to_bits(), Ordering::Relaxed);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(size: NativeSize<u32>) -> (u32, u32) {
        (size.width, size.height)
    }

    #[test]
    fn the_host_gets_the_zoomed_size_in_display_pixels() {
        assert_eq!(
            pixels(zoomed_native_size(Zoom::Percent100, 1.0)),
            (640, 400)
        );
        assert_eq!(
            pixels(zoomed_native_size(Zoom::Percent150, 1.0)),
            (960, 600)
        );
        assert_eq!(
            pixels(zoomed_native_size(Zoom::Percent200, 1.0)),
            (1280, 800)
        );
        // On a display scaled to 125 %.
        assert_eq!(
            pixels(zoomed_native_size(Zoom::Percent150, 1.25)),
            (1200, 750)
        );
    }

    #[test]
    fn a_window_already_zoomed_is_not_zoomed_twice() {
        // The numbers FL Studio showed: at 150 % the stored window is 960 x 600
        // native, 640 x 400 logical, with baseview's scale 1.5 (display 1.0 x
        // zoom 1.5). The host must be told 960 x 600, not 1440 x 900.
        let scale = unzoomed_scale(
            NativeSize::new(960, 600),
            LogicalSize::new(640.0, 400.0),
            1.5,
        );
        assert_eq!(scale, 1.0);
        assert_eq!(
            pixels(zoomed_native_size(Zoom::Percent150, scale)),
            (960, 600)
        );
        // At 200 %: 1280 x 800, not 2560 x 1600.
        let scale = unzoomed_scale(
            NativeSize::new(1280, 800),
            LogicalSize::new(640.0, 400.0),
            2.0,
        );
        assert_eq!(
            pixels(zoomed_native_size(Zoom::Percent200, scale)),
            (1280, 800)
        );
        // On a 125 % display at 150 %: 1200 x 750 native for 640 x 400 logical.
        let scale = unzoomed_scale(
            NativeSize::new(1200, 750),
            LogicalSize::new(640.0, 400.0),
            1.5,
        );
        assert!((scale - 1.25).abs() < 1e-6);
        assert_eq!(
            pixels(zoomed_native_size(Zoom::Percent150, scale)),
            (1200, 750)
        );
    }

    #[test]
    fn an_unknown_window_size_counts_as_an_unscaled_display() {
        assert_eq!(
            unzoomed_scale(NativeSize::new(0, 0), LogicalSize::new(0.0, 0.0), 1.0),
            1.0
        );
        assert_eq!(
            unzoomed_scale(
                NativeSize::new(640, 400),
                LogicalSize::new(640.0, 400.0),
                0.0
            ),
            1.0
        );
    }

    #[test]
    fn applying_a_zoom_takes_effect_on_the_next_frame_and_only_once() {
        let ctx = egui::Context::default();
        let frame = |zoom: Zoom| {
            ctx.run_ui(egui::RawInput::default(), |ui| apply_zoom(ui.ctx(), zoom))
                .drop_without_applying_deltas();
        };

        frame(Zoom::Percent150);
        assert_eq!(ctx.zoom_factor(), 1.0);
        frame(Zoom::Percent150);
        assert_eq!(ctx.zoom_factor(), 1.5);
        frame(Zoom::Percent200);
        frame(Zoom::Percent200);
        assert_eq!(ctx.zoom_factor(), 2.0);
        frame(Zoom::Percent100);
        frame(Zoom::Percent100);
        assert_eq!(ctx.zoom_factor(), 1.0);
    }
}
