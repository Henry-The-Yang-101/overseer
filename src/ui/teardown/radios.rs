use super::*;
use crate::control::{Device, Tab};
use crate::motion::Motion;

// The two radio modules stay on their respective screen sides, like the fans.
// Leave the port trunks, the lower bus and both outer margins untouched.
pub(super) fn draw(b: &mut Buffer, c: Rect, layout: &Layout, a: &mut App) {
    let disk = layout.part(Part::Disk);
    let pmu = layout.part(Part::Power);
    let space = (disk.x.min(pmu.x) - c.x).min(c.right() - disk.right().max(pmu.right()));
    let inset = port_lane(c) + if space >= 22 { 2 } else { 1 };
    let width = space.saturating_sub(inset + 1);
    if width < 9 {
        return;
    }
    for (p, x) in [
        (Part::Wifi, c.x + inset),
        (Part::Bluetooth, c.right() - inset - width),
    ] {
        let r = Rect::new(x, disk.y, width, layout.data_y - disk.y);
        let status = unavailable(p, a);
        let mut color = widgets::tint(p, &a.theme);
        if status.is_some() {
            color = a.theme.muted;
        } else if p == Part::Bluetooth && a.motion == Motion::Full {
            let age = a.control.bluetooth_since.elapsed().as_secs_f32();
            color = blend(color, a.theme.bright, (1. - age * 1.5).max(0.));
        }
        let title = if p == Part::Wifi {
            wifi_title(r, a, status.is_none())
        } else {
            bluetooth_title(r, a, status.is_none())
        };
        let inner = outline(
            b,
            r,
            &title,
            Provenance::Conceptual,
            color,
            &a.theme,
            alignment(r, c),
        );
        if let Some(message) = status {
            side_text(b, inner, c, 0, message, a.theme.muted);
        } else if p == Part::Wifi {
            wifi(b, inner, a);
        } else {
            bluetooth(b, inner, a);
        }
        if a.selection == Some(p) {
            reticle(b, r, a.theme.bright);
        }
        a.parts.push((p, r));
        a.hitmap.add(r, 3, Hit::Part(p));
    }
}

fn unavailable(p: Part, a: &App) -> Option<&'static str> {
    let tab = if p == Part::Wifi {
        Tab::Wifi
    } else {
        Tab::Bluetooth
    };
    let c = &a.control;
    if a.cursor.is_some() {
        return Some("Live only");
    }
    if c.errors[tab.index()].is_some() {
        return Some("Unavailable");
    }
    if a.demo.is_none() && c.updated[tab.index()].is_none_or(|at| at.elapsed().as_secs() >= 12) {
        return Some("Loading…");
    }
    if p == Part::Wifi && !c.wifi.connected {
        return Some(if !c.wifi.powered {
            "Wi-Fi off"
        } else {
            "Not connected"
        });
    }
    None
}

pub(crate) fn summary(p: Part, a: &App) -> String {
    if let Some(message) = unavailable(p, a) {
        return message.into();
    }
    if p == Part::Wifi {
        a.control
            .wifi
            .ssid
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("SSID hidden")
            .into()
    } else {
        format!("{} connected", a.control.bluetooth.connected().count())
    }
}

fn wifi_title(r: Rect, a: &App, connected: bool) -> String {
    if !a.cfg.teardown.labels {
        return String::new();
    }
    let mut title = "WI-FI".to_string();
    if !connected {
        return title;
    }
    let band = a
        .control
        .wifi
        .band
        .as_deref()
        .unwrap_or_default()
        .replace(' ', "");
    if r.height == 5 && !band.is_empty() && band.len() + 8 <= r.width as usize {
        title.push(' ');
        title.push_str(&band);
    }
    if r.width as usize >= title.len() + 10 {
        let antenna = if a.cfg.ui.glyphs == "ascii" {
            "(*)"
        } else if a.motion == Motion::Full {
            match (a.control.probe_time() * 3.) as usize % 3 {
                0 => "  •  ",
                1 => " (•) ",
                _ => "((•))",
            }
        } else {
            "(•)"
        };
        title.push(' ');
        title.push_str(antenna);
    }
    title
}

