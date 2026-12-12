//! Perspective-correct, supersampled device portraits. Each terminal cell holds
//! two independently shaded pixels, or a luminance glyph in the text modes.
use crate::{
    control::models::{Mesh, V, Vertex},
    ui::theme::{Theme, blend},
};
use ratatui::{
    buffer::Buffer,
    layout::{Position, Rect},
    style::Color,
};
use std::time::Instant;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Finish {
    #[default]
    Blocks,
    Hybrid,
    Ascii,
}
impl Finish {
    pub fn next(self) -> Self {
        match self {
            Self::Blocks => Self::Hybrid,
            Self::Hybrid => Self::Ascii,
            Self::Ascii => Self::Blocks,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Blocks => "half blocks",
            Self::Hybrid => "shaded ASCII",
            Self::Ascii => "ASCII",
        }
    }
    pub(super) fn paint(
        self,
        cell: &mut ratatui::buffer::Cell,
        upper: Color,
        bottom: Color,
        theme: &Theme,
    ) {
        if self == Finish::Blocks {
            cell.set_char('▀').set_fg(upper).set_bg(bottom);
        } else {
            let avg = blend(upper, bottom, 0.5);
            let luminance = channels(avg).dot(V(0.25, 0.62, 0.13));
            let ramp = b".:;~=+*xo#%@$";
            cell.set_char(ramp[((luminance / 19.) as usize).min(ramp.len() - 1)] as char)
                .set_fg(blend(avg, theme.bright, 0.16));
            if self == Finish::Hybrid {
                cell.set_bg(blend(theme.panel, avg, 0.55));
            }
        }
    }
}
#[derive(Default)]
pub struct View {
    pub area: Rect,
    pub finish: Finish,
    drag: Option<Position>,
    manual: Option<(f32, f32)>,
    pose: (f32, f32),
    cache: Option<(Pose, Buffer)>,
    fold: Option<(Instant, f32, bool)>,
}
impl View {
    pub fn reset(&mut self) {
        *self = Self {
            finish: self.finish,
            ..Default::default()
        };
    }
    pub fn start_drag(&mut self, pos: Position) {
        self.drag = Some(pos);
    }
    pub fn end_drag(&mut self) {
        self.drag = None;
    }
    pub fn drag(&mut self, p: Position) -> bool {
        let Some(old) = self.drag else { return false };
        self.rotate(
            (p.x as f32 - old.x as f32) * 0.056,
            (p.y as f32 - old.y as f32) * 0.085,
        );
        self.drag = Some(p);
        true
    }
    pub fn rotate(&mut self, dx: f32, dy: f32) {
        let (x, y) = self.manual.unwrap_or(self.pose);
        self.manual = Some((x + dx, (y + dy).clamp(-1.5, 1.5)));
    }
    fn opening(&self, elapsed: f32, moving: bool) -> f32 {
        if let Some((start, from, open)) = self.fold {
            // Reversing mid-motion should preserve the speed along the same path.
            let dt = if moving {
                start.elapsed().as_secs_f32()
            } else {
                1.6
            };
            if open {
                (from + dt).min(1.6)
            } else {
                (from - dt).max(0.)
            }
        } else if moving {
            elapsed.min(1.6)
        } else {
            1.6
        }
    }
    pub fn toggle(&mut self, elapsed: f32, animated: bool) {
        let from = self.opening(elapsed, animated);
        let open = self.fold.is_some_and(|(_, _, open)| !open);
        self.fold = Some((Instant::now(), from, open));
    }
}
fn smooth(t: f32) -> f32 {
    let v = t.clamp(0., 1.);
    v * v * (3. - 2. * v)
}
fn cam(key: &str, t: f32) -> (f32, f32, f32) {
    let a = if key == "airpods-pro" {
        ((t - 1.2).max(0.) * 0.86).sin() * smooth((t - 1.2) / 0.65)
    } else {
        (t * 0.83).sin()
    };
    match key {
        "airpods-pro" => (0.12 + a * 0.52, 0.26, 1.0),
        "sony-xm5" => (-0.48 + a * 0.36, 0.13, 0.90),
        "mx-master-3s" => (0.35 + a * 0.22, 0.55, 0.80),
        "aula-f99" | "keychron-k8" => (0.18 + a * 0.25, 0.86, 1.21),
        "mouse" => (-0.4 + a * 0.55, 0.78, 1.1),
        "iphone" | "ipad-mini" => (2.78 + a * 0.40, 0.09, 0.93),
        "ipad-pro" => (2.68 + a * 0.54, 0.09, 0.97),
        "buds-fe" => (0.35 + a * 0.42, 0.13, 1.22),
        _ => (0.25 + a * 0.52, 0.2, 1.),
    }
}

