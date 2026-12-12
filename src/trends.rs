//! Numeric chart history. No process tables, device metadata or replay snapshots.
use crate::{
    app::{App, Part, metric, metric_available},
    metrics::Sample,
};
use std::collections::VecDeque;
const PARTS: [Part; 11] = [
    Part::Cpu,
    Part::Gpu,
    Part::Memory,
    Part::Ane,
    Part::Power,
    Part::Thermal,
    Part::Disk,
    Part::Network,
    Part::Battery,
    Part::Fan0,
    Part::Fan1,
];

#[derive(Default)]
pub(crate) struct Trends(VecDeque<Point>);
struct Point {
    at: f64,
    values: [f32; 11],
    cores: Vec<f32>,
    io: [[f32; 2]; 2],
    watts: f32,
}

#[derive(Clone, Copy)]
pub(crate) enum Signal {
    Part(Part),
    Core(usize),
    Io { network: bool, write: bool },
    System,
}
impl Signal {
    fn read(self, s: &Sample) -> f32 {
        match self {
            Self::Part(p) if metric_available(p, s) => metric(p, s),
            Self::Part(_) => f32::NAN,
            Self::Core(index) => s
                .tiers
                .iter()
                .flat_map(|t| &t.cores)
                .nth(index)
                .map_or(f32::NAN, |c| c.active),
            Self::Io { network, write } => if network { &s.network } else { &s.disk }
                .value()
                .map_or(f32::NAN, |io| {
                    if write {
                        io.write as f32
                    } else {
                        io.read as f32
                    }
                }),
            Self::System => s.system_power.value().copied().unwrap_or(f32::NAN),
        }
    }
    fn cached(self, s: &Point) -> f32 {
        match self {
            Self::Part(p) => PARTS
                .iter()
                .position(|&id| id == p)
                .map_or(f32::NAN, |i| s.values[i]),
            Self::Core(i) => s.cores.get(i).copied().unwrap_or(f32::NAN),
            Self::Io { network, write } => s.io[network as usize][write as usize],
            Self::System => s.watts,
        }
    }
}
impl Trends {
    pub fn push(&mut self, s: &Sample) {
        if self.0.back().is_some_and(|p| p.at >= s.at) {
            self.0.clear();
        }
        self.0.push_back(Point {
            at: s.at,
            values: PARTS.map(|p| Signal::Part(p).read(s)),
            cores: s
                .tiers
                .iter()
                .flat_map(|t| &t.cores)
                .map(|c| c.active)
                .collect(),
            io: [false, true]
                .map(|network| [false, true].map(|write| Signal::Io { network, write }.read(s))),
            watts: Signal::System.read(s),
        });
        while self.0.len() > 3601 || self.0.front().is_some_and(|p| p.at < s.at - 3600.) {
            self.0.pop_front();
        }
    }
}
impl App {
    pub(crate) fn series(&self, signal: Signal, seconds: u32) -> Vec<f32> {
        let end = self.sample().at;
        let start = end - seconds as f64;
        // Prefer recorded samples throughout the replay window, including pinned frames.
        let cut = self.history.front().map_or(end, |s| s.at);
        let cached = self
            .trends
            .0
            .iter()
            .rev()
            .take_while(|s| s.at >= start)
            .filter(|s| s.at < cut && s.at <= end)
            .map(|s| (s.at, signal.cached(s)));
        let recorded = self
            .history
            .iter()
            .rev()
            .take_while(|s| s.at >= start)
            .filter(|s| s.at <= end)
            .map(|s| (s.at, signal.read(s)));
        timeline(recorded.chain(cached), end, seconds, 1)
    }
    pub(crate) fn core_series(&self, channel: &str, seconds: u32) -> Vec<f32> {
        let s = self.sample();
        let Some(index) = s
            .tiers
            .iter()
            .flat_map(|t| &t.cores)
            .position(|c| c.channel == channel)
        else {
            return vec![];
        };
        self.series(Signal::Core(index), seconds)
    }
}

// Fixed time slots keep warmup and missing measurements blank at the left or in gaps.
pub(crate) fn timeline(
    points: impl Iterator<Item = (f64, f32)>,
    end: f64,
    seconds: u32,
    step: u32,
) -> Vec<f32> {
    let last = (seconds / step) as usize;
    let mut values = vec![f32::NAN; last + 1];
    let mut seen = false;
    for (at, value) in points {
        let age = end - at;
        if age >= 0. && age <= seconds as f64 && value.is_finite() {
            let index = last.saturating_sub((age / step as f64).round() as usize);
            values[index] = values[index].max(value);
            seen = true;
        }
    }
    if seen { values } else { vec![] }
}
