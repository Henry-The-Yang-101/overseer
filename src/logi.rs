//! The Options+ agent loads button assignments from this SQLite database at startup.
//! These are private Options+ formats. Fail closed if the profile or action changes.
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, backup::NO_PROGRESS};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::Path,
    process::Command,
    thread::{self, JoinHandle},
    time::Duration,
};

const SLOT: &str = "mx-master-3s-2b034_c86";
const FORWARD: &str = "card_global_presets_osx_forward";
const SHORTCUT: &str = "card_global_presets_keyboard_shortcut";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Binding {
    Forward,
    One,
}

impl Binding {
    fn label(self) -> &'static str {
        match self {
            Self::Forward => "Forward",
            Self::One => "1",
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Forward => Self::One,
            Self::One => Self::Forward,
        }
    }

    // Match the native macOS Forward gesture and the unmodified top-row 1.
    fn assignment(self) -> Value {
        let card = match self {
            Self::Forward => json!({
                "id": FORWARD, "attribute": "MACRO_PLAYBACK", "name": "ASSIGNMENT_NAME_FORWARD",
                "icons": {"icons": ["Forward.png", "Forward.svg"], "uri": "pipeline://system_actions/"},
                "macro": {"mouse": {"action": "OSX_GESTURE_FORWARD"}, "type": "MOUSE"},
                "readOnly": true, "tags": ["PRESET_TAG_KEY_OR_BUTTON", "PRESET_TAG_LPS_SUPPORTED"],
                "taskId": 61
            }),
            Self::One => json!({
                "id": SHORTCUT, "attribute": "MACRO_PLAYBACK", "name": "ASSIGNMENT_NAME_KEYBOARD_SHORTCUT",
                "icons": {"icons": ["Shortcut.png", "Shortcut.svg"], "uri": "pipeline://system_actions/"},
                "macro": {"actionName": "keyboard_none", "type": "KEYSTROKE",
                    "keystroke": {"code": 30, "displayCharacter": "1", "virtualKeyId": "VK_1"}},
                "tags": ["PRESET_TAG_KEY_OR_BUTTON", "PRESET_TAG_MACROS_UNSUPPORTED", "PRESET_KEYBOARD_FUNCTIONS"],
                "taskId": 73
            }),
        };
        json!({"slotId": SLOT, "cardId": card["id"], "card": card, "tags": ["UI_PAGE_BUTTONS"]})
    }
}

fn open(path: &Path, flags: OpenFlags) -> Result<Connection> {
    let db =
        Connection::open_with_flags(path, flags).context("Cannot open Logi Options+ settings")?;
    db.busy_timeout(Duration::from_millis(250))?;
    Ok(db)
}

fn settings(db: &Connection) -> Result<Value> {
    let bytes: Vec<u8> =
        db.query_one("SELECT file FROM data WHERE _id = 1", [], |row| row.get(0))?;
    serde_json::from_slice(&bytes).context("Unrecognized Logi Options+ settings")
}

#[derive(Debug, PartialEq, Eq)]
struct Target {
    profile: String,
    index: usize,
    binding: Binding,
}

fn target(doc: &Value) -> Result<Target> {
    let mut defaults = doc
        .as_object()
        .context("Invalid Logi profile data")?
        .iter()
        .filter(|(key, profile)| {
            key.starts_with("profile-") && profile["name"] == "PROFILE_NAME_DEFAULT"
        });
    let (key, profile) = defaults.next().context("Missing global Logi profile")?;
    ensure!(
        defaults.next().is_none()
            && profile.get("baseProfileId").is_none()
            && profile["id"] == profile["applicationId"]
            && key.strip_prefix("profile-") == profile["id"].as_str()
            && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
        "Ambiguous global Logi profile"
    );
    let mut slots = profile["assignments"]
        .as_array()
        .context("Missing Logi assignments")?
        .iter()
        .enumerate()
        .filter(|(_, a)| a["slotId"] == SLOT);
    let (index, assignment) = slots
        .next()
        .context("No MX Master 3S forward button in Options+")?;
    ensure!(
        slots.next().is_none(),
        "Duplicate MX Master 3S forward buttons"
    );
    let binding = [Binding::Forward, Binding::One]
        .into_iter()
        .find(|b| *assignment == b.assignment())
        .context("MX button unchanged · expected Forward or plain 1")?;
    Ok(Target {
        profile: key.clone(),
        index,
        binding,
    })
}

