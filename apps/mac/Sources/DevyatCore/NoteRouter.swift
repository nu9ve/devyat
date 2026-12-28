import Foundation
import Nu9veItems
import Nu9veJSON
import Nu9veRegistry

// Notes that sort themselves (v1 of «Voz, notas y lo que se captura en la suite»: deterministic, no model). The
// router reads the start of a note, as the person says it («En curado, …», «Para devyat…», «Tarea: …», «Claude,
// revisa…»), against a vocabulary (the suite's installed apps, nüün's projects, the person's own words and the
// types), and gives the note's tags. Nothing leaves the Mac and nothing is guessed from the whole text: what is not
// said at the start stays untagged, for the Bandeja.
//
// The tags are devyat's, in its own element (items §2, `tags`), with a prefix that says what they are:
// `para:claude`, `tipo:tarea`, `app:curado`, `proyecto:<slug>`, `tema:<slug>`. The project is a tag too, a
// suggestion: the view's `project` (items §5) is an annotation, the Bandeja's decision when the person confirms it.

/// One word (or several) the router looks for, and the tag it gives.
public struct NoteTerm: Equatable, Sendable {
    public enum Place: Equatable, Sendable {
        /// Anywhere in the start of the note.
        case anywhere
        /// At the start of a clause (after «va,», «bueno», …) or right after one of the cue words («en Nun», «para
        /// Cloud»): for words the transcription confuses with others («non», «cloud») and for the types («hay que»).
        case lead(cues: Set<String>)
    }

    public let tag: String
    /// Folded words of each phrase (no case, no accents).
    public let phrases: [[String]]
    public let place: Place

    public init(tag: String, phrases: [String], place: Place) {
        self.tag = tag
        self.phrases = phrases.map(NoteRouter.words).filter { !$0.isEmpty }
        self.place = place
    }
}

/// Everything the router knows: built from the installed apps, nüün's projects and the person's words.
public struct NoteVocabulary: Equatable, Sendable {
    public var terms: [NoteTerm]
    public init(terms: [NoteTerm]) { self.terms = terms }

    /// Words that put an app or a destination right after them: «en curado», «para devyat», «de nüün».
    public static let appCues: Set<String> = ["en", "para", "de", "del", "con", "sobre", "a"]
    /// Only these for a destination: «lo del Cloud» is the cloud, «para Cloud» is Claude.
    public static let agentCues: Set<String> = ["para", "pidele", "dile", "pregunta", "preguntale", "pasale"]

    /// The kinds of note, said at the start: «Tarea: …», «Hay que…», «Idea…», «Recuérdame…».
    public static let types: [NoteTerm] = [
        NoteTerm(tag: "tipo:tarea", phrases: ["tarea", "pendiente", "hay que", "tengo que", "tenemos que", "hay q", "to do"], place: .lead(cues: [])),
        NoteTerm(tag: "tipo:idea", phrases: ["idea", "se me ocurre", "se me ocurrio", "estoy pensando", "estaba pensando", "que tal si",
                                             "podriamos", "estaria bien", "seria bueno", "seria padre", "poder", "vamos a pensar"], place: .lead(cues: [])),
        NoteTerm(tag: "tipo:recordatorio", phrases: ["recordatorio", "recuerdame", "recordar", "acuerdate", "no olvidar", "no olvides",
                                                     "que no se me olvide"], place: .lead(cues: [])),
        NoteTerm(tag: "tipo:error", phrases: ["bug", "error", "falla", "fallo", "no funciona"], place: .lead(cues: [])),
    ]

    /// Who the note is for: «Claude, revisa…», «Para Codex…». Said at the start or after «para», never anywhere:
    /// «Cloud» is also the cloud.
    public static let agents: [NoteTerm] = [
        NoteTerm(tag: "para:claude", phrases: ["claude", "claude code", "clauloud", "claud", "cloud", "cloud code", "clod", "cloude", "clode"],
                 place: .lead(cues: agentCues)),
        NoteTerm(tag: "para:codex", phrases: ["codex", "codecs", "codec", "codex cli"], place: .lead(cues: agentCues)),
    ]

