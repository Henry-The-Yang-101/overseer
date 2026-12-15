//! An oblique desk view. Only the logical layout and panel measurements come from macOS.
use super::{App, Buffer, Hit, Rect, Style, blend, frame, line, row, split, text, truncate, value};
use crate::control::Display;
mod desk;

pub(super) fn draw(b: &mut Buffer, r: Rect, a: &mut App) {
    let sidebar = (r.width.saturating_mul(2) / 5).clamp(25, 38);
    let (map, side) = split(r, r.width.saturating_sub(sidebar));
    let plot = frame(b, map, "DISPLAY / DESK VIEW", "", false, &a.theme);
    if a.control.displays.is_empty() {
        line(b, plot, 1, "Waiting for connected displays…", a.theme.muted);
        return;
    }
    desk::draw(b, plot, a);
    let t = &a.theme;
    let details = frame(b, side, "CONNECTED DISPLAYS", "", false, t);
    let ds = &a.control.displays;
    let selected = a.control.display_index.min(ds.len() - 1);
    let count = ds.len().min(4);
    let first = selected.saturating_sub(count - 1);
    let stride = if details.height >= 13 + count as u16 * 2 {
        2
    } else {
        1
    };
    for (i, d) in ds.iter().enumerate().skip(first).take(count) {
        let rr = row(details, (i - first) as u16 * stride, stride);
        let active = i == selected;
        if active {
            b.set_style(rr, Style::new().bg(t.substrate));
            b.set_style(
                Rect::new(rr.x, rr.y, 2, 1),
                Style::new().bg(t.accent).bold(),
            );
        }
        text(
            b,
            rr,
            0,
            0,
            format!("{:02}", i + 1),
            if active { t.void } else { t.muted },
        );
        text(
            b,
            rr,
            3,
            0,
            truncate(&d.name, rr.width.saturating_sub(3) as usize),
            if active { t.bright } else { t.muted },
        );
        if stride == 2 {
            let role = if d.main {
                "Main"
            } else if d.mirrored {
                "Mirrored"
            } else {
                "Extended"
            };
            let pixels = format!("{}×{}", d.pixel_width, d.pixel_height);
            text(
                b,
                rr,
                3,
                1,
                if rr.width >= 23 {
                    format!("{role} · {pixels}")
                } else {
                    role.to_string()
                },
                t.muted,
            );
        }
        a.hitmap.add(rr, 10, Hit::ControlSelect(i));
    }
    let d = &ds[selected];
    let start = count as u16 * stride + 1;
    let narrow = details.width < 25;
    let role = if d.mirrored { "mirrored" } else { "extended" };
    let size = if d.mm_width > 0. && d.mm_height > 0. {
        let diagonal = d.mm_width.hypot(d.mm_height) / 25.4;
        if details.width >= 32 {
            format!("{diagonal:.1}″ · {:.0} × {:.0} mm", d.mm_width, d.mm_height)
        } else {
            format!("{diagonal:.1}″")
        }
    } else {
        "—".into()
    };
    let fields = [
        ("Pixels", format!("{}×{}", d.pixel_width, d.pixel_height)),
        ("Desktop", format!("{:.0}×{:.0}", d.width, d.height)),
        ("Origin", format!("({:.0},{:.0})", d.x, d.y)),
        ("Refresh", value(d.refresh, |v| format!("{v:.0} Hz"))),
        (
            "Brightness",
            value(d.brightness, |v| format!("{:.0}%", v * 100.)),
        ),
        ("Color", d.color_space.clone()),
        ("Scale", format!("{}× · EDR {:.1}×", d.scale, d.edr)),
        (
            if narrow { "Angle" } else { "Rotation" },
            format!("{:.0}° · {role}", d.rotation),
        ),
        (
            "Panel",
            if d.builtin { "built-in" } else { "external" }.into(),
        ),
        ("Size", size),
        (
            if narrow { "ID" } else { "Vendor / ID" },
            format!(
                "{} / {}",
                value(d.vendor, |n| format!("{n:04X}")),
                value(d.product, |n| format!("{n:04X}"))
            ),
        ),
    ];
    let width: u16 = if narrow { 8 } else { 12 };
    for (i, (name, v)) in fields.iter().enumerate() {
        let y = start + i as u16;
        let width = width.max(name.len() as u16 + 1);
        text(b, details, 0, y, name, t.muted);
        text(
            b,
            details,
            width,
            y,
            truncate(v, details.width.saturating_sub(width) as usize),
            t.text,
        );
    }
    let y = start + fields.len() as u16 + 2;
    if ds.len() > 1 && details.height >= y + 7 {
        let area = row(details, y, (details.height - y).min(13));
        layout_map(b, area, a);
    }
}

// The miniature preserves macOS point-space offsets, independently of the
// screen sizes and stand clearances used to compose the physical view.
fn layout_map(b: &mut Buffer, r: Rect, a: &mut App) {
    let ds = &a.control.displays;
    let t = &a.theme;
    line(b, r, 0, "DESKTOP LAYOUT", t.muted);
    let x0 = ds.iter().map(|d| d.x).reduce(f64::min).unwrap();
    let y0 = ds.iter().map(|d| d.y).reduce(f64::min).unwrap();
    let w = ds.iter().map(|d| d.x + d.width - x0).fold(1., f64::max);
    let h = ds.iter().map(|d| d.y + d.height - y0).fold(1., f64::max);
    let aspect = a.cell_aspect.clamp(1.2, 3.) as f64;
    let scale = ((r.width - 1) as f64 / w).min((r.height - 3) as f64 * aspect / h);
    let ox = ((r.width as f64 - w * scale) * 0.5).floor();
    let oy = 2.;
    for (i, d) in ds.iter().enumerate() {
        let same = |p: &Display| p.x == d.x && p.y == d.y;
        if ds[..i].iter().any(same) {
            continue;
        }
        let active = ds.get(a.control.display_index).is_some_and(same);
        let main = ds.iter().any(|p| p.main && same(p));
        let x = ox + (d.x - x0) * scale;
        let y = oy + (d.y - y0) * scale / aspect;
        let end = (x + d.width * scale).round() as u16;
        let foot = (y + d.height * scale / aspect).round() as u16;
        let inset = y.fract() >= 0.25 && y.fract() < 0.75;
        let (x, y) = (x.round() as u16, (y + 0.25) as u16);
        let rr = Rect::new(r.x + x, r.y + y, end - x, foot - y);
        if rr.is_empty() {
            continue;
        }
        let bg = if active {
            blend(t.panel, t.accent, 0.28)
        } else {
            t.substrate
        };
        b.set_style(rr, Style::new().bg(bg));
        let color = if active { t.accent } else { t.muted };
        if inset {
            b.set_style(
                row(rr, 0, 1),
                Style::new().bg(if main { color } else { bg }),
            );
            line(b, rr, 0, "▀".repeat(rr.width as usize), t.panel);
        } else if main {
            line(b, rr, 0, "▀".repeat(rr.width as usize), color);
        }
        if rr.width >= 4 && rr.height >= 3 {
            let numbers = ds
                .iter()
                .enumerate()
                .filter(|(_, p)| same(p))
                .map(|(j, _)| format!("{:02}", j + 1))
                .collect::<Vec<_>>()
                .join(" + ");
            let label = truncate(&numbers, rr.width as usize);
            text(
                b,
                rr,
                (rr.width - label.chars().count() as u16) / 2,
                rr.height / 2,
                label,
                if active { t.bright } else { t.muted },
            );
        }
        a.hitmap.add(rr, 10, Hit::ControlSelect(i));
    }
}
