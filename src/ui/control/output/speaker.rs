//! A tilted speaker, shaded by intersecting each sample ray with the driver's
//! surfaces of revolution. Local +Z points out of the speaker, screen +Y down.
use super::{App, Buffer, Color, Rect, Scene};
use crate::{
    control::models::V,
    motion::Motion,
    ui::control::model::{Finish, channels},
    ui::theme::blend,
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

// Precompute the two LED strips once per frame. Sample them on the
// same subpixel grid as the driver so the dashes follow its perspective.
struct Ring {
    strips: [Vec<V>; 2],
    half_width: f32,
    tilt: f32,
}

impl Ring {
    fn new(scene: &Scene<'_>, driver: &Driver) -> Self {
        let count = (scene.radius * 0.47).round().clamp(5., 48.) as usize;
        let t = scene.theme;
        let strips = [0, 1].map(|side| {
            // -48 to 0 dBFS, reserving the top 3 dB for the warning colour.
            let index = |amplitude: f32| {
                let db = 20. * amplitude.max(1e-6).log10();
                ((1. + db / 48.).clamp(0., 1.) * count as f32 * scene.power).ceil() as usize
            };
            let lit = index(scene.signal.bars[side]);
            let peak = index(scene.signal.peaks[side]);
            (1..=count)
                .map(|i| {
                    let p = i as f32 / count as f32;
                    let led = if p > 1. - 3. / 48. {
                        t.warn
                    } else {
                        blend(t.accent, t.disk, p)
                    };
                    let color = if i == peak {
                        blend(led, t.bright, if led == t.warn { 0.15 } else { 0.73 })
                    } else if i <= lit {
                        led
                    } else {
                        blend(t.panel, t.wire, 0.82)
                    };
                    channels(color).scaled(if i == peak {
                        1.35
                    } else if i <= lit {
                        1.1
                    } else {
                        1.
                    })
                })
                .collect()
        });
        Self {
            strips,
            half_width: (1.52 / scene.radius).clamp(0.034, 0.09),
            tilt: driver.cos + 0.10 * driver.sin,
        }
    }

    fn sample(&self, x: f32, y: f32) -> Option<V> {
        let y = y / self.tilt;
        let r2 = x * x + y * y;
        if r2 < (1.25 - self.half_width).powi(2) || r2 > (1.25 + self.half_width).powi(2) {
            return None;
        }
        let strip = &self.strips[usize::from(x > 0.)];
        let angle = x.abs().atan2(y);
        let position = (angle - 0.07) * strip.len() as f32 / (std::f32::consts::PI - 0.14);
        if !(0.18..0.82).contains(&position.fract()) {
            return None;
        }
        strip.get(position as usize).copied()
    }
}

impl Scene<'_> {
    pub(super) fn speaker(&self, b: &mut Buffer, r: Rect, a: &App, drive: f32) {
        // Allow more outward travel than inward travel inside the surround.
        let travel = if a.motion == Motion::Full {
            drive * if drive < 0. { 0.23 } else { 0.30 }
        } else {
            0.
        };
        let driver = Driver::new(self, travel);
        let ring = Ring::new(self, &driver);
        let finish = if a.cfg.ui.glyphs == "ascii" {
            Finish::Hybrid
        } else {
            Finish::Blocks
        };
        let rx = self.radius * self.aspect;
        let start = ((self.cx - rx * 1.35) / 2.).floor() as u16;
        for col in start..r.width - start {
            let dx = col as f32 * 2. + 0.5 - self.cx;
            let x = dx / self.aspect;
            let tint =
                channels(self.hue(1.9 * x)).scaled(0.42 + 0.43 * self.power + 0.55 * self.level(x));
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
                            let sample = driver.shade(x, y, tint).or_else(|| ring.sample(x, y));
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