    /// What the transcription makes of the suite's apps, from the person's notes. `anywhere` are names that are not
    /// ordinary words; `lead` are those that are («curado», «non») and need «en», «para»… before them.
    static let appWords: [String: (anywhere: [String], lead: [String])] = [
        "nuun": (["nuun", "nuunn"], ["non", "nun", "noon", "nunn", "nu un"]),
        "fractos": (["fractos", "fractus"], ["fracto", "fractal", "fractals", "fractales"]),
        "curado": ([], ["curado", "curada"]),
        "devyat": (["stalker", "estalker", "devyat", "deviat", "debiat"], ["stocker", "stalke", "stoker"]),
        "soundbender": (["soundbender", "sound bender"], ["son bender", "sombender", "sound vendor"]),
        "neuf": (["neuf"], ["nef", "nuf"]),
        "clipper": (["clipper", "cliper", "klipper", "kliper"], []),
        "kyu": (["kyu"], ["kiu", "kiyu", "quiu"]),
        "jiu": (["jiu"], ["yiu", "jiu jitsu"]),
    ]

    /// An installed app's terms: its name anywhere, plus the known confusions.
    public static func app(_ name: String) -> [NoteTerm] {
        let tag = "app:\(name)"
        let known = appWords[name]
        var anywhere = known?.anywhere ?? []
        if known == nil { anywhere.append(name) }
        var terms: [NoteTerm] = []
        if !anywhere.isEmpty { terms.append(NoteTerm(tag: tag, phrases: anywhere, place: .anywhere)) }
        if let lead = known?.lead, !lead.isEmpty { terms.append(NoteTerm(tag: tag, phrases: lead, place: .lead(cues: appCues))) }
        return terms
    }

    /// nüün's projects, by name (`la-fabula-del-dron` is «la fábula del dron»). A name of fewer than four letters
    /// says too little; one of a single word is often an ordinary one («finales»), so it needs the start of a clause
    /// or «en», «para», «proyecto» before it.
    public static func project(_ name: String) -> NoteTerm? {
        let words = NoteRouter.words(name)
        guard let slug = NoteRouter.slug(name), words.joined().count >= 4 else { return nil }
        return NoteTerm(tag: "proyecto:\(slug)", phrases: [name],
                        place: words.count > 1 ? .anywhere : .lead(cues: appCues.union(["proyecto"])))
    }

    /// The person's words, one per line, from Settings › Notas de voz › Clasificar:
    ///
    ///     orden y caos                  → tema:orden-y-caos
    ///     cliente = cliente, la marca   → tema:cliente
    ///     app:kyu = cu, kiu             → app:kyu (another alias of an app)
    ///
    /// Before `=`, the tag (with no prefix it becomes `tema:`); after it, the words, separated by commas. Without `=`,
    /// the line is the word and its tag. `#` starts a comment. Returns the terms and the lines that did not read.
    public static func custom(_ text: String) -> (terms: [NoteTerm], problems: [String]) {
        var terms: [NoteTerm] = [], problems: [String] = []
        for raw in text.split(whereSeparator: \.isNewline) {
            let line = raw.split(separator: "#", maxSplits: 1, omittingEmptySubsequences: false).first.map(String.init)?
                .trimmingCharacters(in: .whitespaces) ?? ""
            guard !line.isEmpty else { continue }
            let parts = line.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false).map { $0.trimmingCharacters(in: .whitespaces) }
            let head = parts[0]
            let phrases = (parts.count == 2 ? parts[1] : head).split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }
                .filter { !NoteRouter.words($0).isEmpty }
            guard let tag = customTag(head), !phrases.isEmpty else { problems.append(line); continue }
            terms.append(NoteTerm(tag: tag, phrases: phrases, place: .anywhere))
        }
        return (terms, problems)
    }

    /// `prefix:slug` as written, or `tema:<slug>` for a bare word; nil when it does not slug.
    static func customTag(_ head: String) -> String? {
        let pieces = head.split(separator: ":", maxSplits: 1).map(String.init)
        if pieces.count == 2, let prefix = NoteRouter.slug(pieces[0]), let rest = NoteRouter.slug(pieces[1]) {
            let tag = "\(prefix):\(rest)"
            return tag.count <= 64 ? tag : nil
        }
        guard let slug = NoteRouter.slug(head) else { return nil }
        let tag = "tema:\(slug)"
        return tag.count <= 64 ? tag : nil
    }

    /// The vocabulary of this Mac: the types, the destinations, the installed apps, nüün's projects and the person's
    /// words, in that order (the first term that matches a tag wins nothing: every tag found is kept).
    /// Tools of the suite with no app in `installed/` that a note can still be for: Clipper is a CLI and an engine, and
    /// a note «para Clipper» (something to run or automate) is not one «para neuf» (something to edit by eye).
    public static let suiteTools = ["clipper"]

    public static func standard(apps: [String], projects: [String], custom text: String) -> NoteVocabulary {
        let names = apps + suiteTools.filter { !apps.contains($0) }
        return NoteVocabulary(terms: types + agents + names.flatMap(app) + projects.compactMap(project) + custom(text).terms)
    }

    /// The person's words, as Settings keeps them: a text in devyat's defaults (`AgentAccess.defaults`, shared by the
    /// app and the `devyat-session` of its bundle).
    public static let customKey = "notes.vocabulary"
    public static func customText(defaults: UserDefaults) -> String { defaults.string(forKey: customKey) ?? "" }

    /// The vocabulary for this run: installed apps, the projects given (nüün's, when they were at hand) and the words
    /// in the defaults.
    public static func current(projects: [String], defaults: UserDefaults,
                               environment: [String: String] = ProcessInfo.processInfo.environment) -> NoteVocabulary {
        standard(apps: installedApps(environment: environment), projects: projects, custom: customText(defaults: defaults))
    }

    /// The suite's installed apps (registry §10.1), devyat included: the names of the valid records in
    /// `installed/`. Reading is cheap and never launches anything.
    public static func installedApps(environment: [String: String] = ProcessInfo.processInfo.environment) -> [String] {
        guard let directory = InstalledApps.directory(environment: environment),
              let names = try? FileManager.default.contentsOfDirectory(atPath: directory.path) else { return [] }
        let apps = names.filter { $0.hasSuffix(".json") }.map { String($0.dropLast(5)) }.filter { name in
            if case .success? = InstalledApps.read(app: name, in: directory) { return true }
            return false
        }
        // The record of before the app changed its name is this same app.
        return Set(apps.map { $0 == VoiceNotes.formerApp ? VoiceNotes.app : $0 }).sorted()
    }
}

