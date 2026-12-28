import Foundation
import Nu9veItems
import Nu9veJSON
import Testing
@testable import StalkerCore

/// The vocabulary of these tests: the suite's apps as on the person's Mac, two of nüün's projects and two own words.
private let vocabulary = NoteVocabulary.standard(
    apps: ["curado", "fractos", "nuun", "soundbender", "stalker"],
    projects: ["la-fabula-del-dron", "finales", "dj"],
    custom: "orden y caos\ncliente = la marca, el cliente\napp:kyu = cu")

private func tags(_ text: String) -> [String] { NoteRouter.route(text, vocabulary: vocabulary).tags }

@Suite struct NoteRouterTests {
    /// The ways the person starts a note, from their own notes.
    @Test func theStartOfANoteGivesItsTags() {
        #expect(tags("En curado, una función o playlist de orden y caos.") == ["app:curado", "tema:orden-y-caos"])
        #expect(tags("Para Stalker, hay que revisar la ola.") == ["tipo:tarea", "app:stalker"])
        #expect(tags("Para devyat, hay que revisar la ola.") == ["tipo:tarea", "app:stalker"], "its public name")
        #expect(tags("Tarea: mandar el build a Fractos") == ["tipo:tarea", "app:fractos"])
        #expect(tags("Fractos… que las notas se vuelvan tareas") == ["app:fractos"])
        #expect(tags("Hay que hacer en nüün la bandeja") == ["tipo:tarea", "app:nuun"])
        #expect(tags("Va, estoy pensando en un uso para las notas") == ["tipo:idea"])
        #expect(tags("Recuérdame subir el respaldo") == ["tipo:recordatorio"])
        #expect(tags("Claude, en el grabador revisa por qué la escena tarda") == ["para:claude"])
    }

    /// No case, no accents, and what the transcription does with the names.
    @Test func aliasesAndFoldingFindTheSameApp() {
        #expect(tags("Hay que hacer en Non la vista de notas") == ["tipo:tarea", "app:nuun"])
        #expect(tags("Para Nun: el filtro por proyecto") == ["app:nuun"])
        #expect(tags("NÜÜN tiene que leer esto") == ["app:nuun"])
        #expect(tags("Clauloud, revisa el MCP") == ["para:claude"])
        #expect(tags("Cloud, mira esto") == ["para:claude"])
        #expect(tags("Para Codex: corre las pruebas") == ["para:codex"])
        #expect(tags("En sound bender falta el fade") == ["app:soundbender"])
    }

    /// Ordinary words that look like a name only count where a name is said.
    @Test func ordinaryWordsAreNotNames() {
        #expect(tags("Preparar la nube y todo eso lo del Cloud.") == [])
        #expect(tags("Nunca como si fuera el otro") == [])
        #expect(tags("Ya está curado el audio") == [])
        #expect(tags("Los finales de las notas se cortan") == [])
        #expect(tags("Nada de esto tiene tipo") == [])
        #expect(tags("") == [] && NoteRouter.route(nil, vocabulary: vocabulary).tags == [])
    }

    /// Only the start is read: what is said later is the Bandeja's.
    @Test func onlyTheFirstSentenceIsRead() {
        #expect(tags("Una cosa sobre la luz. Luego, en curado, otra.") == [])
        // A sentence of a word or three borrows the next one.
        #expect(tags("Va. En curado falta el orden.") == ["app:curado"])
        let long = (Array(repeating: "palabra", count: 40) + ["stalker"]).joined(separator: " ")
        #expect(tags(long) == [])
    }

    @Test func projectsOfNuunAndTheProjectField() {
        let routing = NoteRouter.route("Para la fábula del dron, una toma más", vocabulary: vocabulary)
        #expect(routing.tags == ["proyecto:la-fabula-del-dron"] && routing.project == "la-fabula-del-dron")
        #expect(tags("En finales, el corte del dron") == ["proyecto:finales"])
        // A name of fewer than four letters is never looked for.
        #expect(tags("DJ, la mezcla de hoy") == [])
        // One type and one project: the first said.
        #expect(tags("Tarea, idea: en finales y en la fábula del dron") == ["tipo:tarea", "proyecto:finales"])
    }

    @Test func thePersonsWords() {
        #expect(tags("El cliente quiere otro corte") == ["tema:cliente"])
        #expect(tags("En cu falta el loop") == ["app:kyu"])
        let read = NoteVocabulary.custom("# comentario\nbien\n = nada\n:\nproyecto:Mi Corto = el corto  # nota")
        #expect(read.terms.map(\.tag) == ["tema:bien", "proyecto:mi-corto"])
        #expect(read.problems == ["= nada", ":"])
    }

    /// Recomputing replaces only the router's tags: an assistant's or the person's other tags stay, first.
    @Test func mergingKeepsTagsThatAreNotTheRouters() {
        #expect(NoteRouter.merged(existing: ["urgente", "app:curado", "tipo:idea"], routed: ["tipo:tarea", "app:curado"])
            == ["urgente", "tipo:tarea", "app:curado"])
        #expect(NoteRouter.merged(existing: ["urgente", "app:curado"], routed: []) == ["urgente"])
    }

    @Test func installedAppsComeFromTheRegistry() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("installed-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: folder) }
        let record = #"{"contract":"nu9ve-installed/1","app":"curado","app_version":"0.1.0","bundle":"/Applications/curado.app","engine":"Contents/MacOS/curado","serve":"lines","profile_arg":false,"team_id":null,"written_at":"2026-12-15T06:52:09.364Z"}"#
        for (name, body) in [("curado.json", record), ("roto.json", "{"), ("nota.txt", record)] {
            let url = folder.appendingPathComponent(name)
            try Data(body.utf8).write(to: url)
            try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
        }
        #expect(NoteVocabulary.installedApps(environment: ["NU9VE_INSTALLED_DIR": folder.path]) == ["curado"])
        #expect(NoteVocabulary.installedApps(environment: ["NU9VE_INSTALLED_DIR": "relativa"]) == [])
    }
}

