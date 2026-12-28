//! The trees of processes that an app of a preset is made of. Windows captures sound by tree: a process and all
//! those it started.

use crate::{apps, com};
use std::collections::HashMap;
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::core::{Owned, PWSTR};

/// Steps up a tree. Windows reuses the number of a process that ended, so parents could go in circles.
const DEEPEST: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Process {
    pub id: u32,
    pub parent: u32,
    /// Name of its executable, in lowercase.
    pub executable: String,
}

/// Every process there is. Empty when Windows does not say.
pub(super) fn running() -> Vec<Process> {
    let mut found = Vec::new();
    // SAFETY: a new handle, which `Owned` closes once.
    let Ok(snapshot) = (unsafe {
        CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map(|handle| Owned::new(handle))
    }) else {
        return found;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..PROCESSENTRY32W::default()
    };
    // SAFETY: a live snapshot, and an entry that says its size and outlives the calls.
    let mut next = unsafe { Process32FirstW(*snapshot, &mut entry) };
    while next.is_ok() {
        found.push(Process {
            id: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
            executable: com::text(&entry.szExeFile).to_lowercase(),
        });
        // SAFETY: as above.
        next = unsafe { Process32NextW(*snapshot, &mut entry) };
    }
    found
}

/// Finds the trees of the apps of a preset. It keeps what it learnt, so asking every second costs little.
pub(super) struct AppFinder {
    /// Ids as in [`crate::apps::AppIdentity`].
    apps: Vec<String>,
    known: HashMap<Process, bool>,
}

impl AppFinder {
    pub fn new(apps: Vec<String>) -> Self {
        Self {
            apps,
            known: HashMap::new(),
        }
    }

    /// The process at the top of each tree that is one of the apps.
    pub fn roots(&mut self, running: &[Process]) -> Vec<u32> {
        self.known = running
            .iter()
            .map(|process| {
                let is_app = self
                    .known
                    .get(process)
                    .copied()
                    .unwrap_or_else(|| self.apps.contains(&identity(process)));
                (process.clone(), is_app)
            })
            .collect();
        roots(running, |process| {
            self.known.get(process).copied().unwrap_or(false)
        })
    }
}

/// The id that [`crate::apps::of_process`] gives, without looking for its name.
fn identity(process: &Process) -> String {
    package_id(process.id).unwrap_or_else(|| process.executable.clone())
}

fn package_id(process: u32) -> Option<String> {
    let mut buffer = [0u16; 512];
    let mut length = buffer.len() as u32;
    // SAFETY: the handle is new and `Owned` closes it once; the buffer has the length it says.
    let result = unsafe {
        let process: Owned<HANDLE> =
            Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?);
        GetApplicationUserModelId(*process, &mut length, Some(PWSTR(buffer.as_mut_ptr())))
    };
    let id = (result == ERROR_SUCCESS).then(|| com::text(&buffer))?;
    (!id.is_empty()).then_some(id)
}

/// The matching processes that no other matching one started, directly or not.
fn roots(running: &[Process], is_app: impl Fn(&Process) -> bool) -> Vec<u32> {
    let by_id: HashMap<u32, &Process> = running.iter().map(|one| (one.id, one)).collect();
    running
        .iter()
        .filter(|process| is_app(process) && !ancestors(&by_id, process.id).any(&is_app))
        .map(|process| process.id)
        .collect()
}

/// From the parent up.
fn ancestors<'a>(
    by_id: &'a HashMap<u32, &'a Process>,
    process: u32,
) -> impl Iterator<Item = &'a Process> {
    let up = move |id: u32| {
        let parent = by_id.get(&id)?.parent;
        by_id
            .get(&parent)
            .copied()
            .filter(|found| parent != 0 && found.id != process)
    };
    std::iter::successors(up(process), move |one| up(one.id)).take(DEEPEST)
}

/// The top of Stalker's own tree: the app when it started this engine, or this process. Its sounds are never
/// part of a recording.
pub(super) fn own_root(running: &[Process]) -> u32 {
    top(running, std::process::id(), |process| {
        apps::is_own(process.id)
    })
}

fn top(running: &[Process], process: u32, is_own: impl Fn(&Process) -> bool) -> u32 {
    let by_id: HashMap<u32, &Process> = running.iter().map(|one| (one.id, one)).collect();
    ancestors(&by_id, process)
        .take_while(|ancestor| is_own(ancestor))
        .last()
        .map_or(process, |ancestor| ancestor.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(id: u32, parent: u32, executable: &str) -> Process {
        Process {
            id,
            parent,
            executable: executable.to_owned(),
        }
    }

    fn machine() -> Vec<Process> {
        vec![
            process(0, 0, "[system process]"),
            process(4, 0, "system"),
            process(100, 4, "explorer.exe"),
            process(200, 100, "chrome.exe"),
            process(201, 200, "chrome.exe"),
            process(202, 201, "helper.exe"),
            process(203, 202, "chrome.exe"),
            // Its parent ended.
            process(300, 999, "chrome.exe"),
            process(400, 100, "stalker.exe"),
            process(401, 400, "stalker-engine.exe"),
            // Two that say they started each other.
            process(500, 501, "circle.exe"),
            process(501, 500, "circle2.exe"),
        ]
    }

    #[test]
    fn an_app_is_the_top_of_each_of_its_trees() {
        let machine = machine();
        let of = |name: &'static str| roots(&machine, move |process| process.executable == name);
        assert_eq!(of("chrome.exe"), [200, 300]);
        assert_eq!(of("helper.exe"), [202]);
        assert_eq!(of("editor.exe"), [0_u32; 0]);
        assert_eq!(of("circle.exe"), [500]);
        // Two apps chosen, one inside the other, are heard once.
        let both = roots(&machine, |process| {
            ["chrome.exe", "helper.exe"].contains(&process.executable.as_str())
        });
        assert_eq!(both, [200, 300]);
    }

    #[test]
    fn stalker_is_the_app_that_started_the_engine() {
        let machine = machine();
        let is_own = |process: &Process| process.executable.starts_with("stalker");
        assert_eq!(top(&machine, 401, is_own), 400);
        assert_eq!(top(&machine, 400, is_own), 400);
        // From a terminal, only itself.
        assert_eq!(top(&machine, 202, is_own), 202);
        assert_eq!(top(&[], 7, is_own), 7);
    }

    #[test]
    fn this_process_is_found_by_its_executable() {
        let running = running();
        let own = running
            .iter()
            .find(|process| process.id == std::process::id())
            .unwrap();
        let mut finder = AppFinder::new(vec![own.executable.clone()]);
        assert!(!finder.roots(&running).is_empty());
        assert!(!finder.roots(&running).is_empty());
        assert!(AppFinder::new(Vec::new()).roots(&running).is_empty());
    }
}
