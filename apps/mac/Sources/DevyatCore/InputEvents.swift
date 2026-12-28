import Foundation

// Contract for events.ndjson and highlights.json. Times are integer microseconds
// since the session epoch, the same clock as t=0 of every v3 media file.

public enum InputEventKind: String, Codable, Sendable {
    case key, typing, mods, mouse, move, scroll, app, canvas, gap, clipboard
}

/// One item of a copied file list: name and extension only (no path, no size).
public struct ClipboardFile: Codable, Equatable, Sendable {
    public var name: String
    public var ext: String?
    public var dir: Bool?
    public init(name: String, ext: String?, dir: Bool?) { self.name = name; self.ext = ext; self.dir = dir }
}

public struct InputEvent: Codable, Equatable, Sendable {
    public var t: Int64
    public var type: InputEventKind
    public var phase: String?
    public var code: Int?
    public var key: String?
    public var chars: String?
    public var mods: [String]?
    public var isRepeat: Bool?
    public var button: String?
    public var clicks: Int?
    public var pt: [Double]?
    public var n: [Double]?
    public var track: String?
    public var drag: Bool?
    public var dx: Double?
    public var dy: Double?
    public var pid: Int32?
    public var bundle: String?
    public var name: String?
    public var reason: String?
    public var until: Int64?
    public var rect: [Double]?
    // clipboard
    /// `copy`, `cut`, `paste`, or `change` (copied without a shortcut: menu, drag, another tool).
    public var op: String?
    /// Content identity within the session: a repeated copy of the same content keeps its id;
    /// a paste carries the id of what was pasted.
    public var clip: Int?
    public var kinds: [String]?
    public var files: [ClipboardFile]?
    public var fileCount: Int?
    public var textChars: Int?
    public var textLines: Int?
    public var preview: String?
    /// Why content details were withheld: `concealed` (password managers), `secretLike`.
    public var redacted: String?
    /// The time is when devyat noticed the change, not the gesture (no shortcut was seen).
    public var approx: Bool?

    private enum CodingKeys: String, CodingKey {
        case t, type, phase, code, key, chars, mods, isRepeat = "repeat", button, clicks, pt, n, track
        case drag, dx, dy, bundle, name, pid, reason, until, rect
        case op, clip, kinds, files, fileCount, textChars, textLines, preview, redacted, approx
    }

    public init(t: Int64, type: InputEventKind) { self.t = t; self.type = type }
}

public struct InputScreen: Codable, Equatable, Sendable {
    public var track: String
    /// Global CoreGraphics points [x, y, width, height] at start.
    public var rect: [Double]
    public var scale: Double
    public init(track: String, rect: [Double], scale: Double) { self.track = track; self.rect = rect; self.scale = scale }
}

public struct InputEventsHeader: Codable, Equatable, Sendable {
    public var type = "header"
    public var schema = InputEventsHeader.schemaName
    public var timescale = 1_000_000
    public var clock = "coremedia-host-clock"
    public var sessionID: UUID
    public var keyboard: KeyboardCapture
    /// Any of clicks/scroll/cursor (kept for readers of the first header).
    public var mouse: Bool
    public var clicks: Bool?
    public var scroll: Bool?
    public var cursor: Bool?
    public var clipboard: ClipboardCapture?
    public var keyboardLayout: String?
    public var screens: [InputScreen]
    /// Lines are written in non-decreasing `t` order.
    public var ordered: Bool?
    /// Modifier snapshots with physical Fn transitions and optional cursor anchors.
    public var modifierTracking: String?

    public static let schemaName = "devyat-events/1"

    public init(sessionID: UUID, keyboard: KeyboardCapture, mouse: Bool, keyboardLayout: String?, screens: [InputScreen]) {
        self.sessionID = sessionID; self.keyboard = keyboard; self.mouse = mouse
        self.keyboardLayout = keyboardLayout; self.screens = screens
    }

    public init(sessionID: UUID, settings: InputCaptureSettings, keyboard: KeyboardCapture, keyboardLayout: String?, screens: [InputScreen]) {
        self.init(sessionID: sessionID, keyboard: keyboard, mouse: settings.mouse, keyboardLayout: keyboardLayout, screens: screens)
        clicks = settings.clicks; scroll = settings.scroll; cursor = settings.cursor
        clipboard = settings.clipboard; ordered = true
    }
}

