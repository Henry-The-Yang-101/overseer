use super::kit::*;
use crate::{
    app::{App, Part},
    audio::Frame,
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    widgets::{Block, BorderType, Clear, Widget},
};
#[derive(Default)]
pub(crate) struct Meter {
    pub dt: f32,
    pub power: Option<f32>,
    pub trail: std::collections::VecDeque<(std::time::Instant, Stereo)>,
    levels: std::cell::RefCell<Vec<Bar>>,
    sides: [std::cell::RefCell<Vec<f32>>; 2],
}
#[derive(Default, Clone, Copy)]
struct Bar {
    height: f32,
    peak: f32,
    hold: f32,
}
#[derive(Clone, Copy, Default)]
pub(crate) struct Stereo {
    pub levels: [f32; 2],
    pub peaks: [f32; 2],
    pub drive: f32,
    pub bars: [f32; 2],
    pub attack: [bool; 2],
    hold: [f32; 2],
}

impl Stereo {
    pub fn measure(frame: &Frame) -> Option<Self> {
        let [left, right, ..] = frame.channels.as_slice() else {
            return None;
        };
        // Keep the sign of the strongest transient. Mix in the latest sample
        // so sustained tones can move the cone between peaks.
        let channels = [left, right];
        let peaks = channels.map(|samples| {
            samples
                .iter()
                .copied()
                .max_by(|a, b| a.abs().total_cmp(&b.abs()))
                .unwrap_or_default()
        });
        let side = usize::from(peaks[1].abs() > peaks[0].abs());
        let latest = channels[side].last().copied().unwrap_or_default();
        let drive = (2. * peaks[side] + latest) / 3.;
        Some(Self {
            levels: [frame.level(0), frame.level(1)],
            peaks: peaks.map(f32::abs),
            bars: peaks.map(f32::abs),
            hold: [0.18; 2],
            attack: [false; 2],
            // Limit before easing so loud peaks get the same soft edge as quiet ones.
            drive: (drive * 5.).tanh(),
        })
    }
}

impl Meter {
    pub fn output(&mut self, frame: &Frame, muted: bool) {
        // Let the last trace collapse in place, even if capture goes silent
        // immediately on mute. Never bring back audio from before the mute.
        let target = if muted { 0. } else { 1. };
        let power = self.power.get_or_insert(target);
        let step = self.dt / 0.26;
        *power += (target - *power).clamp(-step, step);
        if !muted {
            self.push(frame);
        } else if *power == 0. {
            self.trail.clear();
        }
    }

    // The output visualizer draws the last second and a half of stereo energy.
    pub fn push(&mut self, frame: &Frame) {
        self.levels.get_mut().clear();
        let Some(mut stereo) = Stereo::measure(frame) else {
            self.trail.clear();
            return;
        };
        let now = std::time::Instant::now();
        while self
            .trail
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t).as_secs_f32() > 1.6)
        {
            self.trail.pop_front();
        }
        if let Some((last, previous)) = self.trail.back() {
            let dt = now.duration_since(*last).as_secs_f32();
            if dt < 0.012 {
                return;
            }
            // Keep at least 92% of each hit. Fade the carryover on slow frames
            // and let silence stop the cone immediately.
            if stereo.drive != 0. {
                let carry = (-dt / 0.013).exp().min(0.08);
                stereo.drive += (previous.drive - stereo.drive) * carry;
            }
            // Give the bar a fast release and hold just its brightest segment
            // before letting that fall at 24 dB/s alongside the readout.
            for side in 0..2 {
                let peak = stereo.peaks[side];
                stereo.bars[side] = peak.max(previous.bars[side] * (-dt / 0.085).exp());
                if peak < previous.peaks[side] {
                    let left = previous.hold[side] - dt;
                    stereo.hold[side] = left.max(0.);
                    stereo.peaks[side] =
                        peak.max(previous.peaks[side] * 10_f32.powf(1.2 * left.min(0.)));
                }
                let recent = self
                    .trail
                    .iter()
                    .rev()
                    .take_while(|(at, _)| now.duration_since(*at).as_secs_f32() < 0.24);
                let mut low = previous.levels[side];
                let mut triggered = false;
                for (at, sample) in recent {
                    triggered |= sample.attack[side];
                    if now.duration_since(*at).as_secs_f32() < 0.12 {
                        low = low.min(sample.levels[side]);
                    }
                }
                stereo.attack[side] = !triggered && stereo.levels[side] - low > 0.23;
            }
            for (level, old) in stereo.levels.iter_mut().zip(previous.levels) {
                let response = if *level > old { 0.025 } else { 0.13 };
                *level += (old - *level) * (-dt / response).exp();
            }
        }
        self.trail.push_back((now, stereo));
    }
}
impl Bar {
    fn step(&mut self, level: f32, dt: f32) {
        let response = if level > self.height { 0.022 } else { 0.18 };
        self.height += (level - self.height) * (1. - (-dt / response).exp());
        if self.height >= self.peak {
            self.peak = self.height;
            self.hold = 0.16;
        } else if self.hold > 0. {
            self.hold -= dt;
        } else {
            self.peak = (self.peak - dt * 0.85).max(self.height);
        }
    }
}

