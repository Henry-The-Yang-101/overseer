//! Project the device geometry into a common 2 × 4 dot grid per terminal cell.
use super::{App, Buffer, Display, Hit, Rect, Style, blend, text, value};
use crate::{
    control::models::V,
    ui::{control::phase, kit::BrailleGrid, theme::Theme},
};
use ratatui::style::Color;

// An orthographic projection keeps the sizes of neighbouring screens comparable.
// Faces are drawn in their own (u, v) coordinates, including the keys and glass.
#[derive(Clone, Copy)]
struct Face {
    origin: V,
    across: V,
    down: V,
}

impl Face {
    fn at(self, u: f32, v: f32) -> V {
        self.origin
            .plus(self.across.scaled(u))
            .plus(self.down.scaled(v))
    }

    fn section(self, u: f32, v: f32, w: f32, h: f32) -> Self {
        Self {
            origin: self.at(u, v),
            across: self.across.scaled(w),
            down: self.down.scaled(h),
        }
    }

    fn bezel(self) -> f32 {
        (self.across.0 * 0.017).clamp(1.6, 4.)
    }

    fn glass(self) -> Self {
        let bezel = self.bezel();
        let (x, y) = (bezel / self.across.0, bezel / self.down.1);
        self.section(x, y, 1. - 2. * x, 1. - 2.4 * y)
    }

    fn bounds(self) -> [f32; 4] {
        let a = self.at(0.5, 0.5);
        let w = (self.across.0.abs() + self.down.0.abs()) * 0.5;
        let h = (self.across.1.abs() + self.down.1.abs()) * 0.5;
        [a.0 - w, a.1 - h, a.0 + w, a.1 + h]
    }
}

struct Station {
    index: usize,
    screen: Face,
    base: Face,
}

impl Station {
    fn new(index: usize, d: &Display, yaw: f32) -> Self {
        // The mode may be scaled, and some external panels omit physical dimensions.
        let aspect = (d.width / d.height.max(1.)).clamp(0.25, 5.) as f32;
        let (w, h) = if d.mm_width > 0. && d.mm_height > 0. {
            let (w, h) = (d.mm_width as f32, d.mm_height as f32);
            if (w < h) == (aspect < 1.) {
                (w, h)
            } else {
                (h, w)
            }
        } else {
            let diagonal = if d.builtin { 355. } else { 685. };
            let h = diagonal / aspect.hypot(1.);
            (h * aspect, h)
        };
        let view = |p: V| p.yaw(yaw).pitch(-0.38);
        let across = view(V(w, 0., 0.));
        let down = view(V(0., h, if d.builtin { h * 0.21 } else { 0. }));
        let screen = Face {
            origin: across.scaled(-0.5).minus(down),
            across,
            down,
        };
        let base = if d.builtin {
            Face {
                origin: screen.at(0., 1.),
                across,
                down: view(V(0., w * 0.085, w * 0.67)),
            }
        } else {
            let s = w.min(h) * 0.56;
            Face {
                origin: view(V(-0.56 * s, 0.66 * s, -0.42 * s)),
                across: view(V(1.12 * s, 0., 0.)),
                down: view(V(0., 0., 0.96 * s)),
            }
        };
        Self {
            index,
            screen,
            base,
        }
    }

    fn bounds(&self) -> [f32; 4] {
        let [l, t, r, b] = self.screen.bounds();
        let [x, y, u, v] = self.base.bounds();
        [l.min(x), t.min(y), r.max(u), b.max(v)]
    }

    fn shift(&mut self, dx: f32, dy: f32) {
        for face in [&mut self.screen, &mut self.base] {
            face.origin = face.origin.plus(V(dx, dy, 0.));
        }
    }
}

