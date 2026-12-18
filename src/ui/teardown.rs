pub(crate) mod radios;
use super::{
    SizeClass,
    kit::*,
    ports,
    theme::{Theme, blend},
    widgets,
};
use crate::{
    app::{App, Part},
    metrics::{Battery, Tier, ports::PortKind},
};
use ratatui::{
    buffer::Buffer,
    layout::{Alignment, Rect},
    style::{Color, Style},
    symbols::border,
    text::Line,
    widgets::{Block, BorderType, Clear, Widget},
};
use unicode_width::UnicodeWidthStr;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provenance {
    Photo,
    Approximate,
    Conceptual,
}
#[derive(Clone, Copy, Debug)]
pub struct NRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl NRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
}
#[derive(Clone, Copy)]
pub struct Component {
    pub part: Part,
    pub label: &'static str,
    pub rect: NRect,
    pub provenance: Provenance,
}
pub const COMPONENTS: &[Component] = &[
    Component {
        part: Part::Network,
        label: "NETWORK",
        rect: NRect::new(0.35, 0.02, 0.30, 0.10),
        provenance: Provenance::Photo,
    },
    Component {
        part: Part::Fan0,
        label: "FAN 0",
        rect: NRect::new(0.065, 0.12, 0.225, 0.34),
        provenance: Provenance::Photo,
    },
    Component {
        part: Part::Fan1,
        label: "FAN 1",
        rect: NRect::new(0.710, 0.12, 0.225, 0.34),
        provenance: Provenance::Photo,
    },
    Component {
        part: Part::Soc,
        label: "M4 Pro",
        rect: NRect::new(0.42, 0.20, 0.16, 0.28),
        provenance: Provenance::Photo,
    },
    Component {
        part: Part::Memory,
        label: "RAM",
        rect: NRect::new(0.30, 0.22, 0.09, 0.21),
        provenance: Provenance::Conceptual,
    },
    Component {
        part: Part::Memory,
        label: "RAM",
        rect: NRect::new(0.61, 0.22, 0.09, 0.21),
        provenance: Provenance::Conceptual,
    },
    Component {
        part: Part::Power,
        label: "PMU",
        rect: NRect::new(0.27, 0.44, 0.14, 0.12),
        provenance: Provenance::Conceptual,
    },
    Component {
        part: Part::Disk,
        label: "SSD",
        rect: NRect::new(0.59, 0.44, 0.14, 0.12),
        provenance: Provenance::Approximate,
    },
    Component {
        part: Part::Battery,
        label: "BMS",
        rect: NRect::new(0.46, 0.63, 0.08, 0.30),
        provenance: Provenance::Photo,
    },
];
pub const CELLS: [NRect; 6] = [
    NRect::new(0.09, 0.60, 0.18, 0.15),
    NRect::new(0.09, 0.78, 0.18, 0.16),
    NRect::new(0.29, 0.60, 0.16, 0.34),
    NRect::new(0.55, 0.60, 0.16, 0.34),
    NRect::new(0.73, 0.60, 0.18, 0.15),
    NRect::new(0.73, 0.78, 0.18, 0.16),
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CellFlow {
    index: usize,
    charging: bool,
}
fn cell_flow(battery: Option<&Battery>) -> Option<CellFlow> {
    let battery = battery?;
    if !battery.percent.is_finite() {
        return None;
    }
    let charge = battery.percent.clamp(0., 100.) / 100. * CELLS.len() as f32;
    let discharging = battery.watts.value().is_some_and(|w| *w < -0.1)
        || (!battery.ac && battery.watts.value().is_none());
    // Follow the same equal-share boundary as the fill, not invented per-cell readings.
    if battery.charging && charge < CELLS.len() as f32 {
        Some(CellFlow {
            index: charge.floor() as usize,
            charging: true,
        })
    } else if !battery.charging && discharging && charge > 0. {
        Some(CellFlow {
            index: charge.ceil() as usize - 1,
            charging: false,
        })
    } else {
        None
    }
}
pub fn fit_chassis(stage: Rect, aspect: f32, cell_aspect: f32) -> Rect {
    let aspect = aspect.max(0.1) * cell_aspect.max(0.1);
    let h = (stage.width as f32 / aspect)
        .min(stage.height as f32)
        .floor() as u16;
    let mut w = (h as f32 * aspect).floor().min(stage.width as f32) as u16;
    if w > 0 && w.is_multiple_of(2) {
        w -= 1;
    }
    Rect::new(
        stage.x + (stage.width - w) / 2,
        stage.y + (stage.height - h) / 2,
        w,
        h,
    )
}
// Round one canonical half, then reflect integer cells. Paired rectangles cannot drift.
pub fn to_cells(n: NRect, c: Rect, mirror: bool) -> Rect {
    let center = n.x + n.w / 2.;
    let middle = (center - 0.5).abs() < 0.0001;
    let mut w = (n.w * c.width as f32).round() as u16;
    if middle && w.is_multiple_of(2) {
        w += 1;
    }
    w = w.min(c.width);
    let canonical_x = if center > 0.5 { 1. - n.x - n.w } else { n.x };
    let left = grid_x(canonical_x, c.width).min(c.width.saturating_sub(w));
    let x = if middle {
        (c.width - w) / 2
    } else if (center > 0.5) != mirror {
        c.width - left - w
    } else {
        left
    };
    let top = (n.y * c.height as f32).round().clamp(0., c.height as f32) as u16;
    let bottom = ((n.y + n.h) * c.height as f32)
        .round()
        .clamp(0., c.height as f32) as u16;
    Rect::new(c.x + x, c.y + top, w, bottom.saturating_sub(top))
}
fn grid_x(x: f32, width: u16) -> u16 {
    let span = width.saturating_sub(1);
    let left = x.min(1. - x).clamp(0., 0.5);
    // Profile coordinates are decimal fractions; remove float noise before half-cell rounding.
    let left = (left * 10_000.).round() / 10_000.;
    let col = (left * span as f32).round() as u16;
    if x > 0.5 { span - col } else { col }
}
struct Layout {
    components: [Rect; 9],
    cells: [Rect; 6],
    data_y: u16,
    power_y: u16,
    battery_top: u16,
}
impl Layout {
    fn new(c: Rect, mirror: bool) -> Self {
        let mut components: [Rect; 9] = std::array::from_fn(|i| {
            let spec = COMPONENTS[i];
            // Numbered fans keep their screen order and telemetry identity in either view.
            let mirror = mirror && !matches!(spec.part, Part::Fan0 | Part::Fan1);
            to_cells(spec.rect, c, mirror)
        });
        // Reserve a clear trunk and a short lead after even the longest port label.
        for i in [1, 2] {
            let r = &mut components[i];
            let left = r.x < c.x + c.width / 2;
            let inset = if left {
                (c.x + 7).saturating_sub(r.x)
            } else {
                r.right().saturating_sub(c.right() - 7)
            };
            if left {
                r.x += inset;
            }
            r.width = r.width.saturating_sub(inset);
        }
        components[0].y = c.y + 1;
        components[0].height = components[0].height.max(3);
        components[3].y = components[3].y.max(components[0].bottom() + 1);
        let chip = components[3];
        for i in [4, 5] {
            let right = components[i].x > chip.x;
            let gap = if right {
                components[i].x.saturating_sub(chip.right())
            } else {
                chip.x.saturating_sub(components[i].right())
            };
            // Widen inward while retaining a visible bus even in compact layouts.
            let extra = gap.saturating_sub(1).min(2);
            components[i].width += extra;
            if right {
                components[i].x -= extra;
            }
        }
        // Grow the SSD upward so the battery cells retain their existing room.
        let lower_lift = 5u16.saturating_sub(components[7].height.max(4));
        for i in [6, 7] {
            components[i].y = components[i].y.saturating_sub(lower_lift);
            // The SSD needs three interior rows: read, write, and capacity.
            components[i].height = components[i].height.max(if i == 7 { 5 } else { 4 });
            // Open one more terminal column beside the chip, reflected in back view.
            if components[i].x < c.x + c.width / 2 {
                components[i].x -= 1;
            } else {
                components[i].x += 1;
            }
        }
        let disk = &mut components[7];
        let extra = 12u16.saturating_sub(disk.width);
        if disk.x < c.x + c.width / 2 {
            disk.x -= extra;
        }
        disk.width += extra;
        // Leave a row of air between the fans/RAM and the lower board modules.
        let lower_top = components[6].y;
        for i in [1, 2, 4, 5] {
            components[i].height = components[i]
                .height
                .min(lower_top.saturating_sub(components[i].y + u16::from(i == 4 || i == 5)));
        }
        let data_y = components[3]
            .bottom()
            .max(components[6].bottom())
            .max(components[7].bottom());
        // Keep data, system power, and the two BMS output banks on separate rows.
        let power_y = data_y + 1;
        let battery_top = power_y + 2;
        let battery_h = c.bottom().saturating_sub(battery_top + 1);
        // Reclaim the top inset on short boards to keep the flow arrows visible.
        let inset = u16::from(battery_h > 7);
        components[8].y = battery_top + inset;
        components[8].height = battery_h.saturating_sub(inset);
        if components[8].width < 7 {
            components[8].x = c.x + c.width / 2 - 3;
            components[8].width = 7;
        }
        let mut cells = std::array::from_fn(|i| {
            // Cell numbers and configured telemetry slots follow screen order as well.
            let mut r = to_cells(CELLS[i], c, false);
            let upper_h = battery_h.saturating_sub(1) / 2;
            r.y = if i == 1 || i == 5 {
                battery_top + upper_h + 1
            } else {
                battery_top
            };
            r.height = if i == 2 || i == 3 {
                battery_h
            } else if i == 1 || i == 5 {
                battery_h.saturating_sub(upper_h + 1)
            } else {
                upper_h
            };
            r
        });
        // Integer rounding must still leave one visible wiring column between cells.
        cells[2].width = cells[2]
            .width
            .min(components[8].x.saturating_sub(cells[2].x + 1));
        let right = cells[3].right();
        cells[3].x = cells[3].x.max(components[8].right() + 1);
        cells[3].width = right.saturating_sub(cells[3].x);
        for i in [0, 1] {
            cells[i].width = cells[i]
                .width
                .min(cells[2].x.saturating_sub(cells[i].x + 1));
        }
        for i in [4, 5] {
            let right = cells[i].right();
            cells[i].x = cells[i].x.max(cells[3].right() + 1);
            cells[i].width = right.saturating_sub(cells[i].x);
        }
        Self {
            components,
            cells,
            data_y,
            power_y,
            battery_top,
        }
    }
    fn part(&self, p: Part) -> Rect {
        self.components[COMPONENTS.iter().position(|s| s.part == p).unwrap()]
    }
    fn cell_path(&self, i: usize, c: Rect) -> Vec<(u16, u16)> {
        let r = self.cells[i];
        let bms = self.part(Part::Battery);
        let bus_y = self.battery_top - 1;
        let left = i < 3;
        let edge = if left { bms.x } else { bms.right() - 1 };
        let y = bms.y + bms.height / 2;
        if i == 2 || i == 3 {
            // The tall central cells take the shortest route through their inward sides.
            return vec![(if left { r.right() - 1 } else { r.x }, y), (edge, y)];
        }
        let mut path = if i == 1 || i == 5 {
            // Reach the lower pair through the narrow gap beside the tall cells.
            let lane = if left {
                self.cells[2].x - 1
            } else {
                self.cells[3].right()
            };
            let edge = if left { r.right() - 1 } else { r.x };
            let y = r.y + r.height / 2;
            vec![(edge, y), (lane, y), (lane, bus_y)]
        } else {
            let x = center_x(r, c);
            vec![(x, r.y), (x, bus_y)]
        };
        let lane = if left { bms.x - 1 } else { bms.right() };
        path.extend([(lane, bus_y), (lane, y), (edge, y)]);
        path
    }
}
fn alignment(r: Rect, chassis: Rect) -> Alignment {
    let center = chassis.x + chassis.width / 2;
    if r.x <= center && r.right() > center {
        Alignment::Center
    } else if r.x > center {
        Alignment::Right
    } else {
        Alignment::Left
    }
}
fn center_x(r: Rect, chassis: Rect) -> u16 {
    // Even-width side modules attach on the inward center cell of each mirrored pair.
    r.x + if alignment(r, chassis) == Alignment::Right {
        r.width.saturating_sub(1) / 2
    } else {
        r.width / 2
    }
}
fn side_text(b: &mut Buffer, r: Rect, chassis: Rect, y: u16, value: impl AsRef<str>, color: Color) {
    let value = truncate(value.as_ref(), r.width as usize);
    let spare = r.width.saturating_sub(value.width() as u16);
    let x = match alignment(r, chassis) {
        Alignment::Center => spare / 2,
        Alignment::Right => spare,
        _ => 0,
    };
    text(b, r, x, y, value, color);
}
const DASHED: border::Set = border::Set {
    top_left: "┌",
    top_right: "┐",
    bottom_left: "└",
    bottom_right: "┘",
    vertical_left: "┆",
    vertical_right: "┆",
    horizontal_top: "┄",
    horizontal_bottom: "┄",
};
const DOTTED: border::Set = border::Set {
    top_left: "┌",
    top_right: "┐",
    bottom_left: "└",
    bottom_right: "┘",
    vertical_left: "┊",
    vertical_right: "┊",
    horizontal_top: "┈",
    horizontal_bottom: "┈",
};
fn outline(
    b: &mut Buffer,
    r: Rect,
    label: &str,
    p: Provenance,
    color: ratatui::style::Color,
    t: &Theme,
    align: Alignment,
) -> Rect {
    if r.width < 3 || r.height < 2 {
        line(b, r, 0, label, color);
        return r;
    }
    let set = match p {
        Provenance::Photo => border::ROUNDED,
        Provenance::Approximate => DASHED,
        Provenance::Conceptual => DOTTED,
    };
    let block = Block::bordered()
        .border_set(set)
        .border_style(Style::new().fg(color))
        .style(Style::new().bg(t.panel))
        .title_top(
            Line::from(if r.width as usize >= label.width() + 4 {
                format!(" {label} ")
            } else {
                truncate(label, r.width.saturating_sub(2) as usize)
            })
            .alignment(align),
        );
    let inside = block.inner(r);
    Clear.render(r, b);
    block.render(r, b);
    inside
}
pub fn draw(b: &mut Buffer, r: Rect, a: &mut App, size: SizeClass) {
    let t = a.theme.clone();
    let sample = a.sample();
    let verified = sample.machine.model == "Mac16,8";
    const SIDEBAR_WIDTH: u16 = 36;
    let sidebar = a.selection.filter(|_| size == SizeClass::Wide);
    let mut content = r;
    if sidebar.is_some() {
        content.width = content.width.saturating_sub(SIDEBAR_WIDTH + 1);
    }
    let title = if verified {
        "MACBOOK PRO 14 / M4 PRO"
    } else {
        "GENERIC SCHEMATIC / NOT A PHYSICAL LAYOUT"
    };
    let inside = frame(
        b,
        content,
        title,
        if a.cells {
            "TELEMETRY [m]"
        } else {
            "PHYSICAL [m]"
        },
        false,
        &t,
    );
    let disclaimer = if !verified {
        Some("GENERIC SCHEMATIC · NOT THE PHYSICAL LAYOUT OF THIS MACHINE")
    } else {
        None
    };
    let available = Rect::new(
        inside.x,
        inside.y,
        inside.width,
        inside
            .height
            .saturating_sub(u16::from(disclaimer.is_some())),
    );
    dotted_background(b, available, &t, a.cfg.ui.glyphs == "ascii");
    // Keep room for the stereo envelopes even when the inspector is open.
    let board = if sidebar.is_some() {
        inner(available, 7, 0)
    } else {
        available
    };
    let chassis = fit_chassis(board, 312.6 / 221.2, a.cell_aspect);
    if chassis.width < 64 || chassis.height < 22 {
        navigator(b, available, a);
    } else if !verified {
        generic(b, available, a);
    } else {
        physical(b, chassis, available, a);
    }
    if let Some(disclaimer) = disclaimer {
        line(
            b,
            inside,
            inside.height.saturating_sub(1),
            disclaimer,
            t.muted,
        );
    }
    if let Some(part) = sidebar {
        let rail = Rect::new(content.right() + 1, r.y, SIDEBAR_WIDTH, r.height);
        selected(b, rail, a, part);
    }
}
fn dotted_background(b: &mut Buffer, r: Rect, t: &Theme, ascii: bool) {
    let color = blend(t.wire, t.panel, 0.60);
    for y in (1..r.height).step_by(2) {
        for x in (1..r.width).step_by(4) {
            text(b, r, x, y, if ascii { "." } else { "·" }, color);
        }
    }
}
fn clear_panel(b: &mut Buffer, r: Rect, color: Color) {
    Clear.render(r, b);
    b.set_style(r, Style::new().bg(color));
}
fn chassis_outline(b: &mut Buffer, c: Rect, color: Color, cell_aspect: f32, ascii: bool) {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(color))
        .render(c, b);
    if ascii {
        return;
    }
    // A modest physical radius, adjusted for the terminal's taller character cells.
    let rx = (c.width as f32 * 0.03).round().clamp(2., 5.) as u16;
    let ry = (rx as f32 / cell_aspect.max(0.1)).round().max(1.) as u16;
    let w = (rx + 1).min(c.width / 2);
    let h = (ry + 1).min(c.height / 2);
    let right = (w * 2 - 1) as f32;
    let bottom = (h * 4 - 1) as f32;
    let mut corners: [BrailleGrid; 4] = std::array::from_fn(|_| BrailleGrid::new(w, h));
    for i in 0..=64 {
        let angle = i as f32 / 64. * std::f32::consts::FRAC_PI_2;
        let x = (right - (right - 1.) * angle.cos()).round() as i32;
        let y = (bottom - (bottom - 2.) * angle.sin()).round() as i32;
        corners[0].set(x, y, color);
        corners[1].set(right as i32 - x, y, color);
        corners[2].set(x, bottom as i32 - y, color);
        corners[3].set(right as i32 - x, bottom as i32 - y, color);
    }
    for (grid, (x, y)) in corners.iter().zip([
        (c.x, c.y),
        (c.right() - w, c.y),
        (c.x, c.bottom() - h),
        (c.right() - w, c.bottom() - h),
    ]) {
        let corner = Rect::new(x, y, w, h);
        for y in corner.y..corner.bottom() {
            for x in corner.x..corner.right() {
                b[(x, y)].set_symbol(" ");
            }
        }
        grid.flush(corner, b, false);
    }
}
fn physical(b: &mut Buffer, c: Rect, available: Rect, a: &mut App) {
    let t = a.theme.clone();
    let s = a.sample();
    let mirror = a.cfg.teardown.orientation != "back";
    let ascii = a.cfg.ui.glyphs == "ascii";
    let layout = Layout::new(c, mirror);
    clear_panel(b, c, t.panel);
    chassis_outline(b, c, t.wire, a.cell_aspect, ascii);
    let heat = s
        .cpu_temp
        .value()
        .copied()
        .unwrap_or(30.)
        .max(s.gpu_temp.value().copied().unwrap_or(30.));
    let heat =
        if a.anim.heat.pos > 0. && a.motion == crate::motion::Motion::Full && a.cursor.is_none() {
            a.anim.heat.pos
        } else {
            heat
        };
    let heat_color = t.heat(heat);
    let cooling = matches!(a.selection, Some(Part::Thermal | Part::Fan0 | Part::Soc));
    let fin_color = blend(heat_color, t.panel, if cooling { 0.05 } else { 0.30 });
    let chip = layout.part(Part::Soc);
    let center = c.x + c.width / 2;
    let bridge_y = chip.y.saturating_sub(1);
    for fan in [layout.part(Part::Fan0), layout.part(Part::Fan1)] {
        let fx = center_x(fan, c);
        let fin_top = c.y + 1;
        let fin_h = fan.y.saturating_sub(fin_top).max(1);
        let exhaust = super::fan::exhaust(fan, alignment(fan, c) == Alignment::Right);
        let fin = Rect::new(exhaust.x, fin_top, exhaust.width, fin_h);
        for y in 0..fin.height {
            line(
                b,
                fin,
                y,
                "║".repeat(fin.width as usize),
                blend(fin_color, t.panel, y as f32 / fin.height as f32 * 0.20),
            );
        }
        // Fins terminate directly at the fan frame, with a solid neck into the heat pipe.
        for x in fx.saturating_sub(1)..=fx + 1 {
            for y in fin_top..=bridge_y {
                text(b, c, x - c.x, y - c.y, "┃", fin_color);
            }
        }
        for x in fx.min(center)..=fx.max(center) {
            for y in bridge_y.saturating_sub(1)..=bridge_y {
                let distance = x.abs_diff(center) as f32 / fx.abs_diff(center).max(1) as f32;
                let pipe = blend(heat_color, fin_color, distance);
                let pipe = if y == bridge_y {
                    blend(pipe, t.panel, 0.26)
                } else {
                    blend(pipe, t.bright, if cooling { 0.32 } else { 0.09 })
                };
                text(b, c, x - c.x, y - c.y, "═", pipe);
            }
        }
    }
    let fan0 = layout.part(Part::Fan0);
    let fan1 = layout.part(Part::Fan1);
    let pipe_left = fan0.x.min(fan1.x);
    let pipe = Rect::new(
        pipe_left,
        bridge_y.saturating_sub(1),
        fan0.right().max(fan1.right()) - pipe_left,
        2,
    );
    a.parts.push((Part::Thermal, pipe));
    a.hitmap.add(pipe, 1, Hit::Part(Part::Thermal));
    wiring(b, c, a, mirror, &layout);
    for (spec, r) in COMPONENTS.iter().zip(layout.components) {
        let p = spec.part;
        let selected = a.selection.map(Part::selection_group) == Some(p.selection_group());
        let activity = crate::app::metric(p, &s);
        let color =
            if p == Part::Disk || selected || a.cfg.teardown.highlight_active && activity > 0.02 {
                widgets::tint(p, &t)
            } else {
                t.wire
            };
        let label = if a.cfg.teardown.labels {
            spec.label
        } else {
            ""
        };
        let inside = if matches!(p, Part::Fan0 | Part::Fan1) {
            super::fan::housing(
                b,
                r,
                label,
                color,
                &t,
                alignment(r, c) == Alignment::Right,
                ascii,
            )
        } else {
            outline(b, r, label, spec.provenance, color, &t, alignment(r, c))
        };
        a.parts.push((p, r));
        a.hitmap.add(r, 3, Hit::Part(p));
        match p {
            Part::Fan0 | Part::Fan1 => {
                if let Some(fan) = s
                    .fans
                    .value()
                    .and_then(|f| f.get(if p == Part::Fan0 { 0 } else { 1 }))
                {
                    let phase = if a.motion != crate::motion::Motion::Off {
                        a.anim.phases.get(&fan.name).copied().unwrap_or(0.)
                    } else {
                        0.
                    };
                    super::fan::impeller(
                        b,
                        inside,
                        phase,
                        fan,
                        &t,
                        alignment(r, c) == Alignment::Right,
                        ascii,
                    );
                } else {
                    side_text(b, inside, c, 0, s.fans.label(), t.muted);
                }
            }
            Part::Soc => {
                side_text(b, inside, c, 0, format!("C {:.0}%", s.cpu * 100.), t.cpu);
                side_text(
                    b,
                    inside,
                    c,
                    1,
                    s.gpu
                        .value()
                        .map_or("G N/A".into(), |g| format!("G {:.0}%", g * 100.)),
                    t.gpu,
                );
                side_text(b, inside, c, 2, temp(&s.cpu_temp, &a.cfg.units), heat_color);
                side_text(
                    b,
                    inside,
                    c,
                    3,
                    avail(&s.power_mode, |mode| {
                        if inside.width >= 10 {
                            mode.label().into()
                        } else {
                            mode.compact_label().into()
                        }
                    }),
                    t.muted,
                );
                core_map(b, row(inside, 4, inside.height), &s.tiers, &t, ascii);
            }
            Part::Memory => {
                memory_banks(
                    b,
                    inside,
                    s.memory_ratio(),
                    alignment(r, c) == Alignment::Right,
                    a,
                );
                let used = s.memory_used as f64 / 1024f64.powi(3);
                let value = if inside.width >= 5 {
                    format!("{used:.1}")
                } else {
                    format!("{used:.0}")
                };
                let full = format!("{value}GiB");
                side_text(
                    b,
                    inside,
                    c,
                    inside.height.saturating_sub(1),
                    if full.width() <= inside.width as usize {
                        full
                    } else {
                        format!("{value}G")
                    },
                    match s.pressure.value().map(String::as_str) {
                        Some("WARN") => Color::Rgb(255, 215, 95),
                        Some("CRITICAL") => Color::Rgb(255, 95, 95),
                        _ => t.text,
                    },
                );
            }
            Part::Power => {
                side_text(
                    b,
                    inside,
                    c,
                    0,
                    s.total_power()
                        .value()
                        .map_or("N/A".into(), |w| format!("Σ {w:.1}W")),
                    t.accent,
                );
                side_text(
                    b,
                    inside,
                    c,
                    1,
                    s.system_power
                        .value()
                        .map_or("SYS N/A".into(), |w| format!("SYS {w:.0}W")),
                    t.muted,
                );
            }
            Part::Disk => {
                if let Some(flow) = s.disk.value() {
                    for (y, prefix, value) in [(0, "R", flow.read), (1, "W", flow.write)] {
                        let full = format!("{prefix} {}", rate(value, &a.cfg.units, false));
                        let value = if full.width() <= inside.width as usize {
                            full
                        } else {
                            format!("{prefix}{}", compact_rate(value, a, false))
                        };
                        side_text(b, inside, c, y, value, t.disk);
                    }
                } else {
                    side_text(b, inside, c, 0, s.disk.label(), t.muted);
                }
                let capacity = avail(&s.disk_capacity, |(used, total)| {
                    let used = *used as f64 / 1024f64.powi(3);
                    let total = *total as f64 / 1024f64.powi(3);
                    let value = format!("{used:.1}/{total:.1} GiB");
                    if value.width() <= inside.width as usize {
                        value
                    } else {
                        format!("{used:.0}/{total:.0}GiB")
                    }
                });
                side_text(b, inside, c, 2, capacity, t.disk);
                if let Some(&(used, total)) =
                    s.disk_capacity.value().filter(|(_, total)| *total > 0)
                {
                    // On short boards the bottom border doubles as the gauge.
                    let filled = (used as f64 / total as f64 * inside.width as f64).round() as u16;
                    let (full, empty) = if ascii { ('#', '-') } else { ('━', '─') };
                    for x in 0..inside.width {
                        let (glyph, color) = if x < filled {
                            (full, t.disk)
                        } else {
                            (empty, t.wire)
                        };
                        b[(inside.x + x, inside.y + 3)]
                            .set_char(glyph)
                            .set_fg(color);
                    }
                }
            }
            Part::Battery => {
                let pack = s.battery.value();
                let start = pack_readings(b, inside, c, pack, &t);
                let flow = cell_flow(pack);
                let count = inside.height.saturating_sub(start);
                // One missing arrow advances every ~0.8 s, including a beat off either end.
                let step = a.anim.phases.get("bms").copied().unwrap_or(0.) as u16 % (count + 1);
                let gap = if flow.is_some_and(|f| f.charging) {
                    step
                } else {
                    count.saturating_sub(step + 1)
                };
                for y in 0..count {
                    let arrow = match flow {
                        Some(_)
                            if a.motion == crate::motion::Motion::Full
                                && step < count
                                && y == gap =>
                        {
                            " "
                        }
                        Some(f) if f.charging => "↓",
                        Some(_) => "↑",
                        None => "│",
                    };
                    side_text(b, inside, c, y + start, arrow, t.battery);
                }
            }
            Part::Network => {
                if let Some(flow) = s.network.value() {
                    if inside.height >= 2 {
                        side_text(
                            b,
                            inside,
                            c,
                            0,
                            format!("↓ {}", rate(flow.read, &a.cfg.units, true)),
                            t.net,
                        );
                        side_text(
                            b,
                            inside,
                            c,
                            1,
                            format!("↑ {}", rate(flow.write, &a.cfg.units, true)),
                            t.net,
                        );
                    } else {
                        side_text(
                            b,
                            inside,
                            c,
                            0,
                            format!(
                                "↓{} ↑{}",
                                compact_rate(flow.read, a, true),
                                compact_rate(flow.write, a, true)
                            ),
                            t.net,
                        );
                    }
                } else {
                    side_text(b, inside, c, 0, s.network.label(), t.muted);
                }
            }
            _ => {}
        }
        if a.follow.is_some() && !matches!(p, Part::Soc | Part::Memory | Part::Disk) {
            for y in r.y..r.bottom() {
                for x in r.x..r.right() {
                    let cell = &mut b[(x, y)];
                    cell.set_fg(super::theme::blend(cell.fg, t.void, 0.45));
                }
            }
        }
        if selected {
            reticle(b, r, t.bright);
        }
    }
    radios::draw(b, c, &layout, a);
    for (i, r) in layout.cells.into_iter().enumerate() {
        let selected = a.selection == Some(Part::Cell(i as u8));
        if a.cells {
            let p = a.resolve(Part::Cell(i as u8));
            let inside = outline(
                b,
                r,
                &format!("{} / {}", i + 1, short_name(p)),
                Provenance::Photo,
                if selected {
                    t.accent
                } else {
                    widgets::tint(p, &t)
                },
                &t,
                alignment(r, c),
            );
            side_text(b, inside, c, 0, reading(p, a), t.text);
            let hist = a.history_values(p);
            let max = hist.iter().copied().fold(1., f32::max);
            if inside.height >= 3 {
                spark(
                    b,
                    Rect::new(inside.x, inside.y + 1, inside.width, inside.height - 2),
                    &hist,
                    max,
                    widgets::tint(p, &t),
                    &t,
                    ascii,
                );
            }
            if inside.height >= 2 {
                side_text(
                    b,
                    inside,
                    c,
                    inside.height - 1,
                    match p {
                        Part::Cpu => format!("{} cores", s.core_count()),
                        Part::Memory => s.pressure.value().cloned().unwrap_or_else(|| "N/A".into()),
                        Part::Power => format!("SYS {}", watts(&s.system_power)),
                        _ => "60s".into(),
                    },
                    t.muted,
                );
            }
            a.parts.push((Part::Cell(i as u8), r));
            a.hitmap.add(r, 3, Hit::Part(Part::Cell(i as u8)));
        } else {
            let charge = s
                .battery
                .value()
                .map(|b| b.percent)
                .filter(|p| p.is_finite())
                .map(|percent| {
                    (percent.clamp(0., 100.) / 100. * CELLS.len() as f32 - i as f32).clamp(0., 1.)
                });
            let inside = outline(
                b,
                r,
                if a.cfg.teardown.labels {
                    ["CELL 1", "CELL 2", "CELL 3", "CELL 4", "CELL 5", "CELL 6"][i]
                } else {
                    ""
                },
                Provenance::Photo,
                if charge.is_some_and(|v| v > 0.) {
                    t.battery
                } else {
                    t.wire
                },
                &t,
                alignment(r, c),
            );
            if let Some(charge) = charge {
                battery_fill(b, inside, charge, i, a);
                if cell_flow(s.battery.value()).is_some_and(|flow| flow.charging && flow.index == i)
                {
                    charging_cell(b, inside, charge, a);
                }
            } else {
                let label = if s.battery.value().is_some() {
                    "N/A"
                } else {
                    s.battery.label()
                };
                line(b, inside, inside.height / 2, label, t.muted);
            }
            a.hitmap.add(r, 2, Hit::Part(Part::Battery));
        }
        if selected {
            reticle(b, r, t.bright);
        }
    }
    let audio = super::audio::frame(a);
    for (n, label) in [
        (NRect::new(0.02, 0.62, 0.035, 0.30), "R"),
        (NRect::new(0.945, 0.62, 0.035, 0.30), "L"),
    ] {
        let mut r = to_cells(n, c, mirror);
        let left = alignment(r, c) == Alignment::Left;
        // Keep the largest vibration frame inside the space beside the batteries.
        if left {
            let edge = layout.cells.iter().map(|cell| cell.x).min().unwrap();
            r.x = r.x.min(edge.saturating_sub(5)).max(c.x + 1);
            r.width = (edge - r.x).min(7);
            r.width -= u16::from(r.width.is_multiple_of(2));
        } else {
            let edge = layout.cells.iter().map(|cell| cell.right()).max().unwrap();
            let right = r.right().max(edge + 5).min(c.right() - 1);
            r.width = (right - edge).min(7);
            r.width -= u16::from(r.width.is_multiple_of(2));
            r.x = right - r.width;
        }
        let space = c.bottom().saturating_sub(layout.battery_top + 2);
        r.height = ((space / 3).max(5) + 2).min(space.saturating_sub(1));
        r.height -= u16::from(r.height.is_multiple_of(2));
        let graph_height = space;
        let graph_y = layout.battery_top + 1;
        r.y = graph_y + (graph_height - r.height) / 2;
        let p = if n.x > 0.5 {
            Part::SpeakerLeft
        } else {
            Part::SpeakerRight
        };
        a.parts.push((p, r));
        a.hitmap.add(r, 4, Hit::Part(p));
        super::audio::grille(b, r, p, a, &audio);
        let graph = if left {
            Rect::new(
                available.x,
                graph_y,
                c.x.saturating_sub(available.x + 1),
                graph_height,
            )
        } else {
            Rect::new(
                c.right() + 1,
                graph_y,
                available.right().saturating_sub(c.right() + 1),
                graph_height,
            )
        };
        super::audio::bars(b, graph, p, a, left, &audio);
        text(
            b,
            available,
            r.x - available.x + r.width / 2,
            r.bottom() - available.y,
            label,
            t.muted,
        );
        if a.selection == Some(p) {
            reticle(b, r, t.bright);
        }
    }
    edge_ports(b, c, a, mirror);
    device_labels(b, c, available, a, mirror);
}
fn core_map(b: &mut Buffer, r: Rect, tiers: &[Tier], t: &Theme, ascii: bool) {
    let rows = tiers.len() as u16;
    let longest = tiers.iter().map(|tier| tier.cores.len()).max().unwrap_or(0) as u16;
    if longest == 0 || r.height < rows || r.width < longest {
        return;
    }
    // Keep one column per core, separating them when the chip is wide enough.
    let stride = if r.width >= longest * 2 - 1 { 2 } else { 1 };
    let height = if r.height > rows * 2 && !ascii { 2 } else { 1 };
    let gap = u16::from(r.height >= rows * (height + 1));
    let top = (r.height - (rows * height + (rows - 1) * gap)).div_ceil(2);
    for (i, tier) in tiers.iter().enumerate() {
        let base = top + i as u16 * (height + gap) + height - 1;
        let color = if tier.label == "E" {
            blend(t.cpu, t.text, 0.45)
        } else {
            t.cpu
        };
        let count = tier.cores.len() as u16;
        let span = count.saturating_sub(1) * stride + 1;
        let spare = r.width - span;
        // Put an odd spare cell between the two halves to keep both margins equal.
        let middle_gap = if count.is_multiple_of(2) {
            spare % 2
        } else {
            0
        };
        for (j, core) in tier.cores.iter().enumerate() {
            let j = j as u16;
            let x = spare / 2 + j * stride + if j >= count / 2 { middle_gap } else { 0 };
            let active = core.active.clamp(0., 1.);
            let units = (active * f32::from(height * 8)).round() as u16;
            for dy in 0..height {
                let level = units.saturating_sub(8 * dy).min(8) as usize;
                let glyph = if ascii {
                    b".:-=+*#%@"[level] as char
                } else {
                    ['·', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][level]
                };
                let fg = if level == 0 { t.muted } else { color };
                b[(r.x + x, r.y + base - dy)]
                    .set_char(if dy > 0 && level == 0 { ' ' } else { glyph })
                    .set_bg(t.substrate)
                    .set_fg(fg);
            }
        }
    }
}

