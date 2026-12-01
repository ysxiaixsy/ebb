//! The curve editor area: grid, axis labels, the curve with its "water" fill,
//! the points and tension handles, and the playhead. It also lets the user
//! edit the curve with the mouse, like an FL Studio automation clip:
//!
//! - drag a point to move it (Shift: fine adjust), click it to select it,
//! - right-click an empty spot to add a point there,
//! - right-click a point for its menu (delete it, or set its segment's mode),
//! - Delete removes the selected point,
//! - drag a tension handle up or down to bend its segment, double-click it to
//!   straighten the segment again.
//!
//! The drawing follows the mockup's "Host mode" state. Positions below are in
//! logical pixels from the editor's top-left corner, copied from its SVG.

use egui::epaint::RectShape;
use egui::{
    Align2, Color32, CursorIcon, FontId, Frame, Id, Key, Mesh, Painter, PointerButton, Popup,
    PopupCloseBehavior, Pos2, Rect, RectAlign, Sense, Shadow, Shape, Stroke, StrokeKind, Ui, Vec2,
    pos2, vec2,
};

use super::theme;
use crate::curve::{Curve, Point, SegMode, eval_points, snap_x, snap_y};

// ---- Layout from the mockup (editor coordinates) ----

/// Left edge of the plot: cycle position 0.
const PLOT_LEFT: f32 = 40.0;
/// Right edge of the plot: cycle position 1.
const PLOT_RIGHT: f32 = 624.0;
/// Top of the plot: gain 1.0.
const PLOT_TOP: f32 = 18.0;
/// Bottom of the plot: gain 0.0.
const PLOT_BOTTOM: f32 = 258.0;

/// Beat lines split the cycle into quarters.
const BEATS: usize = 4;
/// Sub lines split each beat into four (1/16 of the cycle).
const SUBS_PER_BEAT: usize = 4;
/// Horizontal gain lines at 0, 0.25, 0.5, 0.75 and 1.
const GAIN_STEPS: usize = 4;
/// Grid lines are 1 px wide (`<rect width="1">` in the mockup).
const GRID_LINE_WIDTH: f32 = 1.0;

/// Left edge of the "1.0" / "0.5" / "0.0" labels (mockup: `left:10px`).
const GAIN_LABEL_LEFT: f32 = 10.0;
/// The gain labels' centre sits half a pixel above their line's top edge
/// (mockup: 13 px line box at `top:11px` for the line at y 18).
const GAIN_LABEL_DY: f32 = -0.5;
/// The beat labels' centre, below the plot's bottom (mockup: 13 px line box
/// at `top:266px`, so centre 272.5, and the plot ends at 258).
const BEAT_LABEL_DY: f32 = 14.5;

/// The curve line (mockup: `stroke-width="2.5"`).
const CURVE_WIDTH: f32 = 2.5;

/// A point handle. The mockup draws `r="5"` with a centred 2 px ring; egui
/// paints circle strokes outside the radius, so the fill radius is 4 and the
/// ring reaches 6, as in the mockup.
const POINT_RADIUS: f32 = 4.0;
const POINT_RING: f32 = 2.0;
/// A hovered or dragged point grows by one pixel (not in the mockup).
const POINT_HOVER_RADIUS: f32 = 5.0;
/// The faint ring around the selected point: mockup `r="9.25"` with a
/// centred 1.5 px stroke, so radius 8.5 with the stroke outside.
const SELECTED_HALO_RADIUS: f32 = 8.5;
const HALO_WIDTH: f32 = 1.5;
/// The selected point's ring colour: `ACCENT` at 45 % (mockup
/// `opacity="0.45"`).
const ACCENT_HALO: Color32 = Color32::from_rgba_unmultiplied_const(0xF6, 0xAD, 0x55, 115);

/// A tension handle: mockup `r="3.25"` with a centred 1.5 px ring, so fill
/// radius 2.5 and the ring reaches 4 (8 px across).
const TENSION_RADIUS: f32 = 2.5;
const TENSION_RING: f32 = 1.5;
/// A hovered tension handle: mockup state 3, `r="5.25"` with a centred 1.5 px
/// ring, so fill radius 4.5 and the ring reaches 6 (12 px across).
const TENSION_HOVER_RADIUS: f32 = 4.5;
/// The faint ring around a hovered tension handle: mockup state 3, `r="9"`
/// with a centred 1.5 px stroke.
const TENSION_HALO_RADIUS: f32 = 8.25;
/// Its colour: `CURVE` at 35 % (mockup `opacity="0.35"`).
const CURVE_HALO: Color32 = Color32::from_rgba_unmultiplied_const(0x4F, 0xD1, 0xC5, 89);

/// The playhead line: 1.5 px wide, from y 12 down to the plot's bottom.
const PLAYHEAD_WIDTH: f32 = 1.5;
const PLAYHEAD_TOP: f32 = 12.0;
/// The dot where the playhead crosses the curve (mockup: `r="3.5"`).
const PLAYHEAD_DOT_RADIUS: f32 = 3.5;

// ---- Interaction ----

/// The mouse grabs a point within this distance of its centre (10 px
/// target), and a tension handle within this one (8 px target).
const POINT_HIT_RADIUS: f32 = 5.0;
const TENSION_HIT_RADIUS: f32 = 4.0;
/// Dragging a tension handle this many pixels sweeps the whole -1..1 range.
const TENSION_DRAG_PIXELS: f32 = 100.0;
/// The full tension range, -1 to 1.
const TENSION_RANGE: f32 = 2.0;
/// Shift-drag moves at this fraction of the normal speed (as the fields in
/// the bottom bar do).
const FINE_DRAG_FACTOR: f32 = 0.1;

// ---- Hover label (mockup `.hover`) ----

/// The label's top-left corner sits this far right of and below the thing it
/// describes (mockup: point at 390.4, 18 and label at 402.4, 28).
const LABEL_OFFSET: Vec2 = vec2(12.0, 10.0);
/// Padding `4px 7px`, a 1 px border, radius 5, 10 px text on a 13 px line.
const LABEL_PADDING: Vec2 = vec2(7.0, 4.0);
const LABEL_BORDER: f32 = 1.0;
const LABEL_RADIUS: u8 = 5;
const LABEL_TEXT_SIZE: f32 = 10.0;
const LABEL_LINE_HEIGHT: f32 = 13.0;