fn bluetooth_title(r: Rect, a: &App, ready: bool) -> String {
    let count = a.control.bluetooth.connected().count();
    if !a.cfg.teardown.labels {
        return if ready {
            count.to_string()
        } else {
            String::new()
        };
    }
    let available = r.width.saturating_sub(2) as usize;
    if !ready {
        return if available >= 9 { "BLUETOOTH" } else { "BT" }.into();
    }
    let name = if available >= 12 + count.to_string().len() {
        "BLUETOOTH"
    } else {
        "BT"
    };
    let full = format!("{name} {count} connected");
    if full.len() <= available {
        full
    } else {
        format!("{name} · {count}")
    }
}

// Keep the right-hand value intact even when a device name contains wide glyphs.
fn pair(b: &mut Buffer, r: Rect, y: u16, left: &str, right: &str, colors: (Color, Color)) {
    let x = r.width.saturating_sub(right.width() as u16);
    line(
        b,
        r,
        y,
        truncate(left, x.saturating_sub(1) as usize),
        colors.0,
    );
    text(b, r, x, y, right, colors.1);
}

fn wifi(b: &mut Buffer, r: Rect, a: &App) {
    let t = &a.theme;
    let w = &a.control.wifi;
    let width = r.width as usize;
    let ssid = summary(Part::Wifi, a);
    if let Some(channel) = w.channel.filter(|_| ssid.width() + 7 <= width) {
        pair(
            b,
            r,
            0,
            &ssid,
            &format!("ch {channel}"),
            (t.bright, t.muted),
        );
    } else {
        line(b, r, 0, truncate(&ssid, width), t.bright);
    }
    let signal = w.rssi.map_or("—".into(), |v| format!("{v} dBm"));
    let tx = w.tx_mbps.map_or("—".into(), |v| format!("{v:.0}"));
    if r.height >= 4 {
        let band = w.band.as_deref().unwrap_or("—");
        if signal.width() + band.width() < width {
            pair(b, r, 1, &signal, band, (t.net, t.text));
        } else {
            line(b, r, 1, &signal, t.net);
        }
        let full = format!("TX {tx} Mbps");
        line(
            b,
            r,
            2,
            if full.width() <= width {
                full
            } else {
                format!("TX {tx}M")
            },
            t.net,
        );
    } else {
        let mut rate = format!("TX {tx} Mbps");
        let mut dbm = signal;
        if dbm.width() + rate.width() >= width {
            rate = format!("TX {tx}M");
            dbm.retain(|c| c != ' ');
        }
        if dbm.width() + rate.width() >= width {
            rate = format!("{tx}M");
        }
        if dbm.width() + rate.width() >= width {
            dbm = w.rssi.map_or("—".into(), |v| v.to_string());
        }
        if dbm.width() + rate.width() < width {
            pair(b, r, 1, &dbm, &rate, (t.net, t.text));
        } else {
            line(b, r, 1, format!("TX {tx}"), t.net);
        }
    }
    quality(b, r, if r.height >= 4 { 3 } else { 2 }, a);
}