pub(super) fn channels(c: Color) -> V {
    if let Color::Rgb(r, g, b) = c {
        V(r as f32, g as f32, b as f32)
    } else {
        V::default()
    }
}
#[derive(PartialEq)]
struct Pose {
    area: Rect,
    key: &'static str,
    theme: &'static str,
    finish: Finish,
    connected: bool,
    aspect: f32,
    yaw: f32,
    pitch: f32,
    opening: f32,
}

pub struct Portrait<'a> {
    pub mesh: &'a Mesh,
    pub key: &'static str,
    pub elapsed: f32,
    pub connected: bool,
    pub moving: bool,
    pub aspect: f32,
    pub theme: &'a Theme,
    pub ascii: bool,
}
impl View {
    pub fn draw(&mut self, b: &mut Buffer, r: Rect, scene: Portrait<'_>) {
        self.area = r;
        if r.is_empty() {
            return;
        }
        let Portrait {
            mesh: m,
            key,
            elapsed,
            connected,
            moving,
            aspect,
            theme,
            ascii,
        } = scene;
        let animated = connected && moving;
        let (yaw, tilt, zoom) = cam(key, if animated { elapsed } else { 0. });
        let (ang, pitch) = self.manual.unwrap_or((yaw, tilt));
        self.pose = (ang, pitch);
        let t = self.opening(elapsed, moving && (connected || self.fold.is_some()));
        let aspect = aspect.clamp(1.2, 3.);
        let finish = if ascii { Finish::Ascii } else { self.finish };
        let pose = Pose {
            area: r,
            key,
            theme: theme.name,
            finish,
            connected,
            aspect,
            yaw: ang,
            pitch,
            opening: if m.airpods { t } else { 0. },
        };
        // Frozen poses (including disconnected devices) need no mesh work.
        let (old, rendered) = self
            .cache
            .get_or_insert_with(|| (Pose { aspect: 0., ..pose }, Buffer::empty(r)));
        if *old != pose {
            rendered.resize(r);
            rendered.reset();
            rendered.set_style(r, ratatui::style::Style::new().bg(theme.panel));
            rasterize(rendered, m, &pose, zoom, theme);
            *old = pose;
        }
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                if rendered[(x, y)].symbol() != " " {
                    b[(x, y)] = rendered[(x, y)].clone();
                }
            }
        }
    }
}
// The imported case is open. Its rim lies at y = -0.332 and the lid
// swings about a fixed axle at the rear of that rim.
struct AirPodsPose {
    lid: f32,
    lift: f32,
    spread: f32,
}

impl AirPodsPose {
    fn at(t: f32) -> Self {
        Self {
            lid: smooth(t / 0.68),
            lift: smooth((t - 0.68) / 0.66),
            spread: smooth((t - 1.0) / 0.6),
        }
    }

    fn transform(&self, v: &Vertex) -> (V, V) {
        match v.part {
            3 => {
                let pivot = V(0., -0.251, -0.355);
                let angle = (1. - self.lid) * 115_f32.to_radians();
                (v.p.minus(pivot).pitch(angle).plus(pivot), v.n.pitch(angle))
            }
            1 | 2 => {
                // Turn the stems into their wells. Hold this orientation until
                // they clear the rim, including when playback is reversed.
                let side = if v.part == 1 { -1. } else { 1. };
                let center = V(1.35 * side, 0.8, 0.15);
                let turn = std::f32::consts::FRAC_PI_2;
                let angle = side * ((turn + 0.28) * self.spread - turn);
                let target = V(
                    side * (0.605 + 0.745 * self.spread),
                    -0.381 + 1.231 * self.lift,
                    0.019 + 0.161 * self.spread,
                );
                let p = v.p.minus(center).scaled(0.745).yaw(angle).plus(target);
                (p, v.n.yaw(angle))
            }
            _ => (v.p, v.n),
        }
    }
}