/// What the router says of one note.
public struct NoteRouting: Equatable, Sendable {
    /// In order: destination, type, apps, project, the person's words.
    public var tags: [String]
    /// The project's slug, when one was found (also in `tags` as `proyecto:<slug>`).
    public var project: String?
}

public enum NoteRouter {
    /// The tags that are the router's: they are recomputed every time it runs. Any other tag (an assistant's, one
    /// the person wrote with another prefix) is kept as it is.
    public static let prefixes = ["para:", "tipo:", "app:", "proyecto:", "tema:"]
    /// How much of the note is read: the first sentence, or the first two when the first is a word or three («Va.»),
    /// and never more than this many words.
    static let maxWords = 30
    /// Said at the start of a clause without meaning anything: skipped before looking for a type or a name.
    static let fillers: Set<String> = ["va", "vale", "ok", "okay", "bueno", "este", "eh", "oye", "mira", "si", "y", "entonces",
                                       "pues", "ah", "ya", "a ver", "o sea", "nota", "otra"]

    public static func isRouterTag(_ tag: String) -> Bool { prefixes.contains { tag.hasPrefix($0) } }

    /// The tags of a note from its text. Pure: the same text and vocabulary give the same tags.
    public static func route(_ text: String?, vocabulary: NoteVocabulary) -> NoteRouting {
        let words = start(of: text ?? "")
        guard !words.isEmpty else { return NoteRouting(tags: [], project: nil) }
        let leads = leadPositions(words)
        var found: [(tag: String, at: Int)] = []
        for term in vocabulary.terms {
            guard let at = firstMatch(term, in: words, leads: leads) else { continue }
            if let index = found.firstIndex(where: { $0.tag == term.tag }) {
                found[index].at = min(found[index].at, at)
            } else {
                found.append((term.tag, at))
            }
        }
        // One type and one project, the first said; every app and every word of the person.
        func first(_ prefix: String) -> String? {
            found.filter { $0.tag.hasPrefix(prefix) }.min { $0.at < $1.at }?.tag
        }
        let destination = first("para:"), type = first("tipo:"), project = first("proyecto:")
        let rest = found.filter { !$0.tag.hasPrefix("para:") && !$0.tag.hasPrefix("tipo:") && !$0.tag.hasPrefix("proyecto:") }
        let apps = rest.filter { $0.tag.hasPrefix("app:") }.sorted { $0.at < $1.at }.map(\.tag)
        let others = rest.filter { !$0.tag.hasPrefix("app:") }.sorted { $0.at < $1.at }.map(\.tag)
        let tags = [destination, type].compactMap { $0 } + apps + [project].compactMap { $0 } + others
        return NoteRouting(tags: Array(tags.prefix(16)), project: project.map { String($0.dropFirst("proyecto:".count)) })
    }