fn quality(b: &mut Buffer, r: Rect, y: u16, a: &App) {
    let c = &a.control;
    let t = &a.theme;
    let Some(last) = c.latency.samples.back().filter(|last| {
        c.ping_error.is_none() && (a.demo.is_some() || c.probe_time() - last.at < 5.)
    }) else {
        line(
            b,
            r,
            y,
            if c.ping_error.is_some() {
                "Ping N/A"
            } else {
                "Ping…"
            },
            t.muted,
        );
        return;
    };
    let loss = c.latency.loss().unwrap_or_default();
    let ms = last.ms;
    let mut ping = ms.map_or("Timeout".into(), |v| format!("{v:.1} ms"));
    let mut missed = format!("{loss:.1}% loss");
    if ping.len() + missed.len() >= r.width as usize {
        ping = ms.map_or("—".into(), |v| format!("{v:.0}ms"));
        missed = format!("{loss:.0}% loss");
    }
    if ping.width() + missed.width() >= r.width as usize {
        missed = format!("{loss:.0}%");
    }
    if ping.width() + missed.width() >= r.width as usize {
        ping = ping.trim_end_matches("ms").into();
    }
    pair(
        b,
        r,
        y,
        &ping,
        &missed,
        (
            if ms.is_some() { t.text } else { t.warn },
            if loss > 0. { t.warn } else { t.net },
        ),
    );
}

fn level(value: Option<u8>, t: &Theme) -> (String, Color) {
    match value {
        Some(v) => (
            format!("{v}%"),
            match v {
                0..=10 => t.crit,
                11..=25 => t.warn,
                _ => t.battery,
            },
        ),
        None => ("—".into(), t.muted),
    }
}

fn split_battery(d: &Device) -> bool {
    d.left.is_some()
        || d.right.is_some()
        || d.case.is_some()
        || (d.battery.is_none() && d.name.to_ascii_lowercase().contains("airpods"))
}

fn device_row(b: &mut Buffer, r: Rect, y: u16, d: &Device, t: &Theme) {
    // Without a reported overall value, the first earbud to run out limits stereo use.
    let overall = d
        .battery
        .or_else(|| d.left.into_iter().chain(d.right).min());
    let (value, color) = level(overall, t);
    let available = (r.width as usize).saturating_sub(value.width() + 1);
    let name = if d.name.width() <= available {
        &d.name
    } else if d.name.contains("AirPods") {
        if available >= 7 { "AirPods" } else { "Pods" }
    } else if d.name.starts_with("Keychron ") {
        d.name.split_whitespace().nth(1).unwrap_or(&d.name)
    } else if d.name == "MX Master 3S" {
        if available >= 9 { "MX Master" } else { "MX 3S" }
    } else {
        &d.name
    };
    pair(b, r, y, name, &value, (t.text, color));
}

fn earbuds(b: &mut Buffer, r: Rect, d: &Device, t: &Theme) {
    line(b, r, 0, truncate(&d.name, r.width as usize), t.bright);
    let (left, lc) = level(d.left, t);
    let (right, rc) = level(d.right, t);
    let (case, cc) = level(d.case, t);
    let gap = if r.width >= 13 { " " } else { "" };
    pair(
        b,
        r,
        1,
        &format!("L{gap}{left}"),
        &format!("R{gap}{right}"),
        (lc, rc),
    );
    pair(b, r, 2, "Case", &case, (t.muted, cc));
}

fn bluetooth(b: &mut Buffer, r: Rect, a: &App) {
    let c = &a.control;
    let t = &a.theme;
    let (pods, single): (Vec<_>, Vec<_>) = c
        .bluetooth
        .connected()
        .partition(|d| r.height >= 3 && r.width >= 11 && split_battery(d));
    let rows = r.height as usize;
    let pages = pods.len() + single.len().div_ceil(rows);
    if pages == 0 {
        let status = if c.bluetooth.powered == Some(false) {
            "Off"
        } else {
            "No devices"
        };
        line(b, r, 0, truncate(status, r.width as usize), t.muted);
        return;
    }
    let index = (c.bluetooth_since.elapsed().as_secs() / 3) as usize % pages;
    if let Some(device) = pods.get(index) {
        earbuds(b, r, device, t);
    } else {
        let first = (index - pods.len()) * rows;
        for (y, d) in single.iter().skip(first).take(rows).enumerate() {
            device_row(b, r, y as u16, d, t);
        }
    }
}

