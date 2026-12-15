//! The waves on either side of the speaker carry the left and right channel envelopes.
//! New peaks leave the rim and travel toward the edges of the panel.
mod speaker;

use super::{
    App, BrailleGrid, Buffer, C, Color, Rect, TAU, Theme, blend, button, frame, phase, row, text,
    truncate,
};
use crate::ui::audio::Stereo;

pub(super) fn draw(b: &mut Buffer, area: Rect, a: &mut App) {
    let device = a.control.sound.output();
    let name = device.map_or("No output available", |d| d.name.as_str());
    let volume = device.and_then(|d| d.volume);
    let muted = device.and_then(|d| d.muted) == Some(true);
    let title = truncate(name, area.width.saturating_sub(21) as usize);
    let panel = frame(b, area, "SYSTEM OUTPUT", &title, false, &a.theme);
    let controls = panel.height - 1;
    let visual = row(panel, 0, controls - u16::from(controls >= 10));
    visualizer(b, visual, a, muted);
    fader(b, row(panel, controls, 1), a, volume, muted);
}

fn fader(b: &mut Buffer, r: Rect, a: &mut App, volume: Option<f32>, muted: bool) {
    let ascii = a.cfg.ui.glyphs == "ascii";
    let capture = a.cfg.teardown.audio_enabled;
    let light = match (capture, ascii) {
        (true, false) => "● Capture",
        (false, false) => "○ Capture off",
        (true, true) => "* Capture",
        (false, true) => "o Capture off",
    };
    let capture_x = r.width - light.chars().count() as u16;
    button(b, r, capture_x, 0, light, C::Capture, a);
    let end = r.width - 29;
    let mute = match (muted, ascii) {
        (true, false) => "● Muted",
        (true, true) => "* Muted",
        _ => "  Mute ",
    };
    button(b, r, end + 6, 0, mute, C::Mute, a);
    button(
        b,
        r,
        0,
        0,
        if ascii { " - " } else { " − " },
        C::Volume(-1),
        a,
    );
    button(b, r, end - 4, 0, " + ", C::Volume(1), a);
    let t = &a.theme;
    text(
        b,
        r,
        capture_x,
        0,
        light,
        if capture { t.cpu } else { t.muted },
    );
    if muted {
        text(b, r, end + 6, 0, mute, t.warn);
    }
    let label = volume.map_or_else(|| "   —".into(), |v| format!("{:>3.0}%", v * 100.));
    text(b, r, end, 0, label, if muted { t.muted } else { t.bright });
    let span = end - 10;
    let knob = volume.map(|v| (v.clamp(0., 1.) * span as f32).round() as u16);
    for x in 0..=span {
        let fraction = x as f32 / knob.unwrap_or(span).max(1) as f32;
        let color = blend(t.cpu, t.gpu, fraction);
        let tick = (1..4).any(|i| x == (span * i + 2) / 4);
        let (glyph, ink) = if Some(x) == knob {
            (
                if ascii { "O" } else { "●" },
                if muted { t.warn } else { t.bright },
            )
        } else if knob.is_some_and(|k| x < k) {
            (
                if ascii { "=" } else { "━" },
                if muted { t.muted } else { color },
            )
        } else if tick {
            (if ascii { "|" } else { "┼" }, t.muted)
        } else {
            (if ascii { "-" } else { "─" }, t.wire)
        };
        let light = knob.map_or(0., |k| (1. - k.abs_diff(x) as f32 / 3.).max(0.));
        b[(r.x + 4 + x, r.y)]
            .set_symbol(glyph)
            .set_fg(ink)
            .set_bg(blend(t.panel, color, if muted { 0. } else { light * 0.25 }));
    }
}

struct Scene<'a> {
    theme: &'a Theme,
    time: f32,
    cx: f32,
    cy: f32,
    aspect: f32,
    radius: f32,
    signal: Stereo,
    power: f32,
}