fn pack_readings(b: &mut Buffer, r: Rect, c: Rect, pack: Option<&Battery>, t: &Theme) -> u16 {
    let Some(pack) = pack else {
        side_text(b, r, c, 0, "N/A", t.muted);
        return r.height;
    };
    side_text(b, r, c, 0, format!("{:.0}%", pack.percent), t.battery);
    let mut y = 1;
    if let Some(&watts) = pack.watts.value().filter(|w| w.is_finite()) {
        let mut power = if watts.abs() < 0.05 {
            "0.0W".into()
        } else {
            format!("{watts:+.1}W")
        };
        if power.len() > r.width as usize {
            power = format!("{watts:+.0}W");
        }
        side_text(b, r, c, y, power, t.battery);
        y += 1;
    }
    if let Some(&minutes) = pack.minutes.value().filter(|&&m| m > 0 && m < 65535) {
        let hours = format!("~{}h{:02}m", minutes / 60, minutes % 60);
        let time = if minutes >= 60 && hours.len() <= r.width as usize {
            hours
        } else if minutes < 1000 {
            format!("~{minutes}m")
        } else {
            format!("~{}h", (minutes + 30) / 60)
        };
        side_text(b, r, c, y, time, t.muted);
        y += 1;
    }
    y.max(2)
}