// Keep the write in one transaction. SQLite copies all other JSON values without
// round-tripping unrelated numbers through floating point or losing unknown keys.
fn replace(db: &mut Connection, expected: &Target, backup: Option<&Path>) -> Result<Target> {
    let tx = db.transaction()?;
    let mut doc = settings(&tx)?;
    let mut slot = target(&doc)?;
    ensure!(&slot == expected, "Logi profile changed · try again");
    if let Some(dir) = backup {
        let temp = tempfile::tempdir_in(dir)?;
        let file = tempfile::NamedTempFile::new_in(temp.path())?;
        tx.backup("main", file.path(), NO_PROGRESS)?;
        // A standalone backup must be readable without WAL sidecars.
        let copy = open(file.path(), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        copy.pragma_update(None, "journal_mode", "DELETE")?;
        ensure!(settings(&copy)? == doc, "Could not verify Logi backup");
        drop(copy);
        file.persist(dir.join("logi-settings.db.bak"))?;
    }
    slot.binding = slot.binding.other();
    let path = format!("$.{}.assignments[{}]", slot.profile, slot.index);
    let next = slot.binding.assignment();
    tx.execute(
        "UPDATE data SET file = CAST(json_replace(CAST(file AS TEXT), ?1, json(?2)) AS BLOB) WHERE _id = 1",
        (&path, next.to_string()),
    )?;
    doc[&slot.profile]["assignments"][slot.index] = next;
    ensure!(settings(&tx)? == doc, "Unexpected Logi settings change");
    tx.commit()?;
    Ok(slot)
}

fn support() -> Result<std::path::PathBuf> {
    Ok(std::env::home_dir()
        .context("Missing home directory")?
        .join("Library/Application Support"))
}

fn database() -> Result<std::path::PathBuf> {
    Ok(support()?.join("LogiOptionsPlus/settings.db"))
}

fn agent_pid(service: &str) -> Result<u32> {
    let agent = Command::new("/bin/launchctl")
        .args(["print", service])
        .output()?;
    let details = String::from_utf8_lossy(&agent.stdout);
    ensure!(
        agent.status.success()
            && details.contains("state = running")
            && details.contains("/logioptionsplus_agent.app/Contents/MacOS/logioptionsplus_agent"),
        "Open Logi Options+ and try again"
    );
    details
        .lines()
        .find_map(|line| line.trim().strip_prefix("pid = ")?.parse().ok())
        .context("Options+ helper is not running")
}

// Same per-user job and lifecycle as Options+'s unloadBackend/loadBackend
// scripts. The agent flushes cached settings on exit, so wait for it to finish.
const PLIST: &str = "/Library/LaunchAgents/com.logi.optionsplus.plist";

fn launchctl(action: &str, domain: &str) -> bool {
    Command::new("/bin/launchctl")
        .args([action, domain, PLIST])
        .output()
        .is_ok_and(|o| o.status.success())
}

struct StoppedAgent<'a> {
    domain: &'a str,
    stopped: bool,
}

impl<'a> StoppedAgent<'a> {
    fn stop(domain: &'a str, pid: u32) -> Result<Self> {
        ensure!(
            launchctl("bootout", domain),
            "Could not stop Options+ helper"
        );
        let guard = Self {
            domain,
            stopped: true,
        };
        for _ in 0..100 {
            // SAFETY: signal zero only checks if this process still exists.
            if unsafe { libc::kill(pid as i32, 0) } == -1
                && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
            {
                return Ok(guard);
            }
            thread::sleep(Duration::from_millis(50));
        }
        anyhow::bail!("Options+ helper is still shutting down")
    }

    fn restart(&mut self) -> Result<()> {
        for _ in 0..3 {
            if launchctl("bootstrap", self.domain) {
                self.stopped = false;
                return Ok(());
            }
            thread::sleep(Duration::from_millis(200));
        }
        anyhow::bail!("Restart failed · reopen Logi Options+")
    }
}

impl Drop for StoppedAgent<'_> {
    fn drop(&mut self) {
        if self.stopped {
            let _ = self.restart();
        }
    }
}