// ---- Right-click menu (mockup `.menu`) ----

/// The menu's top-left corner sits this far right of and below the point
/// (mockup: point at 390.4, 18 and menu at 400.4, 28).
const MENU_OFFSET: f32 = 10.0;
/// 170 px wide in all (the mockup uses `box-sizing: border-box`), with 4 px
/// padding and a 1 px border, radius 8.
const MENU_WIDTH: f32 = 170.0;
const MENU_PADDING: f32 = 4.0;
const MENU_BORDER: f32 = 1.0;
const MENU_RADIUS: u8 = 8;
/// Rows: 27 px high, 2 px apart, radius 5, 10 px side padding.
const MENU_ITEM_HEIGHT: f32 = 27.0;
const MENU_ITEM_GAP: f32 = 2.0;
const MENU_ITEM_RADIUS: u8 = 5;
const MENU_ITEM_PADDING: f32 = 10.0;
/// The "Del" key hint (mockup `.menu .key`: monospace 11 px).
const MENU_KEY_SIZE: f32 = 11.0;
/// The check mark's box (mockup `.menu .check`), drawn as a path since the
/// default font has no ✓.
const MENU_CHECK_SIZE: f32 = 8.0;
/// The menu's shadow: `0 6px 16px` (mockup `.menu` box-shadow).
const MENU_SHADOW: Shadow = Shadow {
    offset: [0, 6],
    blur: 16,
    spread: 0,
    color: theme::MENU_SHADOW,
};

/// What is under the mouse: a point, or the tension handle of the segment
/// after a point. Both hold the point's index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Point(usize),
    Tension(usize),
}

/// A drag in progress.
///
/// The drag keeps its own unsnapped, unclamped-by-neighbours value and moves
/// it by the mouse's movement each frame (a tenth of it with Shift held), so
/// fine adjust works and the point does not jump to the cursor.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Point {
        index: usize,
        /// Where the drag wants the point, in curve units (x, gain), 0 to 1.
        target: (f32, f32),
        /// The mouse position last frame.
        last: Pos2,
    },
    Tension {
        index: usize,
        /// The tension the drag wants, -1 to 1.
        tension: f32,
        last: Pos2,
    },
}

impl Drag {
    fn hit(self) -> Hit {
        match self {
            Drag::Point { index, .. } => Hit::Point(index),
            Drag::Tension { index, .. } => Hit::Tension(index),
        }
    }
}

/// A choice in the right-click menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuAction {
    Delete,
    Mode(SegMode),
}

/// The interactive curve editor, and what it remembers between frames: the
/// selected point, what is being dragged, whether the right-click menu is open.
#[derive(Default)]
pub struct CurveEditor {
    /// The selected point's index.
    selected: Option<usize>,
    drag: Option<Drag>,
    /// The point whose right-click menu is open.
    menu: Option<usize>,
}