fn rasterize(b: &mut Buffer, m: &Mesh, pose: &Pose, zoom: f32, theme: &Theme) {
    let Pose {
        area: r,
        aspect,
        yaw: ang,
        pitch,
        opening: t,
        connected,
        finish,
        ..
    } = *pose;
    let cols = r.width as usize;
    let rows = r.height as usize;
    let ss = 3;
    let w = cols * ss;
    let h = rows * 2 * ss;
    let mut depth = vec![-100f32; w * h];
    let mut pixel = vec![(0., 0., 0.); w * h];
    // Keep the camera steady during the orbit. Limit magnification when
    // dragging a wide model toward vertical or resizing a narrow pane.
    let mut scale = rows as f32 * aspect * ss as f32 / 3.15 * zoom;
    let camera_distance = if pose.key == "mx-master-3s" { 6. } else { 10. };
    let case = m.airpods.then(|| AirPodsPose::at(t));
    let mut transf: Vec<_> = m
        .vertices
        .iter()
        .map(|v| {
            let (mut p, mut n) = if let Some(case) = &case {
                let (mut p, n) = case.transform(v);
                // Frame the compact case and then follow the rising earbuds.
                p.1 += 0.2 * (1. - case.lid) + 0.48 * (1. - case.lift);
                (p, n)
            } else {
                (v.p, v.n)
            };
            p = p.yaw(ang).pitch(pitch);
            n = n.yaw(ang).pitch(pitch);
            let z = camera_distance / (camera_distance - p.2);

            let x = p.0 * z;
            let y = -p.1 * z * 2. / aspect;
            scale = scale
                .min(0.47 * w as f32 / x.abs().max(0.001))
                .min(0.47 * h as f32 / y.abs().max(0.001));
            (V(x, y, z), n, v.albedo)
        })
        .collect();
    for (p, _, _) in &mut transf {
        p.0 = p.0 * scale + w as f32 * 0.5;
        p.1 = p.1 * scale + h as f32 * 0.5;
    }
    let light = V(-0.58, 0.89, 0.59).unit();
    let half = light.plus(V(0., 0., 1.)).unit();
    let back = V(0.65, 0.49, -0.45).unit();
    for [i, j, k] in &m.faces {
        let (p0, n0, a0) = transf[*i];
        let (p1, n1, a1) = transf[*j];
        let (p2, n2, a2) = transf[*k];
        let edge = |a: V, b: V, x: f32, y: f32| (x - a.0) * (b.1 - a.1) - (y - a.1) * (b.0 - a.0);
        let area = edge(p0, p1, p2.0, p2.1);
        if area.abs() < 1e-7 {
            continue;
        }
        let x0 = p0.0.min(p1.0).min(p2.0) as usize;
        let y0 = p0.1.min(p1.1).min(p2.1) as usize;
        let x1 = (p0.0.max(p1.0).max(p2.0).ceil() as usize).min(w);
        let y1 = (p0.1.max(p1.1).max(p2.1).ceil() as usize).min(h);
        for y in y0..y1 {
            for x in x0..x1 {
                let xf = x as f32 + 0.5;
                let yf = y as f32 + 0.5;
                let u = edge(p1, p2, xf, yf) / area;
                let v = edge(p2, p0, xf, yf) / area;
                let r = 1. - u - v;
                if u < -1e-5 || v < -1e-5 || r < -1e-5 {
                    continue;
                }
                let idx = y * w + x;
                let d = u * p0.2 + v * p1.2 + r * p2.2;
                if d <= depth[idx] {
                    continue;
                }
                depth[idx] = d;
                let (u, v, r) = (u * p0.2 / d, v * p1.2 / d, r * p2.2 / d);
                let n = n0.scaled(u).plus(n1.scaled(v)).plus(n2.scaled(r)).unit();
                let albedo = (u * a0 + v * a1 + r * a2).powf(1.24);
                let rim = (1. - n.2.abs()).powi(3);
                let mut spec = n.dot(half).max(0.).powi(32) * 0.52;
                if matches!(pose.key, "iphone" | "ipad-mini" | "ipad-pro") {
                    // A broad studio reflection on the rear housing, narrower on the glass.
                    let axis = (xf - w as f32 * 0.5 + 0.44 * (yf - h as f32 * 0.5)) / scale;
                    let glass = ang.cos() > 0.;
                    let delta = axis - 1.5 * n.0;
                    let width = if glass { 0.12 } else { 0.66 };
                    spec += n.2.max(0.) * (if glass { 0.22 } else { 0.16 })
                        / (1. + (delta / width).powi(2));
                }
                let fill = n.dot(back).max(0.).powi(2);
                let base = albedo * (0.14 + 0.94 * n.dot(light).max(0.) + 0.17 * n.1.max(0.));
                pixel[idx] = (base, spec + rim * 0.34, fill + rim * 0.31);
            }
        }
    }

    let panel = channels(theme.panel);
    let tint = if connected { theme.accent } else { theme.muted };
    let shadow = channels(blend(theme.panel, tint, 0.1));
    let diffuse_color =
        channels(blend(tint, theme.bright, 0.69)).scaled(if connected { 0.81 } else { 0.62 });
    let specular = channels(theme.bright);
    let edge = channels(tint).scaled(0.68);
    let mut top = vec![theme.panel; cols];
    for y in 0..rows * 2 {
        for x in 0..cols {
            let mut col = V::default();
            for j in 0..ss {
                for i in 0..ss {
                    let idx = (y * ss + j) * w + x * ss + i;
                    if depth[idx] < 0. {
                        col = col.plus(panel);
                        continue;
                    }
                    let (base, spec, fill) = pixel[idx];
                    // Darken recessed areas near depth discontinuities at two radii.
                    let mut ao = 1.;
                    for step in [ss, ss * 3] {
                        for next in [
                            idx + step,
                            idx.wrapping_sub(step),
                            idx + step * w,
                            idx.wrapping_sub(step * w),
                        ] {
                            let z = depth.get(next).copied().unwrap_or(-100.) - depth[idx];
                            if z > 0.005 && z < 0.09 {
                                ao -= 0.089;
                            }
                        }
                    }
                    col = col.plus(
                        shadow
                            .plus(diffuse_color.scaled(base * ao))
                            .plus(specular.scaled(spec))
                            .plus(edge.scaled(fill * ao)),
                    );
                }
            }
            col = col.scaled(1. / (ss * ss) as f32);
            let bottom = Color::Rgb(
                col.0.round() as u8,
                col.1.round() as u8,
                col.2.round() as u8,
            );
            if y % 2 == 0 {
                top[x] = bottom;
                continue;
            }
            let upper = top[x];
            if upper == theme.panel && bottom == theme.panel {
                continue;
            }
            let cell = &mut b[(r.x + x as u16, r.y + (y / 2) as u16)];
            finish.paint(cell, upper, bottom, theme);
        }
    }
}

#[test]
fn closed_airpods_align_at_the_rim_and_keep_both_buds_inside() {
    let mesh = crate::control::models::load("airpods-pro");
    let closed = AirPodsPose::at(0.);
    let mut front = [f32::NEG_INFINITY; 4];
    let mut rear = [f32::INFINITY; 4];
    let mut lid_bottom = f32::INFINITY;
    let mut rim = f32::NEG_INFINITY;
    for v in &mesh.vertices {
        let (p, _) = closed.transform(v);
        let i = v.part as usize;
        front[i] = front[i].max(p.2);
        rear[i] = rear[i].min(p.2);
        if i == 3 {
            lid_bottom = lid_bottom.min(p.1);
        } else if i == 0 && p.2 > 0. {
            rim = rim.max(p.1);
        }
    }
    assert!((lid_bottom - rim).abs() < 0.01);
    assert!((front[3] - front[0]).abs() < 0.01);
    assert!((rear[3] - rear[0]).abs() < 0.01);
    for i in [1, 2] {
        assert!(rear[i] > rear[0] && front[i] < front[0]);
    }
}