public enum InputEventLog {
    public struct Contents: Sendable {
        public var header: InputEventsHeader
        public var events: [InputEvent]
        /// Lines that could not be decoded, typically a last line cut by a crash.
        public var skippedLines: Int
    }

    public static func encoder() -> JSONEncoder {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.withoutEscapingSlashes]
        return encoder
    }

    public static func read(_ url: URL) throws -> Contents {
        let data = try Data(contentsOf: url)
        let decoder = JSONDecoder()
        var header: InputEventsHeader?
        var events: [InputEvent] = []
        var skipped = 0
        for line in data.split(separator: UInt8(ascii: "\n"), omittingEmptySubsequences: true) {
            let slice = Data(line)
            if header == nil {
                guard let decoded = try? decoder.decode(InputEventsHeader.self, from: slice),
                      CaptureNames.isSchema(decoded.schema, "events/1") else {
                    throw RecorderError.storage("events.ndjson no empieza con un encabezado \(InputEventsHeader.schemaName).")
                }
                header = decoded; continue
            }
            if let event = try? decoder.decode(InputEvent.self, from: slice) { events.append(event) } else { skipped += 1 }
        }
        guard let header else { throw RecorderError.storage("events.ndjson está vacío.") }
        return Contents(header: header, events: events, skippedLines: skipped)
    }
}

/// Turns a pasteboard snapshot into what the log may contain. Pure; the recorder reads
/// NSPasteboard and passes plain values here.
public enum ClipboardSummary {
    public struct Snapshot: Sendable {
        public var types: [String]
        public var text: String?
        /// File list as (name, isDirectory); no paths are kept.
        public var files: [(name: String, directory: Bool)]
        public init(types: [String], text: String?, files: [(name: String, directory: Bool)]) {
            self.types = types; self.text = text; self.files = files
        }
    }

    public struct Description: Equatable, Sendable {
        public var kinds: [String]
        public var files: [ClipboardFile]?
        public var fileCount: Int?
        public var textChars: Int?
        public var textLines: Int?
        public var preview: String?
        public var redacted: String?
        /// Session-local identity of the content; never written to disk.
        public var fingerprint: UInt64
    }

    /// Markers from nspasteboard.org that password managers and clipboard tools honor.
    public static let concealedTypes: Set<String> = [
        "org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType", "org.nspasteboard.AutoGeneratedType",
        "com.agilebits.onepassword", "de.petermaurer.TransientPasteboardType"
    ]
    public static let maximumListedFiles = 50
    public static let previewLength = 80

    public static func describe(_ snapshot: Snapshot, level: ClipboardCapture) -> Description {
        let types = Set(snapshot.types)
        var kinds: [String] = []
        if !snapshot.files.isEmpty { kinds.append("files") }
        if snapshot.files.isEmpty, types.contains("public.url") { kinds.append("url") }
        if snapshot.files.isEmpty, snapshot.text != nil, !types.contains("public.url") { kinds.append("text") }
        if !types.isDisjoint(with: ["public.png", "public.tiff", "public.jpeg", "public.heic", "com.adobe.pdf"]) { kinds.append("image") }
        if kinds.isEmpty { kinds.append("other") }
        var hasher = FNV1a()
        kinds.forEach { hasher.add($0) }
        snapshot.files.forEach { hasher.add($0.name); hasher.add($0.directory ? "/" : "") }
        if snapshot.files.isEmpty, let text = snapshot.text { hasher.add(text) }
        var description = Description(kinds: kinds, fingerprint: hasher.value)
        if !types.isDisjoint(with: concealedTypes) {
            description.redacted = "concealed"
            return description
        }
        if !snapshot.files.isEmpty {
            description.fileCount = snapshot.files.count
            description.files = snapshot.files.prefix(maximumListedFiles).map { file in
                let url = URL(fileURLWithPath: file.name)
                let ext = url.pathExtension.isEmpty || file.directory ? nil : url.pathExtension.lowercased()
                return ClipboardFile(name: file.name, ext: ext, dir: file.directory ? true : nil)
            }
        } else if let text = snapshot.text {
            description.textChars = text.count
            description.textLines = text.isEmpty ? 0 : text.split(separator: "\n", omittingEmptySubsequences: false).count
            if level == .preview {
                if looksSecret(text) { description.redacted = "secretLike" } else { description.preview = preview(text) }
            }
        }
        return description
    }