pub fn frame(a: &App) -> Frame {
    if !a.cfg.teardown.audio_enabled || a.cursor.is_some() {
        return Frame {
            status: String::new(),
            channels: vec![],
        };
    }
    if a.demo.is_some() {
        let time = if a.motion == crate::motion::Motion::Full {
            a.started.elapsed().as_secs_f32()
        } else {
            a.sample().at as f32
        };
        let channels = (0..2)
            .map(|c| {
                let envelope =
                    0.02 + 0.30 * ((time * 3. + c as f32 * 0.8).sin() * 0.5 + 0.5).powi(2);
                (0..64)
                    .map(|i| (i as f32 * 0.31 + c as f32 + time).sin() * envelope)
                    .collect()
            })
            .collect();
        Frame {
            status: "Synthetic stereo waveform · demo".into(),
            channels,
        }
    } else {
        let mut frame = a.audio.snapshot();
        if frame.channels.iter().all(Vec::is_empty) {
            frame.status.clear();
        }
        frame
    }
}
pub fn waveform(b: &mut Buffer, r: Rect, p: Part, a: &App, vertical: bool) {
    if r.is_empty() {
        return;
    }
    let frame = frame(a);
    // Missing samples share the same flat baseline as silent audio.
    let samples = frame
        .channels
        .get(usize::from(p == Part::SpeakerRight))
        .filter(|samples| !samples.is_empty())
        .map(Vec::as_slice)
        .unwrap_or(&[0.]);
    let mut g = BrailleGrid::new(r.width, r.height);
    let count = if vertical {
        r.height as usize * 4
    } else {
        r.width as usize * 2
    };
    let mut previous = None;
    for i in 0..count {
        let v = (samples[i * samples.len() / count] * 4.).clamp(-1., 1.);
        let point = if vertical {
            ((r.width as f32 * 2. - 1.) * (0.5 + v * 0.45), i as f32)
        } else {
            (i as f32, (r.height as f32 * 4. - 1.) * (0.5 - v * 0.45))
        };
        if let Some(old) = previous {
            g.line(old, point, a.theme.accent);
        }
        previous = Some(point);
    }
    g.flush(r, b, a.cfg.ui.glyphs == "ascii");
}

