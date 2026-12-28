//! What is kept of the clipboard: the cases of CoreTests.swift, and Windows' formats and shortcuts.

use stalker_events::*;
use stalker_session::ClipboardCapture::{Names, Preview};

fn snapshot(types: &[&str], text: Option<&str>, files: &[(&str, bool)]) -> Snapshot {
    Snapshot {
        types: types.iter().map(|name| (*name).to_owned()).collect(),
        text: text.map(Into::into),
        files: files
            .iter()
            .map(|(name, directory)| CopiedFile {
                name: (*name).to_owned(),
                directory: *directory,
            })
            .collect(),
    }
}

fn file(name: &str, ext: Option<&str>, dir: Option<bool>) -> ClipboardFile {
    ClipboardFile {
        name: name.into(),
        ext: ext.map(Into::into),
        dir,
    }
}

const TEXT: &str = "public.utf8-plain-text";

#[test]
fn keeps_names_not_paths_and_withholds_secrets() {
    let mac = |snapshot: &Snapshot, level| describe(Platform::Mac, snapshot, level);
    let finder = snapshot(
        &["public.file-url", TEXT],
        None,
        &[("demo.mov", false), ("Clips", true), ("intro.MP4", false)],
    );
    let files = mac(&finder, Names);
    assert_eq!(files.kinds, ["files"]);
    assert_eq!((files.file_count, files.text_chars), (Some(3), None));
    assert_eq!(files.preview, None);
    let listed = [
        file("demo.mov", Some("mov"), None),
        file("Clips", None, Some(true)),
        file("intro.MP4", Some("mp4"), None),
    ];
    assert_eq!(files.files.as_deref(), Some(&listed[..]));

    let command = snapshot(&[TEXT], Some("git status\ngit add ."), &[]);
    let names = mac(&command, Names);
    assert_eq!(names.kinds, ["text"]);
    assert_eq!((names.text_chars, names.text_lines), (Some(20), Some(2)));
    assert_eq!(names.preview, None);
    let shown = mac(&command, Preview).preview;
    assert_eq!(shown.as_deref(), Some("git status ⏎ git add ."));

    let long = snapshot(&[TEXT], Some(&"palabra ".repeat(30)), &[]);
    let shown = mac(&long, Preview).preview.unwrap();
    assert_eq!(shown.chars().count(), 80);
    assert!(shown.ends_with('…'));

    let token = "export KEY=sk-proj-a8F3kQ9zL2mN7xV4bR6t";
    let secret = mac(&snapshot(&[TEXT], Some(token), &[]), Preview);
    assert_eq!(secret.preview, None);
    assert_eq!(secret.redacted.as_deref(), Some("secretLike"));
    assert!(secret.text_chars.is_some());

    let hidden = snapshot(&[TEXT, "org.nspasteboard.ConcealedType"], None, &[]);
    let concealed = mac(&hidden, Preview);
    assert_eq!(concealed.redacted.as_deref(), Some("concealed"));
    assert_eq!(concealed.text_chars, None);

    let url = snapshot(&["public.url", TEXT], Some("https://example.com/a"), &[]);
    assert_eq!(mac(&url, Names).kinds, ["url"]);
    // Same content, same fingerprint; different content, different.
    assert_eq!(mac(&finder, Names).fingerprint, files.fingerprint);
    assert_ne!(names.fingerprint, files.fingerprint);
}

#[test]
fn windows_formats_give_the_same_kinds() {
    let windows = |snapshot: &Snapshot| describe(Platform::Windows, snapshot, Preview);
    let text = snapshot(&["CF_UNICODETEXT"], Some("uno\r\ndos"), &[]);
    let described = windows(&text);
    assert_eq!(described.kinds, ["text"]);
    // `\r\n` is one character, as in Swift, and one line break.
    assert_eq!(
        (described.text_chars, described.text_lines),
        (Some(7), Some(2))
    );
    assert_eq!(described.preview.as_deref(), Some("uno ⏎ dos"));

    let picture = snapshot(&["CF_DIB", "PNG"], None, &[]);
    assert_eq!(windows(&picture).kinds, ["image"]);
    let link = snapshot(&["UniformResourceLocatorW"], Some("https://a.b"), &[]);
    assert_eq!(windows(&link).kinds, ["url"]);
    let other = snapshot(&["CF_LOCALE"], None, &[]);
    assert_eq!(windows(&other).kinds, ["other"]);

    for mark in [
        "ExcludeClipboardContentFromMonitorProcessing",
        "CanIncludeInClipboardHistory",
        "Clipboard Viewer Ignore",
    ] {
        let hidden = snapshot(&["CF_UNICODETEXT", mark], Some("hunter2"), &[]);
        assert!(is_concealed(Platform::Windows, &hidden.types));
        let described = windows(&hidden);
        assert_eq!(described.redacted.as_deref(), Some("concealed"));
        assert_eq!((described.preview, described.text_chars), (None, None));
    }
}

#[test]
fn a_long_path_is_not_a_secret() {
    let path = r"C:\Users\Persona\code\proyecto2\carpeta";
    assert!(!looks_secret(Platform::Windows, path));
    assert!(looks_secret(Platform::Windows, "a8F3kQ9zL2mN7xV4bR6tW1cY"));
    assert!(!looks_secret(
        Platform::Windows,
        "palabras normales de un texto"
    ));
    assert!(looks_secret(
        Platform::Mac,
        "-----BEGIN PRIVATE KEY-----\nabc"
    ));
}

#[test]
fn each_system_has_its_shortcuts() {
    use ClipboardOp::{Copy, Cut, Paste};
    let op = |platform, names: &[&str], code, base| {
        clipboard_op(platform, Modifiers::from_names(names), code, base)
    };
    let mac = |names: &[&str], code, base| op(Platform::Mac, names, code, base);
    assert_eq!(mac(&["cmd"], 8, Some("c")), Some(Copy));
    assert_eq!(mac(&["cmd", "shift"], 9, Some("V")), Some(Paste));
    assert_eq!(mac(&["cmd"], 7, None), Some(Cut));
    // The layout wins over the position of the key.
    assert_eq!(mac(&["cmd"], 8, Some("j")), None);
    assert_eq!(mac(&["ctrl"], 8, Some("c")), None);
    assert_eq!(mac(&["cmd", "opt"], 9, Some("v")), None);

    let windows = |names: &[&str], code| op(Platform::Windows, names, code, None);
    assert_eq!(windows(&["ctrl"], 0x43), Some(Copy));
    assert_eq!(windows(&["ctrl"], 0x58), Some(Cut));
    assert_eq!(windows(&["ctrl", "shift"], 0x56), Some(Paste));
    assert_eq!(windows(&["ctrl"], 0x2D), Some(Copy));
    assert_eq!(windows(&["shift"], 0x2D), Some(Paste));
    assert_eq!(windows(&["shift"], 0x2E), Some(Cut));
    // Win+V is the history, Ctrl+Alt+V another command, Ctrl+Supr erases a word.
    assert_eq!(windows(&["cmd"], 0x56), None);
    assert_eq!(windows(&["ctrl", "opt"], 0x56), None);
    assert_eq!(windows(&["ctrl"], 0x2E), None);
    assert_eq!(windows(&[], 0x43), None);
}
