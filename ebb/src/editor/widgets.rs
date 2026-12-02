//! The window's controls, drawn in the Tide look: the logo, the preset box
//! and its menu, the Host / Audio / MIDI switch, the Mix knob, the fields in
//! the bottom bar and the settings button with its panel.
//!
//! Each control is placed at an exact `rect` from the approved mockup.
//! Controls that change a parameter go through the `ParamSetter`
//! (begin → set → end), so the host records one undoable gesture.

use std::f32::consts::PI;

use egui::epaint::text::TextWrapping;
use egui::style::ScrollStyle;
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Align2, CornerRadius, CursorIcon, EventFilter, FontId, Frame, Id, Key, Margin,
    Modifiers, Painter, Popup, PopupCloseBehavior, Pos2, Rect, RectAlign, Response, ScrollArea,
    Sense, Shadow, Shape, Stroke, StrokeKind, TextEdit, Ui, Vec2, pos2, vec2,
};
use nice_plug::context::gui::ParamSetter;
use nice_plug::prelude::{Enum, EnumParam, FloatParam, Param};

use super::theme;
use crate::params::{DetectSource, EbbParams, Zoom};
use crate::presets::{FactoryPreset, UserPreset};

// ---- Sizes from the mockup that the theme does not hold ----

/// The sidechain notice (mockup `.notice`): half its 25 px height, rounded
/// down to a whole pixel; the dot's centre and radius; where the text starts;
/// the text size.
const NOTICE_RADIUS: u8 = 12;
const NOTICE_DOT_LEFT: f32 = 13.0;
const NOTICE_DOT_RADIUS: f32 = 3.0;
const NOTICE_TEXT_LEFT: f32 = 23.0;
const NOTICE_TEXT_SIZE: f32 = 11.0;

/// Gap between the logo mark and the "ebb" wordmark (mockup `.brand` gap).
const WORDMARK_GAP: f32 = 8.0;
/// The wordmark's letter spacing (mockup `.wordmark`).
const WORDMARK_LETTER_SPACING: f32 = -0.57;
/// Captions' letter spacing (mockup `.ctl-label`).
const CAPTION_LETTER_SPACING: f32 = 0.9;
/// Captions' line box height (mockup `.ctl-label` line-height).
const CAPTION_LINE_HEIGHT: f32 = 11.0;

/// Fields: 1 px border plus 10 px padding before the text (mockup `.field`).
const FIELD_TEXT_INSET: f32 = 11.0;
/// The dropdown chevron's box (mockup: 10 x 10 SVG).
const CHEVRON_SIZE: f32 = 10.0;
/// The chevron's stroke width (mockup SVG `stroke-width`).
const CHEVRON_STROKE: f32 = 1.5;

/// Corner radius of the Sync switch (mockup `.sync`).
const SWITCH_RADIUS: u8 = 7;
/// Corner radius of one segment (mockup `.seg`).
const SEGMENT_RADIUS: u8 = 5;
/// Border plus padding around the segments: 1 px + 2 px (mockup `.sync`).
const SWITCH_INSET: f32 = 3.0;
/// Gap between two segments (mockup `.sync` gap).
const SEGMENT_GAP: f32 = 2.0;
/// Segment widths for Host / Audio / MIDI (mockup `.seg` inline widths).
const SEGMENT_WIDTHS: [f32; 3] = [50.0, 56.0, 48.0];

/// Thickness of the knob's ring: outer radius 28, inner 24.08 (mockup SVG).
const KNOB_RING_WIDTH: f32 = 3.92;
/// Radius of the knob's face (mockup SVG `<circle r="19.5">`).
const KNOB_FACE_RADIUS: f32 = 19.5;
/// The ring's sweep, from 7:30 to 4:30 clockwise (mockup SVG arcs).
const KNOB_SWEEP: f32 = 1.5 * PI;
/// One arc point per this many radians, so the ring looks smooth.
const ARC_STEP: f32 = 3.0 * PI / 180.0;

/// Dragging this many pixels moves a control across its whole range.
const DRAG_PIXELS_FULL_RANGE: f32 = 200.0;
/// Shift-drag moves at this fraction of the normal speed.
const FINE_DRAG_FACTOR: f32 = 0.1;

/// The settings button's corner radius (mockup `.settings`).
const SETTINGS_RADIUS: u8 = 7;
/// The gear icon's box and stroke width (mockup settings SVG).
const GEAR_SIZE: f32 = 16.0;
const GEAR_STROKE: f32 = 1.33333;
/// The gear's hub: a circle at the icon's centre (mockup settings SVG).
const GEAR_HUB_RADIUS: f32 = 2.0;
/// Points per Bézier curve when flattening the gear outline.
const BEZIER_STEPS: usize = 6;

/// Popup list: corner radius, 4 px padding, 27 px rows 2 px apart, 10 px
/// text padding (mockup `.menu` and `.menu .item`).
const MENU_RADIUS: u8 = 8;
const MENU_PADDING: f32 = 4.0;
const MENU_ITEM_HEIGHT: f32 = 27.0;
const MENU_ITEM_GAP: f32 = 2.0;
const MENU_ITEM_RADIUS: u8 = 5;
const MENU_ITEM_PADDING: f32 = 10.0;
/// Gap between a field and its popup list.
const MENU_GAP: f32 = 4.0;
/// Room for the check mark after an item's label (mockup `.menu .check`).
const MENU_CHECK_SIZE: f32 = 8.0;
/// The menu's shadow: `0 6px 16px` (mockup `.menu` box-shadow).
const MENU_SHADOW: Shadow = Shadow {
    offset: [0, 6],
    blur: 16,
    spread: 0,
    color: theme::MENU_SHADOW,
};
/// Rows never grow wider than this; longer preset names end with "…".
const MENU_MAX_ITEM_WIDTH: f32 = 300.0;
/// A section title row ("FACTORY", "USER") in the preset menu.
const MENU_CAPTION_HEIGHT: f32 = 12.0;
/// A separator row: a 1 px line in its middle.
const MENU_SEPARATOR_HEIGHT: f32 = 7.0;
/// Room the preset menu leaves below it, above the window's bottom edge.
const MENU_SCREEN_MARGIN: f32 = 2.0;
/// The preset lists never shrink below this, however small the window.
const MENU_LIST_MIN_HEIGHT: f32 = 2.0 * MENU_ITEM_HEIGHT;
/// "No saved presets yet": `TEXT` at 55 %.
const MENU_DIM_TEXT: egui::Color32 =
    egui::Color32::from_rgba_unmultiplied_const(0x9F, 0xB3, 0xC8, 140);
/// Selected text in the name field: `CURVE` at 35 %.
const MENU_SELECTION: egui::Color32 =
    egui::Color32::from_rgba_unmultiplied_const(0x4F, 0xD1, 0xC5, 90);
const SAVE_AS_LABEL: &str = "Save as\u{2026}";
const OPEN_FOLDER_LABEL: &str = "Open presets folder";

/// The longest preset name the Save as field accepts.
const MAX_NAME_CHARS: usize = 40;
/// Gap between a footer row's edges and its field or buttons.
const NAME_ROW_INSET: f32 = 3.0;
/// Space between the name field's border and its text.
const NAME_FIELD_PADDING: i8 = 7;
/// Small buttons (Save, Replace, Cancel): height, side padding, gap.
const SMALL_BUTTON_HEIGHT: f32 = 21.0;
const SMALL_BUTTON_PADDING: f32 = 9.0;
const SMALL_BUTTON_GAP: f32 = 4.0;

/// The settings panel's width, border included.
const SETTINGS_PANEL_WIDTH: f32 = 180.0;
/// Gap between a settings row's right edge and its switch or field.
const SETTINGS_ROW_INSET: f32 = 6.0;
/// The Smoothing row: a field with 4 px above and below.
const SETTINGS_FIELD_ROW_HEIGHT: f32 = theme::FIELD_HEIGHT + 8.0;
/// The Smoothing field's width (like Offset's).
const SETTINGS_FIELD_WIDTH: f32 = 70.0;
/// The Detect switch's segments: "Sidechain" needs more room than "Self".
const DETECT_SEGMENT_WIDTHS: [f32; 2] = [60.0, 38.0];
/// The Detect switch's width: its segments, the gap between them, and the
/// border and padding on each side.
const DETECT_SWITCH_WIDTH: f32 =
    DETECT_SEGMENT_WIDTHS[0] + SEGMENT_GAP + DETECT_SEGMENT_WIDTHS[1] + 2.0 * SWITCH_INSET;
/// The Detect switch's values and labels, left to right.
const DETECT_OPTIONS: [(DetectSource, &str); 2] = [
    (DetectSource::Sidechain, "Sidechain"),
    (DetectSource::OwnInput, "Self"),
];
/// The Zoom switch's segments, one per choice.
const ZOOM_SEGMENT_WIDTHS: [f32; 3] = [36.0; 3];
/// The Zoom switch's width, like the Detect switch's.
const ZOOM_SWITCH_WIDTH: f32 = ZOOM_SEGMENT_WIDTHS[0]
    + ZOOM_SEGMENT_WIDTHS[1]
    + ZOOM_SEGMENT_WIDTHS[2]
    + 2.0 * SEGMENT_GAP
    + 2.0 * SWITCH_INSET;