fn arrange(ds: &[Display], plot: Rect, cell_aspect: f32) -> Vec<Station> {
    let mut order: Vec<_> = (0..ds.len()).collect();
    order.sort_by(|&i, &j| ds[i].x.total_cmp(&ds[j].x));
    let mut stations: Vec<Station> = Vec::new();
    // Pack neighbours by the projected footprint of the hardware. Mirrored
    // screens share a logical origin but still get separate, clickable places.
    for (rank, &i) in order.iter().enumerate() {
        let d = &ds[i];
        let side = if ds.len() == 1 {
            1.
        } else {
            1. - 2. * rank as f32 / (ds.len() - 1) as f32
        };
        let mut m = Station::new(i, d, side * if d.builtin { 0.39 } else { 0.26 });
        let neighbour = stations
            .iter()
            .filter(|s| {
                let p = &ds[s.index];
                d.y < p.y + p.height && p.y < d.y + d.height
            })
            .map(|s| s.bounds()[2])
            .reduce(f32::max);
        let dx = neighbour.map_or(((d.x + d.width * 0.5) * 0.24) as f32, |right| {
            right + 36. - m.bounds()[0]
        });
        m.shift(dx, ((d.y + d.height) * 0.24) as f32);
        stations.push(m);
    }
    stations.sort_by(|a, b| ds[a.index].y.total_cmp(&ds[b.index].y));
    for i in 0..stations.len() {
        let d = &ds[stations[i].index];
        let [left, top, right, _] = stations[i].bounds();
        let mut target = top;
        for above in &stations[..i] {
            let p = &ds[above.index];
            let [l, _, r, b] = above.bounds();
            if p.y + p.height <= d.y && right > l && left < r {
                target = target.max(b + 85.);
            }
        }
        stations[i].shift(0., target - top);
    }

    // Fit in Braille dots (2 by 4 per cell), reserving room for the captions.
    let [l, t, r, b] = stations
        .iter()
        .map(Station::bounds)
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
        .unwrap();
    let aspect = cell_aspect.clamp(1.2, 3.) * 0.5;
    let width = plot.width as f32 * 2.;
    let height = plot.height as f32 * 4.;
    let scale = ((width - 5.) * 0.96 / (r - l)).min((height - 13.) * 0.96 * aspect / (b - t));
    let project = |p: V| V(p.0 * scale, p.1 * scale / aspect, p.2 * scale);
    for s in &mut stations {
        s.shift(-(l + r) * 0.5, -(t + b) * 0.5);
        for face in [&mut s.screen, &mut s.base] {
            face.origin = project(face.origin).plus(V(width * 0.5, height * 0.5 + 2., 0.));
            face.across = project(face.across);
            face.down = project(face.down);
        }
    }
    stations
}

struct Scene<'a> {
    ink: BrailleGrid,
    plot: Rect,
    ascii: bool,
    theme: &'a Theme,
    time: f32,
}

