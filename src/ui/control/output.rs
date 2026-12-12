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
    let visual = row(panel, 0, controls - u16::from(controls >= 7));
    visualizer(b, visual, a, muted);
    fader(b, row(panel, controls, 1), a, volume, muted);
}

fn fader(b: &mut Buffer, r: Rect, a: &mut App, volume: Option<f32>, muted: bool) {
    let ascii = a.cfg.ui.glyphs == "ascii";
    let capture = a.cfg.teardown.audio_enabled;
    let mut end = r.width;
    if r.width >= 44 {
        let (space, label) = match (r.width >= 58, capture) {
            (true, true) => (17, "[e capture on]"),
            (true, false) => (17, "[e capture off]"),
            (false, true) => (9, "[e on]"),
            (false, false) => (9, "[e off]"),
        };
        button(b, r, end - label.len() as u16, 0, label, C::Capture, a);
        end -= space;
    }
    let compact = r.width < 40;
    let mute = match (compact, muted) {
        (true, _) => "[m]",
        (false, true) => "[unmute]",
        (false, false) => "[ mute ]",
    };
    end -= mute.len() as u16;
    button(b, r, end, 0, mute, C::Mute, a);
    end -= 6;
    button(
        b,
        r,
        0,
        0,
        if ascii { "[-]" } else { "[−]" },
        C::Volume(-1),
        a,
    );
    button(b, r, end - 4, 0, "[+]", C::Volume(1), a);
    let t = &a.theme;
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
    energy: [f32; 2],
}

impl Scene<'_> {
    fn hue(&self, x: f32) -> Color {
        let t = self.theme;
        let mix = (x / self.radius * 0.34 + 0.5).clamp(0., 1.);
        blend(blend(t.cpu, t.accent, 0.55), blend(t.gpu, t.ane, 0.46), mix)
    }

    fn level(&self, x: f32) -> f32 {
        let mix = (x / self.radius + 0.5).clamp(0., 1.);
        self.energy[0] * (1. - mix) + self.energy[1] * mix
    }

    // The halo uses cell backgrounds, leaving all eight dots free for fine lines.
    fn halo(&self, b: &mut Buffer, r: Rect, ascii: bool) {
        let t = self.theme;
        for x in 0..r.width {
            let dx = (x as f32 * 2. + 0.5 - self.cx) / self.aspect;
            let color = self.hue(dx);
            let level = self.level(dx);
            for y in 0..r.height {
                let dy = y as f32 * 4. + 1.5 - self.cy;
                let d = dx.hypot(dy) / self.radius;
                let cell = &mut b[(r.x + x, r.y + y)];
                if d < 0.70 {
                    cell.set_bg(t.void);
                    continue;
                }
                let coverage = ((d - 0.7) * 2.8).clamp(0., 1.);
                let halo = (0.32 + 0.32 * level) / (1. + ((d - 1.) * 4.4).powi(2));
                let glow = 0.14 / (1. + (dy / 3.).powi(2));
                let air = blend(t.panel, color, halo + glow);
                cell.set_bg(blend(t.void, air, coverage));
                let seed = (u32::from(y) * 997 + u32::from(x) + 83).wrapping_mul(0x9e3779b9);
                let seed = seed ^ (seed >> 16);
                if d > 1.45 && seed.is_multiple_of(27) {
                    let light = 0.47 + 0.26 * (seed as u8 as f32 + self.time * 1.7).sin();
                    cell.set_char(if ascii {
                        '.'
                    } else if seed.is_multiple_of(7) {
                        '✦'
                    } else {
                        '·'
                    })
                    .set_fg(blend(t.panel, t.bright, light));
                }
            }
        }
    }

    // Expanding pressure waves pick up the colour and energy of each channel.
    fn ripples(&self, grid: &mut BrailleGrid) {
        if self.radius < 8. {
            return;
        }
        let steps = self.radius.ceil() as usize;
        for (side, &level) in self.energy.iter().enumerate() {
            if level < 0.01 {
                continue;
            }
            let sign = if side == 0 { -1. } else { 1. };
            let hue = self.hue(sign * self.radius);
            for i in 0..2 {
                let age = (self.time * 1.25 + i as f32 * 0.5).fract();
                let radius = self.radius * (1.08 + age * 0.5);
                let strength = (age * TAU * 0.5).sin() * level.sqrt();
                for j in 0..=steps {
                    let u = j as f32 / steps as f32 * 2. - 1.;
                    let (sin, cos) = (u * 0.8).sin_cos();
                    let intensity = strength * (1. - u * u);
                    if intensity < 0.07 {
                        continue;
                    }
                    let ink = blend(self.theme.wire, hue, 0.16 + intensity);
                    grid.set(
                        (self.cx + sign * radius * self.aspect * cos).round() as i32,
                        (self.cy + radius * sin).round() as i32,
                        ink,
                    );
                }
            }
        }
    }

    fn waves(&self, grid: &mut BrailleGrid, a: &App) {
        let history = &a.meter.trail;
        let start = self.radius * self.aspect * 0.96;
        let width = self.cx - start;
        let lines = (self.cy / 6.).round().clamp(2., 7.) as usize;
        for side in 0..2 {
            let sign = if side == 0 { -1. } else { 1. };
            let color = self.hue(sign * 2. * self.radius);
            let mut prev = [None; 7];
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
                    self.energy[side]
                };
                let x = self.cx + sign * (start + u * width);
                let taper = (u * TAU * 0.5).sin().max(0.).sqrt();
                let envelope = level.sqrt() * taper;
                let offset = (age - self.time) * 5.35 + side as f32 * 1.3;
                for (j, last) in prev.iter_mut().enumerate().take(lines) {
                    let depth = j as f32 / (lines - 1) as f32;
                    let wave = (offset + depth * 2.5).sin() * 0.84
                        + (offset * 2.3 - depth * 2.).cos() * 0.16;
                    let y = self.cy + self.cy * 0.88 * envelope * wave;
                    let ink = blend(
                        self.theme.wire,
                        blend(color, self.theme.bright, depth.powi(5) * 0.45),
                        (0.4 + 0.75 * depth) * (0.60 + envelope),
                    );
                    if let Some(p) = *last {
                        grid.line(p, (x, y), ink);
                    }
                    *last = Some((x, y));
                }
            }
        }
    }
}

