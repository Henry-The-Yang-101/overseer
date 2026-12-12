use super::kit::*;
use crate::{
    app::{App, Layer, Page, WINDOWS},
    metrics::{Sample, insights},
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    widgets::{Clear, Widget},
};
use unicode_width::UnicodeWidthChar;

pub fn app_groups(s: &Sample, page: Page) -> Vec<insights::AppGroup<'_>> {
    let mut groups = insights::groups(s);
    let score = |g: &insights::AppGroup<'_>| match page {
        Page::Memory => g.memory as f64,
        Page::Disk => g.read + g.write,
        Page::Network => g.download + g.upload,
        Page::Gpu => g
            .processes
            .iter()
            .filter_map(|p| p.gpu.value())
            .map(|v| *v as f64)
            .sum(),
        _ => g.cpu as f64,
    };
    groups.sort_by(|a, b| score(b).total_cmp(&score(a)).then(a.key.cmp(&b.key)));
    groups
}
pub fn wifi(s: &Sample) -> String {
    if s.extra.stale(s.at) {
        return "Wi-Fi: stale telemetry".into();
    }
    avail(&s.extra.wifi, |v| {
        format!(
            "{} {} dBm · CH {} · {} link",
            v.interface,
            v.rssi,
            v.channel,
            v.tx_mbps.map_or("N/A".into(), |n| format!("{n:.0} Mb/s"))
        )
    })
}
pub fn disk(s: &Sample) -> String {
    if s.extra.stale(s.at) {
        return "IOPS: stale telemetry".into();
    }
    avail(&s.extra.disks, |v| {
        v.first().map_or("IOPS: no matching devices".into(), |d| {
            format!("{} IOPS R {:.0} / W {:.0}", d.name, d.reads, d.writes)
        })
    })
}
pub fn power(s: &Sample) -> String {
    if s.extra.stale(s.at) {
        return "Power details: stale telemetry".into();
    }
    format!(
        "ADAPTER {} · SLEEP ASSERTIONS {}",
        avail(&s.extra.adapter, |v| v
            .watts
            .map_or("watts N/A".into(), |w| format!("{w:.0} W rated"))),
        avail(&s.extra.assertions, |v| v.len().to_string())
    )
}
pub fn charge_limit(s: &Sample) -> String {
    if s.battery.value().is_none() {
        return s.battery.label().into();
    }
    if s.extra.stale(s.at) {
        return "STALE".into();
    }
    avail(&s.extra.charging.limit_enabled, |enabled| {
        if *enabled {
            avail(&s.extra.charging.limit, |v| format!("{v}%"))
        } else {
            "OFF".into()
        }
    })
}
pub fn optimized_charging(s: &Sample) -> String {
    if s.battery.value().is_none() {
        return s.battery.label().into();
    }
    if s.extra.stale(s.at) {
        return "STALE".into();
    }
    avail(&s.extra.charging.optimized, |enabled| {
        if *enabled { "ON" } else { "OFF" }.into()
    })
}
pub fn charging(s: &Sample) -> String {
    format!(
        "LIMIT {} · OPTIMIZED {}",
        charge_limit(s),
        optimized_charging(s)
    )
}
fn signed_bytes(v: i64, a: &App) -> String {
    format!(
        "{}{}",
        if v < 0 { "−" } else { "+" },
        bytes(v.unsigned_abs(), &a.cfg.units)
    )
}
pub fn growth(p: &crate::metrics::Proc, s: &Sample, a: &App, seconds: f64) -> String {
    insights::memory_growth(&a.history, s, p, seconds).map_or("N/A".into(), |n| signed_bytes(n, a))
}
fn details(a: &App, s: &Sample) -> Vec<String> {
    let mut lines = vec![format!(
        "{} · extended sample age {:.1}s",
        a.page.label().to_uppercase(),
        (s.at - s.extra.at).max(0.)
    )];
    if matches!(a.page, Page::Network | Page::Disk | Page::Energy) && s.extra.stale(s.at) {
        lines.push("Extended telemetry is stale; reopen after the collector recovers.".into());
        return lines;
    }
    match a.page {
        Page::Network => {
            lines.push(format!("WI-FI  {}", wifi(s)));
            if let Some(w) = s.extra.wifi.value() {
                lines.push(format!(
                    "Noise {} · SNR {}",
                    w.noise.map_or("N/A".into(), |n| format!("{n} dBm")),
                    w.noise
                        .map_or("N/A".into(), |n| format!("{} dB", w.rssi - n))
                ));
                lines.push(
                    "Link rate is the radio transmit rate, not measured internet speed.".into(),
                );
            } else {
                lines.push(s.extra.wifi.reason().into());
            }
            lines.push("".into());
            lines.push("PRIMARY ROUTES".into());
            if let Some(routes) = s.extra.routes.value() {
                if routes.is_empty() {
                    lines.push("No primary route reported.".into());
                }
                for route in routes {
                    lines.push(format!(
                        "{} · {} · gateway {}",
                        route.family, route.interface, route.gateway
                    ));
                }
            } else {
                lines.push(s.extra.routes.reason().into());
            }
            let tunnels: Vec<_> = s
                .interfaces
                .iter()
                .filter(|f| {
                    ["utun", "tun", "tap", "ppp", "ipsec", "wg"]
                        .iter()
                        .any(|p| f.name.starts_with(p))
                })
                .collect();
            lines.push("".into());
            lines.push("TUNNEL INTERFACES · presence does not prove VPN routing".into());
            if tunnels.is_empty() {
                lines.push("No tunnel interfaces reported.".into());
            }
            for f in tunnels {
                lines.push(format!(
                    "{} · RX {} · TX {}",
                    f.name,
                    rate(f.read, &a.cfg.units, true),
                    rate(f.write, &a.cfg.units, true)
                ));
            }
            lines.push("".into());
            lines.push(format!("PROCESS TRAFFIC · {}", s.extra.traffic.reason()));
            lines.push(
                "Rates use differences between ~5s nettop samples; loopback is excluded.".into(),
            );
            lines.push(
                "New processes need two samples. Missing or reset counters are unavailable.".into(),
            );
            lines.push(
                "Process totals and physical-interface totals have different accounting.".into(),
            );
        }
        Page::Disk => {
            lines.push("DEVICE OPERATIONS · ~5s sample · storage-driver counters".into());
            if let Some(disks) = s.extra.disks.value() {
                if disks.is_empty() {
                    lines.push("No matching devices yet; new devices need two samples.".into());
                }
                for disk in disks {
                    lines.push(format!(
                        "{} · READ {:.0} IOPS · WRITE {:.0} IOPS",
                        disk.name, disk.reads, disk.writes
                    ));
                    lines.push(format!(
                        "  Average operation: read {} · write {}",
                        disk.read_size
                            .map_or("— (idle)".into(), |n| bytes(n as u64, &a.cfg.units)),
                        disk.write_size
                            .map_or("— (idle)".into(), |n| bytes(n as u64, &a.cfg.units))
                    ));
                }
            } else {
                lines.push(s.extra.disks.reason().into());
            }
            lines.push("Each device is listed once; mounted disk images may also appear.".into());
            lines.push("The main throughput graph still uses the root volume.".into());
            lines.push("".into());
            lines.push("VOLUMES · APFS volumes can share capacity".into());
            for v in &s.volumes {
                lines.push(format!(
                    "{} · {} · {} free of {}",
                    v.name,
                    v.mount,
                    bytes(v.total.saturating_sub(v.used), &a.cfg.units),
                    bytes(v.total, &a.cfg.units)
                ));
            }
        }
        Page::Energy => {
            lines.push(format!(
                "POWER MODE {}",
                avail(&s.power_mode, |mode| mode.label().into())
            ));
            if s.battery.value().is_some() {
                lines.push(format!("CHARGE {}", charging(s)));
                if !s.extra.stale(s.at) {
                    for (label, reason) in [
                        ("Charge limit", s.extra.charging.limit.reason()),
                        (
                            "Charge limit status",
                            s.extra.charging.limit_enabled.reason(),
                        ),
                        (
                            "Optimized Battery Charging",
                            s.extra.charging.optimized.reason(),
                        ),
                    ] {
                        if reason != "measured" {
                            lines.push(format!("{label}: {reason}"));
                        }
                    }
                }
            }
            lines.push(power(s));
            if let Some(adapter) = s.extra.adapter.value() {
                if let Some(ma) = adapter.milliamps {
                    lines.push(format!("Adapter reported current capability: {ma:.0} mA"));
                }
            } else {
                lines.push(s.extra.adapter.reason().into());
            }
            lines.push(
                "Adapter capability is separate from measured system and battery power.".into(),
            );
            lines.push("".into());
            lines.push("SLEEP BLOCKERS · active system/display sleep assertions".into());
            if let Some(assertions) = s.extra.assertions.value() {
                if assertions.is_empty() {
                    lines.push("No active sleep-blocking assertions reported.".into());
                }
                for v in assertions {
                    let name = s
                        .processes
                        .iter()
                        .find(|p| p.pid == v.pid)
                        .map_or("process unavailable", |p| &p.name);
                    lines.push(format!("{name} · PID {} · {}", v.pid, v.kind));
                    lines.push(format!("  {}", v.reason));
                }
            } else {
                lines.push(s.extra.assertions.reason().into());
            }
            lines.push("Assertions can be intentional, for example while playing audio.".into());
        }
        Page::Memory => {
            lines.push(
                "FOOTPRINT CHANGE · retained ~15s process history; N/A until enough history".into(),
            );
            if let Some(p) = a
                .selected_process
                .and_then(|key| s.processes.iter().find(|p| p.key() == key))
            {
                lines.push(format!("{} · PID {}", p.name, p.pid));
                for minutes in [1, 5, 15] {
                    lines.push(format!(
                        "  {minutes:>2}m change: {}",
                        growth(p, s, a, minutes as f64 * 60.)
                    ));
                }
            } else {
                lines.push(
                    "Select a task before opening this panel for its 1/5/15m changes.".into(),
                );
            }
            lines.push("".into());
            let span = if s.process_at - a.history.front().map_or(s.process_at, |h| h.process_at)
                >= 300.
            {
                300.
            } else {
                60.
            };
            lines.push(format!(
                "LARGEST GROWTH · last {:.0}m · increases do not prove a leak",
                span / 60.
            ));
            let mut changes: Vec<_> = s
                .processes
                .iter()
                .filter_map(|p| insights::memory_growth(&a.history, s, p, span).map(|n| (p, n)))
                .collect();
            changes.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            if changes.is_empty() {
                lines.push("Not enough retained process history yet.".into());
            }
            for (p, n) in changes.into_iter().take(12) {
                lines.push(format!(
                    "{:>12}  {} ({})",
                    signed_bytes(n, a),
                    p.name,
                    p.pid
                ));
            }
        }
        Page::Cpu | Page::Gpu => {
            if a.page == Page::Cpu {
                lines.push(format!(
                    "{} cores   ·   {} active   ·   {}   ·   {}",
                    s.core_count(),
                    percent(s.cpu),
                    watts(&s.power[0]),
                    temp(&s.cpu_temp, &a.cfg.units)
                ));
                lines.push(String::new());
                lines.push("TIER   CORES    ACTIVE    SCALED    FREQUENCY / MAX".into());
                for tier in &s.tiers {
                    lines.push(format!(
                        "{:<5}  {:>5}    {:>6}    {:>6}    {} / {}",
                        tier.label,
                        tier.cores.len(),
                        percent(tier.active),
                        percent(tier.scaled),
                        freq(tier.mhz),
                        freq(tier.max_mhz)
                    ));
                }
            }
            if a.page == Page::Gpu {
                lines.push(format!(
                    "PROCESS GPU · {} · ~5s samples",
                    s.process_gpu.reason()
                ));
                lines.push(
                    "Driver GPU time / elapsed time × 100. Overlapping work may exceed 100%."
                        .into(),
                );
                lines.push(
                    "Only reporting processes appear in the table; this is not device utilization."
                        .into(),
                );
                lines.push(
                    "New/reset queues need two samples. Missing counters never mean zero.".into(),
                );
                lines.push(
                    "Undocumented driver fields may change. Work between samples can be missed."
                        .into(),
                );
            }
        }
    }
    lines
}
fn history(a: &App, s: &Sample) -> Vec<String> {
    if !a.replay_enabled {
        return vec![
            "REPLAY OFF".into(),
            "".into(),
            "Press R in Systems to record snapshots, averages and events.".into(),
            "Live charts keep rolling independently.".into(),
        ];
    }
    let span = WINDOWS[a.window] as f64;
    let mut lines = vec![
        format!(
            "HISTORY · {:.0}m window ending at this snapshot · [ ] change window",
            span / 60.
        ),
        "Time-weighted samples; missing data and gaps longer than 3s are excluded.".into(),
        "".into(),
    ];
    type Metric = (&'static str, fn(&Sample) -> Option<f64>, f64, &'static str);
    let metrics: [Metric; 6] = [
        (
            "CPU",
            |s| (!s.tiers.is_empty()).then_some(s.cpu as f64 * 100.),
            80.,
            "%",
        ),
        ("GPU", |s| s.gpu.value().map(|v| *v as f64 * 100.), 80., "%"),
        (
            "Memory used",
            |s| (s.machine.memory > 0).then_some(s.memory_ratio() as f64 * 100.),
            90.,
            "%",
        ),
        (
            "System power",
            |s| s.system_power.value().map(|v| *v as f64),
            30.,
            "W",
        ),
        (
            "Disk R+W",
            |s| s.disk.value().map(|f| (f.read + f.write) / 1_048_576.),
            100.,
            "MiB/s",
        ),
        (
            "Network RX+TX",
            |s| s.network.value().map(|f| (f.read + f.write) / 1_048_576.),
            10.,
            "MiB/s",
        ),
    ];
    for (name, value, threshold, unit) in metrics {
        let sum = insights::summary(&a.history, s.at, span, value, threshold);
        if sum.coverage == 0. {
            lines.push(format!("{name}: unavailable / insufficient history"));
            continue;
        }
        lines.push(format!(
            "{name}: avg {:.1} {unit} · peak {:.1} {unit}",
            sum.average, sum.peak
        ));
        lines.push(format!(
            "  ≥ {threshold:.0} {unit} for {} · {} measured",
            duration(sum.above),
            duration(sum.coverage)
        ));
    }
    let pressure = insights::summary(
        &a.history,
        s.at,
        span,
        |s| {
            s.pressure
                .value()
                .map(|v| if v == "NORMAL" { 0. } else { 1. })
        },
        1.,
    );
    if pressure.coverage > 0. {
        lines.push(format!(
            "Elevated memory pressure: {} of {} measured",
            duration(pressure.above),
            duration(pressure.coverage)
        ));
    }
    lines.push("".into());
    lines.push("EVENTS · also marked on the Systems timeline".into());
    let events: Vec<_> = a
        .system_events
        .iter()
        .filter(|e| e.at <= s.at && e.at >= s.at - span)
        .collect();
    if events.is_empty() {
        lines.push("No recorded state changes in this window.".into());
    }
    for e in events.iter().rev() {
        lines.push(format!("−{}  {}", duration(s.at - e.at), e.text));
    }
    lines
}
pub(super) fn wrapped(lines: Vec<String>, width: u16) -> Vec<String> {
    let mut result = vec![];
    for line in lines {
        let mut current = String::new();
        let mut used = 0;
        for c in line.chars().filter(|c| !c.is_control()) {
            let w = c.width().unwrap_or(0);
            if used + w > width as usize && !current.is_empty() {
                result.push(std::mem::take(&mut current));
                used = 0;
            }
            current.push(c);
            used += w;
        }
        result.push(current);
    }
    result
}
pub fn modal(b: &mut Buffer, rect: Rect, a: &mut App) {
    let Some(Layer::SystemsInfo {
        tab,
        mut scroll,
        mut index,
        expanded,
        sample,
    }) = a.layers.last().cloned()
    else {
        return;
    };
    let mut theme = a.theme.clone();
    theme.accent = super::widgets::tint(a.page.part(), &theme);
    let t = &theme;
    let mut selected_line = None;
    let lines = if tab == 2 {
        let groups = app_groups(&sample, a.page);
        index = index.min(groups.len().saturating_sub(1));
        let width = rect.width.saturating_sub(4) as usize;
        let wide = width >= 86;
        let extra = match a.page {
            Page::Gpu => "GPU",
            Page::Network => "RX + TX",
            _ => "READ + WRITE",
        };
        let name_width = (width.saturating_sub(if wide { 56 } else { 38 })).min(38);
        let app_row = |name: String, count: String, cpu: String, rss: String, metric: String| {
            let name = truncate(&name, name_width);
            let gap = " ".repeat(
                name_width.saturating_sub(unicode_width::UnicodeWidthStr::width(name.as_str())),
            );
            let mut row = format!("{name}{gap}  {count:>6}  {cpu:>8}  {rss:>11}");
            if wide {
                row.push_str(&format!("  {metric:>15}"));
            }
            row
        };
        let mut lines = vec![
            "CPU totals use one core as 100%. RSS can count shared memory twice.".into(),
            String::new(),
            app_row(
                "    APPLICATION".into(),
                "TASKS".into(),
                "CPU".into(),
                "RSS".into(),
                extra.into(),
            ),
        ];
        for (i, g) in groups.iter().enumerate() {
            if i == index {
                selected_line = Some(lines.len());
            }
            let open = expanded.contains(&g.key);
            let disk = rate(g.read + g.write, &a.cfg.units, false);
            let net = if g.traffic_count > 0 {
                rate(g.download + g.upload, &a.cfg.units, true)
            } else {
                "N/A".into()
            };
            let gpu = || {
                let mut measured = g.processes.iter().filter_map(|p| p.gpu.value().copied());
                measured.next().map_or("N/A".into(), |first| {
                    format!("{:.1}%", first + measured.sum::<f32>())
                })
            };
            lines.push(app_row(
                format!(
                    "{} {} {}",
                    if i == index { "›" } else { " " },
                    if open { "▾" } else { "▸" },
                    g.name
                ),
                g.processes.len().to_string(),
                format!("{:.1}%", g.cpu),
                bytes(g.memory, &a.cfg.units),
                match a.page {
                    Page::Network => net,
                    Page::Gpu => gpu(),
                    _ => disk.clone(),
                },
            ));
            if open {
                lines.push(format!("    Disk {disk}   ·   GPU {}", gpu()));
                lines.push(if g.traffic_count == 0 {
                    "    Network N/A".into()
                } else {
                    format!(
                        "    RX {}   TX {}   ·   {}/{} reporting",
                        rate(g.download, &a.cfg.units, true),
                        rate(g.upload, &a.cfg.units, true),
                        g.traffic_count,
                        g.processes.len()
                    )
                });
                for p in &g.processes {
                    lines.push(format!(
                        "      {} ({}) · {:.1}% CPU · {} RSS",
                        truncate(&p.name, name_width),
                        p.pid,
                        p.cpu,
                        bytes(p.memory, &a.cfg.units)
                    ));
                    if a.page == Page::Gpu {
                        lines.push(format!(
                            "        GPU {}",
                            avail(&p.gpu, |v| format!("{v:.1}%"))
                        ));
                    }
                }
                lines.push(String::new());
            }
        }
        lines
    } else {
        wrapped(
            if tab == 0 {
                details(a, &sample)
            } else {
                history(a, &sample)
            },
            rect.width.saturating_sub(4),
        )
    };
    let height = (lines.len() + 7).min(rect.height as usize) as u16;
    let width = if tab == 0 && a.page == Page::Cpu || tab == 1 && !a.replay_enabled {
        80
    } else {
        rect.width
    };
    let rect = super::overlays::centered(rect, width, height);
    Clear.render(rect, b);
    let r = frame(
        b,
        rect,
        &format!("SYSTEMS DETAILS / {}", a.page.label().to_uppercase()),
        "Esc close",
        true,
        t,
    );
    line(
        b,
        r,
        0,
        [
            "[Stats]    History    Apps",
            "Stats    [History]    Apps",
            "Stats    History    [Apps]",
        ][tab],
        t.accent,
    );
    line(
        b,
        r,
        1,
        format!(
            "Snapshot at +{} · close / reopen to refresh",
            duration(sample.at)
        ),
        t.muted,
    );
    let body = Rect::new(r.x, r.y + 3, r.width, r.height.saturating_sub(4));
    if let Some(selected) = selected_line
        && scroll == usize::MAX
    {
        scroll = selected.saturating_sub(3);
    }
    scroll = scroll.min(lines.len().saturating_sub(body.height as usize));
    for (i, text0) in lines
        .iter()
        .enumerate()
        .skip(scroll)
        .take(body.height as usize)
    {
        let rr = row(body, (i - scroll) as u16, 1);
        if Some(i) == selected_line {
            b.set_style(rr, Style::new().bg(t.substrate));
        }
        line(
            b,
            rr,
            0,
            text0,
            if Some(i) == selected_line || tab == 2 && i == 2 {
                t.accent
            } else {
                t.text
            },
        );
    }
    if lines.len() > body.height as usize {
        line(
            b,
            r,
            r.height - 1,
            format!(
                "{}–{} / {}    PgUp / PgDn",
                scroll + 1,
                scroll + body.height as usize,
                lines.len()
            ),
            t.muted,
        );
    }
    if let Some(Layer::SystemsInfo {
        scroll: dest,
        index: idx,
        ..
    }) = a.layers.last_mut()
    {
        *dest = scroll;
        *idx = index;
    }
}