fn ambient_phase(a: &App) -> f32 {
    if a.motion == crate::motion::Motion::Full {
        a.anim.phases.get("ambient").copied().unwrap_or(0.)
    } else {
        0.
    }
}
fn memory_banks(b: &mut Buffer, r: Rect, used: f32, mirror: bool, a: &App) {
    let cols = (r.width + 1) / 3;
    let rows = r.height.saturating_sub(1);
    let count = cols * rows;
    if count == 0 {
        return;
    }
    let occupied = (used.clamp(0., 1.) * count as f32).round() as u16;
    let scan = (ambient_phase(a) * count as f32) as u16;
    let ascii = a.cfg.ui.glyphs == "ascii";
    for y in 0..rows {
        for col in 0..cols {
            let index = y * cols + col;
            let allocated = index < occupied;
            let x = if mirror {
                r.width - 2 - col * 3
            } else {
                col * 3
            };
            // Capacity is measured; this slow row refresh is decorative, not memory I/O.
            let color = blend(
                a.theme.memory,
                a.theme.panel,
                if index == scan {
                    if allocated { 0.05 } else { 0.58 }
                } else if allocated {
                    0.38
                } else {
                    0.85
                },
            );
            let glyph = match (ascii, allocated) {
                (true, true) => "##",
                (true, false) => "..",
                (false, true) => "▦▦",
                (false, false) => "▫▫",
            };
            text(b, r, x, y, glyph, color);
            if allocated {
                b.set_style(
                    Rect::new(r.x + x, r.y + y, 2, 1),
                    Style::new().bg(blend(a.theme.memory, a.theme.panel, 0.9)),
                );
            }
        }
    }
}
fn battery_fill(b: &mut Buffer, r: Rect, charge: f32, index: usize, a: &App) {
    let t = &a.theme;
    let ascii = a.cfg.ui.glyphs == "ascii";
    let phase = ambient_phase(a);
    // A narrow level spine preserves exact eighth-row capacity beside electrode ribs.
    let fill = charge * r.height as f32 * 8.;
    for y in 0..r.height {
        let eighths = (fill - (r.height - 1 - y) as f32 * 8.)
            .round()
            .clamp(0., 8.) as u32;
        for x in 0..r.width {
            if eighths == 0 {
                if x > 0 && x % 4 == 2 {
                    text(b, r, x, y, ".", blend(t.battery, t.panel, 0.88));
                }
                continue;
            }
            let color = blend(
                t.battery,
                t.panel,
                if a.selection == Some(Part::Battery) {
                    0.28
                } else {
                    0.50
                },
            );
            if eighths < 8 || x == 0 {
                let glyph = if ascii {
                    '#'
                } else {
                    char::from_u32(0x2580 + eighths).unwrap()
                };
                text(b, r, x, y, glyph.to_string(), color);
                if eighths == 8 {
                    b[(r.x + x, r.y + y)].set_bg(color);
                }
                continue;
            }
            let lane = (x - 1) % 4;
            let glint = (phase - y as f32 * 0.055 - (x / 4) as f32 * 0.09 - index as f32 * 0.13)
                .rem_euclid(1.);
            let glow = (1. - (glint - 0.5).abs() * 7.).max(0.);
            let glyph = if ascii {
                ["-", "=", "-", " "][lane as usize]
            } else {
                ["╶", "─", "╴", " "][lane as usize]
            };
            text(
                b,
                r,
                x,
                y,
                glyph,
                blend(t.battery, t.panel, 0.67 - glow * 0.42),
            );
            b[(r.x + x, r.y + y)].set_bg(blend(t.battery, t.panel, 0.92));
        }
    }
}
fn charging_cell(b: &mut Buffer, r: Rect, charge: f32, a: &App) {
    if r.width < 3 || r.height == 0 || (ambient_phase(a) * 4.).fract() >= 0.5 {
        return;
    }
    let ascii = a.cfg.ui.glyphs == "ascii";
    // Match the fill's eighth-row rounding, including the start of an empty cell.
    let filled = (charge.clamp(0., 1.) * r.height as f32 * 8.).round() as u16;
    let y = r
        .height
        .saturating_sub(filled.div_ceil(8))
        .min(r.height - 1);
    // Flash at the current capacity edge; preserve the capacity spine.
    for x in 1..r.width {
        text(b, r, x, y, if ascii { "=" } else { "━" }, a.theme.battery);
    }
}
fn compact_rate(value: f64, a: &App, network: bool) -> String {
    let bits = network && a.cfg.units.net == "bits";
    let base = if bits || a.cfg.units.bytes == "si" {
        1000.
    } else {
        1024.
    };
    let mut n = value.max(0.) * if bits { 8. } else { 1. };
    let mut unit = 0;
    while n >= base - 0.5 && unit < 4 {
        n /= base;
        unit += 1;
    }
    let prefix = ["", "K", "M", "G", "T"][unit];
    format!(
        "{n:.0}{prefix}{}/s",
        if bits {
            "b"
        } else if unit == 0 {
            "B"
        } else {
            ""
        }
    )
}
fn generic(b: &mut Buffer, r: Rect, a: &mut App) {
    let t = a.theme.clone();
    let s = a.sample();
    let parts: Vec<_> = [
        Part::Soc,
        Part::Memory,
        Part::Power,
        Part::Disk,
        Part::Network,
        Part::Thermal,
    ]
    .into_iter()
    .chain(if s.battery.value().is_some() {
        Some(Part::Battery)
    } else {
        None
    })
    .collect();
    let cols = 3;
    let rows = (parts.len() as u16).div_ceil(cols);
    let w = r.width / cols;
    let h = r.height / rows;
    for (i, p) in parts.into_iter().enumerate() {
        widgets::panel(
            b,
            Rect::new(
                r.x + i as u16 % cols * w,
                r.y + i as u16 / cols * h,
                w.saturating_sub(1),
                h.saturating_sub(1),
            ),
            p,
            a,
        );
    }
    line(
        b,
        r,
        r.height.saturating_sub(1),
        "Telemetry modules · schematic arrangement",
        t.muted,
    );
}
fn short_name(p: Part) -> &'static str {
    match p {
        Part::Cpu => "CPU",
        Part::Gpu => "GPU",
        Part::Soc => "SoC",
        Part::Ane => "ANE",
        Part::Memory => "RAM",
        Part::Disk => "SSD",
        Part::Thermal => "TEMP",
        Part::Network => "NET",
        Part::Power => "POWER",
        Part::Battery => "PACK",
        Part::Fan0 | Part::Fan1 => "FANS",
        _ => p.name(),
    }
}
fn reading(p: Part, a: &App) -> String {
    let s = a.sample();
    match p {
        Part::Memory => bytes(s.memory_used, &a.cfg.units),
        Part::Thermal => temp(&s.cpu_temp, &a.cfg.units),
        Part::Disk | Part::Network => {
            let net = p == Part::Network;
            let flow = if net { &s.network } else { &s.disk };
            avail(flow, |io| compact_rate(io.read + io.write, a, net))
        }
        Part::Fan0 | Part::Fan1 => avail(&s.fans, |fans| {
            fans.iter()
                .take(2)
                .map(|f| f.rpm.to_string())
                .collect::<Vec<_>>()
                .join(" · ")
        }),
        Part::SpeakerLeft => "L".into(),
        Part::SpeakerRight => "R".into(),
        Part::Battery => avail(&s.battery, |bat| format!("{:.0}%", bat.percent)),
        Part::Soc => watts(&s.total_power()),
        _ => widgets::readout(p, &s, a),
    }
}
fn miniature(b: &mut Buffer, r: Rect, a: &mut App) {
    let s = a.sample();
    let t = &a.theme;
    let ascii = a.cfg.ui.glyphs == "ascii";
    let fan_width = (r.width - 15) / 2;
    let chip = Rect::new(r.x + fan_width + 1, r.y + 1, 13, 7);
    let body = frame(b, chip, "SoC", "", a.selection == Some(Part::Soc), t);
    for (i, p) in [Part::Cpu, Part::Gpu, Part::Thermal]
        .into_iter()
        .enumerate()
    {
        let v = reading(p, a);
        line(b, body, i as u16 + 1, short_name(p), widgets::tint(p, t));
        text(
            b,
            body,
            body.width.saturating_sub(v.width() as u16),
            i as u16 + 1,
            v,
            t.bright,
        );
    }
    a.hitmap.add(chip, 3, Hit::Part(Part::Soc));
    for i in 0..2 {
        let x = if i == 0 { r.x } else { r.right() - fan_width };
        let area = Rect::new(x, r.y + 1, fan_width, 7);
        text(
            b,
            r,
            x - r.x + (fan_width - 11) / 2,
            0,
            format!("FAN {i} / RPM"),
            if a.selection == Some(Part::Fan0) {
                t.bright
            } else {
                t.muted
            },
        );
        if let Some(fan) = s.fans.value().and_then(|f| f.get(i)) {
            let phase = if a.motion == crate::motion::Motion::Off {
                0.
            } else {
                a.anim.phases.get(&fan.name).copied().unwrap_or_default()
            };
            super::fan::impeller(b, area, phase, fan, t, i == 1, ascii);
        } else {
            line(b, area, 3, s.fans.label(), t.muted);
        }
        a.hitmap.add(area, 3, Hit::Part(Part::Fan0));
    }
    let charge = s.battery.value().map(|v| v.percent / 100.);
    for i in 0..6 {
        let x = r.width * i / 6;
        let section = Rect::new(r.x + x, r.y + 9, r.width * (i + 1) / 6 - x, r.height - 11);
        let part = if a.cells {
            Part::Cell(i as u8)
        } else {
            Part::Battery
        };
        let resolved = a.resolve(part);
        let label = if a.cells { short_name(resolved) } else { "" };
        let inside = outline(
            b,
            section,
            label,
            Provenance::Photo,
            if a.selection == Some(part) {
                t.bright
            } else {
                t.wire
            },
            t,
            Alignment::Center,
        );
        if a.cells {
            let values = a.history_values(resolved);
            spark(
                b,
                inside,
                &values,
                values.iter().copied().fold(1., f32::max),
                widgets::tint(resolved, t),
                t,
                ascii,
            );
        } else if let Some(v) = charge {
            battery_fill(b, inside, (v * 6. - i as f32).clamp(0., 1.), i as usize, a);
        }
        a.hitmap.add(section, 3, Hit::Part(part));
    }
    let label = if a.cells {
        "TELEMETRY   /   60s".into()
    } else {
        format!("PACK   {}", widgets::readout(Part::Battery, &s, a))
    };
    text(
        b,
        r,
        r.width.saturating_sub(label.width() as u16) / 2,
        r.height - 1,
        label,
        t.battery,
    );
}
fn navigator(b: &mut Buffer, r: Rect, a: &mut App) {
    let t = a.theme.clone();
    clear_panel(b, r, t.panel);
    let list = if a.sample().machine.model == "Mac16,8" && r.width >= 72 && r.height >= 15 {
        let width = (r.width - 29).min(52);
        miniature(b, Rect::new(r.x, r.y, width, r.height), a);
        Rect::new(r.x + width + 2, r.y, r.width - width - 2, r.height)
    } else {
        r
    };
    let order = a.part_order();
    let top = if list.height >= 12 { 2 } else { 0 };
    if top > 0 {
        line(b, list, 0, "COMPONENTS", t.accent);
    }
    let rows = (list.height - top) as usize;
    let start = order
        .iter()
        .position(|p| Some(*p) == a.selection)
        .unwrap_or_default()
        .saturating_sub(rows.saturating_sub(1));
    for (i, &p) in order.iter().skip(start).take(rows).enumerate() {
        let rr = row(list, top + i as u16, 1);
        let selected = a.selection == Some(p);
        let metric = a.resolve(p);
        let label = if let Part::Cell(n) = p {
            format!("{} / {}", n + 1, short_name(metric))
        } else {
            p.selection_name().into()
        };
        if selected {
            b.set_style(rr, Style::new().bg(t.substrate));
        }
        let value = reading(metric, a);
        let start = rr.width.saturating_sub(value.width() as u16);
        line(
            b,
            rr,
            0,
            truncate(
                &format!("{} {label}", if selected { "›" } else { " " }),
                start.saturating_sub(1) as usize,
            ),
            if selected { t.bright } else { t.muted },
        );
        text(b, rr, start, 0, value, widgets::tint(metric, &t));
        a.parts.push((p, rr));
        a.hitmap.add(rr, 2, Hit::Part(p));
    }
    if list.height >= 15 {
        for (i, p) in [Part::Cpu, Part::Gpu].into_iter().enumerate() {
            let y = list.height - 2 + i as u16;
            let color = widgets::tint(p, &t);
            line(b, list, y, short_name(p), color);
            if crate::app::metric_available(p, &a.sample()) {
                meter(
                    b,
                    Rect::new(list.x + 5, list.y + y, list.width - 13, 1),
                    crate::app::metric(p, &a.sample()),
                    color,
                    &t,
                    a.cfg.ui.glyphs == "ascii",
                );
            }
            text(b, list, list.width - 7, y, reading(p, a), t.text);
        }
    }
}
fn overview(b: &mut Buffer, r: Rect, a: &mut App) {
    let t = &a.theme;
    let inner = frame(b, r, "SYSTEM LOAD", "60s", false, t);
    let height = inner.height / 3;
    for (i, p) in [Part::Cpu, Part::Gpu, Part::Memory].into_iter().enumerate() {
        let area = row(inner, 1 + i as u16 * height, height - 1);
        let value = reading(p, a);
        let tint = widgets::tint(p, t);
        line(b, area, 0, short_name(p), tint);
        text(
            b,
            area,
            area.width.saturating_sub(value.width() as u16),
            0,
            value,
            t.text,
        );
        spark(
            b,
            row(area, 1, height - 2),
            &a.history_values(p),
            1.,
            tint,
            t,
            a.cfg.ui.glyphs == "ascii",
        );
        a.hitmap.add(
            area,
            3,
            Hit::Part(if p == Part::Memory { p } else { Part::Soc }),
        );
    }
}
fn selected(b: &mut Buffer, r: Rect, a: &mut App, part: Part) {
    let t = &a.theme;
    let p = a.resolve(part);
    let s = a.sample();
    let card = Rect::new(r.x, r.y, r.width, (r.height * 43 / 100).max(8));
    let title = if p == Part::Soc {
        "CPU"
    } else {
        p.selection_name()
    }
    .to_uppercase();
    let accent = Theme {
        accent: widgets::tint(p, t),
        ..t.clone()
    };
    let inner = frame(b, card, &title, "Enter / z", true, &accent);
    let body = row(inner, 1, inner.height.saturating_sub(1));
    if matches!(p, Part::Wifi | Part::Bluetooth) {
        radios::details(b, body, p, a);
    } else if p.selection_group() == Part::Fan0 {
        super::fan::summary(b, body, &s, a);
    } else if matches!(p, Part::SpeakerLeft | Part::SpeakerRight) {
        super::audio::waveform(b, body, p, a, false);
        a.teardown_player_visible = true;
        let player = row(r, card.height, r.height - card.height);
        super::control::compact_now_playing(b, player, a);
    } else {
        line(b, inner, 1, widgets::readout(p, &s, a), t.text);
        if p == Part::Battery && s.battery.value().is_some() {
            line(
                b,
                inner,
                0,
                format!("LIMIT {}", super::insights::charge_limit(&s)),
                t.battery,
            );
            line(
                b,
                inner,
                2,
                format!(
                    "OPTIMIZED {} · {}",
                    super::insights::optimized_charging(&s),
                    avail(&s.power_mode, |mode| mode.label().into())
                ),
                t.muted,
            );
        }
        let h = (inner.height / 4).max(1);
        let values = a.history_values(p);
        let max = values.iter().copied().fold(1., f32::max);
        let chart = scale_axis(
            b,
            row(inner, 3, h),
            &widgets::history_label(p, max, a),
            &widgets::history_label(p, 0., a),
            t,
        );
        spark(
            b,
            chart,
            &values,
            max,
            widgets::tint(p, t),
            t,
            a.cfg.ui.glyphs == "ascii",
        );
        let text_rect = row(inner, 4 + h, inner.height);
        ratatui::widgets::Paragraph::new(p.note())
            .wrap(ratatui::widgets::Wrap { trim: true })
            .style(Style::new().fg(t.muted))
            .render(text_rect, b);
    }
    if p == Part::Soc {
        let t = &a.theme;
        let gpu = frame(
            b,
            row(r, card.height, r.height - card.height),
            "GPU",
            "",
            true,
            &Theme {
                accent: t.gpu,
                ..t.clone()
            },
        );
        line(
            b,
            gpu,
            1,
            widgets::readout(Part::Gpu, &s, a).trim_start(),
            t.gpu,
        );
        let values = a.history_values(Part::Gpu);
        if values.is_empty() {
            line(b, gpu, 3, "No recorded GPU readings", t.muted);
        } else {
            let chart = scale_axis(
                b,
                row(gpu, 3, gpu.height.saturating_sub(5)),
                "100%",
                "0%",
                t,
            );
            spark(b, chart, &values, 1., t.gpu, t, a.cfg.ui.glyphs == "ascii");
            line(
                b,
                gpu,
                gpu.height.saturating_sub(2),
                "Last 60 seconds",
                t.muted,
            );
        }
    } else if !matches!(p, Part::SpeakerLeft | Part::SpeakerRight) {
        overview(b, row(r, card.height, r.height - card.height), a);
    }
}
fn reticle(b: &mut Buffer, r: Rect, c: ratatui::style::Color) {
    if r.width < 2 || r.height < 2 {
        return;
    }
    for (x, y, s) in [
        (0, 0, "┏"),
        (r.width - 1, 0, "┓"),
        (0, r.height - 1, "┗"),
        (r.width - 1, r.height - 1, "┛"),
    ] {
        text(b, r, x, y, s, c);
    }
}

