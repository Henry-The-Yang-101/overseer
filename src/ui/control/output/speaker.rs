//! A tilted speaker, shaded by intersecting each sample ray with the driver's
//! surfaces of revolution. Local +Z points out of the speaker, screen +Y down.
use super::{App, Buffer, Color, Rect, Scene, TAU};
use crate::{
    control::models::V,
    motion::Motion,
    ui::control::model::{Finish, channels},
};

const CAP: f32 = 0.275;
const MOUTH: f32 = 0.605;
const SURROUND: f32 = 0.87;
const DEPTH: f32 = 0.345;
const HOUSING: f32 = 0.53;

struct Driver {
    sin: f32,
    cos: f32,
    travel: f32,
    scale: f32,
    dark: V,
    light: V,
}

impl Driver {
    fn new(scene: &Scene<'_>, travel: f32) -> Self {
        let (sin, cos) = 32_f32.to_radians().sin_cos();
        Self {
            sin,
            cos,
            travel,
            scale: (1. - 0.28 * travel).recip(),
            dark: channels(scene.theme.void),
            light: channels(scene.theme.bright),
        }
    }

    // A sloping ring has depth z = z0 + slope * r. Undo the pitch at that
    // depth, then solve x² + local_y² = r² for the visible radius.
    fn ring(&self, x: f32, y: f32, z0: f32, slope: f32) -> (f32, V) {
        let a = (y + z0 * self.sin) / self.cos;
        let b = slope * self.sin / self.cos;
        // Travel is bounded so neither wall folds across the line of sight.
        debug_assert!(b.abs() < 1.);
        let d = 1. - b * b;
        let r = (a * b + (a * a + d * x * x).sqrt()) / d;
        (r, V(x, a + b * r, 0.).scaled(r.max(0.001).recip()))
    }

    fn normal(&self, radial: V, slope: f32) -> V {
        let V(x, y, z) = radial.scaled(-slope).plus(V(0., 0., 1.)).unit();
        V(x, y * self.cos - z * self.sin, y * self.sin + z * self.cos)
    }

    fn shade(&self, x: f32, y: f32, tint: V) -> Option<V> {
        if x.abs() >= 1. {
            return None;
        }
        // Centre the silhouette including the exposed lower half of the housing.
        let y = y + 0.5 * HOUSING * self.sin;
        let lit = |n: V| n.dot(V(-0.48, -0.72, 0.50)).max(0.);
        let glint = |n: V| n.dot(V(-0.28, -0.42, 0.864)).max(0.).powi(24);
        let steel = |amount: f32, shine: f32| {
            self.dark
                .plus(tint.scaled(amount))
                .plus(self.light.scaled(shine))
        };
        let face_y = y / self.cos;
        let r = (x * x + face_y * face_y).sqrt();
        if r > 1. {
            // The underside of the fixed chassis is visible below the flange.
            if y < 0. {
                return None;
            }
            let width = (1. - x * x).sqrt();
            let depth = (y - self.cos * width) / (HOUSING * self.sin * width);
            if depth > 1. {
                return None;
            }
            let edge = (1. - (depth - 0.80).abs() * 5.).max(0.);
            let rib = (x.asin() * 34.).cos().max(0.).powi(4);
            return Some(steel(0.015 + edge * 0.75 + 0.14 * x * x, 0.12 * rib));
        }
        if r >= SURROUND {
            let screw = (x.abs() - 0.655).powi(2) + (face_y.abs() - 0.655).powi(2);
            return Some(if screw < 0.044_f32.powi(2) {
                self.dark
            } else if r < 0.96 {
                steel(0.16, 0.06 + 0.15 * lit(V(x, y, 0.)))
            } else {
                steel(1.1, 0.37 * lit(V(x, y, 0.)))
            });
        }

        // The dome, throat and mouth move together along the tilted axis.
        let cap = CAP * self.scale;
        let mouth = MOUTH * self.scale;
        let base = self.travel - DEPTH * self.scale;
        let dy = y + base * self.sin;
        let z2 = cap * cap - x * x - dy * dy;
        if z2 >= 0. {
            let n = V(x, dy, z2.sqrt()).scaled(cap.recip());
            let height = n.2 * self.cos - n.1 * self.sin;
            if height >= 0. {
                let rim = (1. - height * height).powi(4);
                return Some(steel(
                    0.12 + 0.35 * rim,
                    0.10 + 0.71 * lit(n) + 0.58 * glint(n),
                ));
            }
        }

        let slope = DEPTH / (MOUTH - CAP);
        let (r, radial) = self.ring(x, y, base - slope * cap, slope);
        if r < mouth {
            let u = (r - cap) / (mouth - cap);
            let n = self.normal(radial, slope);
            // The near wall sits in the shadow of the dome and surround.
            let near = radial.1.max(0.);
            let shade = ((u - 0.13 - 0.2 * near) * 5.)
                .min((0.98 - u) * 7.)
                .clamp(0., 1.);
            let diffuse = shade * (1. - 0.57 * near * near);
            let highlight = n.dot(V(-0.58, 0.27, 0.77)).max(0.).powi(12);
            return Some(steel(
                diffuse * (0.13 + 0.21 * lit(n) + 0.28 * highlight),
                diffuse * (0.03 + 0.12 * lit(n) + 0.17 * glint(n)),
            ));
        }

        // The roll flexes between the moving cone and the fixed outer edge.
        let slope = -self.travel / (SURROUND - mouth);
        let (r, radial) = self.ring(x, y, -slope * SURROUND, slope);
        let u = (r - mouth) / (SURROUND - mouth) * 2. - 1.;
        let n = self.normal(radial, slope - 2. * u);
        let rim = ((-u - 0.69) * 6.).clamp(0., 1.);
        Some(steel(
            0.11 * lit(n) + 0.71 * rim,
            0.06 * lit(n) + 0.29 * glint(n),
        ))
    }
}