    /// One line, newlines shown as ⏎, at most `previewLength` characters.
    public static func preview(_ text: String) -> String {
        let flat = text.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }.joined(separator: " ⏎ ")
        let collapsed = flat.replacingOccurrences(of: "\\s+", with: " ", options: .regularExpression)
        return collapsed.count > previewLength ? String(collapsed.prefix(previewLength - 1)) + "…" : collapsed
    }

    /// Conservative: API keys, tokens, private keys and long random-looking strings.
    public static func looksSecret(_ text: String) -> Bool {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.contains("PRIVATE KEY-----") { return true }
        let prefixes = ["sk-", "sk_live_", "pk_live_", "ghp_", "gho_", "github_pat_", "xoxb-", "xoxp-", "AKIA", "AIza", "eyJ"]
        for token in trimmed.split(whereSeparator: { $0.isWhitespace }) {
            let word = String(token)
            if prefixes.contains(where: word.hasPrefix) && word.count >= 16 { return true }
            let letters = word.contains { $0.isLetter }, digits = word.contains { $0.isNumber }
            if word.count >= 24, letters, digits, !word.contains("/"), !word.contains("."), Set(word).count >= 12 { return true }
        }
        return false
    }

    private struct FNV1a {
        var value: UInt64 = 0xcbf29ce484222325
        mutating func add(_ string: String) {
            for byte in string.utf8 { value ^= UInt64(byte); value = value &* 0x100000001b3 }
            value ^= 0xff; value = value &* 0x100000001b3
        }
    }
}

/// Virtual key codes (Carbon kVK_*) of keys whose meaning does not depend on layout.
public enum KeyNames {
    public static let special: [Int: String] = [
        36: "Return", 76: "Enter", 48: "Tab", 49: "Space", 51: "Backspace", 117: "Delete", 53: "Escape",
        123: "ArrowLeft", 124: "ArrowRight", 125: "ArrowDown", 126: "ArrowUp",
        115: "Home", 119: "End", 116: "PageUp", 121: "PageDown", 114: "Help",
        122: "F1", 120: "F2", 99: "F3", 118: "F4", 96: "F5", 97: "F6", 98: "F7", 100: "F8", 101: "F9",
        109: "F10", 103: "F11", 111: "F12", 105: "F13", 107: "F14", 113: "F15", 106: "F16",
        64: "F17", 79: "F18", 80: "F19", 90: "F20", 72: "VolumeUp", 73: "VolumeDown", 74: "Mute"
    ]
    public static let modifierCodes: Set<Int> = [54, 55, 56, 57, 58, 59, 60, 61, 62, 63]
    /// macOS sets the Fn flag on these keys even when Fn is not pressed.
    public static let implicitFunctionKeys: Set<String> = [
        "ArrowLeft", "ArrowRight", "ArrowDown", "ArrowUp", "Home", "End", "PageUp", "PageDown", "Delete", "Help",
        "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
        "F13", "F14", "F15", "F16", "F17", "F18", "F19", "F20"
    ]
    public static let navigation: Set<String> = [
        "ArrowLeft", "ArrowRight", "ArrowDown", "ArrowUp", "Tab", "Return", "Enter", "Escape",
        "Home", "End", "PageUp", "PageDown"
    ]
    public static let modifierOrder = ["ctrl", "opt", "shift", "cmd", "fn"]
    private static let modifierSymbols = ["ctrl": "⌃", "opt": "⌥", "shift": "⇧", "cmd": "⌘", "fn": "fn"]
    private static let keySymbols = [
        "Return": "⏎", "Enter": "⌤", "Tab": "⇥", "Space": "␣", "Backspace": "⌫", "Delete": "⌦", "Escape": "⎋",
        "ArrowLeft": "←", "ArrowRight": "→", "ArrowDown": "↓", "ArrowUp": "↑",
        "Home": "↖", "End": "↘", "PageUp": "⇞", "PageDown": "⇟"
    ]

    public static func symbol(forKey key: String) -> String {
        keySymbols[key] ?? (key.count == 1 ? key.uppercased() : key)
    }

    /// e.g. ["cmd", "shift"] + "p" → "⇧⌘P"
    public static func combo(mods: [String], key: String) -> String {
        modifierOrder.filter(mods.contains).compactMap { modifierSymbols[$0] }.joined() + symbol(forKey: key)
    }

    public static func isCommandLike(_ mods: [String]) -> Bool { mods.contains("cmd") || mods.contains("ctrl") }
}

