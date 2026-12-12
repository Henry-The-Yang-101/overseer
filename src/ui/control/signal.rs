//! Signal strength lights the beacon. Each ICMP reply makes one wave on the lake.
use super::{
    App, BrailleGrid, Buffer, Motion, Rect, Tab, Theme, blend, frame, phase, row, text, value,
};
use std::f32::consts::TAU;

const SHORE: f32 = 0.59;
const BASE: f32 = 0.68;
const TIP: f32 = 0.24;

pub(super) fn draw(b: &mut Buffer, r: Rect, a: &App) {
    let t = &a.theme;
    let w = &a.control.wifi;
    let status = match w.status.as_str() {
        "" if a.control.errors[Tab::Wifi.index()].is_some() => "Unavailable",
        "" => "Acquiring",
        "Not associated" if r.width <= 26 => "No network",
        "Wi-Fi interface unavailable" => "Unavailable",
        s => s,
    };
    let title = if r.width >= 36 {
        "WI-FI / SIGNAL"
    } else {
        "WI-FI"
    };
    let v = frame(b, r, title, status, false, t);
    if v.is_empty() {
        return;
    }
    let canvas = row(v, 0, v.height - 1);
    let time = if w.connected { phase(a) } else { 0. };
    let ascii = a.cfg.ui.glyphs == "ascii";
    landscape(b, canvas, t, time, w.connected, ascii);
    let mut grid = BrailleGrid::new(canvas.width, canvas.height);
    let width = canvas.width as f32 * 2. - 1.;
    let height = canvas.height as f32 * 4. - 1.;
    if w.connected {
        ripples(&mut grid, width, height, a, time);
    }
    beacon(&mut grid, width, height, a, time);
    grid.flush(canvas, b, ascii);

    let y = v.height - 1;
    let rssi = w
        .rssi
        .map_or_else(|| "RSSI —".into(), |s| format!("{s} dBm"));
    let rate = value(w.tx_mbps, |s| format!("{s:.0} Mb/s"));
    text(b, v, 0, y, rssi, t.bright);
    let x = v.width.saturating_sub(rate.chars().count() as u16);
    if x >= 15 {
        text(b, v, x - 5, y, "Link", t.muted);
    }
    text(b, v, x, y, rate, t.text);
    if v.width >= 54 && w.connected {
        let key = "One ripple per ping reply";
        text(b, v, (v.width - key.len() as u16) / 2, y, key, t.muted);
    }
}

// Interpolate a pair of fixed ridge lines so resizing preserves the silhouette.
fn ridge(x: f32, peaks: &[f32]) -> f32 {
    let u = x * (peaks.len() - 1) as f32;
    let i = u as usize;
    peaks[i] + (peaks[i + 1] - peaks[i]) * u.fract()
}

fn landscape(b: &mut Buffer, r: Rect, t: &Theme, time: f32, online: bool, ascii: bool) {
    let sky = if online { t.gpu } else { t.wire };
    let light = if online { t.accent } else { t.wire };
    let dusk = blend(sky, t.ane, if online { 0.48 } else { 0. });
    let foothills = blend(t.void, t.wire, 0.18);
    let peaks = blend(t.panel, sky, 0.11);
    for x in 0..r.width {
        let u = (x as f32 + 0.5) / r.width as f32;
        let dx = (2. * u - 1.).abs();
        let far = ridge(
            u,
            &[
                0.38, 0.27, 0.39, 0.34, 0.46, 0.49, 0.55, 0.47, 0.43, 0.31, 0.36, 0.22, 0.32,
            ],
        );
        let near = ridge(
            u,
            &[
                0.33, 0.44, 0.41, 0.52, 0.54, 0.60, 0.55, 0.49, 0.51, 0.39, 0.42,
            ],
        );
        for y in 0..r.height {
            let v = (y as f32 + 0.5) / r.height as f32;
            let cell = &mut b[(r.x + x, r.y + y)];
            if v >= SHORE {
                let depth = (v - SHORE) / (1. - SHORE);
                let shimmer = (v * 82. + time * 2.3 + u * 13.).sin();
                let reflection = (1. - dx / (0.08 + depth * 0.22)).max(0.);
                let glow = (0.32 + 0.16 * shimmer) * reflection * (1. - depth * 0.6);
                let water = blend(t.panel, sky, (0.32 - dx * 0.19) * (1. - depth).powi(2));
                cell.set_bg(blend(water, light, glow));
                continue;
            }
            let horizon = v / SHORE;
            let bg = blend(t.panel, blend(sky, dusk, horizon), 0.56 * horizon);
            let halo = (1. - dx * 2.5 - (v - TIP).abs() * 3.).max(0.);
            let bg = blend(bg, light, 0.36 * halo.powi(2));
            // Blend partial cells along the ridges, including in ASCII mode.
            let coverage = |edge: f32| (v - edge) * r.height as f32 + 0.5;
            let bg = blend(bg, peaks, coverage(far));
            cell.set_bg(blend(bg, foothills, coverage(near)));
            let seed = (17 + u32::from(x) + 997 * u32::from(y)).wrapping_mul(0x9e3779b9);
            if dx > 0.30 && v < far && (seed ^ (seed >> 16)).is_multiple_of(37) {
                cell.set_char(if ascii { '.' } else { '·' }).set_fg(t.text);
            }
        }
    }
}