fn toggle() -> Result<Binding> {
    let dir = support()?.join("Overseer");
    fs::create_dir_all(&dir)?;
    let lock = File::options()
        .create(true)
        .append(true)
        .open(dir.join("logi.lock"))?;
    lock.try_lock()
        .context("Another MX switch is in progress")?;
    let path = database()?;
    let original = target(&settings(&open(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?)?)?;
    // SAFETY: getuid has no preconditions.
    let domain = format!("gui/{}", unsafe { libc::getuid() });
    let service = format!("{domain}/com.logi.cp-dev-mgr");
    let pid = agent_pid(&service)?;
    let mut guard = StoppedAgent::stop(&domain, pid)?;
    let change = open(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .and_then(|mut db| replace(&mut db, &original, Some(&dir)));
    // Even a rejected write must leave the agent running.
    if let Err(error) = guard.restart() {
        if let Ok(next) = change {
            let mut db = open(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            replace(&mut db, &next, None).context("Check MX button · reopen Logi Options+")?;
        }
        return Err(error);
    }
    let expected = change?;
    thread::sleep(Duration::from_secs(1));
    ensure!(
        agent_pid(&service)? != pid,
        "Options+ helper did not restart"
    );
    let db = open(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    ensure!(
        target(&settings(&db)?)? == expected,
        "Check MX button · Options+ changed settings"
    );
    Ok(expected.binding)
}

#[derive(Default)]
pub(crate) struct MouseButton {
    binding: Option<Binding>,
    pending: Option<JoinHandle<Result<Binding>>>,
}

impl MouseButton {
    pub fn refresh(&mut self) {
        if self.pending.is_none() {
            self.binding = database()
                .and_then(|path| open(&path, OpenFlags::SQLITE_OPEN_READ_ONLY))
                .and_then(|db| target(&settings(&db)?))
                .ok()
                .map(|t| t.binding);
        }
    }

    pub fn label(&self) -> Option<&'static str> {
        if self.pending.is_some() {
            Some("switching")
        } else {
            self.binding.map(Binding::label)
        }
    }

    pub fn start(&mut self) {
        if self.pending.is_none() {
            self.pending = Some(thread::spawn(toggle));
        }
    }

    pub fn poll(&mut self) -> Option<String> {
        if !self.pending.as_ref()?.is_finished() {
            return None;
        }
        let result = self
            .pending
            .take()?
            .join()
            .unwrap_or_else(|_| Err(anyhow::anyhow!("MX switch interrupted")));
        Some(match result {
            Ok(binding) => {
                self.binding = Some(binding);
                format!("MX Master 3S · global thumb button → {}", binding.label())
            }
            Err(e) => {
                self.refresh();
                format!("MX · {e}")
            }
        })
    }
}

impl Drop for MouseButton {
    fn drop(&mut self) {
        // A quick quit mustn't strand a committed mapping before the reload.
        if let Some(job) = self.pending.take() {
            let _ = job.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_changes_only_the_global_mx_slot_and_backs_up_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Connection::open(dir.path().join("settings.db")).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode=WAL; CREATE TABLE data(_id INTEGER PRIMARY KEY, file BLOB);",
        )
        .unwrap();
        let original = json!({
            "profile-a": {"name":"PROFILE_NAME_DEFAULT", "id":"a", "applicationId":"a",
                "assignments":[{"slotId":"other_c86"}, Binding::One.assignment()]},
            "profile-b": {"baseProfileId":"a", "assignments":[Binding::Forward.assignment()]},
            "unrelated": 1234567890123456789_u64
        });
        db.execute(
            "INSERT INTO data VALUES(1, ?)",
            [original.to_string().as_bytes()],
        )
        .unwrap();
        let slot = target(&original).unwrap();
        let changed = replace(&mut db, &slot, Some(dir.path())).unwrap();
        let mut wanted = original.clone();
        wanted["profile-a"]["assignments"][1] = Binding::Forward.assignment();
        assert_eq!(settings(&db).unwrap(), wanted);
        assert!(replace(&mut db, &slot, None).is_err());
        let backup = open(
            &dir.path().join("logi-settings.db.bak"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        assert_eq!(settings(&backup).unwrap(), original);
        replace(&mut db, &changed, None).unwrap();
        assert_eq!(settings(&db).unwrap(), original);
    }

    #[test]
    fn refuses_modified_shortcuts_and_duplicate_slots() {
        let mut doc = json!({"profile-a": {"name":"PROFILE_NAME_DEFAULT", "id":"a", "applicationId":"a",
            "assignments":[Binding::One.assignment(), Binding::Forward.assignment()]}});
        assert!(target(&doc).is_err());
        let assignments = doc["profile-a"]["assignments"].as_array_mut().unwrap();
        assignments.pop();
        assignments[0]["card"]["macro"]["keystroke"]["modifiers"] = json!([227]);
        assert!(target(&doc).is_err());
    }
}