/// The Zoom switch's choices and labels, left to right.
const ZOOM_OPTIONS: [(Zoom, &str); 3] = [
    (Zoom::Percent100, "100%"),
    (Zoom::Percent150, "150%"),
    (Zoom::Percent200, "200%"),
];
/// The Snap switch: track size, corner radius, gap around the knob.
const TOGGLE_SIZE: Vec2 = Vec2::new(28.0, 16.0);
const TOGGLE_RADIUS: u8 = 8;
const TOGGLE_KNOB_INSET: f32 = 2.0;

/// What the user picked in the preset menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresetAction {
    /// Load the factory preset at this index.
    Factory(usize),
    /// Load the user preset at this index.
    User(usize),
    /// Save the current curve as a user preset with this name.
    SaveAs(String),
    /// Open the user presets folder in Explorer.
    OpenFolder,
}

/// The preset box in the top bar and its menu.
///
/// The box shows `name`, with a "*" after it when `modified`. Clicking it
/// opens a menu: the factory presets, then the user presets (by name), then
/// "Save as…" (which asks for a name in a text field; if a user preset already
/// has that name, it asks before replacing it) and "Open presets folder".
/// Returns what the user picked, on the frame they picked it.
pub fn preset_menu(
    ui: &mut Ui,
    rect: Rect,
    name: &str,
    modified: bool,
    factory: &[FactoryPreset],
    user: &[UserPreset],
) -> Option<PresetAction> {
    let response = ui
        .interact(rect, Id::unique("ebb-preset-box"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);

    // Clicks inside the menu must not close it: the name field and the
    // Replace question need them. Picking an item closes it by hand.
    let popup = Popup::from_toggle_button_response(&response)
        .align(RectAlign::BOTTOM_START)
        .align_alternatives(&[])
        .gap(MENU_GAP)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .frame(menu_frame());
    let popup_id = popup.get_id();
    let is_open = popup.is_open();

    let painter = ui.painter();
    let border = if response.hovered() || is_open {
        theme::TEXT
    } else {
        theme::GRID
    };
    paint_field(painter, rect, border);
    paint_preset_name(painter, rect, name, modified);
    paint_chevron(painter, rect);

    // What the menu remembers while it is open: the footer's step and the
    // typed name.
    let state_id = response.id.with("menu-state");
    let action = popup
        .show(|ui| preset_menu_contents(ui, rect.width(), name, factory, user, state_id))
        .and_then(|inner| inner.inner);

    if !Popup::is_id_open(ui.ctx(), popup_id) {
        ui.ctx()
            .data_mut(|data| data.remove::<PresetMenuState>(state_id));
    }
    action
}

/// The settings button and its small panel, which opens above it: a Snap
/// on/off switch, the window's Zoom (100% | 150% | 200%) and the Smoothing
/// parameter (a field like Offset), then, under a "TRIGGERS" title, the
/// Detect switch (where Audio mode listens: Sidechain or Self) and the
/// Retrigger field (how soon a hit may restart the curve, in Audio and MIDI
/// mode).
/// Clicking the button again, or anywhere outside the panel, closes it.
pub fn settings(
    ui: &mut Ui,
    rect: Rect,
    snap: &mut bool,
    zoom: &mut Zoom,
    params: &EbbParams,
    setter: &ParamSetter,
) -> Response {
    let response = ui
        .interact(rect, Id::unique("ebb-settings"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);

    // The button sits in the bottom-right corner: the panel opens upward
    // and ends at the button's right edge, inside the window.
    let popup = Popup::from_toggle_button_response(&response)
        .align(RectAlign::TOP_END)
        .align_alternatives(&[])
        .gap(MENU_GAP)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .frame(menu_frame());
    let is_open = popup.is_open();

    let border = if response.hovered() || is_open {
        theme::TEXT
    } else {
        theme::GRID
    };
    paint_gear_button(ui.painter(), rect, border);

    popup.show(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let width = SETTINGS_PANEL_WIDTH - 2.0 * (MENU_PADDING + 1.0);

        // Snap: the whole row toggles it.
        let (row, row_response) =
            ui.allocate_exact_size(vec2(width, MENU_ITEM_HEIGHT), Sense::click());
        let row_response = row_response.on_hover_cursor(CursorIcon::PointingHand);
        if row_response.clicked() {
            *snap = !*snap;
        }
        let painter = ui.painter();
        let label_color = if row_response.hovered() {
            painter.rect_filled(row, MENU_ITEM_RADIUS, theme::GRID);
            theme::TEXT_STRONG
        } else {
            theme::TEXT
        };
        painter.text(
            pos2(row.left() + MENU_ITEM_PADDING, row.center().y),
            Align2::LEFT_CENTER,
            "Snap",
            FontId::proportional(theme::VALUE_SIZE),
            label_color,
        );
        let on = ui
            .ctx()
            .animate_bool_responsive(row_response.id.with("switch"), *snap);
        let track = Rect::from_min_size(
            pos2(
                row.right() - SETTINGS_ROW_INSET - TOGGLE_SIZE.x,
                row.center().y - TOGGLE_SIZE.y / 2.0,
            ),
            TOGGLE_SIZE,
        );
        paint_toggle(painter, track, on);

        ui.add_space(MENU_ITEM_GAP);

        // Zoom: how big the whole window is drawn.
        let row = settings_row(ui, width, "ZOOM");
        let switch = settings_control_rect(row, ZOOM_SWITCH_WIDTH);
        let id = Id::unique("ebb-zoom");
        let (_, picked) =
            segmented_switch(ui, switch, id, *zoom, &ZOOM_OPTIONS, &ZOOM_SEGMENT_WIDTHS);
        if let Some(picked) = picked {
            *zoom = picked;
        }

        // Smoothing: a caption, and a field that drags like Offset.
        let row = settings_row(ui, width, "SMOOTHING");
        let field = settings_control_rect(row, SETTINGS_FIELD_WIDTH);
        float_field(ui, field, &params.smooth, setter);

        // Triggers: what starts the curve in Audio mode, and how soon a hit
        // may restart it.
        menu_separator(ui, width);
        menu_caption(ui, width, "TRIGGERS", MENU_DIM_TEXT);

        let row = settings_row(ui, width, "DETECT");
        let switch = settings_control_rect(row, DETECT_SWITCH_WIDTH);
        segmented_with_widths(
            ui,
            switch,
            &params.detect_src,
            setter,
            &DETECT_OPTIONS,
            &DETECT_SEGMENT_WIDTHS,
        );

        let row = settings_row(ui, width, "RETRIGGER");
        let field = settings_control_rect(row, SETTINGS_FIELD_WIDTH);
        float_field(ui, field, &params.holdoff, setter);
    });

    response
}

/// The "No sidechain signal" notice (mockup `.notice`): an amber pill with a
/// dot and a short hint. Only painted; it does not take clicks.
pub fn sidechain_notice(painter: &Painter, rect: Rect) {
    painter.rect(
        rect,
        CornerRadius::same(NOTICE_RADIUS),
        theme::NOTICE_FILL,
        Stroke::new(1.0, theme::NOTICE_BORDER),
        StrokeKind::Inside,
    );
    let dot = pos2(rect.left() + NOTICE_DOT_LEFT, rect.center().y);
    painter.circle_filled(dot, NOTICE_DOT_RADIUS, theme::ACCENT);
    painter.text(
        pos2(rect.left() + NOTICE_TEXT_LEFT, rect.center().y),
        Align2::LEFT_CENTER,
        "No sidechain signal — route a kick to Ebb",
        FontId::proportional(NOTICE_TEXT_SIZE),
        theme::ACCENT,
    );
}

/// The 24 px "Press" mark with the lowercase "ebb" wordmark to its right.
/// `origin` is the mark's top-left corner.
pub fn logo(painter: &Painter, origin: Pos2) {
    // The mark sits on a 12-unit grid.
    let u = theme::MARK_SIZE / 12.0;
    let at = |x: f32, y: f32| origin + vec2(x * u, y * u);

    // The cup: a rounded rectangle. Drawn as a polygon because egui rounds
    // corner radii to whole pixels and this one is 1.5 px.
    let cup = Rect::from_min_max(at(1.5, 5.25), at(10.5, 9.75));
    painter.add(Shape::convex_polygon(
        rounded_rect_points(cup, 0.75 * u),
        theme::CURVE,
        Stroke::NONE,
    ));
    // The dent, cut into the cup in the bar's colour, then the kick in it.
    painter.circle_filled(at(6.0, 5.25), 3.75 * u, theme::PANEL);
    painter.circle_filled(at(6.0, 5.25), 3.0 * u, theme::ACCENT);

    let galley = painter.layout_job(spaced_text(
        "ebb",
        FontId::proportional(theme::WORDMARK_SIZE),
        theme::TEXT_STRONG,
        WORDMARK_LETTER_SPACING,
    ));
    let pos = pos2(
        origin.x + theme::MARK_SIZE + WORDMARK_GAP,
        origin.y + (theme::MARK_SIZE - galley.size().y) / 2.0,
    );
    painter.galley(pos, galley, theme::TEXT_STRONG);
}

/// A segmented switch (Host | Audio | MIDI) for an enum parameter. `options`
/// lists each value with its label, left to right.
pub fn segmented<T: Enum + PartialEq + Copy + 'static>(
    ui: &mut Ui,
    rect: Rect,
    param: &EnumParam<T>,
    setter: &ParamSetter,
    options: &[(T, &str)],
) -> Response {
    let widths = segment_widths(options.len(), rect.width() - 2.0 * SWITCH_INSET);
    segmented_with_widths(ui, rect, param, setter, options, &widths)
}