impl Scene<'_> {
    fn stroke(&mut self, p: V, q: V, color: Color) {
        self.ink.line((p.0, p.1), (q.0, q.1), color);
    }

    fn outline(&mut self, f: Face, color: Color) {
        let a = f.at(0., 0.);
        let b = f.at(1., 0.);
        let c = f.at(1., 1.);
        let d = f.at(0., 1.);
        for (p, q) in [(a, b), (b, c), (c, d), (d, a)] {
            self.stroke(p, q, color);
        }
    }

    fn surface(&self, b: &mut Buffer, stations: &[Station]) {
        let plot = self.plot;
        // A receding grid catches the reflected light just around each foot.
        let t = self.theme;
        let w = plot.width as f32 * 2.;
        let h = plot.height as f32 * 4.;
        let horizon = stations
            .iter()
            .map(|s| s.screen.at(0.5, 1.).1)
            .fold(0., f32::max);
        let depth = h - horizon;
        let surface = Face {
            origin: V(0., horizon - depth * 0.35, 0.),
            across: V(w, 0., 0.),
            down: V(0., depth * 1.35, 0.),
        };
        let spacing = (w * 0.083).clamp(12., 36.);
        paint(b, plot, surface, self.ascii, |u, v| {
            let p = surface.at(u, v);
            let fade = (4. * v * (1. - v) * (4. * u * (1. - u)).sqrt()).max(0.);
            let grid = |x: f32| (1. - (x - x.round()).abs() * 11.).max(0.);
            let x = (u - 0.5) * w / spacing / (0.65 + 0.64 * v);
            let y = (1. - v) * depth * 1.8 / spacing / (0.5 + 0.6 * v);
            let lines = grid(x) + grid(y);
            let mut light = 0.;
            for s in stations {
                let delta = p.minus(s.base.at(0.5, 0.56));
                let dx = delta.0 / (s.base.across.0 * 0.85);
                let dy = delta.1 / (s.base.down.1 * 1.2);
                light += (1. - dx * dx - dy * dy).max(0.);
            }
            let floor = blend(t.panel, t.wire, fade * (0.09 + 0.34 * lines));
            blend(floor, t.accent, light * fade * 0.12)
        });
    }

    // Decorative lead between adjacent devices, with no assumption about port type.
    fn cable(&mut self, laptop: &Station, display: &Station) {
        let right = laptop.screen.origin.0 < display.screen.origin.0;
        let from = laptop.base.at(if right { 1. } else { 0. }, 0.18);
        let end = display.screen.at(if right { 0.33 } else { 0.67 }, 1.);
        let dx = end.0 - from.0;
        if dx.abs() < 22. || (from.1 - end.1).abs() > dx.abs() * 0.43 {
            return;
        }
        let sag = display.base.down.1 * 1.15;
        let wire = |u: f32| {
            from.plus(V(
                dx * u,
                (end.1 - from.1) * u + sag * 4. * u * u * (1. - u),
                0.,
            ))
        };
        let steps = dx.abs().ceil() as usize;
        for i in 0..steps {
            let u = i as f32 / steps as f32;
            let spark = (1. - (u - (self.time * 0.23).fract()).abs() * 10.).max(0.);
            self.stroke(
                wire(u),
                wire((i + 1) as f32 / steps as f32),
                blend(self.theme.muted, self.theme.bright, spark),
            );
        }
        self.stroke(from, wire(0.08), self.theme.bright);
    }

    fn hardware(&mut self, b: &mut Buffer, s: &Station, laptop: bool, edge: Color) {
        let t = self.theme;
        let base = s.base;
        let w = base.across.0;
        paint(b, self.plot, base, self.ascii, |u, v| {
            let keys = if laptop {
                ((0.44 - (u - 0.5).abs()) * 15.).clamp(0., 1.)
                    * ((0.295 - (v - 0.32).abs()) * 8.).clamp(0., 1.)
            } else {
                0.
            };
            let metal = blend(t.panel, edge, 0.08 + (1. - v) * 0.08 + u * 0.06);
            blend(metal, t.void, keys * 0.76)
        });
        let steel = blend(t.wire, edge, 0.84);
        let lip = V(0., (w * 0.04).clamp(1., 3.), 0.);
        self.stroke(base.at(0., 1.).plus(lip), base.at(1., 1.).plus(lip), t.wire);
        for x in [0., 1.] {
            self.stroke(base.at(x, 1.), base.at(x, 1.).plus(lip), steel);
        }
        let visible_side = if base.down.0 >= 0. { 0. } else { 1. };
        self.stroke(
            base.at(visible_side, 1.).plus(lip),
            base.at(visible_side, 0.).plus(lip),
            t.wire,
        );
        for x in [0., 1.] {
            self.stroke(base.at(x, 0.), base.at(x, 1.), steel);
        }
        self.stroke(base.at(0., 1.), base.at(1., 1.), edge);
        if laptop {
            let keys = base.section(0.085, 0.08, 0.83, 0.49);
            if w > 24. {
                self.outline(base.section(0.31, 0.64, 0.38, 0.31), steel);
                self.stroke(base.at(0.43, 1.), base.at(0.57, 1.), t.bright);
            }
            if w > 64. {
                for x in [0.043, 0.957] {
                    for i in 0..7 {
                        let p = base.at(x, 0.10 + 0.07 * i as f32);
                        self.stroke(p, p.plus(V(1., 0., 0.)), t.wire);
                    }
                }
            }
            let rows = (keys.down.1 / 2.6).clamp(1., 6.) as usize;
            let cols = (keys.across.0 / 3.2).clamp(5., 14.) as usize;
            for j in 0..rows {
                let y = (j as f32 + 0.5) / rows as f32;
                for i in 0..cols {
                    if j + 1 == rows && i >= cols / 4 && i < 3 * cols / 4 {
                        continue;
                    }
                    let x = i as f32 / cols as f32;
                    self.stroke(keys.at(x, y), keys.at(x + 0.56 / cols as f32, y), steel);
                }
            }
            let y = 1. - 0.5 / rows as f32;
            self.stroke(keys.at(0.27, y), keys.at(0.72, y), edge);
        } else {
            // The post meets the back of the display, behind the lower bezel.
            let end = base.at(0.5, 0.32);
            let centre = (end.0 - s.screen.origin.0) / s.screen.across.0;
            let start = s.screen.at(centre, 1.);
            let radius = base.across.scaled(0.067);
            let post = Face {
                origin: start.minus(radius),
                across: radius.scaled(2.),
                down: end.minus(start),
            };
            paint(b, self.plot, post, self.ascii, |u, v| {
                blend(t.panel, edge, 0.08 + 0.25 * (1. - u) * (0.55 + v))
            });
            let joint = (end.0 - base.origin.0) / w;
            self.stroke(base.at(0., 0.), base.at(joint - 0.067, 0.), steel);
            self.stroke(base.at(joint + 0.067, 0.), base.at(1., 0.), steel);
            self.outline(post, steel);
            self.stroke(post.origin, post.at(0., 1.), edge);
            if w > 26. {
                self.stroke(start, end, t.wire);
            }
        }
    }

    fn screen(&mut self, b: &mut Buffer, screen: Face, d: &Display, edge: Color, active: bool) {
        let t = self.theme;
        let w = screen.across.0;
        let h = screen.down.1;
        let bezel = screen.bezel();

        let rim = if active {
            blend(t.accent, t.bright, 0.69)
        } else {
            edge
        };
        if w >= 88. {
            let back = V(-screen.across.1.signum() * bezel * 0.7, -bezel * 0.6, 0.);
            let side = if back.0 > 0. { 1. } else { 0. };
            self.stroke(
                screen.at(0., 0.).plus(back),
                screen.at(1., 0.).plus(back),
                t.wire,
            );
            self.stroke(
                screen.at(side, 0.).plus(back),
                screen.at(side, 1.).plus(back),
                t.wire,
            );
            self.stroke(screen.at(side, 1.).plus(back), screen.at(side, 1.), t.wire);
        }

        if w < 11. || h < 8. {
            self.outline(screen, rim);
            return;
        }

        // Keep the silhouette legible when the camera housing is below a dot high.
        let glass = screen.glass();
        self.wallpaper(b, glass, d, active);
        let (nw, nh) = cutout(d, glass);
        let a = glass.at(0., 0.);
        let z = glass.at(1., 0.);
        let color = blend(t.wire, edge, if active { 0.92 } else { 0.55 });
        if h >= 25. {
            self.stroke(a, glass.at(0., 1.), color);
            self.stroke(z, glass.at(1., 1.), color);
            self.stroke(glass.at(0., 1.), glass.at(1., 1.), color);
        }
        if nw > 0. {
            let p = glass.at(0.5 - nw, 0.);
            let q = glass.at(0.5 + nw, 0.);
            let path = [
                a,
                p,
                glass.at(0.5 - nw, nh * 0.74),
                glass.at(0.5 - nw * 0.84, nh),
                glass.at(0.5 + nw * 0.84, nh),
                glass.at(0.5 + nw, nh * 0.74),
                q,
                z,
            ];
            for pair in path.windows(2) {
                self.stroke(pair[0], pair[1], edge);
            }
        } else if h >= 25. {
            self.stroke(a, z, color);
        }
        if d.builtin && w > 38. {
            let (u, v) = (0.026, 0.026 * w / h);
            let corners = [
                (0., 1.),
                (0., v),
                (u * 0.3, v * 0.3),
                (u, 0.),
                (1. - u, 0.),
                (1. - u * 0.3, v * 0.3),
                (1., v),
                (1., 1.),
                (0., 1.),
            ];
            for pair in corners.windows(2) {
                self.stroke(
                    screen.at(pair[0].0, pair[0].1),
                    screen.at(pair[1].0, pair[1].1),
                    rim,
                );
            }
        } else {
            self.outline(screen, rim);
        }
        if !d.builtin && w >= 56. {
            self.stroke(screen.at(0.48, 1.), screen.at(0.52, 1.), t.bright);
        }
    }
}

