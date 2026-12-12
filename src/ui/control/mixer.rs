use super::*;
use crate::control::mixer::Adjustment;

pub(super) fn draw(b: &mut Buffer, area: Rect, a: &mut App) {
    let t = a.theme.clone();
    let focused = a.control.mixer.focused;
    let count = a
        .control
        .mixer
        .rows
        .iter()
        .filter(|row| a.control.mixer.state(row) == "mixed")
        .count();
    let summary = if count > 0 {
        format!("{count} mixed")
    } else if a
        .control
        .mixer
        .rows
        .iter()
        .any(|row| a.control.mixer.state(row) == "starting")
    {
        "Starting…".into()
    } else {
        "Direct".into()
    };
    let panel = frame(b, area, "APP VOLUME", &summary, focused, &t);
    if panel.width < 24 || panel.height < 2 {
        return;
    }
    button(
        b,
        panel,
        0,
        0,
        if focused { "[a devices]" } else { "[a apps]" },
        C::Apps,
        a,
    );
    let reset = C::Mix(Adjustment::ResetAll);
    button(b, panel, panel.width - 11, 0, "[reset all]", reset, a);
    let mixer = &a.control.mixer;
    if mixer.rows.is_empty() {
        line(
            b,
            panel,
            (panel.height / 2).max(1),
            "Play audio to see apps here",
            t.text,
        );
        if panel.height >= 5 {
            line(
                b,
                panel,
                panel.height / 2 + 1,
                "100% keeps audio direct",
                t.muted,
            );
        }
        return;
    }
    let wide = panel.width >= 56;
    let compact = panel.width < 40;
    let name_width = (panel.width / 4).clamp(8, 28);
    let left = name_width + if wide { 14 } else { 3 };
    let mute_width = if compact { 3 } else { 8 };
    let track_width = (panel.width - left - mute_width - 6 - 1) / 2 * 2 + 1;
    let middle = left + track_width / 2;
    let has_scale = panel.height >= 5 && track_width >= 13;
    if has_scale {
        text(b, panel, left, 1, "0", t.muted);
        text(b, panel, middle - 2, 1, "100%", t.text);
        text(b, panel, left + track_width - 4, 1, "200%", t.muted);
    }
    let top = if has_scale { 2 } else { 1 };
    let footer = panel.height >= 7;
    let space = panel.height - top - u16::from(footer);
    if footer {
        let hint = if count > 0 && panel.width >= 70 {
            "100% plays directly   ·   Screen sharing may include adjusted apps"
        } else if panel.width >= 44 {
            "100% plays directly   ·   Quit resets all"
        } else {
            "100% plays directly"
        };
        line(b, panel, panel.height - 1, hint, t.muted);
    }
    let stride = if space >= 4 && space as usize >= mixer.rows.len() * 2 {
        2
    } else {
        1
    };
    let visible = (space / stride) as usize;
    let start = mixer.selected.saturating_sub(visible.saturating_sub(1));
    if panel.width >= 40 && mixer.rows.len() > visible {
        text(
            b,
            panel,
            13,
            0,
            format!("{} / {}", mixer.selected + 1, mixer.rows.len()),
            t.muted,
        );
    }
    let ascii = a.cfg.ui.glyphs == "ascii";
    for (i, channel) in mixer.rows.iter().enumerate().skip(start).take(visible) {
        let y = top + (i - start) as u16 * stride + stride - 1;
        let rr = row(panel, y, 1);
        let key = &channel.source.key;
        let selected = focused && mixer.selected == i;
        let level = channel.level;
        let state = mixer.state(channel);
        let (label, color) = match state {
            "direct" => ("Direct", t.cpu),
            "idle" => ("Paused", t.muted),
            "starting" => ("Starting", t.muted),
            "mixed" if level == 0 => ("Muted", t.muted),
            "mixed" if level > 100 => ("Boost", t.warn),
            "mixed" => ("Mixed", t.accent),
            "retry" => ("Retrying", t.warn),
            _ => ("Bypassed", t.warn),
        };
        if selected {
            b.set_style(rr, Style::new().bg(t.substrate));
            text(b, rr, 0, 0, if ascii { ">" } else { "▸" }, t.accent);
        }
        text(
            b,
            rr,
            2,
            0,
            truncate(&channel.source.name, name_width as usize),
            if selected { t.bright } else { t.text },
        );
        if wide {
            text(b, rr, name_width + 4, 0, label, color);
        }
        let track = Rect::new(rr.x + left, rr.y, track_width, 1);
        let position = (level as u16 * (track_width - 1) + 100) / 200;
        for x in 0..track_width {
            let center = x == track_width / 2;
            let (glyph, ink) = if x == position {
                (
                    if ascii { "O" } else { "●" },
                    if selected { t.bright } else { color },
                )
            } else if center {
                (if ascii { "|" } else { "┼" }, t.muted)
            } else if x < position {
                (
                    if ascii { "=" } else { "━" },
                    if x < track_width / 2 { t.cpu } else { t.warn },
                )
            } else {
                (
                    if ascii { "-" } else { "─" },
                    if selected { t.muted } else { t.wire },
                )
            };
            text(b, track, x, 0, glyph, ink);
        }
        text(
            b,
            rr,
            panel.width - mute_width - 5,
            0,
            format!("{level:>3}%"),
            color,
        );
        let label = match (compact, level == 0) {
            (true, true) => "[+]",
            (true, false) => "[m]",
            (false, true) => "[unmute]",
            (false, false) => "[ mute ]",
        };
        text(
            b,
            rr,
            panel.width - mute_width,
            0,
            label,
            if level == 0 { t.warn } else { t.accent },
        );
        a.hitmap.add(rr, 10, Hit::MixerRow(key.clone()));
        a.hitmap
            .add(track, 15, Hit::MixerSlider(key.clone(), track));
        a.hitmap.add(
            Rect::new(rr.right() - mute_width, rr.y, mute_width, 1),
            15,
            Hit::MixerMute(key.clone()),
        );
    }
}