/// A segmented switch whose segments have the given `widths`, left to right
/// (one per option). They should fill `rect` inside its border and padding.
fn segmented_with_widths<T: Enum + PartialEq + Copy + 'static>(
    ui: &mut Ui,
    rect: Rect,
    param: &EnumParam<T>,
    setter: &ParamSetter,
    options: &[(T, &str)],
    widths: &[f32],
) -> Response {
    let id = Id::unique(("ebb-segmented", param.name()));
    let (response, picked) = segmented_switch(ui, rect, id, param.value(), options, widths);
    if let Some(value) = picked {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, value);
        setter.end_set_parameter(param);
    }
    response
}

/// A segmented switch for a value that is not a host parameter. `current` is
/// highlighted. Returns the value the user clicked, when it differs from
/// `current`; the switch already shows it.
fn segmented_switch<T: PartialEq + Copy>(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    current: T,
    options: &[(T, &str)],
    widths: &[f32],
) -> (Response, Option<T>) {
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);

    let inner = rect.shrink(SWITCH_INSET);
    let index_at = |pos: Pos2| segment_at(pos.x - inner.left(), widths, SEGMENT_GAP);

    let picked = response
        .clicked()
        .then(|| response.interact_pointer_pos())
        .flatten()
        .and_then(index_at)
        .and_then(|index| options.get(index))
        .map(|&(value, _)| value)
        .filter(|&value| value != current);
    let current = picked.unwrap_or(current);

    let painter = ui.painter();
    painter.rect(
        rect,
        SWITCH_RADIUS,
        theme::BG,
        Stroke::new(1.0, theme::GRID),
        StrokeKind::Inside,
    );
    let hovered = response.hover_pos().and_then(index_at);
    let mut left = inner.left();
    for (index, (&(value, label), &width)) in options.iter().zip(widths).enumerate() {
        let segment = Rect::from_min_size(pos2(left, inner.top()), vec2(width, inner.height()));
        left += width + SEGMENT_GAP;

        let text_color = if value == current {
            painter.rect_filled(segment, SEGMENT_RADIUS, theme::CURVE);
            theme::BG
        } else {
            if hovered == Some(index) {
                painter.rect_filled(segment, SEGMENT_RADIUS, theme::GRID);
            }
            theme::TEXT
        };
        painter.text(
            segment.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(theme::SEGMENT_SIZE),
            text_color,
        );
    }

    (response, picked)
}

/// The Mix knob: a 56 px arc showing the value as a percentage in the middle.
pub fn mix_knob(ui: &mut Ui, rect: Rect, param: &FloatParam, setter: &ParamSetter) -> Response {
    let id = Id::unique(("ebb-knob", param.name()));
    let mut response = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeVertical);
    drag_float(ui, &mut response, param, setter);

    let painter = ui.painter();
    let center = rect.center();
    let radius = rect.width().min(rect.height()) / 2.0 - KNOB_RING_WIDTH / 2.0;
    let ring = |to: f32, color: egui::Color32| {
        let points = arc_points(center, radius, knob_angle(0.0), to);
        painter.add(Shape::line(points, Stroke::new(KNOB_RING_WIDTH, color)));
    };
    ring(knob_angle(1.0), theme::GRID);
    let value = param.modulated_normalized_value();
    if value > 0.0 {
        ring(knob_angle(value), theme::CURVE);
    }
    painter.circle(
        center,
        KNOB_FACE_RADIUS,
        theme::PANEL,
        Stroke::new(1.0, theme::GRID),
    );
    painter.text(
        center,
        Align2::CENTER_CENTER,
        param.to_string(),
        FontId::proportional(theme::VALUE_SIZE),
        theme::TEXT_STRONG,
    );

    response
}

/// A small caps caption above a field ("LENGTH", "OFFSET"). `pos` is the
/// caption's top-left corner.
pub fn caption(painter: &Painter, pos: Pos2, text: &str) {
    caption_in(painter, pos, text, theme::TEXT);
}

/// A caption in `color`. `pos` is its top-left corner.
fn caption_in(painter: &Painter, pos: Pos2, text: &str, color: egui::Color32) {
    let galley = painter.layout_job(caption_text(text, color));
    let y = pos.y + (CAPTION_LINE_HEIGHT - galley.size().y) / 2.0;
    painter.galley(pos2(pos.x, y), galley, color);
}

/// A caption's text: small caps size, spaced out.
fn caption_text(text: &str, color: egui::Color32) -> LayoutJob {
    spaced_text(
        text,
        FontId::proportional(theme::CAPTION_SIZE),
        color,
        CAPTION_LETTER_SPACING,
    )
}

/// A field showing an enum parameter's value with a dropdown arrow. Clicking
/// it opens a list of all values.
pub fn enum_field<T: Enum + PartialEq + Copy + 'static>(
    ui: &mut Ui,
    rect: Rect,
    param: &EnumParam<T>,
    setter: &ParamSetter,
) -> Response {
    let id = Id::unique(("ebb-enum-field", param.name()));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);

    let popup = Popup::from_toggle_button_response(&response)
        .align(RectAlign::BOTTOM_START)
        .align_alternatives(&[RectAlign::TOP_START])
        .gap(MENU_GAP)
        .frame(menu_frame());
    let is_open = popup.is_open();

    let painter = ui.painter();
    let border = if response.hovered() || is_open {
        theme::TEXT
    } else {
        theme::GRID
    };
    paint_field(painter, rect, border);
    paint_field_text(painter, rect, &param.to_string());
    paint_chevron(painter, rect);

    popup.show(|ui| {
        let font = FontId::proportional(theme::VALUE_SIZE);
        let longest = T::variants()
            .iter()
            .map(|name| {
                ui.painter()
                    .layout_no_wrap(name.to_string(), font.clone(), theme::TEXT)
                    .size()
                    .x
            })
            .fold(0.0, f32::max);
        let width = menu_item_width(rect.width(), longest);
        ui.spacing_mut().item_spacing = vec2(0.0, MENU_ITEM_GAP);

        let current = param.value().to_index();
        for (index, name) in T::variants().iter().enumerate() {
            let item_response = menu_item(ui, width, name, index == current);
            if index != current && item_response.clicked() {
                setter.begin_set_parameter(param);
                setter.set_parameter(param, T::from_index(index));
                setter.end_set_parameter(param);
            }
        }
    });

    response
}

/// A field showing a float parameter's value. Drag up/down to change it,
/// double-click to reset it to its default.
pub fn float_field(ui: &mut Ui, rect: Rect, param: &FloatParam, setter: &ParamSetter) -> Response {
    let id = Id::unique(("ebb-float-field", param.name()));
    let mut response = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeVertical);
    drag_float(ui, &mut response, param, setter);

    let painter = ui.painter();
    let border = if response.hovered() || response.dragged() {
        theme::TEXT
    } else {
        theme::GRID
    };
    paint_field(painter, rect, border);
    paint_field_text(painter, rect, &param.to_string());
    response
}

// ---- The preset menu ----

/// Which footer the preset menu shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum PresetFooter {
    /// "Save as…" and "Open presets folder".
    #[default]
    Items,
    /// A text field for the new preset's name, in place of "Save as…".
    Naming,
    /// "Replace “name”?" with Replace and Cancel: a user preset already has
    /// this (trimmed) name.
    Confirm(String),
}

/// What the preset menu remembers from frame to frame while it is open.
#[derive(Clone, Debug, Default)]
struct PresetMenuState {
    footer: PresetFooter,
    /// The name typed in the Save as field, kept while the menu stays open.
    draft: String,
}