impl CurveEditor {
    /// True while a point or a tension handle is being dragged. The window
    /// uses it to make a whole drag one undo step.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Forgets the selection and closes the menu, for when the curve was
    /// replaced (undo, redo, a preset): the old indices may not fit any more.
    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.menu = None;
    }

    /// Draws the curve editor into `rect` (640 x 288 at 1:1) and handles the
    /// mouse. Edits change `curve` in place and keep it valid. Returns true if
    /// the curve changed this frame.
    ///
    /// `playhead` is the position in the cycle, 0 to 1, or `None` to hide it.
    /// With `snap` on, moved and added points snap to 1/16 of the cycle in x
    /// and to 0.05 in y.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        curve: &mut Curve,
        playhead: Option<f32>,
        snap: bool,
    ) -> bool {
        let plot = plot_rect(rect);
        // The curve may have changed elsewhere (a preset was loaded).
        self.forget_missing_points(&curve.points);

        // Points sit on the plot's edges, so the sensing area reaches past
        // them by a point's hit radius.
        let response = ui.interact(
            plot.expand(POINT_HIT_RADIUS),
            Id::unique("ebb-curve-editor"),
            Sense::click_and_drag(),
        );
        let (fine, pointer, press_origin) = ui.input(|i| {
            (
                i.modifiers.shift,
                i.pointer.latest_pos(),
                i.pointer.press_origin(),
            )
        });
        let mut changed = false;

        // ---- Dragging ----
        if !response.dragged_by(PointerButton::Primary) {
            self.drag = None;
        }
        if response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = press_origin
        {
            self.drag = match hit_test(&curve.points, plot, origin) {
                Some(Hit::Point(index)) => {
                    self.selected = Some(index);
                    let p = curve.points[index];
                    Some(Drag::Point {
                        index,
                        target: (p.x, p.y),
                        last: origin,
                    })
                }
                Some(Hit::Tension(index)) => Some(Drag::Tension {
                    index,
                    tension: curve.points[index].tension,
                    last: origin,
                }),
                None => None,
            };
        }
        if let (Some(drag), Some(pointer)) = (&mut self.drag, pointer) {
            match drag {
                Drag::Point {
                    index,
                    target,
                    last,
                } => {
                    *target = drag_point(*target, pointer - *last, plot, fine);
                    *last = pointer;
                    let (x, y) = snapped(*target, snap);
                    let index = *index;
                    changed |= edit(curve, |c| c.move_point(index, x, y));
                }
                Drag::Tension {
                    index,
                    tension,
                    last,
                } => {
                    let rising = segment_rises(&curve.points, *index);
                    *tension = drag_tension(*tension, pointer.y - last.y, rising, fine);
                    *last = pointer;
                    let (index, tension) = (*index, *tension);
                    changed |= edit(curve, |c| c.set_tension(index, tension));
                }
            }
        }

        // ---- Clicks ----
        if let Some(pos) = response.interact_pointer_pos() {
            let hit = hit_test(&curve.points, plot, pos);
            if response.clicked() {
                match hit {
                    Some(Hit::Point(index)) => self.selected = Some(index),
                    Some(Hit::Tension(_)) => {}
                    None => self.selected = None,
                }
            }
            if response.double_clicked()
                && let Some(Hit::Tension(index)) = hit
            {
                changed |= edit(curve, |c| c.set_tension(index, 0.0));
            }
            if response.secondary_clicked() {
                self.menu = None;
                match hit {
                    Some(Hit::Point(index)) => {
                        self.selected = Some(index);
                        if has_menu(&curve.points, index) {
                            self.menu = Some(index);
                        }
                    }
                    Some(Hit::Tension(_)) => {}
                    None if plot.contains(pos) => {
                        let (x, y) = snapped(from_screen(plot, pos), snap);
                        if let Some(index) = curve.insert_point(x, y) {
                            self.selected = Some(index);
                            changed = true;
                        }
                    }
                    None => {}
                }
            }
        }
        let menu_opened = response.secondary_clicked() && self.menu.is_some();

        // ---- Keyboard ----
        let delete_pressed = ui.input(|i| i.key_pressed(Key::Delete));
        if delete_pressed
            && !ui.ctx().text_edit_focused()
            && let Some(index) = self.selected
        {
            changed |= self.delete_point(curve, index);
        }

        // ---- Hover and cursor ----
        let hover = response
            .hover_pos()
            .and_then(|pos| hit_test(&curve.points, plot, pos));
        let active = self.drag.map(Drag::hit).or(hover);
        if self.drag.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if hover.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }

        // ---- Drawing ----
        let painter = ui.painter();
        let points = &curve.points;
        draw_grid(painter, plot);
        draw_labels(painter, rect, plot);
        draw_curve(painter, points, plot);
        if let Some(phase) = playhead {
            draw_playhead(painter, rect, plot, points, phase);
        }
        draw_tension_handles(painter, points, plot, active);
        draw_points(painter, points, plot, self.selected, active);
        match active {
            Some(Hit::Point(index)) => {
                let p = points[index];
                let text = format!("x {} · y {}", two_decimals(p.x), two_decimals(p.y));
                draw_value_label(painter, plot, to_screen(plot, p.x, p.y), text);
            }
            Some(Hit::Tension(index)) => {
                if let Some((_, handle)) = tension_handles(points, plot).find(|h| h.0 == index) {
                    let text = format!("tension {}", two_decimals(points[index].tension));
                    draw_value_label(painter, plot, handle, text);
                }
            }
            None => {}
        }

        // ---- Right-click menu ----
        changed |= self.show_menu(ui, plot, curve, menu_opened);
        changed
    }

    /// Shows the right-click menu if it is open, and applies what the user
    /// picks. Returns true if the curve changed.
    fn show_menu(&mut self, ui: &Ui, plot: Rect, curve: &mut Curve, just_opened: bool) -> bool {
        let Some(index) = self.menu else {
            return false;
        };
        let p = curve.points[index];
        let deletable = is_deletable(&curve.points, index);
        let anchor =
            Rect::from_center_size(to_screen(plot, p.x, p.y), Vec2::splat(2.0 * MENU_OFFSET));

        let mut open = true;
        let mut action = None;
        Popup::new(
            Id::unique("ebb-curve-menu"),
            ui.ctx().clone(),
            anchor,
            ui.layer_id(),
        )
        .open_bool(&mut open)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        // Below and to the right of the point; egui flips it if it does not
        // fit in the window.
        .align(RectAlign {
            parent: Align2::RIGHT_BOTTOM,
            child: Align2::LEFT_TOP,
        })
        .gap(0.0)
        // Measure again when it opens: the Delete row comes and goes.
        .sizing_pass(just_opened)
        .frame(
            Frame::new()
                .fill(theme::PANEL)
                .stroke(Stroke::new(MENU_BORDER, theme::GRID))
                .corner_radius(MENU_RADIUS)
                .inner_margin(MENU_PADDING)
                .shadow(MENU_SHADOW),
        )
        .show(|ui| action = menu_items(ui, deletable, p.mode));
        // The right-click that opened the menu (on another point, while it
        // was already open) must not close it.
        if just_opened {
            open = true;
        }

        let mut changed = false;
        if let Some(action) = action {
            changed = match action {
                MenuAction::Delete => self.delete_point(curve, index),
                MenuAction::Mode(mode) => edit(curve, |c| c.set_mode(index, mode)),
            };
            open = false;
        }
        if !open {
            self.menu = None;
        }
        changed
    }

    /// Deletes point `index` if it can be deleted, and keeps the selection
    /// on the same point. Returns true if the curve changed.
    fn delete_point(&mut self, curve: &mut Curve, index: usize) -> bool {
        if !curve.delete_point(index) {
            return false;
        }
        self.selected = selection_after_delete(self.selected, index);
        self.drag = None;
        self.menu = None;
        true
    }

    /// Drops the selection, drag and menu if their point no longer exists.
    fn forget_missing_points(&mut self, points: &[Point]) {
        let len = points.len();
        if self.selected.is_some_and(|i| i >= len) {
            self.selected = None;
        }
        if self.menu.is_some_and(|i| !has_menu(points, i)) {
            self.menu = None;
        }
        let drag_is_stale = match self.drag {
            Some(Drag::Point { index, .. }) => index >= len,
            Some(Drag::Tension { index, .. }) => index + 1 >= len,
            None => false,
        };
        if drag_is_stale {
            self.drag = None;
        }
    }
}

/// Runs `op` on the curve and returns true if it changed anything.
fn edit(curve: &mut Curve, op: impl FnOnce(&mut Curve)) -> bool {
    let before = curve.points.clone();
    op(curve);
    curve.points != before
}

