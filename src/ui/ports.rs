use super::{kit::*, theme::Theme};
use crate::{
    app::App,
    metrics::{
        Avail, Sample,
        ports::{Port, PortKind},
    },
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Color,
    widgets::{Clear, Widget},
};

pub fn find(s: &Sample, kind: PortKind) -> Option<&Port> {
    s.ports.value()?.iter().find(|p| p.kind == kind)
}
pub fn indicator(s: &Sample, kind: PortKind, t: &Theme) -> (&'static str, Color, &'static str) {
    if s.at - s.ports_at > 10. && s.ports.value().is_some() {
        return ("?", t.warn, "STALE");
    }
    match find(s, kind).map(|p| &p.connected) {
        Some(Avail::Ok(true)) => ("●", t.ok, "CONNECTED"),
        Some(Avail::Ok(false)) => ("○", t.muted, "EMPTY"),
        _ => ("?", t.muted, "UNKNOWN"),
    }
}
pub fn summary(s: &Sample) -> String {
    let Some(ports) = s.ports.value() else {
        return format!("PORTS · {}   [p]", s.ports.label());
    };
    if s.at - s.ports_at > 10. {
        return "PORTS · stale reading   [p]".into();
    }
    let connected = ports
        .iter()
        .filter(|p| p.connected == Avail::Ok(true))
        .count();
    let known = ports
        .iter()
        .filter(|p| matches!(p.connected, Avail::Ok(_)))
        .count();
    format!(
        "PORTS · {connected} connected{}   [p]",
        if known < ports.len() {
            " · some unknown"
        } else {
            ""
        }
    )
}
pub fn modal(b: &mut Buffer, r: Rect, a: &App) {
    Clear.render(r, b);
    let rr = frame(b, r, "PHYSICAL PORTS", "Esc / p close", true, &a.theme);
    contents(b, rr, a);
}
fn contents(b: &mut Buffer, r: Rect, a: &App) {
    let s = a.sample();
    let t = &a.theme;
    line(b, r, 0, summary(&s).trim_end_matches("   [p]"), t.text);
    let Some(ports) = s.ports.value() else {
        let reason = s.ports.reason();
        line(b, r, 2, truncate(reason, r.width as usize), t.muted);
        line(b, r, 4, "Unknown does not mean empty.", t.muted);
        return;
    };
    let grouped = r.height >= 14 && s.machine.model == "Mac16,8";
    let mut y = if grouped { 2 } else { 1 };
    for right in [false, true] {
        let on_side = |port: &&Port| {
            matches!(
                port.kind,
                PortKind::Hdmi | PortKind::UsbC(3) | PortKind::SdCard
            ) == right
        };
        if grouped {
            line(b, r, y, if right { "RIGHT" } else { "LEFT" }, t.accent);
            text(b, r, 14, y, "ATTACHMENT", t.muted);
            text(b, r, r.width - 10, y, "STATE", t.muted);
            y += 1;
        }
        for port in ports.iter().filter(on_side) {
            if y >= r.height.saturating_sub(1) {
                break;
            }
            let (dot, color, status) = indicator(&s, port.kind, t);
            let detail = if status == "EMPTY" {
                String::new()
            } else if port.devices.is_empty() {
                port.detail.clone()
            } else {
                port.devices.join(" · ")
            };
            line(b, r, y, format!("{dot}  {}", port.kind.label()), color);
            text(
                b,
                r,
                14,
                y,
                truncate(&detail, r.width.saturating_sub(26) as usize),
                if status == "CONNECTED" {
                    t.text
                } else {
                    t.muted
                },
            );
            text(b, r, r.width - 10, y, status, color);
            y += 1;
        }
        if grouped {
            y += 1;
        }
    }
    if y + 2 < r.height {
        let input = crate::metrics::ports::power_input(&s);
        let label = input
            .value()
            .map(|p| format!("Power → BMS · ≈ {} (inferred)", p.label()))
            .unwrap_or_else(|| {
                if s.battery.value().is_some_and(|b| !b.ac) {
                    "Power · running on battery".into()
                } else {
                    "Power input · not identified".into()
                }
            });
        line(b, r, r.height.saturating_sub(3), label, t.battery);
    }
    line(
        b,
        r,
        r.height.saturating_sub(1),
        if a.cursor.is_some() {
            "Recorded connections · replay"
        } else if a.demo.is_some() {
            "Synthetic connections · demo"
        } else {
            "Updates every 3s · macOS"
        },
        t.muted,
    );
}