public struct InputHighlights: Codable, Equatable, Sendable {
    public struct Shortcut: Codable, Equatable, Sendable {
        public var t: Int64; public var combo: String; public var key: String; public var mods: [String]; public var app: String?
    }
    public struct TypingRun: Codable, Equatable, Sendable {
        public var start: Int64; public var end: Int64
        /// nil when the keyboard level is `shortcuts`: rhythm only, no content.
        public var text: String?
        public var keystrokes: Int
        public var submitted: Bool
        public var app: String?
    }
    public struct KeySequence: Codable, Equatable, Sendable {
        public var start: Int64; public var end: Int64; public var keys: [String]; public var symbols: String; public var app: String?
    }
    public struct ClickBurst: Codable, Equatable, Sendable {
        public var start: Int64; public var end: Int64; public var count: Int
        public var pt: [Double]?; public var n: [Double]?; public var track: String?; public var app: String?
    }
    public struct ModifiedClick: Codable, Equatable, Sendable {
        public var t: Int64; public var combo: String; public var button: String; public var mods: [String]
        public var pt: [Double]?; public var n: [Double]?; public var track: String?; public var app: String?
    }
    public struct AppRange: Codable, Equatable, Sendable {
        public var start: Int64; public var end: Int64; public var bundle: String; public var name: String?
    }
    public struct Gap: Codable, Equatable, Sendable {
        public var start: Int64; public var end: Int64; public var reason: String
    }
    public struct ClipboardPaste: Codable, Equatable, Sendable {
        public var t: Int64; public var app: String?
    }
    /// One copied content: repeated copies of it within 3 s count as `repeats`
    /// (a nervous triple ⌘C is one item), and every paste of it is listed.
    public struct ClipboardItem: Codable, Equatable, Sendable {
        public var clip: Int
        public var t: Int64
        /// `copy`, `cut`, `change`, or `existing` (pasted content copied before recording).
        public var op: String
        public var repeats: Int
        public var kinds: [String]
        public var files: [ClipboardFile]?
        public var fileCount: Int?
        public var textChars: Int?
        public var preview: String?
        public var redacted: String?
        public var app: String?
        public var pastes: [ClipboardPaste]
    }

    public var schema = "devyat-highlights/1"
    public var timescale = 1_000_000
    public var shortcuts: [Shortcut] = []
    public var typingRuns: [TypingRun] = []
    public var keySequences: [KeySequence] = []
    public var clickBursts: [ClickBurst] = []
    public var modifiedClicks: [ModifiedClick] = []
    public var apps: [AppRange] = []
    public var gaps: [Gap] = []
    public var clipboard: [ClipboardItem] = []

    public init() {}
}

/// Pure O(n) derivation; Clipper may re-run it with its own thresholds on the raw log.
public enum HighlightDeriver {
    public struct Rules: Sendable {
        public var typingPause: Int64 = 1_200_000
        public var sequencePause: Int64 = 800_000
        public var burstInterval: Int64 = 350_000
        public var burstRadius: Double = 24
        public var burstMinimum = 3
        public var copyRepeatWindow: Int64 = 3_000_000
        public init() {}
    }