/// The right-click menu's rows: "Delete point" (if `deletable`), a
/// separator, then the two modes with a check mark on `mode`. Returns the
/// row clicked this frame.
fn menu_items(ui: &mut Ui, deletable: bool, mode: SegMode) -> Option<MenuAction> {
    ui.spacing_mut().item_spacing = vec2(0.0, MENU_ITEM_GAP);
    let mut action = None;
    if deletable {
        if menu_item(ui, "Delete point", Some("Del"), false) {
            action = Some(MenuAction::Delete);
        }
        let (line, _) = ui.allocate_exact_size(vec2(menu_item_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(line, 0.0, theme::GRID);
    }
    for (item_mode, label) in [
        (SegMode::Curve, "Mode: Curve"),
        (SegMode::Hold, "Mode: Hold"),
    ] {
        if menu_item(ui, label, None, item_mode == mode) {
            action = Some(MenuAction::Mode(item_mode));
        }
    }
    action
}

/// One row of the right-click menu, with an optional key hint or check mark
/// on the right. Returns true if it was clicked.
fn menu_item(ui: &mut Ui, label: &str, key: Option<&str>, checked: bool) -> bool {
    let (item, response) =
        ui.allocate_exact_size(vec2(menu_item_width(), MENU_ITEM_HEIGHT), Sense::click());
    let painter = ui.painter();
    let text_color = if response.hovered() {
        painter.rect_filled(item, MENU_ITEM_RADIUS, theme::GRID);
        theme::TEXT_STRONG
    } else {
        theme::TEXT
    };
    painter.text(
        pos2(item.left() + MENU_ITEM_PADDING, item.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(theme::VALUE_SIZE),
        text_color,
    );
    if let Some(key) = key {
        painter.text(
            pos2(item.right() - MENU_ITEM_PADDING, item.center().y),
            Align2::RIGHT_CENTER,
            key,
            FontId::monospace(MENU_KEY_SIZE),
            theme::TEXT,
        );
    }
    if checked {
        paint_check(painter, item);
    }
    response.clicked()
}

/// The width of a menu row: the menu's width inside its border and padding.
fn menu_item_width() -> f32 {
    MENU_WIDTH - 2.0 * (MENU_PADDING + MENU_BORDER)
}

/// A check mark at the right end of a menu row, in `CURVE`.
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

/// Whether point `index` can be deleted: every point but the first and last.
fn is_deletable(points: &[Point], index: usize) -> bool {
    index > 0 && index + 1 < points.len()
}

/// Whether point `index` has a right-click menu. The last point has nothing
/// to offer: it cannot be deleted and has no segment after it to set a mode
/// for.
fn has_menu(points: &[Point], index: usize) -> bool {
    index + 1 < points.len()
}

/// The selected index after point `deleted` was removed: the same point,
/// which moved down by one if it came after, or nothing if it was deleted.
fn selection_after_delete(selected: Option<usize>, deleted: usize) -> Option<usize> {
    match selected {
        Some(i) if i == deleted => None,
        Some(i) if i > deleted => Some(i - 1),
        other => other,
    }
}

// ---- Geometry ----

/// The plot area inside the editor rect: cycle position 0 to 1 left to right,
/// gain 1 at the top and 0 at the bottom.
fn plot_rect(editor: Rect) -> Rect {
    Rect::from_min_max(
        editor.min + vec2(PLOT_LEFT, PLOT_TOP),
        editor.min + vec2(PLOT_RIGHT, PLOT_BOTTOM),
    )
}

/// Screen position of cycle position `x` (0 to 1) and `gain` (0 to 1).
fn to_screen(plot: Rect, x: f32, gain: f32) -> Pos2 {
    pos2(
        plot.left() + x * plot.width(),
        plot.bottom() - gain * plot.height(),
    )
}

/// Cycle position and gain at screen position `pos`, clamped to 0..=1.
fn from_screen(plot: Rect, pos: Pos2) -> (f32, f32) {
    (
        ((pos.x - plot.left()) / plot.width()).clamp(0.0, 1.0),
        ((plot.bottom() - pos.y) / plot.height()).clamp(0.0, 1.0),
    )
}

/// Screen x of the playhead's centre line at cycle position `phase`.
fn playhead_x(plot: Rect, phase: f32) -> f32 {
    to_screen(plot, phase, 0.0).x
}

/// Left (or top) edge of a 1 px grid line at `pos`, snapped to a whole pixel
/// like the mockup's grid rects.
fn grid_edge(pos: f32) -> f32 {
    pos.round()
}

/// Screen positions of the tension handles, with the index of the point
/// their segment starts at: one at the middle of each Curve segment, on the
/// curve. Hold segments have none.
fn tension_handles(points: &[Point], plot: Rect) -> impl Iterator<Item = (usize, Pos2)> + '_ {
    points
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair[0].mode == SegMode::Curve)
        .map(move |(index, pair)| {
            let mid = (pair[0].x + pair[1].x) / 2.0;
            (index, to_screen(plot, mid, eval_points(points, mid)))
        })
}

/// What is under the mouse at `pos`: the nearest point within
/// [`POINT_HIT_RADIUS`], else the nearest tension handle within
/// [`TENSION_HIT_RADIUS`]. A point wins over a tension handle.
fn hit_test(points: &[Point], plot: Rect, pos: Pos2) -> Option<Hit> {
    let nearest = |candidates: &mut dyn Iterator<Item = (usize, Pos2)>, radius: f32| {
        candidates
            .map(|(index, at)| (index, at.distance(pos)))
            .filter(|&(_, distance)| distance <= radius)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    };
    let mut handles = points
        .iter()
        .enumerate()
        .map(|(index, p)| (index, to_screen(plot, p.x, p.y)));
    if let Some(index) = nearest(&mut handles, POINT_HIT_RADIUS) {
        return Some(Hit::Point(index));
    }
    nearest(&mut tension_handles(points, plot), TENSION_HIT_RADIUS).map(Hit::Tension)
}

/// How much of the mouse's movement a drag uses: all of it, or a tenth with
/// Shift held.
fn drag_speed(fine: bool) -> f32 {
    if fine { FINE_DRAG_FACTOR } else { 1.0 }
}

/// A point drag's new target after the mouse moved `delta` screen pixels.
/// The target stays inside the plot, so moving back responds at once.
fn drag_point(target: (f32, f32), delta: Vec2, plot: Rect, fine: bool) -> (f32, f32) {
    let speed = drag_speed(fine);
    (
        (target.0 + delta.x * speed / plot.width()).clamp(0.0, 1.0),
        (target.1 - delta.y * speed / plot.height()).clamp(0.0, 1.0),
    )
}

/// A tension drag's new tension after the mouse moved `dy` screen pixels
/// down (negative: up).
///
/// The handle follows the mouse: dragging it up lifts the middle of the
/// segment. On a rising segment that is a fast start (lower tension); on a
/// falling one it is a slow start (higher tension), so the sign flips. A flat
/// segment counts as rising.
fn drag_tension(tension: f32, dy: f32, rising: bool, fine: bool) -> f32 {
    let direction = if rising { 1.0 } else { -1.0 };
    let change = direction * dy * drag_speed(fine) * TENSION_RANGE / TENSION_DRAG_PIXELS;
    (tension + change).clamp(-1.0, 1.0)
}

/// Whether the segment after point `index` rises (or stays flat).
fn segment_rises(points: &[Point], index: usize) -> bool {
    match (points.get(index), points.get(index + 1)) {
        (Some(a), Some(b)) => b.y >= a.y,
        _ => true,
    }
}

/// `(x, gain)` snapped to the grid when `snap` is on.
fn snapped((x, y): (f32, f32), snap: bool) -> (f32, f32) {
    if snap { (snap_x(x), snap_y(y)) } else { (x, y) }
}

/// Where a hover label of `size` goes for something at `anchor`: below and
/// to the right of it, flipped to the other side where it would leave the
/// plot, and then pushed fully inside the plot.
fn label_rect(anchor: Pos2, size: Vec2, plot: Rect) -> Rect {
    let mut min = anchor + LABEL_OFFSET;
    if min.x + size.x > plot.right() {
        min.x = anchor.x - LABEL_OFFSET.x - size.x;
    }
    if min.y + size.y > plot.bottom() {
        min.y = anchor.y - LABEL_OFFSET.y - size.y;
    }
    min.x = min.x.min(plot.right() - size.x).max(plot.left());
    min.y = min.y.min(plot.bottom() - size.y).max(plot.top());
    Rect::from_min_size(min, size)
}

/// `value` with two decimals, never "-0.00".
fn two_decimals(value: f32) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    // -0.0 == 0.0, so this also turns -0.0 into 0.0.
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    format!("{rounded:.2}")
}