/// The inside of the preset menu: the two preset lists (in a scroll area
/// when they do not fit the window), then the Save as / folder footer.
fn preset_menu_contents(
    ui: &mut Ui,
    field_width: f32,
    current: &str,
    factory: &[FactoryPreset],
    user: &[UserPreset],
    state_id: Id,
) -> Option<PresetAction> {
    let saved = ui
        .ctx()
        .data(|data| data.get_temp::<PresetMenuState>(state_id));
    let just_opened = saved.is_none();
    let mut state = saved.unwrap_or_default();
    style_menu(ui);

    // Escape steps back inside the footer instead of closing the menu.
    // Consuming it here hides it from the popup, which closes on Escape.
    if state.footer != PresetFooter::Items
        && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
    {
        state.footer = match state.footer {
            PresetFooter::Confirm(_) => PresetFooter::Naming,
            _ => PresetFooter::Items,
        };
    }

    let font = FontId::proportional(theme::VALUE_SIZE);
    let longest = factory
        .iter()
        .map(|preset| preset.name)
        .chain(user.iter().map(|preset| preset.name.as_str()))
        .chain([SAVE_AS_LABEL, OPEN_FOLDER_LABEL])
        .map(|label| {
            ui.painter()
                .layout_no_wrap(label.to_owned(), font.clone(), theme::TEXT)
                .size()
                .x
        })
        .fold(0.0, f32::max);
    let width = menu_item_width(field_width, longest).min(MENU_MAX_ITEM_WIDTH);

    let mut action = None;
    let confirming = matches!(state.footer, PresetFooter::Confirm(_));
    let max_height = preset_list_max_height(
        ui.cursor().top(),
        ui.ctx().content_rect().bottom(),
        preset_footer_height(confirming),
    );
    ScrollArea::vertical()
        .id_salt("ebb-preset-list")
        .max_height(max_height)
        .show(ui, |ui| {
            // Each list item; on the frame the menu opens, scroll to the
            // current preset.
            let item = |ui: &mut Ui, index: usize, label: &str| {
                if index > 0 {
                    ui.add_space(MENU_ITEM_GAP);
                }
                let checked = label == current;
                let response = menu_item(ui, width, label, checked);
                if checked && just_opened {
                    ui.scroll_to_rect(response.rect, Some(Align::Center));
                }
                response.clicked()
            };

            menu_caption(ui, width, "FACTORY", theme::TEXT);
            for (index, preset) in factory.iter().enumerate() {
                if item(ui, index, preset.name) {
                    action = Some(PresetAction::Factory(index));
                }
            }
            menu_separator(ui, width);
            menu_caption(ui, width, "USER", theme::TEXT);
            if user.is_empty() {
                let (row, _) =
                    ui.allocate_exact_size(vec2(width, MENU_ITEM_HEIGHT), Sense::hover());
                ui.painter().text(
                    pos2(row.left() + MENU_ITEM_PADDING, row.center().y),
                    Align2::LEFT_CENTER,
                    "No saved presets yet",
                    font.clone(),
                    MENU_DIM_TEXT,
                );
            }
            for (index, preset) in user.iter().enumerate() {
                if item(ui, index, &preset.name) {
                    action = Some(PresetAction::User(index));
                }
            }
        });
    menu_separator(ui, width);

    match state.footer.clone() {
        PresetFooter::Items => {
            if menu_item(ui, width, SAVE_AS_LABEL, false).clicked() {
                state.footer = PresetFooter::Naming;
                ui.ctx().request_repaint();
            }
        }
        PresetFooter::Naming => {
            let names = user.iter().map(|preset| preset.name.as_str());
            if name_row(ui, width, state_id, &mut state.draft) {
                match check_save_name(&state.draft, names) {
                    SaveCheck::Empty => {}
                    SaveCheck::New(name) => action = Some(PresetAction::SaveAs(name)),
                    SaveCheck::Replaces(name) => state.footer = PresetFooter::Confirm(name),
                }
            }
        }
        PresetFooter::Confirm(name) => match replace_rows(ui, width, state_id, &name) {
            Some(true) => action = Some(PresetAction::SaveAs(name)),
            Some(false) => state.footer = PresetFooter::Naming,
            None => {}
        },
    }
    ui.add_space(MENU_ITEM_GAP);
    if menu_item(ui, width, OPEN_FOLDER_LABEL, false).clicked() {
        action = Some(PresetAction::OpenFolder);
    }

    if action.is_some() {
        ui.close();
    }
    ui.ctx().data_mut(|data| data.insert_temp(state_id, state));
    action
}

/// The Save as row: a text field for the name and a Save button. The field
/// keeps the keyboard focus while it is shown. Returns `true` when the user
/// pressed Enter or clicked Save.
fn name_row(ui: &mut Ui, width: f32, state_id: Id, draft: &mut String) -> bool {
    let (row, _) = ui.allocate_exact_size(vec2(width, MENU_ITEM_HEIGHT), Sense::hover());
    let button_width = small_button_width(ui.painter(), "Save");
    let button = small_button_rect(row, row.right() - NAME_ROW_INSET, button_width);
    let field = Rect::from_min_max(
        pos2(row.left() + NAME_ROW_INSET, button.top()),
        pos2(button.left() - SMALL_BUTTON_GAP, button.bottom()),
    );

    let field_id = state_id.with("name-field");
    if !ui.ctx().memory(|memory| memory.has_focus(field_id)) {
        ui.ctx().memory_mut(|memory| memory.request_focus(field_id));
    }
    let text_edit = TextEdit::singleline(draft)
        .id(field_id)
        .hint_text("Preset name")
        .font(FontId::proportional(theme::VALUE_SIZE))
        .text_color(theme::TEXT_STRONG)
        .char_limit(MAX_NAME_CHARS)
        .align(Align2::LEFT_CENTER)
        .min_size(field.size())
        .desired_width(field.width())
        // Escape is ours (it leaves the field), not egui's (which would
        // drop the focus and close the menu).
        .event_filter(EventFilter {
            escape: true,
            ..EventFilter::default()
        })
        .frame(
            Frame::new()
                .fill(theme::BG)
                .stroke(Stroke::new(1.0, theme::GRID))
                .corner_radius(MENU_ITEM_RADIUS)
                .inner_margin(Margin::symmetric(NAME_FIELD_PADDING, 0)),
        );
    let field_response = ui.put(field, text_edit);
    let entered = field_response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));

    let saved = small_button(ui, button, state_id.with("save"), "Save", true).clicked();
    entered || saved
}

/// "Replace “name”?" with Replace and Cancel under it. Returns `Some(true)`
/// for Replace, `Some(false)` for Cancel.
fn replace_rows(ui: &mut Ui, width: f32, state_id: Id, name: &str) -> Option<bool> {
    let (row, _) = ui.allocate_exact_size(vec2(width, MENU_ITEM_HEIGHT), Sense::hover());
    paint_elided(
        ui.painter(),
        pos2(row.left() + MENU_ITEM_PADDING, row.center().y),
        &format!("Replace \u{201C}{name}\u{201D}?"),
        theme::TEXT_STRONG,
        width - 2.0 * MENU_ITEM_PADDING,
    );

    ui.add_space(MENU_ITEM_GAP);
    let (row, _) = ui.allocate_exact_size(vec2(width, MENU_ITEM_HEIGHT), Sense::hover());
    let cancel_width = small_button_width(ui.painter(), "Cancel");
    let replace_width = small_button_width(ui.painter(), "Replace");
    let cancel = small_button_rect(row, row.right() - NAME_ROW_INSET, cancel_width);
    let replace = small_button_rect(row, cancel.left() - SMALL_BUTTON_GAP, replace_width);
    if small_button(ui, replace, state_id.with("replace"), "Replace", true).clicked() {
        Some(true)
    } else if small_button(ui, cancel, state_id.with("cancel"), "Cancel", false).clicked() {
        Some(false)
    } else {
        None
    }
}

// ---- Shared drawing ----

/// The look of every popup: the mockup's `.menu`.
fn menu_frame() -> Frame {
    Frame::new()
        .fill(theme::PANEL)
        .stroke(Stroke::new(1.0, theme::GRID))
        .corner_radius(MENU_RADIUS)
        .inner_margin(MENU_PADDING)
        .shadow(MENU_SHADOW)
}

/// Spacing, scroll bar and text cursor colours for a menu's contents.
fn style_menu(ui: &mut Ui) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    ui.spacing_mut().scroll = ScrollStyle::thin();
    let visuals = ui.visuals_mut();
    visuals.extreme_bg_color = theme::PANEL;
    visuals.widgets.inactive.bg_fill = theme::GRID;
    visuals.widgets.hovered.bg_fill = theme::TEXT;
    visuals.widgets.active.bg_fill = theme::TEXT;
    visuals.text_cursor.stroke.color = theme::CURVE;
    visuals.selection.bg_fill = MENU_SELECTION;
}

/// One clickable row of a popup list, with a check mark when `checked`.
fn menu_item(ui: &mut Ui, width: f32, label: &str, checked: bool) -> Response {
    let (item, response) = ui.allocate_exact_size(vec2(width, MENU_ITEM_HEIGHT), Sense::click());
    let painter = ui.painter();
    let text_color = if response.hovered() {
        painter.rect_filled(item, MENU_ITEM_RADIUS, theme::GRID);
        theme::TEXT_STRONG
    } else {
        theme::TEXT
    };
    paint_elided(
        painter,
        pos2(item.left() + MENU_ITEM_PADDING, item.center().y),
        label,
        text_color,
        width - 3.0 * MENU_ITEM_PADDING - MENU_CHECK_SIZE,
    );
    if checked {
        paint_check(painter, item);
    }
    response
}

/// A small caps section title in a menu ("FACTORY", "USER") in `color`.
fn menu_caption(ui: &mut Ui, width: f32, text: &str, color: egui::Color32) {
    let (row, _) = ui.allocate_exact_size(vec2(width, MENU_CAPTION_HEIGHT), Sense::hover());
    caption_in(
        ui.painter(),
        pos2(
            row.left() + MENU_ITEM_PADDING,
            row.center().y - CAPTION_LINE_HEIGHT / 2.0,
        ),
        text,
        color,
    );
}

/// A settings row with `label` as a caption at its left end. Returns the
/// row, for the control at its right end.
fn settings_row(ui: &mut Ui, width: f32, label: &str) -> Rect {
    let (row, _) = ui.allocate_exact_size(vec2(width, SETTINGS_FIELD_ROW_HEIGHT), Sense::hover());
    caption(
        ui.painter(),
        pos2(
            row.left() + MENU_ITEM_PADDING,
            row.center().y - CAPTION_LINE_HEIGHT / 2.0,
        ),
        label,
    );
    row
}

/// A field-high control `width` wide at the right end of a settings row,
/// centred vertically.
fn settings_control_rect(row: Rect, width: f32) -> Rect {
    Rect::from_min_size(
        pos2(
            row.right() - SETTINGS_ROW_INSET - width,
            row.center().y - theme::FIELD_HEIGHT / 2.0,
        ),
        vec2(width, theme::FIELD_HEIGHT),
    )
}

/// A thin line between two parts of a menu.
fn menu_separator(ui: &mut Ui, width: f32) {
    let (row, _) = ui.allocate_exact_size(vec2(width, MENU_SEPARATOR_HEIGHT), Sense::hover());
    ui.painter()
        .hline(row.x_range(), row.center().y, Stroke::new(1.0, theme::GRID));
}