impl Scene<'_> {
    fn excursion(&self, a: &App) -> f32 {
        // Slow the vibration to a visible rate. The envelope controls its
        // amplitude and a sudden level change pushes the suspension off centre.
        let mean = |[l, r]: [f32; 2]| (l + r) * 0.5;
        let level = mean(self.energy);
        if level == 0. || a.motion != Motion::Full {
            return 0.;
        }
        let trail = &a.meter.trail;
        let previous = trail.back().and_then(|(now, _)| {
            trail
                .iter()
                .rev()
                .find(|(t, _)| now.duration_since(*t).as_secs_f32() >= 0.15)
        });
        let attack = previous.map_or(0., |(_, old)| level - mean(old.levels));
        let vibration = (self.time * TAU * 3.8 + 2. * level).sin();
        (level.sqrt() * (0.04 + 0.24 * vibration) + 0.40 * attack).clamp(-0.23, 0.30)
    }

    pub(super) fn speaker(&self, b: &mut Buffer, r: Rect, a: &App) {
        let driver = Driver::new(self, self.excursion(a));
        let finish = if a.cfg.ui.glyphs == "ascii" {
            Finish::Hybrid
        } else {
            Finish::Blocks
        };
        let rx = self.radius * self.aspect;
        let start = ((self.cx - rx) / 2.).floor() as u16;
        for col in start..r.width - start {
            let dx = col as f32 * 2. + 0.5 - self.cx;
            let x = dx / self.aspect;
            let tint = channels(self.hue(1.9 * x)).scaled(0.85 + 0.55 * self.level(x));
            for row in 0..r.height {
                let dy = row as f32 * 4. + 1.5 - self.cy;
                let cell = &mut b[(r.x + col, r.y + row)];
                let sky = channels(cell.bg);
                // Supersample each half cell, blending the silhouette into the halo.
                let mut covered = false;
                let [upper, lower] = [-1., 1.].map(|offset| {
                    let mut color = V::default();
                    // Rotate the sample grid so all 16 rays meet the rim at
                    // distinct heights, including at the top of the ellipse.
                    for i in [-0.75, -0.25, 0.25, 0.75] {
                        for j in [-0.75, -0.25, 0.25, 0.75] {
                            let x = (dx + i + j * 0.25) / rx;
                            let y = (dy + offset + j - i * 0.25) / self.radius;
                            let sample = driver.shade(x, y, tint);
                            covered |= sample.is_some();
                            color = color.plus(sample.unwrap_or(sky));
                        }
                    }
                    let v = color.scaled(1. / 16.);
                    Color::Rgb(v.0.round() as u8, v.1.round() as u8, v.2.round() as u8)
                });
                if covered {
                    finish.paint(cell, upper, lower, self.theme);
                }
            }
        }
    }
}