pub fn histogram(b: &mut Buffer, r: Rect, a: &App, frame: &Frame) {
    if r.is_empty() || frame.channels.iter().all(Vec::is_empty) {
        return;
    }
    let bars = usize::from(r.width.div_ceil(2));
    let ascii = a.cfg.ui.glyphs == "ascii";
    let blocks = ["", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
    let mut levels = a.meter.levels.borrow_mut();
    if levels.len() != bars {
        *levels = vec![Bar::default(); bars];
    }
    for (i, bar) in levels.iter_mut().enumerate() {
        let mut energy = 0.;
        let mut count = 0;
        for samples in &frame.channels {
            if samples.is_empty() {
                continue;
            }
            let start = i * samples.len() / bars;
            let end = ((i + 1) * samples.len() / bars).max(start + 1);
            energy += samples[start..end].iter().map(|v| v * v).sum::<f32>();
            count += end - start;
        }
        let level = ((energy / count as f32).sqrt() * 4.).clamp(0., 1.);
        // Give quieter audio more of the display: quarter amplitude draws a half-height bar.
        let mut height = level.sqrt();
        if a.meter.dt > 0. && a.motion == crate::motion::Motion::Full {
            bar.step(height, a.meter.dt);
            height = bar.height;
            let peak = (bar.peak * r.height as f32).round() as u16;
            if peak > 0 && peak <= r.height && bar.peak > height + 1. / r.height as f32 {
                text(
                    b,
                    r,
                    (i * 2) as u16,
                    r.height - peak,
                    if ascii { "-" } else { "▔" },
                    a.theme.bright,
                );
            }
        }
        let eighths = (height * f32::from(r.height) * 8.).round() as u32;
        for y in 0..eighths.div_ceil(8) {
            let block = if ascii {
                "#"
            } else {
                blocks[(eighths - y * 8).min(8) as usize]
            };
            text(
                b,
                r,
                (i * 2) as u16,
                r.height - 1 - y as u16,
                block,
                super::theme::blend(
                    a.theme.gpu,
                    a.theme.cpu,
                    (y as f32 / r.height as f32 * 1.3).min(1.),
                ),
            );
        }
    }
}

pub fn inspector(b: &mut Buffer, r: Rect, p: Part, a: &App) {
    Clear.render(r, b);
    let t = &a.theme;
    let rr = super::kit::frame(b, r, &p.name().to_uppercase(), "Esc close", true, t);
    line(
        b,
        rr,
        0,
        if a.cfg.teardown.audio_enabled {
            "[ Enter / e: turn capture OFF ]"
        } else {
            "[ Enter / e: turn capture ON ]"
        },
        t.accent,
    );
    line(
        b,
        rr,
        2,
        truncate(&frame(a).status, rr.width as usize),
        t.text,
    );
    line(b, rr, 4, "STEREO OUTPUT  /  4× DISPLAY GAIN", t.accent);
    let graph = row(rr, 5, rr.height.saturating_sub(9));
    waveform(b, graph, p, a, false);
    line(
        b,
        rr,
        rr.height.saturating_sub(3),
        "Includes headphones and external outputs.",
        t.muted,
    );
    line(
        b,
        rr,
        rr.height.saturating_sub(2),
        "Both channels share capture. Audio is never saved.",
        t.muted,
    );
}

/// Two centered sprites, selected directly from the current waveform's amplitude.
pub fn grille(b: &mut Buffer, r: Rect, p: Part, a: &App, frame: &Frame) -> Rect {
    let enlarged = a.motion == crate::motion::Motion::Full
        && a.cursor.is_none()
        && frame.level(usize::from(p == Part::SpeakerRight)) >= 0.03;
    let size = if enlarged { 7 } else { 5 };
    // Odd dimensions keep both sprites on exactly the same center cell.
    let width = size.min(r.width.saturating_sub(u16::from(r.width.is_multiple_of(2))));
    let height = size.min(
        r.height
            .saturating_sub(u16::from(r.height.is_multiple_of(2))),
    );
    let pill = Rect::new(
        r.x + (r.width - width) / 2,
        r.y + (r.height - height) / 2,
        width,
        height,
    );
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(a.theme.wire))
        .render(pill, b);
    if width >= 5 && height >= 5 {
        Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(a.theme.muted))
            .render(Rect::new(pill.x + 1, pill.y + 1, width - 2, height - 2), b);
    }
    pill
}