/// A small text button inside a menu. `primary` fills it with `CURVE`.
fn small_button(ui: &Ui, rect: Rect, id: Id, label: &str, primary: bool) -> Response {
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered();
    let painter = ui.painter();
    let text_color = if primary {
        let fill = if hovered {
            theme::CURVE.lerp_to_gamma(theme::TEXT_STRONG, 0.25)
        } else {
            theme::CURVE
        };
        painter.rect_filled(rect, MENU_ITEM_RADIUS, fill);
        theme::BG
    } else {
        let fill = if hovered { theme::GRID } else { theme::BG };
        painter.rect(
            rect,
            MENU_ITEM_RADIUS,
            fill,
            Stroke::new(1.0, theme::GRID),
            StrokeKind::Inside,
        );
        theme::TEXT_STRONG
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(theme::SEGMENT_SIZE),
        text_color,
    );
    response
}

/// A small button's width: its label plus padding on both sides.
fn small_button_width(painter: &Painter, label: &str) -> f32 {
    let galley = painter.layout_no_wrap(
        label.to_owned(),
        FontId::proportional(theme::SEGMENT_SIZE),
        theme::TEXT,
    );
    galley.size().x + 2.0 * SMALL_BUTTON_PADDING
}

/// A small button's rectangle in `row`, ending at `right`, centred
/// vertically.
fn small_button_rect(row: Rect, right: f32, width: f32) -> Rect {
    Rect::from_min_max(
        pos2(right - width, row.center().y - SMALL_BUTTON_HEIGHT / 2.0),
        pos2(right, row.center().y + SMALL_BUTTON_HEIGHT / 2.0),
    )
}

/// The preset box's text: the name in `TEXT_STRONG`, cut short with "…" if
/// it would run into the chevron, then " *" in `TEXT` when it is modified.
fn paint_preset_name(painter: &Painter, rect: Rect, name: &str, modified: bool) {
    let font = FontId::proportional(theme::VALUE_SIZE);
    let star = modified.then(|| painter.layout_no_wrap(" *".to_owned(), font, theme::TEXT));
    let star_width = star.as_ref().map_or(0.0, |star| star.size().x);
    let room = rect.width() - 2.0 * FIELD_TEXT_INSET - CHEVRON_SIZE - star_width;
    let left = pos2(rect.left() + FIELD_TEXT_INSET, rect.center().y);
    let name_width = paint_elided(painter, left, name, theme::TEXT_STRONG, room);
    if let Some(star) = star {
        let pos = pos2(left.x + name_width, left.y - star.size().y / 2.0);
        painter.galley(pos, star, theme::TEXT);
    }
}

/// One line of `VALUE_SIZE` text starting at `left` (vertically centred on
/// it), cut short with "…" past `max_width`. Returns the width painted.
fn paint_elided(
    painter: &Painter,
    left: Pos2,
    text: &str,
    color: egui::Color32,
    max_width: f32,
) -> f32 {
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat::simple(FontId::proportional(theme::VALUE_SIZE), color),
    );
    job.wrap = TextWrapping::truncate_at_width(max_width.max(0.0));
    let galley = painter.layout_job(job);
    let width = galley.size().x;
    painter.galley(pos2(left.x, left.y - galley.size().y / 2.0), galley, color);
    width
}

/// The square settings button with the gear icon and a 1 px `border`.
fn paint_gear_button(painter: &Painter, rect: Rect, border: egui::Color32) {
    painter.rect(
        rect,
        SETTINGS_RADIUS,
        theme::BG,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let origin = rect.center() - Vec2::splat(GEAR_SIZE / 2.0);
    let stroke = Stroke::new(GEAR_STROKE, theme::TEXT);
    painter.add(Shape::closed_line(gear_outline(origin), stroke));
    painter.circle_stroke(rect.center(), GEAR_HUB_RADIUS, stroke);
}

/// An on/off switch in `track`. `on` runs from 0 (off) to 1 (on) while it
/// animates.
fn paint_toggle(painter: &Painter, track: Rect, on: f32) {
    let fill = theme::GRID.lerp_to_gamma(theme::CURVE, on);
    painter.rect_filled(track, CornerRadius::same(TOGGLE_RADIUS), fill);
    painter.circle_filled(
        toggle_knob_center(track, on),
        track.height() / 2.0 - TOGGLE_KNOB_INSET,
        theme::HANDLE,
    );
}

/// The field look: `BG` fill and a 1 px border inside `rect`.
fn paint_field(painter: &Painter, rect: Rect, border: egui::Color32) {
    painter.rect(
        rect,
        theme::FIELD_RADIUS,
        theme::BG,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
}

/// A field's value, left-aligned and vertically centred.
fn paint_field_text(painter: &Painter, rect: Rect, text: &str) {
    painter.text(
        pos2(rect.left() + FIELD_TEXT_INSET, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(theme::VALUE_SIZE),
        theme::TEXT_STRONG,
    );
}

/// The dropdown chevron at the right end of a field (mockup: 10 px SVG,
/// path `M2.5 3.75 L5 6.25 L7.5 3.75`).
fn paint_chevron(painter: &Painter, rect: Rect) {
    let origin = pos2(
        rect.right() - FIELD_TEXT_INSET - CHEVRON_SIZE,
        rect.center().y - CHEVRON_SIZE / 2.0,
    );
    let points = vec![
        origin + vec2(2.5, 3.75),
        origin + vec2(5.0, 6.25),
        origin + vec2(7.5, 3.75),
    ];
    painter.add(Shape::line(
        points,
        Stroke::new(CHEVRON_STROKE, theme::TEXT),
    ));
}

/// The check mark at the right end of the current item in a popup list.
fn paint_check(painter: &Painter, item: Rect) {
    let origin = pos2(
        item.right() - MENU_ITEM_PADDING - MENU_CHECK_SIZE,
        item.center().y - MENU_CHECK_SIZE / 2.0,
    );
    let points = vec![
        origin + vec2(0.5, 4.25),
        origin + vec2(3.0, 6.75),
        origin + vec2(7.5, 1.5),
    ];
    painter.add(Shape::line(points, Stroke::new(1.5, theme::CURVE)));
}

/// One line of text with extra space between its letters.
fn spaced_text(text: &str, font_id: FontId, color: egui::Color32, spacing: f32) -> LayoutJob {
    LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            extra_letter_spacing: spacing,
            ..TextFormat::simple(font_id, color)
        },
    )
}

// ---- Shared interaction ----

/// Vertical drag and double-click reset for a float parameter.
///
/// A drag is one host gesture: begin when it starts, set while it moves, end
/// when it stops. A double-click is a gesture of its own.
fn drag_float(ui: &Ui, response: &mut Response, param: &FloatParam, setter: &ParamSetter) {
    // While a drag runs, the value it has reached (before snapping).
    let drag_id = response.id.with("drag-value");

    if response.drag_started() {
        setter.begin_set_parameter(param);
        let start = param.unmodulated_normalized_value();
        ui.ctx().data_mut(|data| data.insert_temp(drag_id, start));
    }
    if response.dragged()
        && let Some(value) = ui.ctx().data(|data| data.get_temp::<f32>(drag_id))
    {
        let fine = ui.input(|input| input.modifiers.shift);
        let value = drag_value(value, response.drag_delta().y, fine);
        ui.ctx().data_mut(|data| data.insert_temp(drag_id, value));
        let plain = param.preview_plain(value);
        if plain != param.unmodulated_plain_value() {
            setter.set_parameter(param, plain);
            response.mark_changed();
        }
    }
    if response.drag_stopped()
        && ui
            .ctx()
            .data_mut(|data| data.remove_temp::<f32>(drag_id))
            .is_some()
    {
        setter.end_set_parameter(param);
    }

    if response.double_clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, param.default_plain_value());
        setter.end_set_parameter(param);
        response.mark_changed();
    }
}

// ---- Value math ----

/// The normalized value after dragging `dy` pixels down from `value`
/// (negative `dy` is up, which raises the value). `fine` slows it down.
fn drag_value(value: f32, dy: f32, fine: bool) -> f32 {
    let speed = if fine { FINE_DRAG_FACTOR } else { 1.0 };
    (value - dy * speed / DRAG_PIXELS_FULL_RANGE).clamp(0.0, 1.0)
}

/// The knob angle for a normalized value, in radians clockwise from 12
/// o'clock: -135° at 0, +135° at 1.
fn knob_angle(normalized: f32) -> f32 {
    -KNOB_SWEEP / 2.0 + normalized.clamp(0.0, 1.0) * KNOB_SWEEP
}

/// Points along a circular arc from angle `from` to angle `to` (radians
/// clockwise from 12 o'clock, screen coordinates with y down).
fn arc_points(center: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    let steps = ((to - from).abs() / ARC_STEP).ceil().max(1.0) as usize;
    (0..=steps)
        .map(|step| {
            let angle = from + (to - from) * step as f32 / steps as f32;
            center + radius * vec2(angle.sin(), -angle.cos())
        })
        .collect()
}

/// Each segment's width: the mockup's widths for the three sync modes,
/// otherwise equal shares of `inner_width`.
fn segment_widths(count: usize, inner_width: f32) -> Vec<f32> {
    if count == SEGMENT_WIDTHS.len() {
        return SEGMENT_WIDTHS.to_vec();
    }
    let gaps = SEGMENT_GAP * count.saturating_sub(1) as f32;
    vec![(inner_width - gaps) / count.max(1) as f32; count]
}

