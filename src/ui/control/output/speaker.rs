//! A front-facing loudspeaker. Revolving the driver profile around the view
//! axis lets us shade it analytically, even at very small terminal sizes.
use super::{App, Buffer, Color, Rect, Scene};
use crate::{
    control::models::V,
    motion::Motion,
    ui::control::model::{Finish, channels},
};

struct Driver {
    cap: f32,
    cone: f32,
    dark: V,
    light: V,
}

impl Driver {
    fn new(scene: &Scene<'_>, travel: f32) -> Self {
        // Project the two ends of the rigid diaphragm at different depths.
        // Only the rubber surround stretches to meet the stationary chassis.
        let project = |radius: f32, z: f32| radius / (1. - z / 1.35);
        Self {
            cap: project(0.35, travel - 0.36),
            cone: project(0.62, travel),
            dark: channels(scene.theme.void),
            light: channels(scene.theme.bright),
        }
    }

    fn shade(&self, x: f32, y: f32, r: f32, tint: V) -> V {
        let radial = V(x, y, 0.).scaled(r.max(0.001).recip());
        // Key light from the upper left, with a coloured reflection opposite.
        let lit = |normal: V| normal.dot(V(-0.48, -0.72, 0.50)).max(0.);
        let glint = |normal: V| normal.dot(V(-0.28, -0.42, 0.864)).max(0.).powi(24);
        let steel = |amount: f32, shine: f32| {
            self.dark
                .plus(tint.scaled(amount))
                .plus(self.light.scaled(shine))
        };
        if r < self.cap {
            // Spherical metallic dust cap and a dark gasket at its base.
            let u = r / self.cap;
            let n = radial.scaled(u).plus(V(0., 0., (1. - u * u).sqrt()));
            let edge = u.powi(8);
            return steel(0.14 + 0.50 * edge, 0.12 + 0.63 * lit(n) + 0.55 * glint(n));
        }
        if r < self.cone {
            let u = (r - self.cap) / (self.cone - self.cap);
            let n = V(-radial.0, -radial.1, 0.82).unit();
            // The recessed throat and outer lip shadow both ends of the cone.
            let ao = ((u - 0.1) * 5.).min((0.97 - u) * 9.).clamp(0., 1.);
            let diffuse = lit(n);
            return steel(
                ao * (0.10 + 0.31 * diffuse),
                ao * (0.025 + 0.13 * diffuse + 0.3 * glint(n)),
            );
        }
        if r < 0.86 {
            let u = (r - self.cone) / (0.86 - self.cone) * 2. - 1.;
            let n = radial
                .scaled(u)
                .plus(V(0., 0., (1. - u * u).max(0.).sqrt()));
            let rim = ((-u - 0.75) * 6.).clamp(0., 1.);
            return steel(0.12 * lit(n) + rim, 0.08 * lit(n) + 0.40 * glint(n));
        }
        // Fixed flange with inset screws and a chamfered outer edge.
        if (x.abs() - 0.655).powi(2) + (y.abs() - 0.655).powi(2) < 0.044_f32.powi(2) {
            return self.dark;
        }
        let key = lit(radial);
        if r < 0.89 {
            steel(0.1, 0.02)
        } else if r < 0.96 {
            steel(0.16, 0.05 + 0.17 * key)
        } else {
            steel(1.10, 0.37 * key)
        }
    }
}

impl Scene<'_> {
    fn excursion(&self, a: &App) -> f32 {
        // Emphasise attacks and let the cone recoil on release. Use a time
        // interval rather than a number of frames so this works at any FPS.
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
        (0.22 * level + 0.24 * attack).clamp(-0.06, 0.26)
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
                    for i in 0..4 {
                        for j in 0..4 {
                            let x = (dx + i as f32 * 0.5 - 0.75) / rx;
                            let y = (dy + offset + j as f32 * 0.5 - 0.75) / self.radius;
                            let radius = (x * x + y * y).sqrt();
                            color = color.plus(if radius <= 1. {
                                covered = true;
                                driver.shade(x, y, radius, tint)
                            } else {
                                sky
                            });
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
