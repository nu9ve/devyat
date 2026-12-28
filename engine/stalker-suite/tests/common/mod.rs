//! A QA root of its own per test: nothing here reads or writes the person's folders, nor their recycle bin.
#![allow(dead_code)]

use serde_json::Value;
use stalker_session::Result;
use stalker_suite::paths::QA_VARIABLE;
use stalker_suite::{AgentChanges, NotesEngine, Paths, Trash, VoiceNotes};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use tempfile::TempDir;

/// An environment with only these variables.
pub fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
    let pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|&(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
    move |key| {
        pairs
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    }
}

pub fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// The code of what failed.
pub fn code<T: std::fmt::Debug>(result: Result<T>) -> String {
    result.unwrap_err().code
}

pub fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

pub struct Sandbox {
    pub root: TempDir,
    pub paths: Paths,
    pub notes: VoiceNotes,
    pub changes: AgentChanges,
}

impl Sandbox {
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let paths = Paths::new(&env(&[(QA_VARIABLE, text(root.path()))]), None).unwrap();
        let notes = VoiceNotes::new(
            paths.suite.items.clone(),
            paths.default_library.clone(),
            Trash::for_paths(&paths),
        )
        .unwrap();
        let changes = AgentChanges::new(paths.agent_changes());
        Self {
            root,
            paths,
            notes,
            changes,
        }
    }

    pub fn engine(&self, text_for_agents: bool) -> NotesEngine<'_> {
        NotesEngine {
            notes: &self.notes,
            changes: &self.changes,
            text_for_agents,
        }
    }

    pub fn log(&self) -> String {
        let folder = self.notes.items_root().join("stalker").join("log");
        let mut files: Vec<PathBuf> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        files.sort();
        files
            .iter()
            .map(|file| fs::read_to_string(file).unwrap())
            .collect()
    }

    /// Every line of the log of items, parsed.
    pub fn lines(&self) -> Vec<Value> {
        self.log()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    pub fn item(&self, id: &str) -> Value {
        nu9ve_items::read_app(self.notes.items_root(), "stalker").items[id].clone()
    }
}

/// Another process of this user, which only waits.
pub struct Sleeper(Child);

impl Sleeper {
    pub fn start() -> Self {
        let mut command = if cfg!(windows) {
            let mut ping = Command::new("ping");
            ping.args(["-n", "60", "127.0.0.1"]);
            ping
        } else {
            let mut sleep = Command::new("sleep");
            sleep.arg("60");
            sleep
        };
        Self(command.stdout(Stdio::null()).spawn().unwrap())
    }

    pub fn pid(&self) -> u32 {
        self.0.id()
    }

    pub fn kill(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for Sleeper {
    fn drop(&mut self) {
        self.kill();
    }
}