fn cutout(d: &Display, glass: Face) -> (f32, f32) {
    match d.notch {
        Some((w, h)) if d.builtin && w > 0. && h > 0. => (
            ((0.5 * w / d.width) as f32)
                .max(1.7 / glass.across.0)
                .min(0.17),
            ((h / d.height) as f32).max(2.4 / glass.down.1).min(0.19),
        ),
        _ => (0., 0.),
    }
}

// Invert the two projected axes to shade the two halves of a terminal cell.
// A separate dot layer keeps the thin hardware outlines sharp at small sizes.
fn paint(b: &mut Buffer, r: Rect, face: Face, ascii: bool, shade: impl Fn(f32, f32) -> Color) {
    let [l, t, right, bottom] = face.bounds();
    let (u, v) = (face.across, face.down);
    let det = u.0 * v.1 - u.1 * v.0;
    // Change coverage gradually as the angled edges cross a cell.
    let span_x = det / (v.0.abs() + v.1.abs());
    let span_y = det / (u.0.abs() + u.1.abs());
    for y in ((t - 1.) / 4.) as u16..(((bottom + 1.) / 4.).ceil() as u16).min(r.height) {
        for x in ((l - 1.) / 2.) as u16..(((right + 1.) / 2.).ceil() as u16).min(r.width) {
            let cell = &mut b[(r.x + x, r.y + y)];
            let sample = |dy: f32| {
                let dx = x as f32 * 2. + 0.5 - face.origin.0;
                let dy = y as f32 * 4. + dy - face.origin.1;
                let a = (dx * v.1 - dy * v.0) / det;
                let c = (dy * u.0 - dx * u.1) / det;
                let distance = (span_x * a.min(1. - a)).min(span_y * c.min(1. - c));
                (distance > -1.).then(|| {
                    let rgb = shade(a.clamp(0., 1.), c.clamp(0., 1.));
                    if distance >= 1. {
                        rgb
                    } else {
                        blend(cell.bg, rgb, 0.5 + distance * 0.5)
                    }
                })
            };
            let (up, lo) = (sample(0.5), sample(2.5));
            if up.is_none() && lo.is_none() {
                continue;
            }
            let upper = up.unwrap_or(cell.bg);
            let lower = lo.unwrap_or(cell.bg);
            if ascii || upper == lower {
                cell.set_char(' ').set_bg(blend(upper, lower, 0.5));
            } else {
                cell.set_char('▀').set_fg(upper).set_bg(lower);
            }
        }
    }
}