/// The segment under `x`, measured from the first segment's left edge. A
/// point in a gap belongs to the nearer segment; points past either end
/// belong to the end segment.
fn segment_at(x: f32, widths: &[f32], gap: f32) -> Option<usize> {
    let mut right = 0.0;
    for (index, width) in widths.iter().enumerate() {
        right += width;
        if x < right + gap / 2.0 {
            return Some(index);
        }
        right += gap;
    }
    widths.len().checked_sub(1)
}

/// The width of the rows in a field's popup list: as wide as the field's
/// inside, or wider if the longest label and its check mark need it.
fn menu_item_width(field_width: f32, longest_label: f32) -> f32 {
    let inside = field_width - 2.0 * (MENU_PADDING + 1.0);
    let needed = longest_label + MENU_CHECK_SIZE + 3.0 * MENU_ITEM_PADDING;
    inside.max(needed)
}

/// What happens to a name typed in the Save as field.
#[derive(Clone, Debug, PartialEq, Eq)]
enum SaveCheck {
    /// Nothing but spaces: nothing to save.
    Empty,
    /// A new name (trimmed): save it.
    New(String),
    /// A user preset already has this name (ignoring case): ask first.
    Replaces(String),
}

/// Trims a typed preset name and checks it against the user presets'
/// `existing` names.
fn check_save_name<'a>(typed: &str, existing: impl IntoIterator<Item = &'a str>) -> SaveCheck {
    let name = typed.trim();
    if name.is_empty() {
        SaveCheck::Empty
    } else if name_taken(name, existing) {
        SaveCheck::Replaces(name.to_owned())
    } else {
        SaveCheck::New(name.to_owned())
    }
}

/// Whether one of `existing` is `name`, ignoring case and surrounding
/// spaces (Windows file names ignore case too).
fn name_taken<'a>(name: &str, existing: impl IntoIterator<Item = &'a str>) -> bool {
    let name = name.trim().to_lowercase();
    existing
        .into_iter()
        .any(|other| other.trim().to_lowercase() == name)
}

/// The height of the preset menu's footer below the lists: a separator,
/// then "Save as…" (or the name field) and "Open presets folder". The
/// Replace question adds a row.
fn preset_footer_height(confirming: bool) -> f32 {
    let rows: f32 = if confirming { 3.0 } else { 2.0 };
    MENU_SEPARATOR_HEIGHT + rows * MENU_ITEM_HEIGHT + (rows - 1.0) * MENU_ITEM_GAP
}

/// How tall the preset lists may grow before they scroll, so that the whole
/// menu ends above the window's bottom edge. `list_top` is where the lists
/// start; the footer and the menu's padding and border follow them.
fn preset_list_max_height(list_top: f32, window_bottom: f32, footer_height: f32) -> f32 {
    let below = footer_height + MENU_PADDING + 1.0 + MENU_SCREEN_MARGIN;
    (window_bottom - list_top - below).max(MENU_LIST_MIN_HEIGHT)
}

/// The centre of the Snap switch's knob: at the left end when `on` is 0, at
/// the right end when it is 1.
fn toggle_knob_center(track: Rect, on: f32) -> Pos2 {
    let radius = track.height() / 2.0;
    let x = egui::lerp(
        track.left() + radius..=track.right() - radius,
        on.clamp(0.0, 1.0),
    );
    pos2(x, track.center().y)
}

/// The corners of a rounded rectangle as a convex outline.
fn rounded_rect_points(rect: Rect, radius: f32) -> Vec<Pos2> {
    let radius = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    // Corner centres, each with the angle (clockwise from 12 o'clock) its
    // arc starts at.
    let corners = [
        (pos2(rect.right() - radius, rect.top() + radius), 0.0),
        (
            pos2(rect.right() - radius, rect.bottom() - radius),
            0.5 * PI,
        ),
        (pos2(rect.left() + radius, rect.bottom() - radius), PI),
        (pos2(rect.left() + radius, rect.top() + radius), 1.5 * PI),
    ];
    corners
        .iter()
        .flat_map(|&(center, start)| arc_points(center, radius, start, start + 0.5 * PI))
        .collect()
}

/// One piece of the gear outline after its starting point.
enum GearSegment {
    Line(f32, f32),
    /// Two control points, then the end point.
    Cubic([f32; 6]),
}

/// Where the gear outline starts (mockup settings SVG, 16 x 16 box).
const GEAR_START: (f32, f32) = (8.14667, 1.33333);

/// The gear outline from the mockup's settings SVG, copied command by
/// command. It ends back at [`GEAR_START`].
const GEAR_OUTLINE: &[GearSegment] = {
    use GearSegment::{Cubic, Line};
    &[
        Line(7.85333, 1.33333),
        Cubic([7.49971, 1.33333, 7.16057, 1.47381, 6.91052, 1.72386]),
        Cubic([6.66048, 1.97391, 6.52, 2.31304, 6.52, 2.66667]),
        Line(6.52, 2.78667),
        Cubic([6.51976, 3.02048, 6.45804, 3.25013, 6.34103, 3.45256]),
        Cubic([6.22401, 3.65499, 6.05582, 3.82309, 5.85333, 3.94]),
        Line(5.56667, 4.10667),
        Cubic([5.36397, 4.22369, 5.13405, 4.2853, 4.9, 4.2853]),
        Cubic([4.66595, 4.2853, 4.43603, 4.22369, 4.23333, 4.10667]),
        Line(4.13333, 4.05333),
        Cubic([3.82738, 3.87684, 3.46389, 3.82896, 3.12267, 3.92021]),
        Cubic([2.78144, 4.01145, 2.49037, 4.23436, 2.31333, 4.54]),
        Line(2.16667, 4.79333),
        Cubic([1.99018, 5.09929, 1.9423, 5.46278, 2.03354, 5.804]),
        Cubic([2.12478, 6.14522, 2.34769, 6.4363, 2.65333, 6.61333]),
        Line(2.75333, 6.68),
        Cubic([2.95485, 6.79634, 3.12241, 6.96339, 3.23937, 7.16455]),
        Cubic([3.35632, 7.36572, 3.4186, 7.59398, 3.42, 7.82667]),
        Line(3.42, 8.16667),
        Cubic([3.42093, 8.40161, 3.35977, 8.63264, 3.2427, 8.83634]),
        Cubic([3.12562, 9.04004, 2.95681, 9.20919, 2.75333, 9.32667]),
        Line(2.65333, 9.38667),
        Cubic([2.34769, 9.5637, 2.12478, 9.85478, 2.03354, 10.196]),
        Cubic([1.9423, 10.5372, 1.99018, 10.9007, 2.16667, 11.2067]),
        Line(2.31333, 11.46),
        Cubic([2.49037, 11.7656, 2.78144, 11.9886, 3.12267, 12.0798]),
        Cubic([3.46389, 12.171, 3.82738, 12.1232, 4.13333, 11.9467]),
        Line(4.23333, 11.8933),
        Cubic([4.43603, 11.7763, 4.66595, 11.7147, 4.9, 11.7147]),
        Cubic([5.13405, 11.7147, 5.36397, 11.7763, 5.56667, 11.8933]),
        Line(5.85333, 12.06),
        Cubic([6.05582, 12.1769, 6.22401, 12.345, 6.34103, 12.5474]),
        Cubic([6.45804, 12.7499, 6.51976, 12.9795, 6.52, 13.2133]),
        Line(6.52, 13.3333),
        Cubic([6.52, 13.687, 6.66048, 14.0261, 6.91052, 14.2761]),
        Cubic([7.16057, 14.5262, 7.49971, 14.6667, 7.85333, 14.6667]),
        Line(8.14667, 14.6667),
        Cubic([8.50029, 14.6667, 8.83943, 14.5262, 9.08948, 14.2761]),
        Cubic([9.33952, 14.0261, 9.48, 13.687, 9.48, 13.3333]),
        Line(9.48, 13.2133),
        Cubic([9.48024, 12.9795, 9.54196, 12.7499, 9.65897, 12.5474]),
        Cubic([9.77599, 12.345, 9.94418, 12.1769, 10.1467, 12.06]),
        Line(10.4333, 11.8933),
        Cubic([10.636, 11.7763, 10.866, 11.7147, 11.1, 11.7147]),
        Cubic([11.334, 11.7147, 11.564, 11.7763, 11.7667, 11.8933]),
        Line(11.8667, 11.9467),
        Cubic([12.1726, 12.1232, 12.5361, 12.171, 12.8773, 12.0798]),
        Cubic([13.2186, 11.9886, 13.5096, 11.7656, 13.6867, 11.46]),
        Line(13.8333, 11.2),
        Cubic([14.0098, 10.894, 14.0577, 10.5306, 13.9665, 10.1893]),
        Cubic([13.8752, 9.84811, 13.6523, 9.55703, 13.3467, 9.38]),
        Line(13.2467, 9.32667),
        Cubic([13.0432, 9.20919, 12.8744, 9.04004, 12.7573, 8.83634]),
        Cubic([12.6402, 8.63264, 12.5791, 8.40161, 12.58, 8.16667]),
        Line(12.58, 7.83333),
        Cubic([12.5791, 7.59839, 12.6402, 7.36736, 12.7573, 7.16366]),
        Cubic([12.8744, 6.95996, 13.0432, 6.79081, 13.2467, 6.67333]),
        Line(13.3467, 6.61333),
        Cubic([13.6523, 6.4363, 13.8752, 6.14522, 13.9665, 5.804]),
        Cubic([14.0577, 5.46278, 14.0098, 5.09929, 13.8333, 4.79333]),
        Line(13.6867, 4.54),
        Cubic([13.5096, 4.23436, 13.2186, 4.01145, 12.8773, 3.92021]),
        Cubic([12.5361, 3.82896, 12.1726, 3.87684, 11.8667, 4.05333]),
        Line(11.7667, 4.10667),
        Cubic([11.564, 4.22369, 11.334, 4.2853, 11.1, 4.2853]),
        Cubic([10.866, 4.2853, 10.636, 4.22369, 10.4333, 4.10667]),
        Line(10.1467, 3.94),
        Cubic([9.94418, 3.82309, 9.77599, 3.65499, 9.65897, 3.45256]),
        Cubic([9.54196, 3.25013, 9.48024, 3.02048, 9.48, 2.78667]),
        Line(9.48, 2.66667),
        Cubic([9.48, 2.31304, 9.33952, 1.97391, 9.08948, 1.72386]),
        Cubic([8.83943, 1.47381, 8.50029, 1.33333, 8.14667, 1.33333]),
    ]
};