pub(crate) fn details(b: &mut Buffer, r: Rect, p: Part, a: &App) {
    let t = &a.theme;
    line(
        b,
        r,
        0,
        truncate(&summary(p, a), r.width as usize),
        t.bright,
    );
    if unavailable(p, a).is_some() {
        return;
    }
    if p == Part::Bluetooth {
        let mut y = 2;
        for d in a.control.bluetooth.connected() {
            if split_battery(d) && y + 3 <= r.height {
                earbuds(b, row(r, y, 3), d, t);
                y += 3;
            } else {
                device_row(b, r, y, d, t);
                y += 1;
            }
        }
    } else {
        let w = &a.control.wifi;
        let stats = a.control.latency.stats();
        line(
            b,
            r,
            2,
            format!("{} · {}", w.interface, w.band.as_deref().unwrap_or("—")),
            t.net,
        );
        if let Some(rssi) = w.rssi {
            line(b, r, 3, format!("Signal  {rssi} dBm"), t.text);
        }
        if let Some(rate) = w.tx_mbps {
            line(b, r, 4, format!("TX      {rate:.0} Mbps"), t.text);
        }
        line(
            b,
            r,
            6,
            format!("1.1.1.1 · {} probes", a.control.latency.samples.len()),
            t.muted,
        );
        quality(b, r, 7, a);
        if let Some(jitter) = stats.jitter {
            line(b, r, 8, format!("Jitter  {jitter:.1} ms"), t.muted);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, control::Ping};
    use std::time::{Duration, Instant};

    #[test]
    fn battery_pages_keep_earbuds_together_and_skip_disconnected_devices() {
        let mut app = App::new(Config::default(), Some("balanced".into()));
        app.control.bluetooth.devices.push(Device {
            connected: true,
            name: "Unknown".into(),
            ..Device::default()
        });
        let page = |app: &mut App, width, height, seconds| {
            let r = Rect::new(0, 0, width, height);
            let mut b = Buffer::empty(r);
            app.control.bluetooth_since = Instant::now() - Duration::from_secs(seconds);
            bluetooth(&mut b, r, app);
            (0..height)
                .map(|y| {
                    (0..width)
                        .map(|x| b[(x, y)].symbol())
                        .collect::<String>()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect::<Vec<_>>()
        };
        let first = page(&mut app, 21, 3, 0);
        assert_eq!(first, ["AirPods Pro", "L 94% R 96%", "Case 68%"]);
        assert_eq!(page(&mut app, 21, 3, 2), first);
        assert_eq!(
            page(&mut app, 21, 3, 3),
            ["Keychron K8 Pro 58%", "MX Master 3S 76%", "Unknown —"]
        );
        assert_eq!(page(&mut app, 21, 3, 6), first);
        assert_eq!(
            page(&mut app, 21, 2, 0),
            ["AirPods Pro 94%", "Keychron K8 Pro 58%"]
        );
        app.control.bluetooth.devices[0].battery = Some(50);
        assert_eq!(page(&mut app, 21, 2, 3), ["MX Master 3S 76%", "Unknown —"]);
        assert_eq!(page(&mut app, 9, 3, 0)[0], "Pods 50%");
    }

    #[test]
    fn wifi_uses_latest_probe_and_shows_loss_even_on_timeout() {
        let mut app = App::new(Config::default(), Some("balanced".into()));
        app.control.latency.samples.clear();
        let r = Rect::new(0, 0, 23, 4);
        let mut b = Buffer::empty(r);
        for (ms, expected, loss) in [
            (Some(11.), "11.0 ms", "0.0%"),
            (None, "Timeout", "50.0%"),
            (Some(32.), "32.0 ms", "33.3%"),
        ] {
            app.control.latency.push(Ping {
                at: 0.,
                ms,
                loaded: false,
            });
            b.reset();
            wifi(&mut b, r, &app);
            let value = (0..r.width).map(|x| b[(x, 3)].symbol()).collect::<String>();
            assert!(value.contains(expected) && value.contains(loss), "{value}");
        }
    }
}
