use serde::Deserialize;
use std::{
    collections::HashMap,
    process::Child,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Deserialize)]
pub struct Source {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub objects: Vec<u32>,
}

pub struct Channel {
    pub source: Source,
    pub level: u8,
    restore: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adjustment {
    Step(i8),
    Set(u8),
    Mute,
    ResetAll,
}

type States = HashMap<String, String>;

#[derive(Default)]
pub struct Mixer {
    pub rows: Vec<Channel>,
    pub focused: bool,
    pub(crate) visible: std::ops::Range<usize>,
    pub selected: usize,
    error: Option<String>,
    states: States,
    session: Option<Session>,
}

impl Mixer {
    pub fn discover(&mut self, sources: &[Source]) {
        let selected = self
            .rows
            .get(self.selected)
            .map(|row| row.source.key.clone());
        // Keep adjusted apps accessible while paused, including for reset.
        self.rows
            .retain(|row| row.level != 100 || sources.iter().any(|s| s.key == row.source.key));
        for row in &mut self.rows {
            row.source.objects.clear();
        }
        for source in sources {
            if let Some(row) = self
                .rows
                .iter_mut()
                .find(|row| row.source.key == source.key)
            {
                row.source.clone_from(source);
            } else {
                self.rows.push(Channel {
                    source: source.clone(),
                    level: 100,
                    restore: 100,
                });
            }
        }
        self.rows
            .sort_by_cached_key(|row| (row.source.name.to_lowercase(), row.source.key.clone()));
        self.selected = self
            .rows
            .iter()
            .position(|row| Some(&row.source.key) == selected.as_ref())
            .unwrap_or(0);
    }

    pub fn state(&self, row: &Channel) -> &str {
        if row.level == 100 {
            "direct"
        } else {
            self.states
                .get(&row.source.key)
                .map_or("starting", String::as_str)
        }
    }

    pub fn warning(&self) -> Option<String> {
        if let Some(error) = &self.error {
            return Some(error.clone());
        }
        for row in &self.rows {
            match self.state(row) {
                "direct" | "starting" | "mixed" | "idle" => {}
                "retry" => {
                    return Some(format!("{} · Direct playback · retrying", row.source.name));
                }
                error => return Some(format!("{} · Direct playback · {error}", row.source.name)),
            }
        }
        None
    }

    pub fn adjust(&mut self, action: Adjustment, demo: bool) {
        self.error = None;
        if action == Adjustment::ResetAll {
            self.reset();
            return;
        }
        let Some(row) = self.rows.get_mut(self.selected) else {
            return;
        };
        let level = match action {
            Adjustment::Set(level) => level.min(200),
            Adjustment::Mute => {
                if row.level == 0 {
                    row.restore
                } else {
                    0
                }
            }
            Adjustment::Step(delta) => {
                let next = row.level.saturating_add_signed(delta).min(200);
                // Always land on the direct-playback detent before crossing it.
                if (row.level < 100 && next > 100) || (row.level > 100 && next < 100) {
                    100
                } else {
                    next
                }
            }
            Adjustment::ResetAll => unreachable!(),
        };
        if level == row.level {
            return;
        }
        row.level = level;
        if level != 0 {
            row.restore = level;
        }
        if level == 100 {
            self.states.remove(&row.source.key);
        } else if demo {
            self.states.insert(row.source.key.clone(), "mixed".into());
        }
        let levels: HashMap<_, _> = self
            .rows
            .iter()
            .filter(|r| r.level != 100)
            .map(|r| (&r.source.key, r.level))
            .collect();
        if levels.is_empty() {
            self.reset();
        } else if !demo {
            let mut line = serde_json::to_vec(&levels).expect("string keys and integer levels");
            line.push(b'\n');
            if let Err(error) = self.send(line) {
                self.reset();
                self.error = Some(error);
            }
        }
    }

    fn send(&mut self, line: Vec<u8>) -> Result<(), String> {
        if self.session.is_none() {
            self.session = Some(Session::start()?);
        }
        self.session
            .as_ref()
            .and_then(|s| s.commands.as_ref())
            .expect("active session")
            .send(line)
            .map_err(|_| "Mixer stopped · direct playback".into())
    }

    pub fn tick(&mut self) {
        let Some(session) = &mut self.session else {
            return;
        };
        while let Ok(states) = session.reports.try_recv() {
            self.states = states;
        }
        if let Ok(Some(status)) = session.child.try_wait() {
            self.reset();
            self.error = Some(
                match status.code() {
                    Some(2) => "App volume requires macOS 15 or later",
                    Some(3) => "Core Audio timed out · direct playback restored",
                    _ => "Mixer stopped · direct playback · check System Audio Recording",
                }
                .into(),
            );
        }
    }

    fn reset(&mut self) {
        self.session = None;
        self.states.clear();
        for row in &mut self.rows {
            row.level = 100;
            row.restore = 100;
        }
    }
}

// The pipe, helper and private taps exist only while there is a non-unity
// setting. Keep the session alive across tab changes, never across app exits.
struct Session {
    child: Child,
    commands: Option<mpsc::Sender<Vec<u8>>>,
    reports: mpsc::Receiver<States>,
    _lock: std::fs::File,
}

impl Session {
    #[cfg(target_os = "macos")]
    fn start() -> Result<Self, String> {
        use std::{
            io::{BufRead, BufReader, Write},
            process::{Command, Stdio},
        };
        let path = super::worker::install_helper(
            "overseer-mixer",
            include_bytes!(concat!(env!("OUT_DIR"), "/overseer-mixer")),
        )?;
        let lock = std::fs::File::create(path.with_extension("lock")).map_err(|e| e.to_string())?;
        lock.try_lock()
            .map_err(|_| "Another Overseer mixer is active".to_owned())?;
        let mut child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (commands, pending) = mpsc::channel::<Vec<u8>>();
        let (writer, reports) = mpsc::channel();
        // Coalesce rapid drags. Each command is a complete desired mix.
        thread::spawn(move || {
            while let Ok(line) = pending.recv() {
                if input
                    .write_all(&pending.try_iter().last().unwrap_or(line))
                    .is_err()
                {
                    break;
                }
            }
        });
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let Ok(states) = serde_json::from_str(&line)
                    && writer.send(states).is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            commands: Some(commands),
            reports,
            _lock: lock,
        })
    }

    #[cfg(not(target_os = "macos"))]
    fn start() -> Result<Self, String> {
        Err("App volume requires macOS".into())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Close stdin via the writer first so normal exit can ramp and stop
        // IO. A wedged HAL must not strand a helper after Overseer quits.
        self.commands.take();
        let deadline = Instant::now() + Duration::from_millis(1100);
        while Instant::now() < deadline {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