// Port coordinates use the underside basis and mirror with the chassis orientation.
const PORTS: [(PortKind, bool, f32, &str); 7] = [
    (PortKind::MagSafe, false, 0.15, "MAG"),
    (PortKind::UsbC(1), false, 0.25, "TB1"),
    (PortKind::UsbC(2), false, 0.35, "TB2"),
    (PortKind::Audio, false, 0.45, "3.5"),
    (PortKind::Hdmi, true, 0.18, "HDMI"),
    (PortKind::UsbC(3), true, 0.30, "TB3"),
    (PortKind::SdCard, true, 0.42, "SD"),
];
fn edge_ports(b: &mut Buffer, c: Rect, a: &mut App, mirror: bool) {
    let s = a.sample();
    let t = &a.theme;
    for (kind, left, y, label) in PORTS {
        let left = left != mirror;
        let (dot, color, _) = ports::indicator(&s, kind, t);
        let y = (y * c.height as f32).round() as u16;
        let x = if left { 0 } else { c.width.saturating_sub(1) };
        text(b, c, x, y, dot, color);
        let x = if left {
            2
        } else {
            c.width.saturating_sub(label.len() as u16 + 2)
        };
        text(b, c, x, y, label, color);
        a.hitmap.add(
            Rect::new(
                c.x + if left { 0 } else { x },
                c.y + y,
                label.len() as u16 + 2,
                1,
            ),
            6,
            Hit::Ports,
        );
    }
}
fn device_labels(b: &mut Buffer, c: Rect, area: Rect, a: &mut App, mirror: bool) {
    let s = a.sample();
    let power_input = crate::metrics::ports::power_input(&s);
    for left in [true, false] {
        // Reserve an arrow and a space beside the port, outside both text lines.
        let width = if left {
            c.x.saturating_sub(area.x + 3)
        } else {
            area.right().saturating_sub(c.right() + 3)
        };
        if width < 6 {
            continue;
        }
        let x = if left { area.x } else { c.right() + 3 };
        let mut next_y = area.y + 1;
        for (kind, side, y, _) in PORTS {
            if kind == PortKind::Audio
                || (side != mirror) != left
                || ports::indicator(&s, kind, &a.theme).2 != "CONNECTED"
            {
                continue;
            }
            let Some(port) = ports::find(&s, kind) else {
                continue;
            };
            let y = (c.y + (y * c.height as f32).round() as u16).max(next_y);
            if y >= area.bottom() {
                break;
            }
            let mut r = Rect::new(x, y, width, area.bottom() - y);
            let is_power_input = power_input.value() == Some(&kind);
            let charger_watts = port.charger_watts.or_else(|| {
                (is_power_input && !s.extra.stale(s.at) && s.extra.at <= s.at)
                    .then(|| s.extra.adapter.value().and_then(|adapter| adapter.watts))
                    .flatten()
            });
            let unnamed_charger = kind == PortKind::MagSafe
                || ((is_power_input || charger_watts.is_some()) && port.devices.is_empty());
            let mut names = if unnamed_charger {
                "Charger".into()
            } else if port.devices.is_empty() {
                "Device name unavailable".into()
            } else {
                port.devices.join(" · ")
            };
            if let Some(watts) = charger_watts.filter(|watts| watts.is_finite() && *watts > 0.) {
                let charger = format!("{watts:.0}W Charger");
                if unnamed_charger {
                    names = charger;
                } else {
                    names.push('\n');
                    names.push_str(&charger);
                }
            }
            let title = truncate(&kind.label(), width as usize);
            let mut rows = Vec::new();
            for name_line in names.lines() {
                rows.push(String::new());
                for word in name_line.split_whitespace() {
                    let last = rows.last_mut().unwrap();
                    if !last.is_empty() && last.width() + word.width() + 1 > width as usize {
                        rows.push(String::new());
                    }
                    let last = rows.last_mut().unwrap();
                    if !last.is_empty() {
                        last.push(' ');
                    }
                    last.push_str(word);
                }
            }
            let count = (rows.len() as u16).min(5).min(r.height.saturating_sub(2)) + 1;
            let label_width = rows
                .iter()
                .take(count.saturating_sub(1) as usize)
                .map(|value| value.width())
                .chain([title.width()])
                .chain((rows.len() >= count as usize).then_some("… p for details".width()))
                .max()
                .unwrap_or(0)
                .min(width as usize) as u16;
            if left {
                r.x += width - label_width;
            }
            r.width = label_width;
            let aligned_x = |value: &str| {
                if left {
                    r.width.saturating_sub(value.width() as u16)
                } else {
                    0
                }
            };
            // Include the separate arrow in the quiet margin around the label.
            clear_panel(
                b,
                Rect::new(
                    r.x.saturating_sub(if left { 1 } else { 3 }),
                    r.y,
                    label_width + 4,
                    count,
                ),
                a.theme.panel,
            );
            let arrow_x = if left { c.x - 2 } else { c.right() + 1 };
            text(
                b,
                area,
                arrow_x - area.x,
                y - area.y,
                if left { "→" } else { "←" },
                a.theme.ok,
            );
            text(b, r, aligned_x(&title), 0, &title, a.theme.ok);
            for (i, value) in rows
                .iter()
                .take(count.saturating_sub(1) as usize)
                .enumerate()
            {
                let value = truncate(value, r.width as usize);
                text(b, r, aligned_x(&value), i as u16 + 1, &value, a.theme.text);
            }
            if rows.len() >= count as usize {
                text(
                    b,
                    r,
                    aligned_x("… p for details"),
                    count.saturating_sub(1),
                    "… p for details",
                    a.theme.muted,
                );
            }
            a.hitmap
                .add(Rect::new(r.x, r.y, r.width, count), 5, Hit::Ports);
            next_y = y + count + 1;
        }
    }
}
fn port_lane(c: Rect) -> u16 {
    grid_x(0.03, c.width).max(5) + 1
}
fn wiring(b: &mut Buffer, c: Rect, a: &App, mirror: bool, layout: &Layout) {
    let t = &a.theme;
    let s = a.sample();
    let phase = if a.motion == crate::motion::Motion::Full {
        a.anim.phases.get("ambient").copied().unwrap_or(0.)
    } else {
        0.
    };
    let moving = a.motion == crate::motion::Motion::Full;
    let wire = blend(t.wire, t.panel, 0.25);
    let selected = a.selection.map(|p| a.resolve(p));
    let focused = |part| {
        selected == Some(part) || matches!(selected, Some(Part::Soc | Part::Cpu | Part::Gpu))
    };
    let lead = |part| {
        if focused(part) {
            blend(widgets::tint(part, t), t.panel, 0.24)
        } else if selected.is_some() {
            blend(wire, t.panel, 0.34)
        } else {
            wire
        }
    };
    let signal = |part| {
        blend(
            widgets::tint(part, t),
            t.bright,
            if focused(part) { 0.54 } else { 0.08 },
        )
    };
    let io_phase = |key: &str| a.anim.phases.get(key).copied().unwrap_or(phase);
    let center = c.x + c.width / 2;
    let soc = layout.part(Part::Soc);
    let network = layout.part(Part::Network);
    trace(
        b,
        c,
        &[(center, network.bottom() - 1), (center, soc.y)],
        lead(Part::Network),
        (moving && s.network.value().is_some_and(|io| io.read + io.write > 0.))
            .then_some((io_phase("network"), signal(Part::Network))),
    );
    for r in [layout.components[4], layout.components[5]] {
        let right = r.x > center;
        let top = (r.y + 1).max(soc.y + 1);
        let bottom = r.bottom().min(soc.bottom()).saturating_sub(1);
        // Use every shared interior row without running through either module's title.
        for (i, y) in (top..bottom).enumerate() {
            let (from, to) = if right {
                (r.x, soc.right() - 1)
            } else {
                (r.right() - 1, soc.x)
            };
            trace(
                b,
                c,
                &[(from, y), (to, y)],
                lead(Part::Memory),
                // Four passes per ambient cycle: faster dots and shorter gaps.
                moving.then_some((phase * 4. + i as f32 * 0.17, signal(Part::Memory))),
            );
        }
    }
    for part in [Part::Disk, Part::Power] {
        let r = layout.part(part);
        let right = r.x > center;
        let port = if right {
            soc.x + soc.width * 3 / 4
        } else {
            soc.x + soc.width / 4
        };
        let edge = if right { r.x } else { r.right() - 1 };
        let y = r.y + r.height / 2;
        let mut route = [(port, soc.bottom() - 1), (port, y), (edge, y)];
        let pulse = if part == Part::Disk {
            s.disk
                .value()
                .filter(|io| io.read + io.write > 0.)
                .map(|io| {
                    if io.read > io.write {
                        route.reverse();
                    }
                    io_phase("disk")
                })
        } else {
            route.reverse();
            Some((phase * 3.).fract())
        };
        trace(
            b,
            c,
            &route,
            lead(part),
            pulse.filter(|_| moving).map(|v| (v, signal(part))),
        );
    }
    for i in 0..CELLS.len() {
        trace(
            b,
            c,
            &layout.cell_path(i, c),
            if selected == Some(Part::Battery) {
                lead(Part::Battery)
            } else {
                wire
            },
            None,
        );
    }
    let power_input = crate::metrics::ports::power_input(&s);
    let bms = (center, layout.part(Part::Battery).y);
    let mut adapter_paths = None;
    for (i, (kind, left, y, label)) in PORTS.iter().enumerate() {
        let left = *left != mirror;
        let y = c.y + (y * c.height as f32).round() as u16;
        let lane = port_lane(c);
        // End beneath the label so even a flush lead retains its horizontal bend.
        let edge = if left {
            c.x + label.len() as u16 + 1
        } else {
            c.right() - label.len() as u16 - 2
        };
        let lane = if left {
            c.x + lane
        } else {
            c.right() - 1 - lane
        };
        let target = if left { center - 2 } else { center + 2 };
        let path = [
            (edge, y),
            (lane, y),
            (lane, layout.data_y),
            (target, layout.data_y),
            (target, soc.bottom() - 1),
        ];
        let connected = ports::indicator(&s, *kind, t).2 == "CONNECTED";
        if power_input.value() == Some(kind) {
            adapter_paths = Some((
                path,
                [
                    (edge, y),
                    (lane, y),
                    (lane, layout.power_y),
                    (center, layout.power_y),
                    bms,
                ],
            ));
        } else {
            trace(
                b,
                c,
                &path,
                blend(wire, t.panel, 0.15),
                (moving && connected).then_some((phase + i as f32 * 0.17, signal(Part::Soc))),
            );
        }
    }
    let battery = s.battery.value();
    let flow = cell_flow(battery);
    if let Some(battery) = battery {
        let chip = (center, soc.bottom() - 1);
        let color = blend(
            t.battery,
            t.panel,
            if focused(Part::Battery) || selected == Some(Part::Power) {
                0.12
            } else {
                0.50
            },
        );
        let pulse = moving.then_some((phase, t.battery));
        let supplying_power = !battery.ac || flow.is_some_and(|f| !f.charging);

        if let Some((upper, lower)) = adapter_paths {
            if supplying_power {
                let route = trace(b, c, &upper, color, None);
                inferred(b, &route);
            } else {
                let lower = trace(b, c, &lower, color, None);
                let upper = trace(b, c, &upper, color, None);
                inferred(b, &upper);
                inferred(b, &lower);
                if let Some((phase, color)) = pulse {
                    // Use the same distance on both routes so the dots overlap until the fork.
                    let step = (phase.fract() * upper.len().max(lower.len()) as f32) as usize;
                    for route in [&upper, &lower] {
                        pulse_trail(b, route, step.min(route.len() - 1), color, t.panel);
                    }
                }
            }
        } else if !supplying_power {
            // Without a known input port, show power flow along the center rail only.
            trace(b, c, &[bms, chip], color, None);
            if battery.charging {
                trace(b, c, &[(center, layout.power_y + 1), bms], color, pulse);
            }
            trace(b, c, &[(center, layout.power_y), chip], color, pulse);
        }
        if supplying_power {
            trace(b, c, &[bms, chip], color, pulse);
        }
    }
    if !a.cells
        && let Some(flow) = flow
    {
        let mut path = layout.cell_path(flow.index, c);
        // Paths start at the cell; charging runs from the BMS toward that cell.
        if flow.charging {
            path.reverse();
        }
        trace(
            b,
            c,
            &path,
            blend(t.battery, t.panel, 0.30),
            moving.then_some((phase, t.battery)),
        );
    }
}
// The adapter is inferred from the reported attachments. Dashes preserve junctions.
fn inferred(b: &mut Buffer, route: &[(u16, u16)]) {
    for &pos in route {
        let cell = &mut b[pos];
        match cell.symbol() {
            "│" => {
                cell.set_symbol("┊");
            }
            "─" => {
                cell.set_symbol("┄");
            }
            _ => {}
        }
    }
}
fn pulse_trail(b: &mut Buffer, route: &[(u16, u16)], head: usize, color: Color, base: Color) {
    let length = route.len().clamp(2, 7);
    for (i, &pos) in route[..=head].iter().rev().take(length).enumerate() {
        let cell = &mut b[pos];
        let level = 1. - i as f32 / length as f32;
        cell.set_bg(blend(base, color, 0.26 * level * level));
        if i == 0 {
            if matches!(cell.symbol(), "─" | "│" | "┄" | "┊") {
                cell.set_symbol("·");
            }
            cell.set_fg(color);
        }
    }
}
fn trace(
    b: &mut Buffer,
    c: Rect,
    points: &[(u16, u16)],
    color: Color,
    pulse: Option<(f32, Color)>,
) -> Vec<(u16, u16)> {
    let mut cells = Vec::new();
    for pair in points.windows(2) {
        let (mut x, mut y) = pair[0];
        let (tx, ty) = pair[1];
        cells.push((x, y));
        while (x, y) != (tx, ty) {
            if x != tx {
                x = (x as i32 + if x < tx { 1 } else { -1 }) as u16;
            } else {
                y = (y as i32 + if y < ty { 1 } else { -1 }) as u16;
            }
            cells.push((x, y));
        }
    }
    cells.dedup();
    for (i, &(x, y)) in cells.iter().enumerate() {
        let mut dirs = [false; 4]; // up, right, down, left
        for j in [i.checked_sub(1), (i + 1 < cells.len()).then_some(i + 1)]
            .into_iter()
            .flatten()
        {
            let (nx, ny) = cells[j];
            dirs[if ny < y {
                0
            } else if nx > x {
                1
            } else if ny > y {
                2
            } else {
                3
            }] = true;
        }
        let existing = match b[(x, y)].symbol() {
            "│" => [true, false, true, false],
            "─" => [false, true, false, true],
            "╭" => [false, true, true, false],
            "╮" => [false, false, true, true],
            "╰" => [true, true, false, false],
            "╯" => [true, false, false, true],
            "├" => [true, true, true, false],
            "┤" => [true, false, true, true],
            "┬" => [false, true, true, true],
            "┴" => [true, true, false, true],
            "┼" => [true; 4],
            _ => [false; 4],
        };
        for i in 0..4 {
            dirs[i] |= existing[i];
        }
        let glyph = match dirs {
            [true, true, true, true] => "┼",
            [true, true, true, false] => "├",
            [true, false, true, true] => "┤",
            [false, true, true, true] => "┬",
            [true, true, false, true] => "┴",
            [false, true, true, false] => "╭",
            [false, false, true, true] => "╮",
            [true, true, false, false] => "╰",
            [true, false, false, true] => "╯",
            [true, _, _, _] | [_, _, true, _] => "│",
            _ => "─",
        };
        text(b, c, x - c.x, y - c.y, glyph, color);
    }
    if let Some((phase, color)) = pulse
        && !cells.is_empty()
    {
        let i = (phase.fract() * cells.len() as f32) as usize % cells.len();
        pulse_trail(b, &cells, i, color, b[cells[i]].bg);
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, metrics::Avail};

    #[test]
    fn connected_port_labels_face_ports_and_match_charger_wattage() {
        use std::sync::Arc;

        let c = Rect::new(40, 2, 107, 38);
        let area = Rect::new(0, 0, 187, 42);
        for mirror in [false, true] {
            for kind in [PortKind::MagSafe, PortKind::UsbC(2)] {
                for state in ["fresh", "missing", "stale", "ambiguous", "per-port"] {
                    let mut a = App::new(Config::default(), Some("balanced".into()));
                    let sample = Arc::make_mut(a.history.back_mut().unwrap());
                    if let Avail::Ok(ports) = &mut sample.ports {
                        for port in Arc::make_mut(ports) {
                            port.connected = Avail::Ok(
                                port.kind == kind
                                    || port.kind == PortKind::Audio
                                    || (matches!(state, "ambiguous" | "per-port")
                                        && port.kind == PortKind::UsbC(3)),
                            );
                            port.charger_watts =
                                (state == "per-port" && port.kind == kind).then_some(67.8);
                            port.devices.clear();
                        }
                    }
                    let extra = Arc::make_mut(&mut sample.extra);
                    extra.at = if state == "stale" {
                        sample.at - 16.
                    } else {
                        sample.at
                    };
                    if let Avail::Ok(adapter) = &mut extra.adapter {
                        adapter.watts = if state == "missing" { None } else { Some(96.) };
                    }
                    let mut buffer = Buffer::empty(area);
                    device_labels(&mut buffer, c, area, &mut a, mirror);
                    let (.., side, y, _) = PORTS.iter().find(|p| p.0 == kind).unwrap();
                    let left = *side != mirror;
                    let y = c.y + (*y * c.height as f32).round() as u16;
                    let title = if left {
                        format!("{} →", kind.label())
                    } else {
                        format!("← {}", kind.label())
                    };
                    let row = |y| {
                        (area.x..area.right())
                            .map(|x| buffer[(x, y)].symbol())
                            .collect::<String>()
                    };
                    assert!(row(y).contains(&title));
                    let arrow_x = if left { c.x - 2 } else { c.right() + 1 };
                    assert_eq!(buffer[(arrow_x, y)].symbol(), if left { "→" } else { "←" });
                    let view = (0..area.height).map(row).collect::<Vec<_>>().join("\n");
                    if matches!(state, "fresh" | "per-port") {
                        let charger = if state == "per-port" {
                            "68W Charger"
                        } else {
                            "96W Charger"
                        };
                        let charger_x = if left {
                            c.x - 3 - charger.len() as u16
                        } else {
                            c.right() + 3
                        };
                        assert!(row(y + 1).contains(charger));
                        assert_eq!(
                            buffer[(charger_x, y + 1)].symbol(),
                            if state == "per-port" { "6" } else { "9" },
                            "white text shares the port name's alignment, excluding the arrow"
                        );
                        let title_x = if left {
                            c.x - 3 - kind.label().len() as u16
                        } else {
                            c.right() + 3
                        };
                        assert_eq!(
                            buffer[(title_x, y)].symbol(),
                            if kind == PortKind::MagSafe { "M" } else { "U" }
                        );
                    } else if kind == PortKind::MagSafe || state != "ambiguous" {
                        assert!(view.contains("Charger"));
                    }
                    assert_eq!(view.contains("96W Charger"), state == "fresh");
                    assert_eq!(view.contains("68W Charger"), state == "per-port");
                    assert!(!view.contains("MagSafe Charger"));
                    assert!(!view.contains("W rated"));
                    assert!(!view.contains("3.5 mm"));
                }
            }
        }
    }

    #[test]
    fn adapter_uses_separate_wires_and_battery_power_uses_the_center_rail() {
        use std::sync::Arc;

        for mirror in [false, true] {
            let c = Rect::new(2, 3, 107, 38);
            let layout = Layout::new(c, mirror);
            let center = c.x + c.width / 2;
            let bms = layout.part(Part::Battery);
            let soc = layout.part(Part::Soc);
            let chip_y = soc.bottom() - 1;
            let mut a = App::new(Config::default(), Some("balanced".into()));
            let sample = Arc::make_mut(a.history.back_mut().unwrap());
            let Avail::Ok(ports) = &mut sample.ports else {
                unreachable!()
            };
            for port in Arc::make_mut(ports) {
                port.connected = Avail::Ok(port.kind == PortKind::MagSafe);
            }
            assert_eq!(
                crate::metrics::ports::power_input(&a.sample()).value(),
                Some(&PortKind::MagSafe)
            );
            a.motion = crate::motion::Motion::Off;
            let mut buffer = Buffer::empty(Rect::new(0, 0, c.right(), c.bottom()));
            wiring(&mut buffer, c, &a, mirror, &layout);
            for p in [Part::Disk, Part::Power] {
                let r = layout.part(p);
                let x = if r.x > center { r.x - 1 } else { r.right() };
                let y = r.y + r.height / 2;
                assert_eq!(
                    buffer[(x, y)].symbol(),
                    "─",
                    "module tap must enter at mid-side"
                );
                assert_eq!(
                    buffer[(x, r.y + 1)].symbol(),
                    " ",
                    "leave the top of the module clear"
                );
                let port = soc.x
                    + if r.x > center {
                        soc.width * 3 / 4
                    } else {
                        soc.width / 4
                    };
                assert_ne!(
                    buffer[(port, soc.bottom())].symbol(),
                    " ",
                    "trace leaves the SoC bottom"
                );
            }
            let wire_color = blend(a.theme.battery, a.theme.panel, 0.50);
            let chip_input = if mirror { center - 2 } else { center + 2 };
            let upper_bend = (chip_input, layout.data_y);
            let lower_bend = (center, layout.power_y);
            assert_eq!(buffer[upper_bend].symbol(), if mirror { "╯" } else { "╰" });
            assert_eq!(buffer[lower_bend].symbol(), if mirror { "╮" } else { "╭" });
            for y in chip_y..layout.power_y {
                assert_eq!(buffer[(center, y)].symbol(), " ");
                assert_eq!(buffer[(chip_input, y)].fg, wire_color);
            }
            for y in layout.power_y..=bms.y {
                assert_eq!(buffer[(center, y)].fg, wire_color);
            }
            a.motion = crate::motion::Motion::Full;
            a.cells = true;
            a.anim.phases.insert("ambient".into(), 0.12);
            buffer.reset();
            wiring(&mut buffer, c, &a, mirror, &layout);
            assert_eq!(
                buffer
                    .content
                    .iter()
                    .filter(|cell| cell.symbol() == "·" && cell.fg == a.theme.battery)
                    .count(),
                1,
                "only one dot should appear on the shared wire before the split"
            );
            a.anim.phases.insert("ambient".into(), 0.5);
            buffer.reset();
            wiring(&mut buffer, c, &a, mirror, &layout);
            for y in [layout.data_y, layout.power_y] {
                assert!((c.x..c.right()).any(|x| {
                    let cell = &buffer[(x, y)];
                    cell.symbol() == "·" && cell.fg == a.theme.battery
                }));
            }
            a.anim.phases.insert("ambient".into(), 0.9999);
            buffer.reset();
            wiring(&mut buffer, c, &a, mirror, &layout);
            assert_eq!(buffer[(center, bms.y)].symbol(), "·");
            assert_eq!(buffer[(chip_input, chip_y)].symbol(), "·");

            let sample = Arc::make_mut(a.history.back_mut().unwrap());
            let Avail::Ok(battery) = &mut sample.battery else {
                unreachable!()
            };
            battery.charging = false;
            battery.watts = Avail::Ok(0.);
            buffer.reset();
            wiring(&mut buffer, c, &a, mirror, &layout);
            assert_eq!(buffer[(chip_input, chip_y)].symbol(), "·");
            assert_eq!(buffer[(center, bms.y)].symbol(), "·");

            Arc::make_mut(a.history.back_mut().unwrap()).ports = Avail::Acquiring;
            buffer.reset();
            wiring(&mut buffer, c, &a, mirror, &layout);
            assert_eq!(buffer[(center, chip_y)].symbol(), "·");
            for y in layout.power_y..=bms.y {
                assert_eq!(buffer[(center, y)].symbol(), "│");
                assert_eq!(buffer[(center, y)].fg, wire_color);
            }

            let sample = Arc::make_mut(a.history.back_mut().unwrap());
            let Avail::Ok(battery) = &mut sample.battery else {
                unreachable!()
            };
            battery.ac = false;
            battery.watts = Avail::Ok(-10.);
            for (phase, y) in [
                (0., bms.y),
                (0.5, bms.y - (bms.y - chip_y).div_ceil(2)),
                (0.9999, chip_y),
            ] {
                a.anim.phases.insert("ambient".into(), phase);
                buffer.reset();
                wiring(&mut buffer, c, &a, mirror, &layout);
                for row in chip_y..=bms.y {
                    let cell = &buffer[(center, row)];
                    assert_eq!(cell.symbol(), if row == y { "·" } else { "│" });
                    assert_eq!(
                        cell.fg,
                        if row == y {
                            a.theme.battery
                        } else {
                            wire_color
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn battery_flow_tracks_one_fill_boundary_and_stops_when_idle() {
        let app = App::new(Config::default(), Some("balanced".into()));
        let mut battery = app.sample().battery.value().unwrap().clone();
        for index in 0..6 {
            battery.percent = (index as f32 + 0.5) / 6. * 100.;
            for charging in [true, false] {
                battery.charging = charging;
                battery.ac = charging;
                battery.watts = Avail::Ok(if charging { 20. } else { -10. });
                assert_eq!(
                    cell_flow(Some(&battery)),
                    Some(CellFlow { index, charging })
                );
            }
        }
        battery.percent = 50.;
        assert_eq!(cell_flow(Some(&battery)).unwrap().index, 2);
        battery.charging = true;
        assert_eq!(cell_flow(Some(&battery)).unwrap().index, 3);
        battery.percent = 100.;
        assert_eq!(cell_flow(Some(&battery)), None);
        battery.charging = false;
        battery.percent = 0.;
        assert_eq!(cell_flow(Some(&battery)), None);
        battery.percent = 82.;
        battery.ac = true;
        battery.watts = Avail::Ok(0.);
        assert_eq!(cell_flow(Some(&battery)), None);
        battery.watts = Avail::Ok(-5.); // Battery can supplement adapter power.
        assert_eq!(cell_flow(Some(&battery)).unwrap().index, 4);
        battery.percent = f32::NAN;
        assert_eq!(cell_flow(Some(&battery)), None);
        assert_eq!(cell_flow(None), None);
    }

    #[test]
    fn cell_leads_reach_only_the_bms_and_highlight_one_terminal() {
        for (width, height) in [(65, 22), (79, 27), (107, 38), (133, 47)] {
            let c = Rect::new(2, 3, width, height);
            for mirror in [false, true] {
                let layout = Layout::new(c, mirror);
                let bms = layout.part(Part::Battery);
                for i in 0..6 {
                    let path = layout.cell_path(i, c);
                    assert!(layout.cells[i].contains(path[0].into()));
                    assert!(bms.contains((*path.last().unwrap()).into()));
                    for pair in path.windows(2) {
                        assert!(pair[0].0 == pair[1].0 || pair[0].1 == pair[1].1);
                        for x in pair[0].0.min(pair[1].0)..=pair[0].0.max(pair[1].0) {
                            for y in pair[0].1.min(pair[1].1)..=pair[0].1.max(pair[1].1) {
                                assert!(y > layout.power_y, "Battery leads must not bypass BMS");
                                for (j, other) in layout.cells.iter().enumerate() {
                                    if i != j {
                                        assert!(
                                            !other.contains((x, y).into()),
                                            "{width}x{height}, cell {i} crosses {j}"
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                let mut a = App::new(Config::default(), Some("balanced".into()));
                a.motion = crate::motion::Motion::Off;
                for index in 0..6 {
                    let sample = std::sync::Arc::make_mut(a.history.back_mut().unwrap());
                    if let Avail::Ok(battery) = &mut sample.battery {
                        battery.percent = (index as f32 + 0.5) / 6. * 100.;
                    }
                    let mut buffer = Buffer::empty(Rect::new(0, 0, c.right(), c.bottom()));
                    wiring(&mut buffer, c, &a, mirror, &layout);
                    for i in 0..6 {
                        let terminal = layout.cell_path(i, c)[0];
                        assert_eq!(
                            buffer[terminal].fg == blend(a.theme.battery, a.theme.panel, 0.30),
                            i == index
                        );
                    }
                    for charging in [true, false] {
                        if let Avail::Ok(battery) =
                            &mut std::sync::Arc::make_mut(a.history.back_mut().unwrap()).battery
                        {
                            battery.charging = charging;
                            battery.ac = charging;
                            battery.watts = Avail::Ok(if charging { 20. } else { -10. });
                        }
                        a.motion = crate::motion::Motion::Full;
                        for phase in [0., 0.9999] {
                            a.anim.phases.insert("ambient".into(), phase);
                            buffer.reset();
                            wiring(&mut buffer, c, &a, mirror, &layout);
                            let path = layout.cell_path(index, c);
                            let endpoint = if charging == (phase == 0.) {
                                *path.last().unwrap()
                            } else {
                                path[0]
                            };
                            assert_eq!(
                                buffer[endpoint].symbol(),
                                "·",
                                "Pulse must travel from source to sink"
                            );
                            assert_eq!(buffer[endpoint].fg, a.theme.battery);
                        }
                    }
                    a.motion = crate::motion::Motion::Off;
                }
            }
        }
    }
}
