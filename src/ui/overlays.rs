use super::{kit::*, processes, theme::blend, widgets};
use crate::{
    app::{App, CAFFEINATE_OPTIONS, Layer, Part, filtered_commands},
    motion::Motion,
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    widgets::{Clear, Paragraph, Widget, Wrap},
};
pub fn centered(r: Rect, w: u16, h: u16) -> Rect {
    let (w, h) = (w.min(r.width), h.min(r.height));
    Rect::new(r.x + (r.width - w) / 2, r.y + (r.height - h) / 2, w, h)
}
pub fn draw(b: &mut Buffer, r: Rect, a: &mut App) {
    let t = a.theme.clone();
    if let Some(layer) = a.layers.last().cloned() {
        let dim = if matches!(layer, Layer::Process { .. })
            && r.width >= 98
            && a.task_rect.height >= 16
        {
            a.task_rect
        } else {
            r
        };
        for y in dim.y..dim.bottom() {
            for x in dim.x..dim.right() {
                let c = &mut b[(x, y)];
                c.set_fg(blend(c.fg, t.void, 0.55));
                c.set_bg(blend(c.bg, t.void, 0.55));
            }
        }
        match layer {
            Layer::Help => help(b, centered(r, 82, 26), a),
            Layer::Ports => super::ports::modal(b, centered(r, 80, 20), a),
            Layer::Caffeinate {
                index,
                custom,
                error,
            } => {
                let rect = centered(r, 56, if custom.is_some() { 10 } else { 13 });
                Clear.render(rect, b);
                let rr = frame(b, rect, "CAFFEINATE", "Esc back", true, &t);
                if let Some(input) = custom {
                    line(b, rr, 0, "How many minutes?", t.text);
                    line(b, rr, 2, format!("› {input}▏"), t.accent);
                    if let Some(error) = error {
                        line(b, rr, 4, error, t.crit);
                    }
                    line(b, rr, rr.height - 1, "Enter start   Esc back", t.muted);
                } else {
                    line(b, rr, 0, "Keep this Mac and its display awake.", t.muted);
                    for (i, label) in CAFFEINATE_OPTIONS.iter().enumerate() {
                        let option = row(rr, i as u16 + 2, 1);
                        if i == index {
                            b.set_style(option, Style::new().bg(t.substrate));
                        }
                        line(
                            b,
                            option,
                            0,
                            format!("{} {label}", if i == index { "›" } else { " " }),
                            if i == index { t.accent } else { t.text },
                        );
                        a.hitmap.add(option, 30, Hit::CaffeinateOption(i));
                    }
                    if let Some(error) = error {
                        line(b, rr, 8, error, t.crit);
                    }
                    line(
                        b,
                        rr,
                        rr.height - 1,
                        "↑↓ choose   Enter start   Esc cancel",
                        t.muted,
                    );
                }
            }
            Layer::SystemsInfo { .. } => super::insights::modal(b, centered(r, 116, 34), a),
            Layer::Palette { query, index } => {
                let rect = centered(r, 76, 18);
                Clear.render(rect, b);
                let rr = frame(b, rect, "COMMAND PALETTE", "Esc back", true, &t);
                line(b, rr, 0, format!("› {query}▏"), t.accent);
                line(
                    b,
                    rr,
                    1,
                    "Find a view, component, setting, or action",
                    t.muted,
                );
                let commands = filtered_commands(&query);
                let index = index.min(commands.len().saturating_sub(1));
                if let Some(Layer::Palette { index: i, .. }) = a.layers.last_mut() {
                    *i = index;
                }
                let visible = rr.height.saturating_sub(4) as usize;
                let offset = index.saturating_sub(visible.saturating_sub(1));
                for (i, c) in commands.iter().skip(offset).take(visible).enumerate() {
                    let row0 = row(rr, i as u16 + 3, 1);
                    if i + offset == index {
                        b.set_style(row0, Style::new().bg(t.substrate));
                    }
                    line(
                        b,
                        row0,
                        0,
                        format!("{} {}", if i + offset == index { "›" } else { " " }, c.name),
                        if i + offset == index {
                            t.bright
                        } else {
                            t.text
                        },
                    );
                    if !query.is_empty()
                        && let Some((_, indices)) = crate::app::fuzzy(&query, &c.name)
                    {
                        for index in indices {
                            if index + 2 < row0.width as u32 {
                                b[(row0.x + 2 + index as u16, row0.y)]
                                    .set_fg(t.accent)
                                    .set_style(Style::new().bold());
                            }
                        }
                    }
                    text(
                        b,
                        row0,
                        row0.width.saturating_sub(c.key.len() as u16 + 1),
                        0,
                        c.key,
                        t.muted,
                    );
                }
                if commands.is_empty() {
                    line(b, rr, 4, "No matching commands", t.muted);
                }
            }
            Layer::Inspector(p) => detail(b, centered(r, 112, 32), a, p, false),
            Layer::Signal { process, force } => {
                let rect = centered(r, 72, 15);
                Clear.render(rect, b);
                let rr = frame(b, rect, "SEND SIGNAL", "Esc cancel", true, &t);
                line(
                    b,
                    rr,
                    1,
                    format!("{} · PID {} · {}", process.name, process.pid, process.user),
                    t.text,
                );
                line(
                    b,
                    rr,
                    3,
                    format!(
                        "CPU {:.1}% · MEM {} · up {}",
                        process.cpu,
                        bytes(process.memory, &a.cfg.units),
                        duration(process.runtime as f64)
                    ),
                    t.muted,
                );
                line(
                    b,
                    rr,
                    5,
                    format!(
                        "{} SIGTERM  Ask the process to quit",
                        if !force { "›" } else { " " }
                    ),
                    if !force { t.accent } else { t.muted },
                );
                line(
                    b,
                    rr,
                    7,
                    format!(
                        "{} SIGKILL  Force quit; unsaved work may be lost",
                        if force { "›" } else { " " }
                    ),
                    if force { t.crit } else { t.muted },
                );
                line(
                    b,
                    rr,
                    10,
                    if force {
                        "Y confirm force quit   ↑↓ choose   Esc cancel"
                    } else {
                        "y confirm   ↑↓ choose   Esc cancel"
                    },
                    if force { t.crit } else { t.accent },
                );
                line(b, rr, 11, "Enter does not send a signal.", t.muted);
            }
            Layer::Process { process, tab } => {
                let mut t = t.clone();
                t.accent = widgets::tint(a.page.part(), &t);
                let rect = if r.width < 98 {
                    r
                } else {
                    let w = r.width * if r.width >= 148 { 40 } else { 55 } / 100;
                    let height = a.task_rect.height.max(16).min(r.height);
                    Rect::new(r.right() - w, r.bottom() - height, w, height)
                };
                Clear.render(rect, b);
                let rr = frame(
                    b,
                    rect,
                    &format!("{} / PID {}", process.name, process.pid),
                    &a.page.label().to_uppercase(),
                    true,
                    &t,
                );
                let tabs = ["Overview", "History", "Tree", "Files", "Network"];
                let mut x = 0;
                for (i, label) in tabs.iter().enumerate() {
                    text(
                        b,
                        rr,
                        x,
                        0,
                        format!(" {label} "),
                        if i == tab { t.accent } else { t.muted },
                    );
                    x += label.len() as u16 + 3;
                }
                let body = row(rr, 2, rr.height.saturating_sub(2));
                let sample = a.sample();
                let current = sample
                    .processes
                    .iter()
                    .find(|p| p.key() == process.key())
                    .unwrap_or(&process);
                match tab {
                    0 => processes::overview(b, body, current, a),
                    1 if !a.replay_enabled => {
                        let values = a.task_values(current, a.page);
                        let span = values
                            .iter()
                            .position(|v| v.is_finite())
                            .map_or(0, |n| (values.len() - 1 - n) * 5);
                        line(
                            b,
                            body,
                            0,
                            format!("LIVE TREND   {} of 02:00", duration(span as f64)),
                            t.accent,
                        );
                        line(
                            b,
                            body,
                            body.height.saturating_sub(1),
                            "R starts replay recording in Systems.",
                            t.muted,
                        );
                        let max = values.iter().copied().fold(1., f32::max);
                        line(
                            b,
                            body,
                            2,
                            format!("{} · relative to peak", a.page.label().to_uppercase()),
                            widgets::tint(a.page.part(), &t),
                        );
                        spark(
                            b,
                            row(body, 3, body.height.saturating_sub(5)),
                            &values,
                            max,
                            widgets::tint(a.page.part(), &t),
                            &t,
                            a.cfg.ui.glyphs == "ascii",
                        );
                    }
                    1 => {
                        let seconds = crate::app::WINDOWS[a.window];
                        let records: Vec<_> = a
                            .history
                            .iter()
                            .filter(|s| s.at <= sample.at && s.at >= sample.at - seconds as f64)
                            .filter_map(|s| {
                                s.processes
                                    .iter()
                                    .find(|p| p.key() == current.key())
                                    .map(|p| (s.at, p))
                            })
                            .collect();
                        let span = records
                            .first()
                            .zip(records.last())
                            .map_or(0., |(first, last)| last.0 - first.0);
                        line(
                            b,
                            body,
                            0,
                            format!(
                                "CPU · 100% per core   {} of {}",
                                duration(span),
                                duration(seconds as f64)
                            ),
                            t.cpu,
                        );
                        let history = crate::trends::timeline(
                            records.iter().map(|(at, p)| (*at, p.cpu)),
                            sample.at,
                            seconds,
                            1,
                        );
                        let max = history.iter().copied().fold(100., f32::max);
                        let chart = scale_axis(
                            b,
                            Rect::new(body.x, body.y + 2, body.width, body.height / 3),
                            &format!("{max:.0}%"),
                            "0%",
                            &t,
                        );
                        spark(
                            b,
                            chart,
                            &history,
                            max,
                            t.cpu,
                            &t,
                            a.cfg.ui.glyphs == "ascii",
                        );
                        let y = body.height / 2;
                        line(b, body, y, "MEMORY · resident bytes", t.memory);
                        let mem = crate::trends::timeline(
                            records.iter().map(|(at, p)| (*at, p.memory as f32)),
                            sample.at,
                            seconds,
                            1,
                        );
                        let max = mem.iter().copied().fold(1., f32::max);
                        let chart = scale_axis(
                            b,
                            Rect::new(
                                body.x,
                                body.y + y + 2,
                                body.width,
                                body.height.saturating_sub(y + 3),
                            ),
                            &bytes(max as u64, &a.cfg.units),
                            &bytes(0, &a.cfg.units),
                            &t,
                        );
                        spark(
                            b,
                            chart,
                            &mem,
                            max,
                            t.memory,
                            &t,
                            a.cfg.ui.glyphs == "ascii",
                        );
                    }
                    2 => {
                        line(b, body, 0, "ANCESTORS / CHILDREN", t.muted);
                        let mut chain = vec![];
                        let mut parent = current.parent;
                        let mut seen = std::collections::HashSet::new();
                        while parent > 0 && seen.insert(parent) && chain.len() < 8 {
                            if let Some(p) = sample.processes.iter().find(|p| p.pid == parent) {
                                chain.push(p);
                                parent = p.parent;
                            } else {
                                break;
                            }
                        }
                        let mut y = 2;
                        for p in chain.into_iter().rev() {
                            line(b, body, y, format!("{} #{}", p.name, p.pid), t.muted);
                            y += 1;
                        }
                        line(
                            b,
                            body,
                            y,
                            format!("› {} #{}", current.name, current.pid),
                            t.accent,
                        );
                        y += 1;
                        for p in sample.processes.iter().filter(|p| p.parent == current.pid) {
                            line(
                                b,
                                body,
                                y,
                                format!("  └ {} #{} · {:.1}%", p.name, p.pid, p.cpu),
                                t.text,
                            );
                            y += 1;
                        }
                    }
                    3 | 4 => {
                        line(
                            b,
                            body,
                            1,
                            if tab == 3 { "OPEN FILES" } else { "SOCKETS" },
                            t.accent,
                        );
                        if a.cursor.is_some() {
                            line(
                                b,
                                body,
                                3,
                                "Files and sockets are not retained in history.",
                                t.muted,
                            );
                        } else if a.demo.is_some() {
                            line(
                                b,
                                body,
                                3,
                                "Synthetic demo: no real process access.",
                                t.muted,
                            );
                        } else if let Some(data) = &a.detail_data {
                            if data.key == process.key() && data.tab == tab {
                                if let Some(lines) = data.lines.value() {
                                    let count = body.height.saturating_sub(4) as usize;
                                    let offset =
                                        a.detail_scroll.min(lines.len().saturating_sub(count));
                                    for (i, l) in lines.iter().skip(offset).take(count).enumerate()
                                    {
                                        line(
                                            b,
                                            body,
                                            i as u16 + 3,
                                            truncate(l, body.width as usize),
                                            if i == 0 && offset == 0 {
                                                t.muted
                                            } else {
                                                t.text
                                            },
                                        );
                                    }
                                } else {
                                    line(
                                        b,
                                        body,
                                        3,
                                        format!("{} · {}", data.lines.label(), data.lines.reason()),
                                        t.muted,
                                    );
                                }
                            } else {
                                line(b, body, 3, "Reading process details…", t.muted);
                            }
                        } else {
                            line(b, body, 3, "Reading process details…", t.muted);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    if a.layers.is_empty() {
        let mut y = r.y;
        for toast in a.toasts.iter().filter(|t| t.key != "info").take(3) {
            let width = (toast.text.len() as u16 + 5).clamp(32, 72).min(r.width);
            let rect = Rect::new(r.right() - width, y, width, 4.min(r.height));
            Clear.render(rect, b);
            let rr = frame(
                b,
                rect,
                if toast.critical { "ALERT" } else { "NOTICE" },
                "",
                false,
                &t,
            );
            paragraph(
                b,
                rr,
                &toast.text,
                if toast.critical { t.crit } else { t.text },
            );
            y += 4;
            if y + 4 > r.bottom() {
                break;
            }
        }
    }
}
fn paragraph(b: &mut Buffer, r: Rect, text: &str, c: ratatui::style::Color) {
    Paragraph::new(text)
        .wrap(Wrap { trim: true })
        .style(Style::new().fg(c))
        .render(r, b);
}
fn help(b: &mut Buffer, r: Rect, a: &mut App) {
    use crate::app::Screen;
    let t = &a.theme;
    let board = [
        "TEARDOWN",
        "Tab selects a part · arrows move across the board · g opens its page",
        "Enter inspect · z zoom · m telemetry cells · L labels · H highlight",
        "o mirror · p ports · c caffeinate · e toggle speaker capture",
        "Dashed power lines show an inferred adapter route.",
    ];
    let systems = [
        "SYSTEMS",
        "← → or Tab switch pages · ↑ ↓ select task · Enter inspect",
        "i stats, history and apps · z expand visualizer · f pin task",
        "/ filter · s sort · S reverse · T tree · Shift+← → fold tree",
        "Drawer   ← → tabs · ↑ ↓ tasks · PgUp/PgDn scroll",
        "X signal prompt · y confirms SIGTERM · Y confirms SIGKILL",
        "Enter never sends a signal. Signals are disabled in demo and replay.",
    ];
    let controls = [
        "CONTROL CENTER",
        "Tab / Shift+Tab switch tabs · ↑ ↓ select · r refresh",
        "Wi-Fi         s start or cancel speed test",
        "Bluetooth     Drag or [ ] orbit · 0 automatic · b change style",
        "              d device details · x open or close AirPods case",
        "Display       ↑ ↓ select display",
        "Sound         i / o inputs or outputs · Enter set device",
        "              a apps / devices · ↑ ↓ choose app · drag slider",
        "              ← → or + − 5% · [ ] 1% · m mute / restore",
        "              0 return to 100% · Backspace reset all apps",
        "              100% plays directly. Adjusted audio may be",
        "              included in screen sharing. Quit resets all apps.",
        "Now Playing   j previous · k / Space play or pause · l next",
        "              ← → seek 10s · ↑ ↓ players · b artwork style",
        "Sound and Now Playing   + − volume · m mute · e capture",
    ];
    let global = [
        "NAVIGATION",
        "1 Teardown · 2 Systems · 3 Control Center · v cycle views",
        "t theme · a motion · : commands · ? help · Esc back · q quit",
        "Click to select · double-click to inspect · scroll to move",
        "",
        "REPLAY",
        "R record · Space pause or play · , . step · < > step ten",
        "{ } spikes · [ ] window · + − speed · End live · drag to scrub",
        "≈ estimate · N/A unavailable · zero means measured zero",
    ];
    let sections = [
        (Screen::Teardown, board.as_slice()),
        (Screen::Systems, systems.as_slice()),
        (Screen::ControlCenter, controls.as_slice()),
    ];
    let mut entries = vec![];
    for current in [true, false] {
        for (screen, lines) in sections {
            if (screen == a.screen) == current {
                entries.extend_from_slice(lines);
                entries.push("");
            }
        }
        if current {
            entries.extend_from_slice(&global);
            entries.push("");
        }
    }
    let lines = super::insights::wrapped(
        entries.into_iter().map(str::to_string).collect(),
        r.width.saturating_sub(4),
    );
    let height = r.height.saturating_sub(3) as usize;
    a.detail_scroll = a.detail_scroll.min(lines.len().saturating_sub(height));
    Clear.render(r, b);
    let rr = frame(
        b,
        r,
        "OVERSEER / CONTROLS",
        &format!(
            "{}–{} / {}",
            a.detail_scroll + 1,
            (a.detail_scroll + height).min(lines.len()),
            lines.len()
        ),
        true,
        t,
    );
    for (i, l) in lines.iter().skip(a.detail_scroll).take(height).enumerate() {
        line(
            b,
            rr,
            i as u16 + 1,
            l,
            if l == &l.to_uppercase() {
                t.accent
            } else {
                t.text
            },
        );
    }
}
pub fn boot(b: &mut Buffer, r: Rect, a: &App) {
    let t = &a.theme;
    let panel = centered(r, 88, 18);
    Clear.render(panel, b);
    let rr = frame(b, panel, "O V E R S E E R", "POWER-ON SELF TEST", true, t);
    let s = a.sample();
    line(
        b,
        rr,
        1,
        if s.machine.chip.is_empty() {
            "Connecting to hardware telemetry…".into()
        } else {
            format!("{} · {}", s.machine.chip, s.machine.model)
        },
        t.text,
    );
    let rows = [
        (
            "SOC TOPOLOGY",
            if s.tiers.is_empty() {
                "ACQUIRING".into()
            } else {
                format!("{} cores / {} tiers", s.core_count(), s.tiers.len())
            },
        ),
        ("IOREPORT POWER", s.power[0].reason().into()),
        ("SMC TEMPERATURE", s.cpu_temp.reason().into()),
        ("SYSTEM POWER", s.system_power.reason().into()),
        ("FAN CONTROLLER", s.fans.reason().into()),
        ("BATTERY", s.battery.reason().into()),
        ("MEMORY PRESSURE", s.pressure.reason().into()),
        ("PER-PROCESS GPU", s.process_gpu.reason().into()),
    ];
    let visible = if a.motion == Motion::Full {
        (a.started.elapsed().as_secs_f32() * 10.) as usize
    } else {
        8
    };
    for (i, (key, value)) in rows.iter().take(visible).enumerate() {
        line(
            b,
            rr,
            3 + i as u16,
            format!("POST  {key:20}  {value}"),
            t.muted,
        );
    }
    meter(
        b,
        row(rr, 12, 1),
        if a.history.is_empty() {
            (a.started.elapsed().as_secs_f32() / 2.).min(0.9)
        } else {
            1.
        },
        t.accent,
        t,
        false,
    );
    line(
        b,
        rr,
        14,
        "Any key skips · sensors continue sampling in the background",
        t.muted,
    );
}
pub fn detail(b: &mut Buffer, r: Rect, a: &mut App, part: Part, zoom: bool) {
    let mut t = a.theme.clone();
    let p = a.resolve(part);
    t.accent = widgets::tint(p, &t);
    if matches!(p, Part::Wifi | Part::Bluetooth) {
        Clear.render(r, b);
        let inner = frame(b, r, &p.name().to_uppercase(), "Esc back", true, &t);
        super::teardown::radios::details(b, inner, p, a);
        return;
    }
    if matches!(p, Part::SpeakerLeft | Part::SpeakerRight) {
        super::audio::inspector(b, r, p, a);
        return;
    }
    if matches!(p, Part::Fan0 | Part::Fan1) {
        super::fan::inspector(b, r, a, zoom);
        return;
    }
    let s = a.sample();
    let cores: Vec<_> = s
        .tiers
        .iter()
        .flat_map(|t| t.cores.iter().map(move |c| (t, c)))
        .collect();
    let core = if p == Part::Cpu && !zoom {
        cores.get(a.inspect_core % cores.len().max(1)).copied()
    } else {
        None
    };
    let active = core.map_or(s.cpu, |(_, c)| c.active);
    Clear.render(r, b);
    let inside = frame(
        b,
        r,
        &core.map_or_else(
            || p.name().to_uppercase(),
            |(_, c)| format!("{} / {}", p.name().to_uppercase(), c.channel),
        ),
        if zoom {
            "ZOOM · ← → siblings · Esc back"
        } else {
            if core.is_some() {
                "← → core · Esc back"
            } else {
                "INSPECTOR · Esc back"
            }
        },
        true,
        &t,
    );
    let wide = inside.width >= 85;
    let header_h = if wide {
        inside.height * 50 / 100
    } else {
        inside.height * 45 / 100
    };
    let widget = Rect::new(
        inside.x,
        inside.y + 1,
        inside.width,
        header_h.saturating_sub(1),
    );
    if p == Part::Soc || (p == Part::Cpu && wide) {
        let ring_w = 24.min(widget.width / 2);
        arc(
            b,
            Rect::new(widget.x, widget.y, ring_w, widget.height.min(10)),
            active,
            t.cpu,
            &t,
            a.cfg.ui.glyphs == "ascii",
        );
        digits(
            b,
            Rect::new(
                widget.x + ring_w + 3,
                widget.y + 1,
                widget.width - ring_w - 3,
                3,
            ),
            (active * 100.).round() as u32,
            t.cpu,
        );
        text(
            b,
            widget,
            ring_w + 3,
            if p == Part::Soc && widget.height <= 5 {
                0
            } else {
                5
            },
            if p == Part::Soc {
                "% TOTAL CPU UTILIZATION"
            } else {
                "% ACTIVE RESIDENCY"
            },
            t.muted,
        );
        text(
            b,
            widget,
            ring_w + 3,
            7,
            core.map_or_else(
                || format!("{} cores / {} tiers", s.core_count(), s.tiers.len()),
                |(_, c)| format!("{} · scaled {}", freq(c.mhz), percent(c.scaled)),
            ),
            t.text,
        );
        text(b, widget, ring_w + 3, 8, watts(&s.power[0]), t.text);
    } else if p == Part::Memory && widget.height >= 9 {
        line(
            b,
            widget,
            0,
            format!(
                "{} USED   /   {}",
                bytes(s.memory_used, &a.cfg.units),
                bytes(s.machine.memory, &a.cfg.units)
            ),
            t.bright,
        );
        widgets::content(b, row(widget, 2, widget.height - 2), p, &s, a);
    } else {
        widgets::content(b, widget, p, &s, a);
    }
    let hist_y = header_h + 1;
    let hist_h = inside.height.saturating_sub(header_h + 7).max(1);
    let seconds = crate::app::WINDOWS[a.window];
    let history = if let Some((_, core)) = core {
        a.core_series(&core.channel, seconds)
    } else {
        a.series(
            crate::trends::Signal::Part(if p == Part::Soc { Part::Cpu } else { p }),
            seconds,
        )
    };
    let max = history.iter().copied().fold(1., f32::max);
    let chart = Rect::new(
        inside.x,
        inside.y + hist_y,
        inside.width,
        hist_h.min(inside.height.saturating_sub(hist_y)),
    );
    let plot_area = scale_axis(
        b,
        chart,
        &widgets::history_label(p, max, a),
        &widgets::history_label(p, 0., a),
        &t,
    );

    spark(
        b,
        plot_area,
        &history,
        max,
        widgets::tint(p, &t),
        &t,
        a.cfg.ui.glyphs == "ascii",
    );
    if !history.is_empty() {
        line(
            b,
            inside,
            hist_y + hist_h,
            format!(
                "{} history   min {}   peak {}   {}",
                ["1m", "5m", "15m", "1h"][a.window],
                widgets::history_label(
                    p,
                    history.iter().copied().reduce(f32::min).unwrap_or(0.),
                    a
                ),
                widgets::history_label(
                    p,
                    history.iter().copied().reduce(f32::max).unwrap_or(0.),
                    a
                ),
                widgets::readout(p, &s, a)
            ),
            t.muted,
        );
    } else {
        line(
            b,
            plot_area,
            0,
            "No recorded readings for this sensor",
            t.muted,
        );
    }
    let note_y = inside.height.saturating_sub(4);
    if p == Part::Soc && note_y <= hist_y + hist_h {
        return;
    }

    paragraph(
        b,
        Rect::new(
            inside.x,
            inside.y + note_y + 1,
            inside.width,
            3.min(inside.height.saturating_sub(note_y + 1)),
        ),
        p.note(),
        t.muted,
    );
}