// ---- Drawing ----

/// Beat lines, sub lines, then gain lines, as 1 px rects.
fn draw_grid(painter: &Painter, plot: Rect) {
    let columns = BEATS * SUBS_PER_BEAT;
    for i in 0..=columns {
        let x = grid_edge(to_screen(plot, i as f32 / columns as f32, 0.0).x);
        let color = if i % SUBS_PER_BEAT == 0 {
            theme::BEAT_LINE
        } else {
            theme::SUB_LINE
        };
        let line = Rect::from_min_size(pos2(x, plot.top()), vec2(GRID_LINE_WIDTH, plot.height()));
        painter.rect_filled(line, 0.0, color);
    }
    for j in 0..=GAIN_STEPS {
        let gain = 1.0 - j as f32 / GAIN_STEPS as f32;
        let y = grid_edge(to_screen(plot, 0.0, gain).y);
        let line = Rect::from_min_size(pos2(plot.left(), y), vec2(plot.width(), GRID_LINE_WIDTH));
        painter.rect_filled(line, 0.0, theme::GAIN_LINE);
    }
}

/// "1.0" / "0.5" / "0.0" on the left, "0" / "1/4" / "1/2" / "3/4" below.
fn draw_labels(painter: &Painter, editor: Rect, plot: Rect) {
    let font = FontId::monospace(theme::AXIS_SIZE);
    for (gain, label) in [(1.0, "1.0"), (0.5, "0.5"), (0.0, "0.0")] {
        let y = grid_edge(to_screen(plot, 0.0, gain).y) + GAIN_LABEL_DY;
        painter.text(
            pos2(editor.left() + GAIN_LABEL_LEFT, y),
            Align2::LEFT_CENTER,
            label,
            font.clone(),
            theme::TEXT,
        );
    }
    for (beat, label) in ["0", "1/4", "1/2", "3/4"].into_iter().enumerate() {
        let x = grid_edge(to_screen(plot, beat as f32 / BEATS as f32, 0.0).x);
        painter.text(
            pos2(x + GRID_LINE_WIDTH / 2.0, plot.bottom() + BEAT_LABEL_DY),
            Align2::CENTER_CENTER,
            label,
            font.clone(),
            theme::TEXT,
        );
    }
}

/// The curve, sampled from the real math, with the water under it.
fn draw_curve(painter: &Painter, points: &[Point], plot: Rect) {
    let line = curve_polyline(points, plot);
    if line.len() >= 2 {
        painter.add(Shape::mesh(water_mesh(&line, plot.bottom())));
        painter.add(Shape::line(line, Stroke::new(CURVE_WIDTH, theme::CURVE)));
    }
}

/// The playhead line at `phase`, and its dot on the curve.
fn draw_playhead(painter: &Painter, editor: Rect, plot: Rect, points: &[Point], phase: f32) {
    let x = playhead_x(plot, phase);
    let bar = Rect::from_min_max(
        pos2(x - PLAYHEAD_WIDTH / 2.0, editor.top() + PLAYHEAD_TOP),
        pos2(x + PLAYHEAD_WIDTH / 2.0, plot.bottom()),
    );
    // Not snapped to pixels, or the 1.5 px line would become 1 or 2 px.
    painter.add(RectShape::filled(bar, 0.0, theme::ACCENT).with_round_to_pixels(false));
    let dot = to_screen(plot, phase, eval_points(points, phase));
    painter.circle_filled(dot, PLAYHEAD_DOT_RADIUS, theme::ACCENT);
}