    /// A note's tags after routing: the ones that are not the router's stay, first and as they were; the router's
    /// are replaced by the new ones. At most 64 (items §2).
    public static func merged(existing: [String], routed: [String]) -> [String] {
        var out = existing.filter { !isRouterTag($0) }
        for tag in routed where !out.contains(tag) { out.append(tag) }
        return Array(out.prefix(64))
    }

    // MARK: Reading the start of a note

    struct Word: Equatable {
        let text: String
        /// First of the note, or after `,` `:` `;` `—`, or of a sentence.
        let clause: Bool
    }

    /// The folded words of the first sentence (or two), each with whether it starts a clause.
    static func start(of text: String) -> [Word] {
        var sentences: [[Word]] = [[]]
        var current = "", clause = true
        func flush() {
            guard !current.isEmpty else { return }
            sentences[sentences.count - 1].append(Word(text: current, clause: clause))
            current = ""; clause = false
        }
        for character in fold(text) {
            if character.isLetter || character.isNumber {
                current.append(character)
            } else {
                flush()
                if ".?!¿¡\n".contains(character) {
                    if !(sentences.last?.isEmpty ?? true) { sentences.append([]) }
                    clause = true
                } else if ",:;—–-".contains(character) {
                    clause = true
                }
            }
            if sentences.count > 2 { break }
        }
        flush()
        let filled = sentences.filter { !$0.isEmpty }
        guard let first = filled.first else { return [] }
        let words = first.count <= 3 && filled.count > 1 ? first + filled[1] : first
        return Array(words.prefix(maxWords))
    }

    /// Where a lead phrase may start: the first word of each clause after its fillers.
    static func leadPositions(_ words: [Word]) -> Set<Int> {
        var out = Set<Int>()
        for index in words.indices where words[index].clause {
            var at = index
            out.insert(at)
            while at < words.count {
                if at + 1 < words.count, fillers.contains(words[at].text + " " + words[at + 1].text) { at += 2 }
                else if fillers.contains(words[at].text) { at += 1 }
                else { break }
                out.insert(at)
            }
        }
        return out
    }

    static func firstMatch(_ term: NoteTerm, in words: [Word], leads: Set<Int>) -> Int? {
        var best: Int?
        for phrase in term.phrases {
            guard phrase.count <= words.count else { continue }
            for at in 0...(words.count - phrase.count) where (0..<phrase.count).allSatisfy({ words[at + $0].text == phrase[$0] }) {
                let fits: Bool = switch term.place {
                case .anywhere: true
                case .lead(let cues): leads.contains(at) || (at > 0 && cues.contains(words[at - 1].text))
                }
                if fits { best = min(best ?? at, at); break }
            }
        }
        return best
    }

    // MARK: Text

    /// No case, no accents: «Nüün» and «nuun» are the same word.
    public static func fold(_ text: String) -> String {
        text.folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], locale: Locale(identifier: "es"))
    }

    /// The folded words of a phrase.
    public static func words(_ text: String) -> [String] {
        fold(text).split { !($0.isLetter || $0.isNumber) }.map(String.init)
    }

    /// A tag's slug: folded, words joined with `-`; nil when nothing is left.
    public static func slug(_ text: String) -> String? {
        let joined = words(text).joined(separator: "-")
        return joined.isEmpty ? nil : String(joined.prefix(48))
    }
}

// MARK: - Reviewing without an assistant

/// `devyat-session notes digest`: the notes grouped by tag, to read in a terminal or hand to something else. Only
/// reads. A note with several tags is in each of their groups; the notes without tags go last.
public enum NoteDigest {
    public struct Group: Equatable, Sendable {
        /// nil for the notes without tags.
        public let tag: String?
        public let notes: [VoiceNote]
    }

    /// Since when: `12h`, `1d`, `2w` back from `now`, or a day (`2026-12-14`, from its midnight here) or an instant
    /// (RFC 3339). Nil when it does not read.
    public static func since(_ text: String, now: Date = Date(), calendar: Calendar = .current) -> Date? {
        let units: [Character: Double] = ["h": 3600, "d": 86_400, "w": 604_800]
        if let unit = text.last, let seconds = units[unit], let count = Double(text.dropLast()), count >= 0 {
            return now.addingTimeInterval(-count * seconds)
        }
        let day = DateFormatter()
        day.calendar = calendar; day.timeZone = calendar.timeZone
        day.locale = Locale(identifier: "en_US_POSIX"); day.dateFormat = "yyyy-MM-dd"
        if text.count == 10, let date = day.date(from: text) { return calendar.startOfDay(for: date) }
        return VoiceNotes.date(text)
    }