    public static func derive(_ events: [InputEvent], end: Int64? = nil, rules: Rules = Rules()) -> InputHighlights {
        var out = InputHighlights()
        let sessionEnd = max(end ?? 0, events.last?.t ?? 0)
        var app: (bundle: String, name: String?, start: Int64)?
        var typing: InputHighlights.TypingRun?
        var sequence: InputHighlights.KeySequence?
        var burst: (events: [InputEvent], last: Int64)?

        func closeTyping() { if let run = typing { out.typingRuns.append(run) }; typing = nil }
        func closeSequence() {
            if let seq = sequence, seq.keys.count >= 2 { out.keySequences.append(seq) }
            sequence = nil
        }
        func closeBurst() {
            if let current = burst, current.events.count >= rules.burstMinimum, let first = current.events.first {
                out.clickBursts.append(.init(start: first.t, end: current.last, count: current.events.count,
                    pt: first.pt, n: first.n, track: first.track, app: app?.bundle))
            }
            burst = nil
        }
        func typingKeystroke(_ event: InputEvent, text: String?) {
            if var run = typing, event.t - run.end <= rules.typingPause {
                run.end = event.t; run.keystrokes += 1
                if let text { run.text = (run.text ?? "") + text }
                typing = run
            } else {
                closeTyping()
                typing = .init(start: event.t, end: event.t, text: text, keystrokes: 1, submitted: false, app: app?.bundle)
            }
        }

        for event in events {
            switch event.type {
            case .app:
                closeTyping(); closeSequence(); closeBurst()
                if let current = app { out.apps.append(.init(start: current.start, end: event.t, bundle: current.bundle, name: current.name)) }
                app = event.bundle.map { ($0, event.name, event.t) }
            case .clipboard:
                let op = event.op ?? "change"
                if op == "paste" {
                    let paste = InputHighlights.ClipboardPaste(t: event.t, app: app?.bundle)
                    if let index = out.clipboard.lastIndex(where: { $0.clip == event.clip }) {
                        out.clipboard[index].pastes.append(paste)
                    } else {
                        out.clipboard.append(.init(clip: event.clip ?? 0, t: event.t, op: "existing", repeats: 1, kinds: event.kinds ?? [],
                            files: event.files, fileCount: event.fileCount, textChars: event.textChars, preview: event.preview,
                            redacted: event.redacted, app: nil, pastes: [paste]))
                    }
                } else if let last = out.clipboard.last, last.clip == event.clip, last.pastes.isEmpty,
                          event.t - last.t <= rules.copyRepeatWindow {
                    out.clipboard[out.clipboard.count - 1].repeats += 1
                } else {
                    out.clipboard.append(.init(clip: event.clip ?? 0, t: event.t, op: op, repeats: 1, kinds: event.kinds ?? [],
                        files: event.files, fileCount: event.fileCount, textChars: event.textChars, preview: event.preview,
                        redacted: event.redacted, app: app?.bundle, pastes: []))
                }
            case .gap:
                closeTyping(); closeSequence(); closeBurst()
                out.gaps.append(.init(start: event.t, end: event.until ?? event.t, reason: event.reason ?? "unknown"))
            case .typing where event.phase != "up":
                closeSequence()
                typingKeystroke(event, text: nil)
            case .key where event.phase == "down":
                let mods = event.mods ?? []
                let key = event.key ?? ""
                if KeyNames.isCommandLike(mods) {
                    closeSequence()
                    if event.isRepeat != true {
                        out.shortcuts.append(.init(t: event.t, combo: KeyNames.combo(mods: mods, key: key), key: key, mods: mods, app: app?.bundle))
                    }
                    continue
                }
                if key == "Backspace", var run = typing, event.t - run.end <= rules.typingPause {
                    run.end = event.t; run.keystrokes += 1
                    if var text = run.text, !text.isEmpty { text.removeLast(); run.text = text }
                    typing = run; continue
                }
                if (key == "Return" || key == "Enter"), var run = typing, event.t - run.end <= rules.typingPause {
                    run.end = event.t; run.submitted = true
                    typing = run; closeTyping(); continue
                }
                if KeyNames.navigation.contains(key) {
                    closeTyping()
                    if var seq = sequence, event.t - seq.end <= rules.sequencePause {
                        seq.end = event.t; seq.keys.append(key); seq.symbols += " " + KeyNames.symbol(forKey: key)
                        sequence = seq
                    } else {
                        closeSequence()
                        sequence = .init(start: event.t, end: event.t, keys: [key], symbols: KeyNames.symbol(forKey: key), app: app?.bundle)
                    }
                    continue
                }
                if let chars = event.chars, !chars.isEmpty, KeyNames.special[event.code ?? -1] == nil || key == "Space" {
                    closeSequence()
                    typingKeystroke(event, text: key == "Space" ? " " : chars)
                }
            case .mouse where event.phase == "down":
                let mods = (event.mods ?? []).filter { $0 != "fn" }
                if !mods.isEmpty {
                    out.modifiedClicks.append(.init(t: event.t,
                        combo: KeyNames.combo(mods: mods, key: "") + "+clic",
                        button: event.button ?? "left", mods: mods, pt: event.pt, n: event.n, track: event.track, app: app?.bundle))
                }
                if let current = burst, event.t - current.last <= rules.burstInterval,
                   let origin = current.events.first?.pt, let pt = event.pt, origin.count == 2, pt.count == 2,
                   hypot(pt[0] - origin[0], pt[1] - origin[1]) <= rules.burstRadius {
                    burst = (current.events + [event], event.t)
                } else {
                    closeBurst()
                    burst = ([event], event.t)
                }
            default:
                break
            }
        }
        closeTyping(); closeSequence(); closeBurst()
        if let current = app { out.apps.append(.init(start: current.start, end: sessionEnd, bundle: current.bundle, name: current.name)) }
        return out
    }
}