/// The tension handles. The hovered or dragged one (`active`) is bigger,
/// with a faint ring.
fn draw_tension_handles(painter: &Painter, points: &[Point], plot: Rect, active: Option<Hit>) {
    for (index, handle) in tension_handles(points, plot) {
        let radius = if active == Some(Hit::Tension(index)) {
            painter.circle_stroke(
                handle,
                TENSION_HALO_RADIUS,
                Stroke::new(HALO_WIDTH, CURVE_HALO),
            );
            TENSION_HOVER_RADIUS
        } else {
            TENSION_RADIUS
        };
        painter.circle(
            handle,
            radius,
            theme::BG,
            Stroke::new(TENSION_RING, theme::CURVE),
        );
    }
}

/// The points. The selected one is in `ACCENT` with a faint ring, and the
/// hovered or dragged one (`active`) is a little bigger.
fn draw_points(
    painter: &Painter,
    points: &[Point],
    plot: Rect,
    selected: Option<usize>,
    active: Option<Hit>,
) {
    for (index, point) in points.iter().enumerate() {
        let center = to_screen(plot, point.x, point.y);
        let fill = if selected == Some(index) {
            painter.circle_stroke(
                center,
                SELECTED_HALO_RADIUS,
                Stroke::new(HALO_WIDTH, ACCENT_HALO),
            );
            theme::ACCENT
        } else {
            theme::HANDLE
        };
        let radius = if active == Some(Hit::Point(index)) {
            POINT_HOVER_RADIUS
        } else {
            POINT_RADIUS
        };
        painter.circle(center, radius, fill, Stroke::new(POINT_RING, theme::BG));
    }
}

/// A small value label near `anchor`, kept inside the plot.
fn draw_value_label(painter: &Painter, plot: Rect, anchor: Pos2, text: String) {
    let galley =
        painter.layout_no_wrap(text, FontId::monospace(LABEL_TEXT_SIZE), theme::TEXT_STRONG);
    let inset = LABEL_PADDING + Vec2::splat(LABEL_BORDER);
    let size = vec2(galley.size().x, LABEL_LINE_HEIGHT) + 2.0 * inset;
    let rect = label_rect(anchor, size, plot);
    // Whole pixels, so the border and text stay crisp.
    let rect = Rect::from_min_size(rect.min.round(), rect.size());
    painter.rect(
        rect,
        LABEL_RADIUS,
        theme::PANEL,
        Stroke::new(LABEL_BORDER, theme::GRID),
        StrokeKind::Inside,
    );
    let text_pos = rect.center() - galley.size() / 2.0;
    painter.galley(text_pos, galley, theme::TEXT_STRONG);
}

/// The curve as a screen polyline: one sample per pixel column of the plot,
/// plus every point exactly, so corners stay sharp.
///
/// A Hold segment is flat, then jumps: it ends with a vertex at the next
/// point's x and the held y, and the next segment starts at the same x with
/// the new y. Consecutive duplicate vertices are dropped.
fn curve_polyline(points: &[Point], plot: Rect) -> Vec<Pos2> {
    let columns = plot.width().round().max(1.0) as usize;
    let mut line: Vec<Pos2> = Vec::with_capacity(columns + 2 * points.len() + 1);
    let mut push = |p: Pos2| {
        if line.last() != Some(&p) {
            line.push(p);
        }
    };

    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        push(to_screen(plot, a.x, a.y));
        let first = (a.x * columns as f32).floor().max(0.0) as usize + 1;
        for i in first..columns {
            let x = i as f32 / columns as f32;
            if x >= b.x {
                break;
            }
            if x > a.x {
                push(to_screen(plot, x, eval_points(points, x)));
            }
        }
        // The segment's end, reached from the left.
        let end = match a.mode {
            SegMode::Hold => a.y,
            SegMode::Curve => b.y,
        };
        push(to_screen(plot, b.x, end));
    }
    if let Some(last) = points.last() {
        push(to_screen(plot, last.x, last.y));
    }
    line
}