    /// The groups: the router's prefixes in their order (`para:`, `tipo:`, `app:`, `proyecto:`, `tema:`), then any
    /// other tag, each by how many notes it has; then the notes without tags. `tag` keeps only that tag (or the ones
    /// that start with it, when it ends in `:`), and then there is no group of notes without tags.
    public static func groups(_ notes: [VoiceNote], since: Date? = nil, tag: String? = nil) -> [Group] {
        let kept = notes.filter { since == nil || $0.created >= since! }.sorted { ($0.created, $0.id) > ($1.created, $1.id) }
        let wanted = tag.map(NoteRouter.fold)
        func fits(_ value: String) -> Bool {
            guard let wanted else { return true }
            let have = NoteRouter.fold(value)
            return wanted.hasSuffix(":") ? have.hasPrefix(wanted) : have == wanted
        }
        var byTag: [String: [VoiceNote]] = [:]
        for note in kept { for value in Set(note.tags) where fits(value) { byTag[value, default: []].append(note) } }
        func rank(_ value: String) -> Int { NoteRouter.prefixes.firstIndex { value.hasPrefix($0) } ?? NoteRouter.prefixes.count }
        let ordered = byTag.keys.sorted { a, b in
            (rank(a), -(byTag[a]?.count ?? 0), a) < (rank(b), -(byTag[b]?.count ?? 0), b)
        }
        var out = ordered.map { Group(tag: $0, notes: byTag[$0] ?? []) }
        if tag == nil {
            let untagged = kept.filter(\.tags.isEmpty)
            if !untagged.isEmpty { out.append(Group(tag: nil, notes: untagged)) }
        }
        return out
    }

    /// Markdown: a heading per group and a line per note, with its date, length and whole text in one line.
    public static func markdown(_ groups: [Group], since: Date?, total: Int, timeZone: TimeZone = .current) -> String {
        let when = DateFormatter()
        when.locale = Locale(identifier: "es"); when.timeZone = timeZone; when.dateFormat = "d MMM HH:mm"
        var lines = ["# Notas de devyat" + (since.map { " desde \(when.string(from: $0))" } ?? "") + " · \(total) " + (total == 1 ? "nota" : "notas"), ""]
        for group in groups {
            lines.append("## \(group.tag ?? "Sin etiqueta") (\(group.notes.count))")
            lines.append("")
            for note in group.notes {
                let length = note.typed ? "escrita" : clock(note.duration)
                let text = note.text.map { $0.replacingOccurrences(of: "\n", with: " ") } ?? (note.transcribed ? "(sin texto)" : "(sin transcripción)")
                let others = note.tags.filter { $0 != group.tag }
                lines.append("- \(when.string(from: note.created)) · \(length) · \(text)" + (others.isEmpty ? "" : " · " + others.joined(separator: " ")))
            }
            lines.append("")
        }
        if groups.isEmpty { lines.append("No hay notas.") }
        return lines.joined(separator: "\n")
    }

    /// JSON: `{since, total, groups: [{tag, notes: [{id, created_at, duration_s, typed, text, tags}]}]}`, `tag` null
    /// for the notes without tags.
    public static func json(_ groups: [Group], since: Date?, total: Int) -> JSONValue {
        func stamp(_ date: Date) -> String {
            let formatter = ISO8601DateFormatter()
            formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
            return formatter.string(from: date)
        }
        return ["since": since.map { .string(stamp($0)) } ?? .null, "total": .int(total), "groups": .array(groups.map { group in
            ["tag": group.tag.map(JSONValue.string) ?? .null, "notes": .array(group.notes.map { note in
                ["id": .string(note.id), "created_at": .string(stamp(note.created)), "duration_s": JSONValue.double(note.duration) ?? 0,
                 "typed": .bool(note.typed), "text": note.text.map(JSONValue.string) ?? .null,
                 "tags": .array(note.tags.map(JSONValue.string))]
            })]
        })]
    }

    static func clock(_ seconds: Double) -> String {
        let value = Int(max(0, seconds).rounded())
        return String(format: "%d:%02d", value / 60, value % 60)
    }
}