fn wave(u: f32, depth: f32, time: f32) -> f32 {
    0.445
        + 0.165 * (u * 9.2 - 0.55 + depth * 3.0 - time * 0.47).sin()
        + 0.075 * (u * 15.4 + depth * 1.5 + time * 0.31).cos()
        + depth * 0.245
}

impl Scene<'_> {
    fn wallpaper(&mut self, b: &mut Buffer, face: Face, d: &Display, active: bool) {
        let t = self.theme;
        let (nw, nh) = cutout(d, face);
        let time = self.time;
        let glow = if active { 1. } else { 0.86 } * (0.87 + 0.25 * d.brightness.unwrap_or(0.7));
        let palette = |u: f32| {
            blend(
                t.accent,
                blend(t.gpu, t.ane, 0.58),
                0.50 - 0.49 * (u * 8. - 1.76 + time * 0.27).cos(),
            )
        };
        // A mirror shows the same wallpaper on each panel. Extended screens
        // look through different windows onto one continuous ribbon.
        let width = self.plot.width as f32 * 2.;
        let panorama = |u: f32| {
            if d.mirrored {
                u
            } else {
                (face.origin.0 + u * face.across.0) / width
            }
        };
        paint(b, self.plot, face, self.ascii, |u, v| {
            if (u - 0.5).abs() < nw && v < nh {
                return t.void;
            }
            let x = panorama(u);
            let hue = palette(x);
            let d = (v - wave(x, 0., time)).abs();
            let d2 = (v - wave(x, 0.75, time)).abs();
            let light = 0.08
                + 0.29 / (1. + d * d * 90.)
                + 0.24 / (1. + d2 * d2 * 140.)
                + 0.13 * (1. - v).powi(6);
            blend(t.void, hue, glow * light)
        });
        let lines = (face.down.1 / 6.).clamp(2., 14.) as usize;
        let n = face.across.0.ceil() as usize;
        for j in (0..=lines).rev() {
            let z = j as f32 / lines as f32;
            let mut prev = None;
            for k in 0..=n {
                let u = k as f32 / n as f32;
                let x = panorama(u);
                let v = wave(x, z, time);
                let p = face.at(u, v);
                let hue = palette(x + z * 0.14);
                let intensity = 0.87 - 0.31 * z + 0.12 * (z * 11. + time * 0.6 - x * 6.).cos();
                let c = blend(t.panel, hue, glow * intensity);
                let c = if j == 0 { blend(c, t.bright, 0.52) } else { c };
                if let Some(from) = prev {
                    self.stroke(from, p, c);
                }
                prev = Some(p);
            }
        }
    }
}