@Suite struct NoteRoutingWriteTests {
    /// A note whose transcript arrives gets its tags as one more version (rev + 1, the same element); routing it again
    /// writes nothing, and a dry run never writes.
    @Test func routingWritesOneVersionWithTheTags() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("stalker-route-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let notes = VoiceNotes(itemsRoot: root.appendingPathComponent("items"), library: root.appendingPathComponent("lib"))
        let writer = try ItemsWriter(root: notes.itemsRoot, app: VoiceNotes.app)
        let item = try writer.create(kind: "note", fields: ["privacy": "personal", "text": "Hay que hacer en Non la bandeja",
                                                            "tags": ["urgente"], "body": ["input": "typed"]])
        let id = try #require(item["id"]?.stringValue)
        let dry = try #require(try notes.route(id: id, vocabulary: vocabulary, dryRun: true))
        #expect(dry.changed && dry.tags == ["urgente", "tipo:tarea", "app:nuun"])
        #expect(writer.read().items[id]?["rev"] == 1)
        let wet = try #require(try notes.route(id: id, vocabulary: vocabulary))
        #expect(wet.changed)
        let now = try #require(writer.read().items[id])
        #expect(now["rev"] == 2 && now["tags"] == ["urgente", "tipo:tarea", "app:nuun"] && now["text"] == "Hay que hacer en Non la bandeja")
        #expect(try notes.route(id: id, vocabulary: vocabulary)?.changed == false)
        #expect(writer.read().items[id]?["rev"] == 2)
        #expect(notes.all().first?.note.tags == ["urgente", "tipo:tarea", "app:nuun"])
        #expect(try notes.route(id: "nada", vocabulary: vocabulary) == nil)
    }

    @Test func theDigestGroupsByTagWithTheUntaggedLast() throws {
        func note(_ id: String, _ hour: Int, _ tags: [String], _ text: String?) -> VoiceNote {
            VoiceNote(id: id, created: Date(timeIntervalSince1970: 1_800_000_000 + Double(hour) * 3600), text: text, language: "es",
                      duration: 65, folder: URL(fileURLWithPath: "/tmp/\(id)"), audio: nil, transcribed: text != nil, session: nil, tags: tags)
        }
        let notes = [note("a", 1, ["app:curado", "tipo:tarea"], "Tarea en curado"), note("b", 2, ["app:curado"], "En curado"),
                     note("c", 3, [], "Nada"), note("d", 4, ["urgente"], nil), note("e", 0, ["tipo:tarea"], "Vieja")]
        let groups = NoteDigest.groups(notes)
        #expect(groups.map(\.tag) == ["tipo:tarea", "app:curado", "urgente", nil])
        #expect(groups[1].notes.map(\.id) == ["b", "a"] && groups.last?.notes.map(\.id) == ["c"])
        let since = Date(timeIntervalSince1970: 1_800_000_000 + 1800)
        #expect(NoteDigest.groups(notes, since: since).first?.notes.map(\.id) == ["a"])
        #expect(NoteDigest.groups(notes, tag: "APP:").map(\.tag) == ["app:curado"])
        let markdown = NoteDigest.markdown(NoteDigest.groups(notes, tag: "tipo:tarea"), since: nil, total: 2, timeZone: TimeZone(identifier: "UTC")!)
        #expect(markdown.contains("## tipo:tarea (2)") && markdown.contains("1:05 · Tarea en curado · app:curado"))
        let json = NoteDigest.json(groups, since: nil, total: 5)
        #expect(json["groups"]?[3]?["tag"] == .null && json["groups"]?[0]?["notes"]?[0]?["tags"] == ["app:curado", "tipo:tarea"])
    }

    @Test func sinceReadsSpansDaysAndInstants() {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        #expect(NoteDigest.since("1d", now: now) == now.addingTimeInterval(-86_400))
        #expect(NoteDigest.since("12h", now: now) == now.addingTimeInterval(-43_200))
        #expect(NoteDigest.since("2w", now: now) == now.addingTimeInterval(-1_209_600))
        var utc = Calendar(identifier: .gregorian); utc.timeZone = TimeZone(identifier: "UTC")!
        #expect(NoteDigest.since("2026-12-14", calendar: utc) == VoiceNotes.date("2026-12-14T00:00:00Z"))
        #expect(NoteDigest.since("2026-12-14T10:00:00Z") == VoiceNotes.date("2026-12-14T10:00:00Z"))
        #expect(NoteDigest.since("ayer") == nil && NoteDigest.since("xd") == nil)
    }

    @Test func clipperAndNeufAreSeparateApps() {
        let vocabulary = NoteVocabulary.standard(apps: ["neuf", "stalker"], projects: [], custom: "")
        #expect(NoteRouter.route("Para Clipper, que corte los silencios del lote", vocabulary: vocabulary).tags == ["app:clipper"])
        #expect(NoteRouter.route("En neuf, abrir la toma para editarla", vocabulary: vocabulary).tags == ["app:neuf"])
        #expect(NoteRouter.route("Hay que ver en clíper y en neuf el layout", vocabulary: vocabulary).tags
            == ["tipo:tarea", "app:clipper", "app:neuf"])
    }
}
