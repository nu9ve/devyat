//! Whether the control with the focus takes a password. UI Automation asks the app in front, which can take a
//! while or never answer, so it has a thread of its own that nobody waits for.

use super::privacy::Verdict;
use super::signal::{Outbox, Signal};
use crate::clock::{self, Epoch};
use crate::{Error, Result, apps, code, com};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomation2, UIA_CONTROLTYPE_ID,
    UIA_DocumentControlTypeId, UIA_PaneControlTypeId, UIA_WindowControlTypeId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ES_PASSWORD, GUITHREADINFO, GWL_STYLE, GetGUIThreadInfo, GetWindowLongW,
};
use windows::core::Interface;

/// How long UI Automation waits for an app, in ms. Text does not wait much longer than this.
const ANSWER_LIMIT_MS: u32 = 400;

/// Looks at the focus when asked.
pub(super) struct FocusWatch {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Default)]
struct State {
    asked: bool,
    stopped: bool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for a request. False when there will be no more.
    fn next(&self) -> bool {
        let mut state = self
            .wake
            .wait_while(self.lock(), |state| !state.asked && !state.stopped)
            .unwrap_or_else(PoisonError::into_inner);
        state.asked = false;
        !state.stopped
    }
}

impl FocusWatch {
    pub fn start(outbox: Outbox, epoch: Epoch) -> Result<Self> {
        com::join_apartment()?;
        let shared = Arc::new(Shared::default());
        let thread = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("stalker-input-focus".to_owned())
            .spawn(move || {
                let automation = automation();
                while thread.next() {
                    let asked = epoch.micros(clock::now());
                    let verdict = look(automation.as_ref());
                    outbox.send(Signal::FocusChecked { asked, verdict });
                }
            })
            .map_err(|error| {
                Error::new(
                    code::CAPTURE,
                    format!("No se pudo vigilar los campos de contraseña: {error}."),
                )
            })?;
        Ok(Self { shared })
    }

    /// Asks for a look. Several requests while it is busy are one, which starts after all of them.
    pub fn ask(&self) {
        self.shared.lock().asked = true;
        self.shared.wake.notify_all();
    }
}

impl Drop for FocusWatch {
    /// It does not wait for the thread: an app that hangs must not keep the recording from closing. The thread
    /// ends as soon as its question does.
    fn drop(&mut self) {
        self.shared.lock().stopped = true;
        self.shared.wake.notify_all();
    }
}

fn automation() -> Option<IUIAutomation> {
    // SAFETY: COM is ready for every thread of the process since `join_apartment`.
    let automation: IUIAutomation = unsafe {
        CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
            .or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER))
    }
    .ok()?;
    if let Ok(automation) = automation.cast::<IUIAutomation2>() {
        // SAFETY: a live object. Without these limits an app that hangs keeps the question for seconds.
        unsafe {
            let _ = automation.SetConnectionTimeout(ANSWER_LIMIT_MS);
            let _ = automation.SetTransactionTimeout(ANSWER_LIMIT_MS);
        }
    }
    Some(automation)
}

fn look(automation: Option<&IUIAutomation>) -> Verdict {
    let window = focused_window();
    let class = window.map_or_else(String::new, apps::class_name);
    let is_edit = is_edit(&class);
    // SAFETY: takes any value; a window that no longer exists gives 0.
    let style = window.map_or(0, |window| unsafe { GetWindowLongW(window, GWL_STYLE) });
    if is_edit && style & ES_PASSWORD != 0 {
        return Verdict::Password;
    }
    match automation.and_then(ask_element) {
        Some((true, _)) => Verdict::Password,
        Some((false, kind)) => judge(&class, kind),
        // The classic control already said that it is not one.
        None if is_edit => Verdict::Plain,
        None => Verdict::Unknown,
    }
}

/// Whether the focused element takes a password, and its kind.
fn ask_element(automation: &IUIAutomation) -> Option<(bool, UIA_CONTROLTYPE_ID)> {
    // SAFETY: live objects of this process; each call only reads.
    unsafe {
        let element = automation.GetFocusedElement().ok()?;
        let is_password = element.CurrentIsPassword().ok()?.as_bool();
        let kind = element.CurrentControlType().unwrap_or_default();
        Some((is_password, kind))
    }
}

/// An element that says it takes no password. Some answer for a whole window because the app does not tell what
/// is inside: then nobody knows, and the text is left out.
fn judge(class: &str, kind: UIA_CONTROLTYPE_ID) -> Verdict {
    let is_container = kind == UIA_WindowControlTypeId || kind == UIA_PaneControlTypeId;
    // A page whose fields the browser has not described yet is only a document.
    let is_page = is_web(class) && kind == UIA_DocumentControlTypeId;
    // A console has no fields, only text.
    if (is_container && class != "ConsoleWindowClass") || is_page || kind.0 == 0 {
        Verdict::Unknown
    } else {
        Verdict::Plain
    }
}

/// Chromium, with everything built on it (Edge, Electron, WebView2), and Firefox.
fn is_web(class: &str) -> bool {
    class.starts_with("Chrome_") || class.starts_with("Mozilla")
}

/// The text boxes of Windows and those made from them, the ones where `ES_PASSWORD` has a meaning.
fn is_edit(class: &str) -> bool {
    let class = class.to_ascii_lowercase();
    class == "edit" || class == "tedit" || class.contains(".edit.") || class.contains("richedit")
}

/// The window with the keyboard focus, or the one in front.
fn focused_window() -> Option<HWND> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure says its size and outlives the call; 0 is the thread in front.
    unsafe { GetGUIThreadInfo(0, &mut info) }.ok()?;
    [info.hwndFocus, info.hwndActive]
        .into_iter()
        .find(|window| !window.is_invalid())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Accessibility::UIA_EditControlTypeId;

    #[test]
    fn a_window_that_does_not_say_what_is_inside_is_a_doubt() {
        let field = UIA_EditControlTypeId;
        assert_eq!(judge("Chrome_WidgetWin_1", field), Verdict::Plain);
        for kind in [UIA_PaneControlTypeId, UIA_DocumentControlTypeId] {
            assert_eq!(judge("Chrome_WidgetWin_1", kind), Verdict::Unknown);
            assert_eq!(judge("MozillaWindowClass", kind), Verdict::Unknown);
        }
        // The document of a word processor is where one writes.
        assert_eq!(judge("_WwG", UIA_DocumentControlTypeId), Verdict::Plain);
        assert_eq!(judge("Juego", UIA_WindowControlTypeId), Verdict::Unknown);
        assert_eq!(
            judge("ConsoleWindowClass", UIA_WindowControlTypeId),
            Verdict::Plain
        );
        assert_eq!(judge("Editor", UIA_CONTROLTYPE_ID(0)), Verdict::Unknown);
    }

    #[test]
    fn the_password_style_is_only_read_in_text_boxes() {
        assert!(is_edit("Edit"));
        assert!(is_edit("WindowsForms10.EDIT.app.0.141b42a_r8_ad1"));
        assert!(!is_edit("Button"));
        assert!(!is_edit("Chrome_WidgetWin_1"));
    }

    #[test]
    #[ignore = "mira el control que tiene el foco"]
    fn the_focus_of_this_pc_has_an_answer() {
        com::join_apartment().unwrap();
        println!("{:?}", look(automation().as_ref()));
    }
}