/// The gear outline as points, with the icon's top-left corner at `origin`.
/// The last point repeats the first; draw it as a closed line.
fn gear_outline(origin: Pos2) -> Vec<Pos2> {
    let at = |x: f32, y: f32| origin + vec2(x, y);
    let mut points = vec![at(GEAR_START.0, GEAR_START.1)];
    for segment in GEAR_OUTLINE {
        match *segment {
            GearSegment::Line(x, y) => points.push(at(x, y)),
            GearSegment::Cubic([x1, y1, x2, y2, x, y]) => {
                let p0 = *points.last().unwrap_or(&origin);
                let (p1, p2, p3) = (at(x1, y1), at(x2, y2), at(x, y));
                points
                    .extend((1..=BEZIER_STEPS).map(|step| {
                        cubic_point(p0, p1, p2, p3, step as f32 / BEZIER_STEPS as f32)
                    }));
            }
        }
    }
    points
}

/// The point at `t` (0 to 1) on a cubic Bézier curve.
fn cubic_point(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let s = 1.0 - t;
    let weights = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
    let v = p0.to_vec2() * weights[0]
        + p1.to_vec2() * weights[1]
        + p2.to_vec2() * weights[2]
        + p3.to_vec2() * weights[3];
    v.to_pos2()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn dragging_up_200_px_covers_the_whole_range() {
        assert!(close(drag_value(0.0, -200.0, false), 1.0));
        assert!(close(drag_value(1.0, 200.0, false), 0.0));
        assert!(close(drag_value(0.5, -20.0, false), 0.6));
        assert!(close(drag_value(0.5, 20.0, false), 0.4));
    }

    #[test]
    fn shift_drag_moves_at_a_tenth_of_the_speed() {
        assert!(close(drag_value(0.5, -20.0, true), 0.51));
        assert!(close(drag_value(0.5, -200.0, true), 0.6));
    }

    #[test]
    fn dragging_stops_at_the_ends_of_the_range() {
        assert_eq!(drag_value(0.9, -1000.0, false), 1.0);
        assert_eq!(drag_value(0.1, 1000.0, false), 0.0);
    }

    #[test]
    fn the_knob_sweeps_from_seven_thirty_to_four_thirty() {
        assert!(close(knob_angle(0.0), -0.75 * PI));
        assert!(close(knob_angle(0.5), 0.0));
        assert!(close(knob_angle(1.0), 0.75 * PI));
        // The mockup's 80 % arc ends at about 81° past 12 o'clock.
        assert!(close(knob_angle(0.8), 81.0_f32.to_radians()));
    }

    #[test]
    fn arcs_start_and_end_at_their_angles() {
        let center = pos2(28.0, 28.0);
        let points = arc_points(center, 10.0, knob_angle(0.0), knob_angle(1.0));
        let first = points[0];
        let last = points[points.len() - 1];
        // 7:30 is down and left, 4:30 down and right.
        assert!(close(first.x, 28.0 - 10.0 * 0.5_f32.sqrt()));
        assert!(close(first.y, 28.0 + 10.0 * 0.5_f32.sqrt()));
        assert!(close(last.x, 28.0 + 10.0 * 0.5_f32.sqrt()));
        assert!(close(last.y, first.y));
        for point in points {
            assert!(close((point - center).length(), 10.0));
        }
    }

    #[test]
    fn the_sync_switch_uses_the_mockup_widths() {
        assert_eq!(segment_widths(3, 158.0), vec![50.0, 56.0, 48.0]);
        // They fill the switch: 164 px minus border and padding on each side.
        let total: f32 = SEGMENT_WIDTHS.iter().sum::<f32>() + 2.0 * SEGMENT_GAP;
        assert!(close(total, 164.0 - 2.0 * SWITCH_INSET));
    }

    #[test]
    fn other_switches_share_the_width_equally() {
        assert_eq!(segment_widths(2, 102.0), vec![50.0, 50.0]);
        assert!(segment_widths(0, 100.0).is_empty());
    }

    #[test]
    fn a_click_picks_the_segment_under_it() {
        let widths = [50.0, 56.0, 48.0];
        assert_eq!(segment_at(0.0, &widths, 2.0), Some(0));
        assert_eq!(segment_at(49.0, &widths, 2.0), Some(0));
        // The 2 px gap after Host is split between Host and Audio.
        assert_eq!(segment_at(50.5, &widths, 2.0), Some(0));
        assert_eq!(segment_at(51.5, &widths, 2.0), Some(1));
        assert_eq!(segment_at(100.0, &widths, 2.0), Some(1));
        assert_eq!(segment_at(130.0, &widths, 2.0), Some(2));
        // Past either end: the end segment.
        assert_eq!(segment_at(-3.0, &widths, 2.0), Some(0));
        assert_eq!(segment_at(170.0, &widths, 2.0), Some(2));
        assert_eq!(segment_at(10.0, &[], 2.0), None);
    }

    #[test]
    fn popup_rows_are_as_wide_as_the_field_or_their_label() {
        // A 64 px field leaves 54 px inside the menu's border and padding.
        assert_eq!(menu_item_width(64.0, 10.0), 54.0);
        assert_eq!(menu_item_width(64.0, 40.0), 40.0 + MENU_CHECK_SIZE + 30.0);
    }

    #[test]
    fn the_logo_cup_stays_inside_its_rectangle() {
        let rect = Rect::from_min_max(pos2(3.0, 10.5), pos2(21.0, 19.5));
        let points = rounded_rect_points(rect, 1.5);
        for point in &points {
            assert!(rect.expand(1e-4).contains(*point));
        }
        // Each corner's arc touches both of its edges.
        assert!(points.iter().any(|p| close(p.x, 21.0) && close(p.y, 12.0)));
        assert!(points.iter().any(|p| close(p.x, 19.5) && close(p.y, 10.5)));
    }

    #[test]
    fn the_gear_outline_is_closed_and_fits_its_box() {
        let origin = pos2(100.0, 50.0);
        let points = gear_outline(origin);
        let first = points[0];
        let last = points[points.len() - 1];
        assert!(close(first.x, last.x) && close(first.y, last.y));
        assert!(close(first.x, 100.0 + GEAR_START.0));
        let bounds = Rect::from_min_size(origin, Vec2::splat(GEAR_SIZE));
        assert!(points.iter().all(|p| bounds.contains(*p)));
    }

    #[test]
    fn bezier_points_run_from_start_to_end() {
        let (p0, p1, p2, p3) = (
            pos2(0.0, 0.0),
            pos2(0.0, 1.0),
            pos2(1.0, 1.0),
            pos2(1.0, 0.0),
        );
        assert_eq!(cubic_point(p0, p1, p2, p3, 0.0), p0);
        assert_eq!(cubic_point(p0, p1, p2, p3, 1.0), p3);
        let mid = cubic_point(p0, p1, p2, p3, 0.5);
        assert!(close(mid.x, 0.5) && close(mid.y, 0.75));
    }

    #[test]
    fn a_typed_name_is_trimmed_before_saving() {
        let none: [&str; 0] = [];
        assert_eq!(
            check_save_name("  Big Pump \t", none),
            SaveCheck::New("Big Pump".to_owned())
        );
    }

    #[test]
    fn a_blank_name_saves_nothing() {
        assert_eq!(check_save_name("", ["Mine"]), SaveCheck::Empty);
        assert_eq!(check_save_name("   ", ["Mine"]), SaveCheck::Empty);
    }

    #[test]
    fn an_existing_name_asks_before_replacing_whatever_its_case() {
        let existing = ["Big Pump", "Slow"];
        assert_eq!(
            check_save_name(" big PUMP ", existing),
            SaveCheck::Replaces("big PUMP".to_owned())
        );
        assert_eq!(
            check_save_name("Big Pump 2", existing),
            SaveCheck::New("Big Pump 2".to_owned())
        );
    }

    #[test]
    fn names_match_ignoring_case_and_outer_spaces() {
        assert!(name_taken("ÉTÉ", ["été"]));
        assert!(name_taken("slow", ["Fast", " Slow "]));
        assert!(!name_taken("Slo", ["Slow"]));
        let none: [&str; 0] = [];
        assert!(!name_taken("Slow", none));
    }

    /// The preset lists' height, laid out as `preset_menu_contents` does:
    /// two captions, the rows 2 px apart, a separator, and one dim line when
    /// there are no user presets.
    fn preset_list_height(factory: usize, user: usize) -> f32 {
        let rows =
            |n: usize| n as f32 * MENU_ITEM_HEIGHT + n.saturating_sub(1) as f32 * MENU_ITEM_GAP;
        2.0 * MENU_CAPTION_HEIGHT + rows(factory) + MENU_SEPARATOR_HEIGHT + rows(user.max(1))
    }

    /// Where the preset lists start in the window: under the preset box
    /// (top bar y 6.5), the gap, and the menu's border and padding.
    const LIST_TOP: f32 = 6.5 + theme::FIELD_HEIGHT + MENU_GAP + 1.0 + MENU_PADDING;

    #[test]
    fn the_preset_menu_fits_the_window_without_scrolling_at_first() {
        let factory = crate::presets::FACTORY_PRESETS.len();
        let max =
            preset_list_max_height(LIST_TOP, theme::WINDOW_HEIGHT, preset_footer_height(false));
        assert!(preset_list_height(factory, 0) <= max);
        assert!(preset_list_height(factory, 1) <= max);
    }

    #[test]
    fn many_user_presets_scroll_and_the_menu_still_fits() {
        let factory = crate::presets::FACTORY_PRESETS.len();
        for confirming in [false, true] {
            let footer = preset_footer_height(confirming);
            let max = preset_list_max_height(LIST_TOP, theme::WINDOW_HEIGHT, footer);
            assert!(preset_list_height(factory, 30) > max);
            let bottom = LIST_TOP + max + footer + MENU_PADDING + 1.0;
            assert!(bottom <= theme::WINDOW_HEIGHT);
        }
    }

    #[test]
    fn the_replace_question_adds_one_row_to_the_footer() {
        let added = preset_footer_height(true) - preset_footer_height(false);
        assert!(close(added, MENU_ITEM_HEIGHT + MENU_ITEM_GAP));
    }

    #[test]
    fn the_preset_lists_keep_two_rows_in_a_tiny_window() {
        assert_eq!(
            preset_list_max_height(LIST_TOP, 100.0, preset_footer_height(false)),
            MENU_LIST_MIN_HEIGHT
        );
    }

    #[test]
    fn the_snap_knob_slides_from_left_to_right() {
        let track = Rect::from_min_size(pos2(100.0, 20.0), TOGGLE_SIZE);
        assert_eq!(toggle_knob_center(track, 0.0), pos2(108.0, 28.0));
        assert_eq!(toggle_knob_center(track, 1.0), pos2(120.0, 28.0));
        assert_eq!(toggle_knob_center(track, 0.5), pos2(114.0, 28.0));
        // Overshooting animations stay on the track.
        assert_eq!(toggle_knob_center(track, 1.5), pos2(120.0, 28.0));
    }

    #[test]
    fn the_settings_panel_opens_inside_the_window() {
        // The button's top-left corner is at (596, 21.5) in the bottom bar.
        let button_top = theme::WINDOW_HEIGHT - theme::BOTTOM_BAR_HEIGHT + 21.5;
        let button_right = 596.0 + 30.0;
        let bottom = button_top - MENU_GAP;
        let panel = Rect::from_min_max(
            pos2(
                button_right - SETTINGS_PANEL_WIDTH,
                bottom - settings_panel_height(),
            ),
            pos2(button_right, bottom),
        );
        let window =
            Rect::from_min_size(Pos2::ZERO, vec2(theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT));
        assert!(window.contains_rect(panel));
    }

    /// The settings panel's height, border included, laid out as `settings`
    /// does: Snap, Zoom, Smoothing, a separator, the TRIGGERS title, then
    /// Detect and Retrigger.
    fn settings_panel_height() -> f32 {
        let content = MENU_ITEM_HEIGHT
            + MENU_ITEM_GAP
            + 2.0 * SETTINGS_FIELD_ROW_HEIGHT
            + MENU_SEPARATOR_HEIGHT
            + MENU_CAPTION_HEIGHT
            + 2.0 * SETTINGS_FIELD_ROW_HEIGHT;
        content + 2.0 * (MENU_PADDING + 1.0)
    }

    #[test]
    fn the_zoom_switch_has_one_segment_per_choice_filling_it() {
        assert_eq!(ZOOM_OPTIONS.len(), ZOOM_SEGMENT_WIDTHS.len());
        let percents: Vec<u32> = ZOOM_OPTIONS
            .iter()
            .map(|(zoom, _)| zoom.percent())
            .collect();
        assert_eq!(percents, [100, 150, 200]);
        for (zoom, label) in ZOOM_OPTIONS {
            assert_eq!(label, format!("{}%", zoom.percent()));
        }
        let total = ZOOM_SEGMENT_WIDTHS.iter().sum::<f32>() + 2.0 * SEGMENT_GAP;
        assert!(close(total, ZOOM_SWITCH_WIDTH - 2.0 * SWITCH_INSET));
        // A click picks the choice under it.
        assert_eq!(segment_at(10.0, &ZOOM_SEGMENT_WIDTHS, SEGMENT_GAP), Some(0));
        assert_eq!(segment_at(55.0, &ZOOM_SEGMENT_WIDTHS, SEGMENT_GAP), Some(1));
        assert_eq!(
            segment_at(100.0, &ZOOM_SEGMENT_WIDTHS, SEGMENT_GAP),
            Some(2)
        );
    }

    #[test]
    fn the_zoom_row_fits_its_caption_and_labels() {
        // Measure the real text with egui's fonts, in one headless frame.
        let ctx = egui::Context::default();
        let mut measured = None;
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter();
            let caption = painter
                .layout_job(caption_text("ZOOM", theme::TEXT))
                .size()
                .x;
            let widest = ZOOM_OPTIONS
                .iter()
                .map(|(_, label)| {
                    painter
                        .layout_no_wrap(
                            (*label).to_owned(),
                            FontId::proportional(theme::SEGMENT_SIZE),
                            theme::TEXT,
                        )
                        .size()
                        .x
                })
                .fold(0.0, f32::max);
            measured = Some((caption, widest));
        });
        output.drop_without_applying_deltas();
        let (caption, widest) = measured.unwrap();

        // Same rules as the trigger rows: the caption keeps 4 px clear of
        // the switch, and each label 4 px clear of its segment's sides.
        let row_width = SETTINGS_PANEL_WIDTH - 2.0 * (MENU_PADDING + 1.0);
        let switch_left = row_width - SETTINGS_ROW_INSET - ZOOM_SWITCH_WIDTH;
        assert!(MENU_ITEM_PADDING + caption + 4.0 <= switch_left);
        for width in ZOOM_SEGMENT_WIDTHS {
            assert!(widest + 8.0 <= width);
        }
    }

    #[test]
    fn the_detect_switch_segments_fill_it() {
        assert_eq!(DETECT_OPTIONS.len(), DETECT_SEGMENT_WIDTHS.len());
        let total = DETECT_SEGMENT_WIDTHS.iter().sum::<f32>() + SEGMENT_GAP;
        assert!(close(total, DETECT_SWITCH_WIDTH - 2.0 * SWITCH_INSET));
        // The 2 px gap after Sidechain is split between the two segments.
        assert_eq!(
            segment_at(0.0, &DETECT_SEGMENT_WIDTHS, SEGMENT_GAP),
            Some(0)
        );
        assert_eq!(
            segment_at(60.5, &DETECT_SEGMENT_WIDTHS, SEGMENT_GAP),
            Some(0)
        );
        assert_eq!(
            segment_at(61.5, &DETECT_SEGMENT_WIDTHS, SEGMENT_GAP),
            Some(1)
        );
        assert_eq!(
            segment_at(99.0, &DETECT_SEGMENT_WIDTHS, SEGMENT_GAP),
            Some(1)
        );
    }

    #[test]
    fn the_trigger_rows_fit_their_captions_and_values() {
        // Measure the real text with egui's fonts, in one headless frame.
        let ctx = egui::Context::default();
        let mut measured = None;
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter();
            let caption = |text: &str| painter.layout_job(caption_text(text, theme::TEXT)).size().x;
            let text = |text: &str, size: f32| {
                painter
                    .layout_no_wrap(text.to_owned(), FontId::proportional(size), theme::TEXT)
                    .size()
                    .x
            };
            measured = Some((
                caption("DETECT"),
                caption("RETRIGGER"),
                text("Sidechain", theme::SEGMENT_SIZE),
                text("Self", theme::SEGMENT_SIZE),
                text("500 ms", theme::VALUE_SIZE),
            ));
        });
        output.drop_without_applying_deltas();
        let (detect, retrigger, sidechain, own, longest_value) = measured.unwrap();

        // Rows run from the panel's inside left edge; controls end 6 px
        // before its inside right edge. Captions keep 4 px clear of them.
        let row_width = SETTINGS_PANEL_WIDTH - 2.0 * (MENU_PADDING + 1.0);
        let control_left = |width: f32| row_width - SETTINGS_ROW_INSET - width;
        assert!(MENU_ITEM_PADDING + detect + 4.0 <= control_left(DETECT_SWITCH_WIDTH));
        assert!(MENU_ITEM_PADDING + retrigger + 4.0 <= control_left(SETTINGS_FIELD_WIDTH));
        // Each label keeps 4 px on both sides inside its segment.
        assert!(sidechain + 8.0 <= DETECT_SEGMENT_WIDTHS[0]);
        assert!(own + 8.0 <= DETECT_SEGMENT_WIDTHS[1]);
        // The longest Retrigger value fits its field.
        assert!(FIELD_TEXT_INSET + longest_value + 4.0 <= SETTINGS_FIELD_WIDTH);
    }
}