fn visualizer(b: &mut Buffer, r: Rect, a: &App, muted: bool) {
    let sample = if muted || !a.cfg.teardown.audio_enabled {
        None
    } else {
        a.meter
            .trail
            .back()
            .map(|(_, sample)| *sample)
            .or_else(|| Stereo::measure(&crate::ui::audio::frame(a)))
    };
    let signal = sample.unwrap_or_default();
    // Leave the meters a dedicated row if they would meet the speaker rim.
    let inset = u16::from(r.width < 38 && r.height >= 5);
    let stage = row(r, inset, r.height - inset);
    let aspect = a.cell_aspect.clamp(1., 3.) * 0.5;
    let cx = stage.width as f32 - 0.5;
    let cy = stage.height as f32 * 2. - 0.5;
    let radius = (cy * 0.96).min(cx * 0.37 / aspect);
    let scene = Scene {
        theme: &a.theme,
        time: phase(a),
        cx,
        cy,
        aspect,
        radius,
        energy: signal.levels,
    };
    let ascii = a.cfg.ui.glyphs == "ascii";
    let mut grid = BrailleGrid::new(stage.width, stage.height);
    scene.halo(b, stage, ascii);
    if sample.is_some() {
        scene.ripples(&mut grid);
        scene.waves(&mut grid, a);
    }
    grid.flush(stage, b, ascii);
    scene.speaker(b, stage, a, signal.drive);
    if let Some(stereo) = sample {
        if r.height >= 5 {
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
        }
    } else {
        let compact = inset == 0 && r.width < 50;
        let status = match (muted, a.cfg.teardown.audio_enabled, compact) {
            (true, _, _) => "Muted",
            (_, true, true) => "No samples\ne off/on",
            (_, true, false) => "No samples · e off/on",
            (_, false, true) => "Capture off\ne enable",
            (_, false, false) => "Capture off · e enable",
        };
        for (y, line) in status.lines().enumerate() {
            text(b, r, 0, y as u16, line, a.theme.muted);
        }
    }
}