fn ripples(g: &mut BrailleGrid, width: f32, height: f32, a: &App, time: f32) {
    let t = &a.theme;
    let samples = &a.control.latency.samples;
    let Some(last) = samples.back() else { return };
    let now = if a.motion != Motion::Full {
        last.at + 0.55
    } else if a.demo.is_some() {
        last.at + time.fract() as f64
    } else {
        a.control.probe_time()
    };
    // Leave vertical space between wave fronts even on very short screens.
    let duration = (height / 15.).clamp(1., 3.8);
    for p in samples.iter().rev() {
        let age = (now - p.at) as f32 / duration;
        if age >= 1. {
            break;
        }
        if p.ms.is_none() {
            continue;
        }
        // Shift expanding ellipses toward the viewer to foreshorten the far bank.
        let radius = width * 0.60 * age;
        let steps = (radius.max(height * age * 0.22) * TAU).ceil().max(1.) as usize;
        for i in 0..steps {
            let (sin, cos) = (TAU * i as f32 / steps as f32).sin_cos();
            if sin < 0. && (height < 24. || radius * cos.abs() < height * 0.14) {
                continue;
            }
            let x = width * 0.5 + radius * cos;
            let y = height * (BASE + age * (0.14 + 0.22 * sin));
            let fade = (1. - age.powi(3)) * (0.70 + 0.30 * sin);
            let color = blend(t.wire, if p.loaded { t.warn } else { t.accent }, fade);
            g.set(x.round() as i32, y.round() as i32, color);
        }
    }
}

fn beacon(g: &mut BrailleGrid, w: f32, h: f32, a: &App, time: f32) {
    let t = &a.theme;
    let wifi = &a.control.wifi;
    let bars = match wifi.rssi.filter(|_| wifi.connected) {
        Some(-55..) => 4,
        Some(-65..) => 3,
        Some(-75..) => 2,
        Some(_) => 1,
        None => 0,
    };
    let (cx, tip, base) = (w * 0.5, h * TIP, h * BASE);
    let aspect = a.cell_aspect / 2.;
    let scale = (h * aspect).min(w * 0.72);
    // Spread the arcs horizontally when four circular arcs would share cells.
    let spread = scale.max(46.).min(w * 0.80);
    let steel = if wifi.connected { t.bright } else { t.muted };
    let foot = (scale * 0.10).max(1.5);
    let point = |side: f32, depth: f32| (cx + side * foot * depth, tip + (base - tip) * depth);
    let braces = (h / 11.).clamp(1., 5.) as usize;
    for side in [-1., 1.] {
        for i in 1..braces {
            let d = i as f32 / braces as f32;
            g.line(
                point(side, d),
                point(-side, (i + 1) as f32 / braces as f32),
                t.muted,
            );
        }
        g.line((cx, tip), point(side, 1.), steel);
        for ring in 1..=4 {
            let pulse = (time * 3.8 - ring as f32 * 1.25).cos();
            let color = if ring <= bars {
                blend(t.accent, t.bright, 0.48 + 0.48 * pulse)
            } else {
                t.wire
            };
            let radius = spread * (0.04 + 0.065 * ring as f32);
            let vertical = radius * scale / spread / aspect;
            let steps = (radius * 2.).ceil().max(1.) as usize;
            for i in 0..=steps {
                let angle = (i as f32 / steps as f32 - 0.5) * 1.50;
                let x = cx + side * radius * angle.cos();
                let y = tip + vertical * angle.sin();
                g.set(x.round() as i32, y.round() as i32, color);
            }
        }
    }
    g.line((cx - foot * 1.4, base), (cx + foot * 1.4, base), steel);
    let bulb = (scale * 0.035).max(1.);
    for i in 0..=bulb.ceil() as usize {
        g.circle(cx, tip, (i as f32).min(bulb), steel);
    }
}

#[test]
fn only_replies_disturb_the_water_and_reduced_motion_holds_still() {
    use crate::control::Ping;
    let render = |a: &App| {
        let area = Rect::new(0, 0, 64, 18);
        let mut b = Buffer::empty(area);
        draw(&mut b, area, a);
        b
    };
    let mut a = App::new(Default::default(), None);
    a.motion = Motion::Reduced;
    a.control.wifi.connected = true;
    a.control.wifi.rssi = Some(-54);
    let still = render(&a);
    a.control.latency.push(Ping {
        at: 1.,
        ms: None,
        loaded: false,
    });
    assert_eq!(render(&a), still);
    a.control.latency.push(Ping {
        at: 2.,
        ms: Some(16.),
        loaded: false,
    });
    let reply = render(&a);
    assert_ne!(reply, still);
    a.started -= std::time::Duration::from_secs(1);
    assert_eq!(render(&a), reply);
    a.control.wifi.connected = false;
    let offline = render(&a);
    a.control.latency.samples.clear();
    assert_eq!(render(&a), offline);
}
