//! The curve editor area: grid, axis labels, the curve with its "water" fill,
//! the points and tension handles, and the playhead.
//!
//! Read-only for now. Editing the curve (dragging points, the right-click
//! menu, hover labels) comes in milestone M4.
//!
//! The drawing follows the mockup's "Host mode" state. Positions below are in
//! logical pixels from the editor's top-left corner, copied from its SVG.

use egui::epaint::RectShape;
use egui::{Align2, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

use super::theme;
use crate::curve::{Point, SegMode, eval_points};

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

/// A tension handle: mockup `r="3.25"` with a centred 1.5 px ring, so fill
/// radius 2.5 and the ring reaches 4 (8 px across).
const TENSION_RADIUS: f32 = 2.5;
const TENSION_RING: f32 = 1.5;

/// The playhead line: 1.5 px wide, from y 12 down to the plot's bottom.
const PLAYHEAD_WIDTH: f32 = 1.5;
const PLAYHEAD_TOP: f32 = 12.0;
/// The dot where the playhead crosses the curve (mockup: `r="3.5"`).
const PLAYHEAD_DOT_RADIUS: f32 = 3.5;

/// Draws the whole curve editor into `rect` (640 x 288 at 1:1).
///
/// `points` is a valid curve (see `Curve::normalize`). `playhead` is the
/// current position in the cycle, 0 to 1, or `None` to hide it.
pub fn draw(painter: &Painter, rect: Rect, points: &[Point], playhead: Option<f32>) {
    let plot = plot_rect(rect);

    draw_grid(painter, plot);
    draw_labels(painter, rect, plot);

    // The curve, sampled from the real math, with the water under it.
    let line = curve_polyline(points, plot);
    if line.len() >= 2 {
        painter.add(Shape::mesh(water_mesh(&line, plot.bottom())));
        painter.add(Shape::line(line, Stroke::new(CURVE_WIDTH, theme::CURVE)));
    }

    if let Some(phase) = playhead {
        let x = playhead_x(plot, phase);
        let bar = Rect::from_min_max(
            pos2(x - PLAYHEAD_WIDTH / 2.0, rect.top() + PLAYHEAD_TOP),
            pos2(x + PLAYHEAD_WIDTH / 2.0, plot.bottom()),
        );
        // Not snapped to pixels, or the 1.5 px line would become 1 or 2 px.
        painter.add(RectShape::filled(bar, 0.0, theme::ACCENT).with_round_to_pixels(false));
        let dot = to_screen(plot, phase, eval_points(points, phase));
        painter.circle_filled(dot, PLAYHEAD_DOT_RADIUS, theme::ACCENT);
    }

    for handle in tension_handles(points, plot) {
        painter.circle(
            handle,
            TENSION_RADIUS,
            theme::BG,
            Stroke::new(TENSION_RING, theme::CURVE),
        );
    }

    for point in points {
        painter.circle(
            to_screen(plot, point.x, point.y),
            POINT_RADIUS,
            theme::HANDLE,
            Stroke::new(POINT_RING, theme::BG),
        );
    }
}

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

/// Screen x of the playhead's centre line at cycle position `phase`.
fn playhead_x(plot: Rect, phase: f32) -> f32 {
    to_screen(plot, phase, 0.0).x
}

/// Left (or top) edge of a 1 px grid line at `pos`, snapped to a whole pixel
/// like the mockup's grid rects.
fn grid_edge(pos: f32) -> f32 {
    pos.round()
}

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

/// Screen positions of the tension handles: one at the middle of each Curve
/// segment, on the curve. Hold segments have none.
fn tension_handles(points: &[Point], plot: Rect) -> impl Iterator<Item = Pos2> + '_ {
    points
        .windows(2)
        .filter(|pair| pair[0].mode == SegMode::Curve)
        .map(move |pair| {
            let mid = (pair[0].x + pair[1].x) / 2.0;
            to_screen(plot, mid, eval_points(points, mid))
        })
}