/// The "water": the area between the curve and `baseline`, as one vertical
/// quad (two triangles) per polyline step. The area is not convex, so a
/// convex polygon fill would be wrong. Vertical jumps add no quad.
fn water_mesh(line: &[Pos2], baseline: f32) -> Mesh {
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(2 * line.len());
    mesh.reserve_triangles(2 * line.len());
    for (i, &top) in line.iter().enumerate() {
        mesh.colored_vertex(top, theme::CURVE_FILL);
        mesh.colored_vertex(pos2(top.x, baseline), theme::CURVE_FILL);
        if i > 0 && line[i - 1].x != top.x {
            let (prev_top, prev_base) = (2 * i as u32 - 2, 2 * i as u32 - 1);
            let (top, base) = (2 * i as u32, 2 * i as u32 + 1);
            mesh.add_triangle(prev_top, prev_base, top);
            mesh.add_triangle(prev_base, base, top);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::FACTORY_PRESETS;

    /// The editor at the window's origin, so screen positions are editor
    /// coordinates, as in the mockup.
    fn editor() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(640.0, 288.0))
    }

    fn assert_near(actual: Pos2, expected: Pos2) {
        assert!(
            (actual - expected).length() < 0.01,
            "expected {expected:?}, got {actual:?}"
        );
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-5,
            "expected {expected}, got {actual}"
        );
    }

    /// Classic Pump: (0, 0) curving up to (0.6, 1), then flat to (1, 1).
    fn classic_pump() -> &'static [Point] {
        FACTORY_PRESETS[0].points
    }

    #[test]
    fn plot_rect_matches_the_mockup_and_follows_the_editor() {
        assert_eq!(
            plot_rect(editor()),
            Rect::from_min_max(pos2(40.0, 18.0), pos2(624.0, 258.0))
        );
        // The editor sits below the 40 px top bar in the window.
        let moved = Rect::from_min_size(pos2(0.0, 40.0), vec2(640.0, 288.0));
        assert_eq!(
            plot_rect(moved),
            Rect::from_min_max(pos2(40.0, 58.0), pos2(624.0, 298.0))
        );
    }

    #[test]
    fn corners_map_to_the_plot_corners() {
        let plot = plot_rect(editor());
        assert_near(to_screen(plot, 0.0, 0.0), pos2(40.0, 258.0));
        assert_near(to_screen(plot, 0.0, 1.0), pos2(40.0, 18.0));
        assert_near(to_screen(plot, 1.0, 0.0), pos2(624.0, 258.0));
        assert_near(to_screen(plot, 1.0, 1.0), pos2(624.0, 18.0));
        assert_near(to_screen(plot, 0.6, 1.0), pos2(390.4, 18.0));
    }

    #[test]
    fn screen_and_curve_positions_round_trip() {
        let plot = plot_rect(Rect::from_min_size(pos2(0.0, 40.0), vec2(640.0, 288.0)));
        for (x, y) in [(0.0, 0.0), (0.6, 1.0), (0.25, 0.4), (1.0, 0.05)] {
            let (back_x, back_y) = from_screen(plot, to_screen(plot, x, y));
            assert_close(back_x, x);
            assert_close(back_y, y);
        }
        // Outside the plot clamps to its edges.
        assert_eq!(from_screen(plot, pos2(0.0, 0.0)), (0.0, 1.0));
        assert_eq!(from_screen(plot, pos2(700.0, 400.0)), (1.0, 0.0));
    }

    #[test]
    fn playhead_at_0_42_is_where_the_mockup_draws_it() {
        let x = playhead_x(plot_rect(editor()), 0.42);
        assert!((x - 285.28).abs() < 0.01, "got {x}");
    }

    #[test]
    fn classic_pump_tension_handles_match_the_mockup() {
        let plot = plot_rect(editor());
        let handles: Vec<(usize, Pos2)> = tension_handles(classic_pump(), plot).collect();
        assert_eq!(handles.len(), 2);
        assert_eq!((handles[0].0, handles[1].0), (0, 1));
        assert_near(handles[0].1, pos2(215.2, 192.16));
        assert_near(handles[1].1, pos2(507.2, 18.0));
    }

    #[test]
    fn hold_segment_is_flat_then_jumps_and_has_no_tension_handle() {
        let plot = plot_rect(editor());
        let points = [
            Point {
                x: 0.0,
                y: 0.5,
                tension: 0.0,
                mode: SegMode::Hold,
            },
            Point::new(0.5, 1.0),
            Point::new(1.0, 1.0),
        ];
        let line = curve_polyline(&points, plot);
        let jump_x = to_screen(plot, 0.5, 0.0).x;
        let held_y = to_screen(plot, 0.0, 0.5).y;
        let top_y = to_screen(plot, 0.0, 1.0).y;

        let jump = line
            .windows(2)
            .position(|w| w[0].x == jump_x && w[1].x == jump_x)
            .expect("no vertical step at the hold's end");
        assert_eq!(line[jump].y, held_y);
        assert_eq!(line[jump + 1].y, top_y);
        // Flat before the jump.
        assert!(line[..=jump].iter().all(|p| p.y == held_y));

        // Only the Curve segment after the jump gets a handle.
        let handles: Vec<(usize, Pos2)> = tension_handles(&points, plot).collect();
        assert_eq!(handles.len(), 1);
        assert_eq!(handles[0].0, 1);
        assert_near(handles[0].1, to_screen(plot, 0.75, 1.0));
    }

    #[test]
    fn polyline_is_dense_ordered_and_hits_every_point() {
        let plot = plot_rect(editor());
        let points = classic_pump();
        let line = curve_polyline(points, plot);
        assert!(line.len() >= 584, "only {} vertices", line.len());
        assert!(line.windows(2).all(|w| w[0].x <= w[1].x && w[0] != w[1]));
        for p in points {
            let at = to_screen(plot, p.x, p.y);
            assert!(line.contains(&at), "missing point {at:?}");
        }
    }

    #[test]
    fn water_covers_exactly_the_area_under_a_flat_curve() {
        let plot = plot_rect(editor());
        let line = curve_polyline(FACTORY_PRESETS[7].points, plot);
        let mesh = water_mesh(&line, plot.bottom());
        assert!(mesh.is_valid());
        let area: f32 = mesh
            .triangles()
            .map(|[a, b, c]| {
                let [a, b, c] = [a, b, c].map(|i| mesh.vertices[i as usize].pos);
                ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.0
            })
            .sum();
        assert!((area - plot.area()).abs() < 1.0, "area {area}");
    }

    #[test]
    fn hit_test_finds_points_within_five_pixels() {
        let plot = plot_rect(editor());
        let points = classic_pump();
        // P1 at (390.4, 18).
        assert_eq!(
            hit_test(points, plot, pos2(390.4, 18.0)),
            Some(Hit::Point(1))
        );
        assert_eq!(
            hit_test(points, plot, pos2(393.4, 21.0)),
            Some(Hit::Point(1))
        );
        assert_eq!(hit_test(points, plot, pos2(390.4, 23.5)), None);
        // The corners, even from just outside the plot.
        assert_eq!(
            hit_test(points, plot, pos2(37.0, 260.0)),
            Some(Hit::Point(0))
        );
        assert_eq!(
            hit_test(points, plot, pos2(626.0, 16.0)),
            Some(Hit::Point(2))
        );
        // Empty plot.
        assert_eq!(hit_test(points, plot, pos2(300.0, 200.0)), None);
    }

    #[test]
    fn hit_test_finds_tension_handles_within_four_pixels() {
        let plot = plot_rect(editor());
        let points = classic_pump();
        // The P0 -> P1 handle at (215.2, 192.16).
        assert_eq!(
            hit_test(points, plot, pos2(215.2, 192.16)),
            Some(Hit::Tension(0))
        );
        assert_eq!(
            hit_test(points, plot, pos2(218.2, 194.16)),
            Some(Hit::Tension(0))
        );
        assert_eq!(hit_test(points, plot, pos2(215.2, 196.7)), None);
        assert_eq!(
            hit_test(points, plot, pos2(507.2, 18.0)),
            Some(Hit::Tension(1))
        );
    }

    #[test]
    fn a_point_wins_over_a_tension_handle_and_the_nearest_point_wins() {
        let plot = plot_rect(editor());
        // A short segment: its handle sits 2.9 px from each point.
        let points = [
            Point::new(0.0, 0.0),
            Point::new(0.49, 0.5),
            Point::new(0.5, 0.5),
            Point::new(1.0, 1.0),
        ];
        let handle = tension_handles(&points, plot).find(|h| h.0 == 1).unwrap().1;
        assert!(matches!(
            hit_test(&points, plot, handle),
            Some(Hit::Point(_))
        ));
        let p1 = to_screen(plot, 0.49, 0.5);
        let p2 = to_screen(plot, 0.5, 0.5);
        assert_eq!(
            hit_test(&points, plot, p1 + vec2(1.0, 0.0)),
            Some(Hit::Point(1))
        );
        assert_eq!(
            hit_test(&points, plot, p2 - vec2(1.0, 0.0)),
            Some(Hit::Point(2))
        );
    }

    #[test]
    fn a_point_drag_follows_the_mouse_and_shift_slows_it_tenfold() {
        let plot = plot_rect(editor());
        // The plot is 584 x 240 px.
        let (x, y) = drag_point((0.5, 0.5), vec2(58.4, -24.0), plot, false);
        assert_close(x, 0.6);
        assert_close(y, 0.6);
        let (x, y) = drag_point((0.5, 0.5), vec2(58.4, -24.0), plot, true);
        assert_close(x, 0.51);
        assert_close(y, 0.51);
        // The target stays inside the plot.
        assert_eq!(
            drag_point((0.9, 0.1), vec2(500.0, 500.0), plot, false),
            (1.0, 0.0)
        );
    }

    #[test]
    fn a_tension_drag_bends_the_segment_toward_the_mouse() {
        // Rising segment: dragging up (negative dy) lifts the middle, which
        // is a fast start, so tension goes down.
        assert_close(drag_tension(0.0, -10.0, true, false), -0.2);
        assert_close(drag_tension(0.0, 10.0, true, false), 0.2);
        // Falling segment: the same drag lifts the middle with a slow start,
        // so tension goes up.
        assert_close(drag_tension(0.0, -10.0, false, false), 0.2);
        assert_close(drag_tension(0.0, 10.0, false, false), -0.2);
        // 100 px sweeps the whole range; past it, tension stays at the end.
        assert_close(drag_tension(1.0, -100.0, true, false), -1.0);
        assert_close(drag_tension(0.5, -300.0, true, false), -1.0);
        // Shift: a tenth of the speed.
        assert_close(drag_tension(0.0, -10.0, true, true), -0.02);
    }

    #[test]
    fn dragging_a_tension_handle_up_raises_the_middle_of_the_segment() {
        let middle = |a: Point, b: Point, tension: f32| {
            let a = Point { tension, ..a };
            eval_points(&[a, b], 0.5)
        };
        for (a, b) in [
            (Point::new(0.0, 0.0), Point::new(1.0, 1.0)),
            (Point::new(0.0, 1.0), Point::new(1.0, 0.2)),
        ] {
            let rising = segment_rises(&[a, b], 0);
            let up = drag_tension(0.0, -20.0, rising, false);
            assert!(middle(a, b, up) > middle(a, b, 0.0), "{a:?} -> {b:?}");
        }
    }

    #[test]
    fn a_flat_segment_counts_as_rising() {
        let flat = [Point::new(0.0, 0.5), Point::new(1.0, 0.5)];
        assert!(segment_rises(&flat, 0));
        let falling = [Point::new(0.0, 0.6), Point::new(1.0, 0.5)];
        assert!(!segment_rises(&falling, 0));
    }

    #[test]
    fn the_label_sits_below_right_and_stays_inside_the_plot() {
        let plot = plot_rect(editor());
        let size = vec2(110.0, 23.0);
        // Where the mockup puts P1's label.
        let rect = label_rect(pos2(390.4, 18.0), size, plot);
        assert_near(rect.min, pos2(402.4, 28.0));
        // Near the right edge: flips to the left of the point.
        let rect = label_rect(pos2(624.0, 18.0), size, plot);
        assert_near(rect.min, pos2(624.0 - 12.0 - 110.0, 28.0));
        // Near the bottom: flips above.
        let rect = label_rect(pos2(40.0, 258.0), size, plot);
        assert_near(rect.min, pos2(52.0, 258.0 - 10.0 - 23.0));
        // Anywhere, it stays inside the plot.
        for anchor in [
            pos2(40.0, 18.0),
            pos2(624.0, 258.0),
            pos2(300.0, 250.0),
            pos2(620.0, 140.0),
            pos2(0.0, 0.0),
            pos2(700.0, 300.0),
        ] {
            let rect = label_rect(anchor, size, plot);
            assert!(plot.contains_rect(rect), "{anchor:?} -> {rect:?}");
        }
    }

    #[test]
    fn values_show_two_decimals_and_never_minus_zero() {
        assert_eq!(two_decimals(0.6), "0.60");
        assert_eq!(two_decimals(1.0), "1.00");
        assert_eq!(two_decimals(-0.3), "-0.30");
        assert_eq!(two_decimals(-0.001), "0.00");
        assert_eq!(two_decimals(-0.0), "0.00");
    }

    #[test]
    fn only_inner_points_can_be_deleted_and_the_last_has_no_menu() {
        let points = classic_pump();
        assert!(!is_deletable(points, 0));
        assert!(is_deletable(points, 1));
        assert!(!is_deletable(points, 2));
        assert!(has_menu(points, 0));
        assert!(has_menu(points, 1));
        assert!(!has_menu(points, 2));
    }

    #[test]
    fn the_selection_follows_its_point_after_a_delete() {
        assert_eq!(selection_after_delete(Some(2), 2), None);
        assert_eq!(selection_after_delete(Some(3), 2), Some(2));
        assert_eq!(selection_after_delete(Some(1), 2), Some(1));
        assert_eq!(selection_after_delete(None, 2), None);
    }

    #[test]
    fn the_menu_is_170_px_wide_in_all() {
        assert_eq!(
            menu_item_width() + 2.0 * (MENU_PADDING + MENU_BORDER),
            170.0
        );
    }
}
