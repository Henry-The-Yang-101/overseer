use super::*;
use crate::control::mixer::Adjustment;

pub(super) fn draw(b: &mut Buffer, area: Rect, a: &mut App) {
    let t = a.theme.clone();
    a.control.mixer.visible = 0..0;
    let mixer = &a.control.mixer;
    let focused = mixer.focused;
    let total = mixer.rows.len();
    let count = mixer
        .rows
        .iter()
        .filter(|row| mixer.state(row) == "mixed")
        .count();
    let summary = if count > 0 {
        format!("{count} mixed")
    } else if mixer.rows.iter().any(|row| mixer.state(row) == "starting") {
        "Starting…".into()
    } else {
        "Direct".into()
    };
    let panel = frame(b, area, "MIXER", &summary, focused, &t);
    button(b, panel, 0, 0, " Apps ", C::Apps, a);
    if focused {
        b.set_style(
            Rect::new(panel.x, panel.y, 6, 1),
            Style::new().bg(t.substrate).fg(t.bright).bold(),
        );
    }
    button(
        b,
        panel,
        panel.width - 9,
        0,
        "Reset all",
        C::Mix(Adjustment::ResetAll),
        a,
    );
    if total == 0 {
        line(
            b,
            panel,
            (panel.height / 2).max(1),
            "Play audio to see apps",
            t.muted,
        );
        return;
    }

    let name_width = (panel.width / 4).clamp(8, 24);
    let meter_width = match panel.width {
        0..=35 => 0,
        36..=54 => 5,
        _ => 8,
    };
    let left = name_width + 3 + if meter_width == 0 { 0 } else { meter_width + 2 };
    let track_width = (panel.width - left - 11) / 2 * 2 + 1;
    let middle = left + track_width / 2;
    if meter_width == 8 && a.cfg.teardown.audio_enabled {
        text(b, panel, name_width + 3, 0, "Source", t.muted);
    }
    if track_width >= 13 {
        text(b, panel, left, 0, "0", t.muted);
        text(b, panel, middle - 2, 0, "100%", t.text);
        text(b, panel, left + track_width - 4, 0, "200%", t.muted);
    }
    let footer = panel.height >= 6;
    if footer {
        let hint = if count > 0 && panel.width >= 66 {
            "100% plays directly   ·   Screen sharing may include adjusted apps"
        } else if count > 0 && panel.width >= 41 {
            "Screen sharing may include adjusted apps"
        } else if panel.width >= 42 {
            "100% plays directly   ·   Quit resets all"
        } else {
            "100% plays directly"
        };
        line(b, panel, panel.height - 1, hint, t.muted);
    }
    let space = panel.height - 1 - u16::from(footer);
    let stride = if space as usize >= total * 2 { 2 } else { 1 };
    let visible = (space / stride) as usize;
    let start = a.control.mixer.selected.saturating_sub(visible - 1);
    a.control.mixer.visible = start..(start + visible).min(total);
    let mixer = &a.control.mixer;
    if name_width >= 15 && total > visible {
        text(
            b,
            panel,
            10,
            0,
            format!("{} / {total}", mixer.selected + 1),
            t.muted,
        );
    }
    let ascii = a.cfg.ui.glyphs == "ascii";
    for (i, channel) in mixer.rows.iter().enumerate().skip(start).take(visible) {
        let y = (i - start + 1) as u16 * stride;
        let rr = row(panel, y, 1);
        let key = &channel.source.key;
        let selected = focused && mixer.selected == i;
        let level = channel.level;
        let (label, color) = match mixer.state(channel) {
            "direct" => ("", t.cpu),
            "idle" => ("Paused", t.muted),
            "starting" => ("Starting", t.muted),
            "mixed" if level == 0 => ("Muted", t.warn),
            "mixed" if level > 100 => ("Boost", t.warn),
            "mixed" => ("", t.accent),
            "retry" => ("Retrying", t.warn),
            _ => ("Bypassed", t.warn),
        };
        if selected {
            b.set_style(rr, Style::new().bg(t.substrate));
            text(b, rr, 0, 0, if ascii { ">" } else { "▸" }, t.accent);
        }
        let badge = label == "Boost" && name_width >= 13;
        if badge {
            text(b, rr, name_width - 3, 0, label, color);
        }
        let name = truncate(
            &channel.source.name,
            name_width as usize - if badge { 6 } else { 0 },
        );
        text(b, rr, 2, 0, name, if selected { t.bright } else { t.text });
        let track = Rect::new(rr.x + left, rr.y, track_width, 1);
        let meter = Rect::new(rr.x + name_width + 3, rr.y, meter_width, 1);
        let show_label = !label.is_empty() && !badge;
        if show_label && meter_width > 0 {
            line(b, meter, 0, truncate(label, meter_width as usize), color);
        }
        if a.cfg.teardown.audio_enabled && level > 0 {
            let compact = meter_width == 0 || show_label;
            activity(
                b,
                if compact { track } else { meter },
                a,
                key,
                i,
                color,
                compact,
            );
        }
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
        text(b, rr, panel.width - 8, 0, format!("{level:>3}%"), color);
        text(
            b,
            rr,
            panel.width - 2,
            0,
            if level == 0 { "M" } else { "m" },
            if level == 0 { t.warn } else { t.muted },
        );
        a.hitmap.add(rr, 10, Hit::MixerRow(key.clone()));
        a.hitmap
            .add(track, 15, Hit::MixerSlider(key.clone(), track));
        a.hitmap.add(
            Rect::new(rr.right() - 3, rr.y, 3, 1),
            15,
            Hit::MixerMute(key.clone()),
        );
    }
}

fn activity(
    b: &mut Buffer,
    r: Rect,
    a: &App,
    key: &str,
    index: usize,
    color: Color,
    compact: bool,
) {
    let peaks = if a.demo.is_some() {
        let time = phase(a);
        std::array::from_fn(|i| {
            let t = time - (7 - i) as f32 / 15.;
            let beat = (t * (7. + index as f32 * 2.) + index as f32 * 4.).sin();
            (0.5 + beat * 0.42 + (t * 25.).cos() * 0.08).powi(3)
        })
    } else if let Some(samples) = a.audio.peaks(key) {
        samples
    } else {
        return;
    };
    // At narrow widths the signal lights up the track behind the fader.
    if compact {
        let level = peaks[7].cbrt() * r.width as f32;
        for x in 0..r.width {
            let cell = &mut b[(r.x + x, r.y)];
            cell.set_bg(blend(
                cell.bg,
                color,
                (level - x as f32).clamp(0., 1.) * 0.28,
            ));
        }
        return;
    }
    let ramp = if a.cfg.ui.glyphs == "ascii" {
        b".:-=+*#@".map(char::from)
    } else {
        ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█']
    };
    for (x, &peak) in peaks[8 - r.width as usize..].iter().enumerate() {
        let height = peak.cbrt().clamp(0., 1.);
        b[(r.x + x as u16, r.y)]
            .set_char(ramp[(height * 7.).round() as usize])
            .set_fg(blend(a.theme.wire, color, 0.25 + 0.75 * height));
    }
}