impl Scene<'_> {
    fn hue(&self, x: f32) -> Color {
        let t = self.theme;
        let mix = (x / self.radius * 0.34 + 0.5).clamp(0., 1.);
        let hue = blend(blend(t.cpu, t.accent, 0.55), blend(t.gpu, t.ane, 0.46), mix);
        blend(t.muted, hue, self.power)
    }

    fn level(&self, x: f32) -> f32 {
        let mix = (x / self.radius + 0.5).clamp(0., 1.);
        let [left, right] = self.signal.levels;
        (left * (1. - mix) + right * mix) * self.power
    }

    fn halo(&self, b: &mut Buffer, r: Rect) {
        let t = self.theme;
        for x in 0..r.width {
            let dx = (x as f32 * 2. + 0.5 - self.cx) / self.aspect;
            if dx.abs() > self.radius * 2.6 {
                continue;
            }
            let color = self.hue(dx);
            let strength = 0.035 + 0.11 * self.power + 0.22 * self.level(dx);
            for y in 0..r.height {
                let dy = y as f32 * 4. + 1.5 - self.cy;
                let d = dx.hypot(dy / 0.92) / self.radius;
                let halo = strength / (1. + ((d - 1.06) * 5.).powi(2));
                b[(r.x + x, r.y + y)].set_bg(blend(t.panel, color, halo));
            }
        }
    }

    // Each rising edge launches a short-lived arc on its own side.
    fn ripples(&self, grid: &mut BrailleGrid, a: &App) {
        if self.radius < 8. || self.power == 0. {
            return;
        }
        let steps = self.radius.ceil() as usize;
        for (at, sample) in a.meter.trail.iter().rev() {
            let age = at.elapsed().as_secs_f32() / 0.46;
            if age >= 1. {
                break;
            }
            for side in 0..2 {
                if !sample.attack[side] {
                    continue;
                }
                let sign = if side == 0 { -1. } else { 1. };
                let hue = self.hue(sign * self.radius);
                let radius = self.radius * (1.39 + age * 0.74);
                let strength = (1. - age).powi(2) * self.power * sample.levels[side].sqrt();
                for j in 0..=steps {
                    let u = j as f32 / steps as f32 * 2. - 1.;
                    let (sin, cos) = (u * 0.75).sin_cos();
                    let ink = blend(self.theme.panel, hue, strength * (1. - u * u));
                    grid.set(
                        (self.cx + sign * radius * self.aspect * cos).round() as i32,
                        (self.cy + radius * sin * 0.9).round() as i32,
                        ink,
                    );
                }
            }
        }
    }

    fn waves(&self, b: &mut Buffer, r: Rect, grid: &mut BrailleGrid, a: &App) {
        let history = &a.meter.trail;
        let start = self.radius * self.aspect * 1.36;
        let width = self.cx - start;
        for side in 0..2 {
            let sign = if side == 0 { -1. } else { 1. };
            let color = self.hue(sign * 2. * self.radius);
            let mut prev = [None; 3];
            let mut index = history.len().saturating_sub(1);
            for i in 0..=width.ceil() as usize {
                let u = (i as f32 / width).min(1.);
                let age = 1.5 * u;
                let level = if let Some((now, _)) = history.back() {
                    let at = |i: usize| now.duration_since(history[i].0).as_secs_f32();
                    while index > 0 && at(index - 1) <= age {
                        index -= 1;
                    }
                    let recent = history[index].1.levels[side];
                    if index == 0 {
                        recent
                    } else {
                        let f = (age - at(index)) / (at(index - 1) - at(index));
                        recent + (history[index - 1].1.levels[side] - recent) * f
                    }
                } else {
                    self.signal.levels[side]
                };
                let x = self.cx + sign * (start + u * width);
                let envelope = level.sqrt() * (u * TAU * 0.5).sin().max(0.).sqrt() * self.power;
                let offset = (age - self.time) * 6.4 + side as f32 * 1.3;
                let fade = 1. - u.powi(3);
                for (j, last) in prev.iter_mut().enumerate() {
                    let delay = (2 - j) as f32 * 0.52;
                    let phase = offset + delay;
                    let wave = phase.sin() * 0.76 + (phase * 2.35).cos() * 0.24;
                    let y = self.cy + self.cy * 0.79 * envelope * wave;
                    let strength = [0.21, 0.43, 1.][j] * fade * (0.18 + 0.82 * self.power);
                    let ink = blend(
                        self.theme.panel,
                        if j == 2 {
                            blend(color, self.theme.bright, 0.3)
                        } else {
                            color
                        },
                        strength,
                    );
                    if let Some(p) = *last {
                        grid.line(p, (x, y), ink);
                    }
                    *last = Some((x, y));
                    if j == 2 && i % 2 == 0 {
                        let col = x as u16 / 2;
                        let row = y as u16 / 4;
                        for yy in row.saturating_sub(2)..=(row + 2).min(r.height - 1) {
                            let d = (yy as f32 * 4. + 1.5 - y) / 3.6;
                            let light = 0.18 * envelope * fade / (1. + d * d);
                            let cell = &mut b[(r.x + col, r.y + yy)];
                            cell.set_bg(blend(cell.bg, color, light));
                        }
                    }
                }
            }
        }
    }
}

fn visualizer(b: &mut Buffer, r: Rect, a: &App, muted: bool) {
    let capture = a.cfg.teardown.audio_enabled;
    let power = a.meter.power.unwrap_or(if muted { 0. } else { 1. });
    let sample = if !capture || power == 0. {
        None
    } else {
        a.meter
            .trail
            .back()
            .map(|(_, sample)| *sample)
            .or_else(|| Stereo::measure(&crate::ui::audio::frame(a)))
    };
    let aspect = a.cell_aspect.clamp(1., 3.) * 0.5;
    let cx = r.width as f32 - 0.5;
    let cy = r.height as f32 * 2. - 0.5;
    let scene = Scene {
        theme: &a.theme,
        time: phase(a),
        cx,
        cy,
        aspect,
        radius: (cy * 0.83).min(cx * 0.32 / aspect),
        signal: sample.unwrap_or_default(),
        power,
    };
    let mut grid = BrailleGrid::new(r.width, r.height);
    scene.halo(b, r);
    if sample.is_some() || (muted && capture) {
        scene.ripples(&mut grid, a);
        scene.waves(b, r, &mut grid, a);
    }
    grid.flush(r, b, a.cfg.ui.glyphs == "ascii");
    scene.speaker(b, r, a, scene.signal.drive * power);
    if let Some(stereo) = sample
        && !muted
        && r.height >= 5
    {
        let label = |v: f32| {
            if v > 0.0001 {
                format!("{:>3.0} dBFS", 20. * v.log10())
            } else {
                "  — dBFS".into()
            }
        };
        text(
            b,
            r,
            0,
            0,
            format!("L  {}", label(stereo.peaks[0])),
            scene.hue(-cx),
        );
        text(
            b,
            r,
            r.width - 11,
            0,
            format!("{}  R", label(stereo.peaks[1])),
            scene.hue(cx),
        );
    } else if capture && !muted && sample.is_none() {
        text(b, r, 0, 0, "No samples · e off/on", a.theme.muted);
    }
}