pub(super) fn draw(b: &mut Buffer, plot: Rect, a: &mut App) {
    if plot.width < 8 || plot.height < 5 {
        return;
    }
    let t = &a.theme;
    let ds = &a.control.displays;
    let stations = arrange(ds, plot, a.cell_aspect);
    let ascii = a.cfg.ui.glyphs == "ascii";
    let mut scene = Scene {
        ink: BrailleGrid::new(plot.width, plot.height),
        plot,
        ascii,
        theme: t,
        time: phase(a),
    };
    scene.surface(b, &stations);
    if let [one, two] = stations.as_slice()
        && ds[one.index].builtin != ds[two.index].builtin
    {
        if ds[one.index].builtin {
            scene.cable(one, two)
        } else {
            scene.cable(two, one)
        }
    }
    for s in &stations {
        let d = &ds[s.index];
        let active = s.index == a.control.display_index;
        let edge = if active {
            t.accent
        } else {
            blend(t.muted, t.memory, 0.74)
        };
        scene.hardware(b, s, d.builtin, edge);
        scene.screen(b, s.screen, d, edge, active);
    }
    scene.ink.flush(plot, b, ascii);
    for s in &stations {
        let d = &ds[s.index];
        let [left, top, right, bottom] = s.bounds();
        let x = (left / 2.) as u16;
        let y = (top / 4.) as u16;
        let end = ((right / 2.).ceil() as u16).min(plot.width);
        let foot = ((bottom / 4.).ceil() as u16).min(plot.height);
        let caption = y.saturating_sub(2);
        let target = Rect::new(plot.x + x, plot.y + caption, end - x, foot - caption);
        a.hitmap.add(target, 12, Hit::ControlSelect(s.index));
        // Omit captions if a tight stack would put text through the stand above.
        if y == 0
            || stations.iter().any(|other| {
                let [l, t, r, b] = other.bounds();
                s.index != other.index
                    && left < r
                    && right > l
                    && t < top
                    && b + 2. >= caption as f32 * 4.
            })
        {
            continue;
        }
        let num = format!("{:02}", s.index + 1);
        let role = if d.main { " MAIN" } else { "" };
        let pixels = format!("{}×{}", d.pixel_width, d.pixel_height);
        let rate = value(d.refresh, |hz| format!("{hz:.0} Hz"));
        let labels = [
            format!("{num}{role}  {pixels}  {rate}"),
            format!("{num}{role}  {pixels}"),
            format!("{num}{role}"),
            num,
        ];
        let available = (end - x) as usize;
        if let Some(label) = labels.iter().find(|l| l.chars().count() <= available) {
            let cx = (s.screen.at(0.5, 0.).0 / 2.) as u16;
            let x = cx
                .saturating_sub(label.chars().count() as u16 / 2)
                .clamp(x, end - label.chars().count() as u16);
            let active = s.index == a.control.display_index;
            text(
                b,
                plot,
                x,
                caption,
                label,
                if active { t.accent } else { t.muted },
            );
            if active {
                b.set_style(
                    Rect::new(plot.x + x, plot.y + caption, 2, 1),
                    Style::new().fg(t.void).bg(t.accent).bold(),
                );
            }
        }
    }
}

#[test]
fn desk_keeps_display_indices_and_only_cuts_out_a_reported_notch() {
    use crate::motion::Motion;
    use std::time::Duration;
    let area = Rect::new(0, 0, 126, 38);
    let render = |a: &mut App| {
        a.hitmap.0.clear();
        let mut buffer = Buffer::empty(area);
        draw(&mut buffer, area, a);
        buffer
    };
    let mut a = App::new(Default::default(), Some("balanced".into()));
    a.motion = Motion::Reduced;
    a.control.displays.reverse();
    let still = render(&mut a);
    a.started -= Duration::from_secs(1);
    assert_eq!(still, render(&mut a));
    for s in arrange(&a.control.displays, area, a.cell_aspect) {
        let p = s.screen.at(0.5, 0.5);
        let cell = ((p.0 / 2.) as u16, (p.1 / 4.) as u16).into();
        assert_eq!(a.hitmap.at(cell), Some(&Hit::ControlSelect(s.index)));
    }
    a.control.displays[0].notch = Some((185., 32.));
    assert_eq!(still, render(&mut a));
    a.control.displays[1].notch = None;
    assert_ne!(still, render(&mut a));
}