/// Mirrored amplitude bars with a bell envelope, half-width at the outer rows.
pub fn bars(b: &mut Buffer, r: Rect, p: Part, a: &App, left: bool, frame: &Frame) {
    if r.is_empty() {
        return;
    }
    let Some(samples) = frame.channels.get(usize::from(p == Part::SpeakerRight)) else {
        return;
    };
    if samples.is_empty() {
        return;
    }
    let mut levels = a.meter.sides[usize::from(left)].borrow_mut();
    levels.resize(r.height as usize, 0.);
    let half_height = r.height.saturating_sub(1) / 2;
    for y in 0..r.height {
        let start = y as usize * samples.len() / r.height as usize;
        let end = (((y + 1) as usize * samples.len() / r.height as usize).max(start + 1))
            .min(samples.len());
        let level =
            (samples[start..end].iter().map(|v| v * v).sum::<f32>() / (end - start) as f32).sqrt();
        let decay = if a.motion == crate::motion::Motion::Full && a.meter.dt > 0. {
            (-a.meter.dt / 0.13).exp()
        } else {
            0.
        };
        let level = level.max(levels[y as usize] * decay);
        levels[y as usize] = level;
        let distance = if half_height == 0 {
            0.
        } else {
            1. - y.min(r.height - 1 - y) as f32 / half_height as f32
        };
        let envelope = (-std::f32::consts::LN_2 * distance * distance).exp();
        // Limit the audio level first so loud signals retain the bell shape.
        let width = ((level * 4.).clamp(0., 1.) * envelope * r.width as f32).round() as u16;
        for x in 0..width {
            text(
                b,
                r,
                if left { r.width - 1 - x } else { x },
                y,
                if a.cfg.ui.glyphs == "ascii" {
                    "="
                } else {
                    "▬"
                },
                super::theme::blend(
                    a.theme.accent,
                    a.theme.wire,
                    x as f32 / r.width.max(1) as f32 * 0.76,
                ),
            );
        }
    }
}

#[test]
fn cone_eases_the_hit_and_stops_while_meters_still_hold_it() {
    use std::time::{Duration, Instant};

    let tick = Duration::from_millis(33);
    let mut meter = Meter::default();
    let mut frame = Frame {
        channels: vec![vec![0.25, 0.], vec![-0.75, 0.]],
        ..Frame::default()
    };
    let target = Stereo::measure(&frame).unwrap().drive;
    meter
        .trail
        .push_back((Instant::now() - tick, Stereo::default()));
    meter.push(&frame);
    let (time, hit) = meter.trail.back_mut().unwrap();
    assert!(hit.drive < 0.);
    assert!((0.90..1.).contains(&(hit.drive / target)));
    assert_eq!(hit.peaks, [0.25, 0.75]);
    assert_eq!(hit.attack, [true, true]);

    *time -= tick;
    for channel in &mut frame.channels {
        channel.fill(0.);
    }
    meter.push(&frame);
    let (_, quiet) = meter.trail.back().unwrap();
    assert_eq!(quiet.drive, 0.);
    assert!(quiet.levels[1] > 0. && quiet.bars[1] < quiet.peaks[1]);
    assert_eq!(quiet.peaks[1], 0.75);
    assert_eq!(quiet.attack, [false, false]);

    meter.dt = 0.13;
    meter.output(&frame, false);
    meter.output(&frame, true);
    assert_eq!(meter.power, Some(0.5));
    assert!(!meter.trail.is_empty());
    meter.output(&frame, true);
    assert!(meter.trail.is_empty());
    meter.output(&frame, false);
    assert_eq!(meter.trail.back().unwrap().1.peaks, [0., 0.]);
}
