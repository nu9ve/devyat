import Foundation
import Nu9veEngine
import AVFoundation
import StalkerCore
import StalkerCapture
import Darwin

/// Recovery tools for a session folder. Every command writes a NEW file chosen by
/// the user and never modifies the session, so it is safe on interrupted captures.
/// `archived` only reports backup state; release is owned by nüün.
@main
struct SessionCommand {
    static let usage = """
    Uso:
      stalker-session backup <sesion.stalker> <salida.mov>      pantalla + audio de la computadora (passthrough)
      stalker-session voice <sesion.stalker> <salida.wav|.caf>   voz alineada al t=0 de screen.mov
      stalker-session highlights <sesion.stalker> <salida.json>  atajos, comandos y clics desde events.ndjson
      stalker-session inspect <sesion.stalker>                   tamaños y formatos reales (sólo lectura)
      stalker-session info <sesion.stalker>                      resumen del manifest
      stalker-session retitle <sesion> <proyecto> <pais> --confirm-no-external-consumers
      stalker-session nuun-retitle capabilities|status|apply --json  protocolo nüün, stdin JSON
      stalker-session archived <carpeta> [--trash]               consulta de copias verificadas; liberar desde nüün
      stalker-session serve                                      motor nu9ve-engine-v1 por líneas: notas y catálogo MCP (stalker-engine/1)
      stalker-session notes classify [--dry-run]                 etiqueta las notas por cómo empiezan (local, sin modelo)
      stalker-session notes digest [--since 1d|2026-12-14] [--tag x] [--format md|json]
                                                                 las notas agrupadas por etiqueta (sólo lectura)

    """

    static func main() async {
        let arguments = CommandLine.arguments
        if arguments.count == 2, arguments[1] == "serve" { await serve(); return }
        if arguments.count >= 3, arguments[1] == "notes" { await notes(Array(arguments.dropFirst(2))); return }
        guard arguments.count >= 3 else { fail(usage, code: 2) }
        if arguments[1] == "nuun-retitle" {
            guard arguments.count == 4, arguments[3] == "--json" else { fail(usage, code: 2) }
            do {
                var input = Data()
                while let chunk = try FileHandle.standardInput.read(upToCount: 65_536), !chunk.isEmpty {
                    input.append(chunk)
                    guard input.count <= 1_048_576 else { fail("Request demasiado grande\n", code: 2) }
                }
                let response = try CoordinatedRetitle.respond(action: arguments[2], data: input)
                FileHandle.standardOutput.write(response + Data([10]))
            } catch { fail(error.localizedDescription + "\n", code: 1) }
            return
        }
        if arguments[1] == "retitle" {
            guard arguments.count == 6, arguments[5] == "--confirm-no-external-consumers" else {
                fail("Uso: stalker-session retitle SESION PROYECTO PAIS --confirm-no-external-consumers\nConfirma apps reiniciadas y ausencia de consumidores externos.\n", code: 2)
            }
            do {
                let script = ProcessInfo.processInfo.environment["STALKER_ARCHIVER"] ?? ArchivedSessions.defaultScript
                let (url, _) = try await RetitleClient.run(script: script, directory: URL(fileURLWithPath: arguments[2]).standardizedFileURL,
                    project: SessionProject(name: arguments[3], country: arguments[4]),
                    state: ProcessInfo.processInfo.environment["STALKER_RETITLE_FIXTURE_ROOT"].map { URL(fileURLWithPath: $0).appendingPathComponent("client") } ?? CoordinatedRetitle.home)
                print("Retitle confirmado: \(url.path)")
            } catch { fail("Retitle sin confirmar: " + error.localizedDescription + "\n", code: 1) }
            return
        }
        if arguments[1] == "archived", arguments.count <= 4 {
            let trash = arguments.count == 4
            guard !trash || arguments[3] == "--trash" else { fail(usage, code: 2) }
            if trash {
                fail("La liberación se hace desde nüün con un plan revisado, dependencias y reenlace de Clipper. captures sólo informa del archivo; --trash ya no retira originales.\n", code: 2)
            }
            do { try await archived(URL(fileURLWithPath: arguments[2], isDirectory: true).standardizedFileURL) }
            catch { fail(error.localizedDescription + "\n", code: 1) }
            return
        }
        do {
            let directory = URL(fileURLWithPath: arguments[2], isDirectory: true).resolvingSymlinksInPath()
            let manifest = try AtomicJSON.read(SessionManifest.self, from: directory.appendingPathComponent("manifest.json"))
            try manifest.validate()
            switch (arguments[1], arguments.count) {
            case ("backup", 4): try await backup(directory, manifest, output: try newOutput(arguments[3]))
            case ("voice", 4): try await voice(directory, manifest, output: try newOutput(arguments[3]))
            case ("highlights", 4): try highlights(directory, manifest, output: try newOutput(arguments[3]))
            case ("info", 3): info(manifest)
            case ("inspect", 3): info(manifest); try await inspect(directory, manifest)
            default: fail(usage, code: 2)
            }
        } catch {
            fail(error.localizedDescription + "\n", code: 1)
        }
    }

    private static func backup(_ directory: URL, _ manifest: SessionManifest, output: URL) async throws {
        guard let screen = manifest.tracks(of: .screen).first(where: { $0.acceptedSamples > 0 }),
              let system = manifest.tracks(of: .systemAudio).first(where: { $0.acceptedSamples > 0 }),
              let videoOrigin = manifest.fileOrigin(of: screen), let audioOrigin = manifest.fileOrigin(of: system) else {
            throw RecorderError.storage("La sesión no tiene pantalla y audio de la computadora válidos. El micrófono no se usa como sustituto.")
        }
        let screenURL = try contained(directory, screen.relativePath)
        let audioURL = try contained(directory, system.relativePath)
        guard try await ScreenBackupMuxer.export(screenURL: screenURL, systemAudioURL: audioURL,
            videoOrigin: videoOrigin, audioOrigin: audioOrigin, to: output) else {
            throw RecorderError.storage("No hay audio de la computadora que se solape con la pantalla.")
        }
        print("Respaldo guardado: \(output.path)")
    }

    private static func voice(_ directory: URL, _ manifest: SessionManifest, output: URL) async throws {
        let tracks = manifest.tracks(of: .microphone).filter { $0.acceptedSamples > 0 }
        guard !tracks.isEmpty else { throw RecorderError.storage("La sesión no tiene audio de micrófono.") }
        for track in tracks { _ = try contained(directory, track.relativePath) }
        let duration = manifest.duration ?? tracks.compactMap(\.lastEndPTS).max { $0.seconds < $1.seconds } ?? .zero
        // Export into a scratch folder next to the output, then move: the session stays untouched.
        let scratch = output.deletingLastPathComponent().appendingPathComponent(".stalker-voice-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: scratch) }
        let sources = scratch.appendingPathComponent("sources")
        try FileManager.default.createDirectory(at: sources, withIntermediateDirectories: true)
        for track in tracks {
            try FileManager.default.createSymbolicLink(at: scratch.appendingPathComponent(track.relativePath),
                withDestinationURL: directory.appendingPathComponent(track.relativePath))
        }
        let export = try await VoiceExporter.export(directory: scratch, manifest: manifest, tracks: tracks, duration: duration,
            destinationName: "voice.\(output.pathExtension.lowercased() == "caf" ? "caf" : "wav")")
        try FileManager.default.moveItem(at: scratch.appendingPathComponent(export.name), to: output)
        let rendering = export.rendering
        print("Voz guardada: \(output.path) · \(rendering.channels) canal(es) · ganancia \(String(format: "%+.1f", rendering.appliedGainDB)) dB"
            + (rendering.measuredSpeechDB.map { String(format: " · habla a %.1f dBFS antes de ganancia", $0) } ?? ""))
    }

    private static func highlights(_ directory: URL, _ manifest: SessionManifest, output: URL) throws {
        let events = try contained(directory, manifest.outputs?.events ?? SessionLayout.events)
        let contents = try InputEventLog.read(events)
        let end = manifest.duration.map { Int64(($0.seconds * 1_000_000).rounded()) }
        try AtomicJSON.write(HighlightDeriver.derive(contents.events, end: end), to: output)
        print("Highlights guardados: \(output.path) (\(contents.events.count) eventos, \(contents.skippedLines) líneas ilegibles)")
    }

    private static func archived(_ folder: URL) async throws {
        let script = ProcessInfo.processInfo.environment["STALKER_ARCHIVER"] ?? ArchivedSessions.defaultScript
        let candidates = ArchivedSessions.releasable(try await ArchivedSessions.query(script: script, library: folder), library: folder)
        for candidate in candidates {
            print("\(candidate.url.lastPathComponent) · \(ByteCountFormatter.string(fromByteCount: candidate.bytes, countStyle: .file)) · \(candidate.sessionID)")
        }
        print("\(candidates.count) sesiones archivadas. Abre nüün para revisar y aplicar un plan de liberación.")
    }

    private static func info(_ manifest: SessionManifest) {
        print("Sesión \(manifest.sessionID) · v\(manifest.schemaVersion) · \(manifest.status.rawValue) · \(String(format: "%.2f", manifest.duration?.seconds ?? 0)) s")
        print("Origen: \(manifest.usesSessionOrigin ? "t=0 de cada archivo = epoch de la sesión" : "por archivo (firstPTS)")")
        if let project = manifest.project { print("Proyecto: \(project.country) · \(project.name)") }
        for track in manifest.tracks {
            let rate = track.sampleRate.map { " · \(Int($0)) Hz × \(track.channels ?? 0)" } ?? ""
            print("  \(track.id): \(track.relativePath) · \(track.acceptedSamples) muestras\(rate)\(track.issue.map { " · ⚠︎ \($0)" } ?? "")")
        }
        if let audio = manifest.screenAudio { print("Audio en screen.mov: \(audio.state.rawValue)\(audio.method.map { " (\($0.rawValue))" } ?? "")") }
        if let outputs = manifest.outputs {
            print("Derivados: voz=\(outputs.voice ?? "—") eventos=\(outputs.events ?? "—") highlights=\(outputs.highlights ?? "—")")
        }
        for warning in manifest.warnings { print("Aviso: \(warning)") }
        if let failure = manifest.failure { print("Fallo: \(failure)") }
    }

    private static func inspect(_ directory: URL, _ manifest: SessionManifest) async throws {
        let names = manifest.tracks.filter { $0.acceptedSamples > 0 }.map(\.relativePath)
            + [manifest.outputs?.voice].compactMap { $0 }
        for name in names {
            let url = try contained(directory, name)
            let bytes = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
            let asset = AVURLAsset(url: url)
            let duration = try await asset.load(.duration).seconds
            let mbps = duration > 0 ? Double(bytes) * 8 / duration / 1_000_000 : 0
            print("\(name): \(bytes) bytes · \(String(format: "%.3f", duration)) s · \(String(format: "%.3f", mbps)) Mbps · \(url.pathExtension)")
            for track in try await asset.loadTracks(withMediaType: .audio) {
                let range = try await track.load(.timeRange)
                for description in try await track.load(.formatDescriptions) {
                    guard let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(description)?.pointee else { continue }
                    let code = asbd.mFormatID
                    let fourCC = String(bytes: [24, 16, 8, 0].map { UInt8((code >> $0) & 255) }, encoding: .ascii) ?? "?"
                    print("  audio \(fourCC) · \(asbd.mSampleRate) Hz × \(asbd.mChannelsPerFrame) · bits/sample \(asbd.mBitsPerChannel) (0 = consultar codec) · rango AVFoundation \(range.start.seconds)…\(range.end.seconds) s (incluye empty edits)")
                }
            }
        }
    }

    /// Rejects manifest paths that escape the session folder (symlinks included).
    private static func contained(_ directory: URL, _ relative: String) throws -> URL {
        let url = directory.appendingPathComponent(relative).resolvingSymlinksInPath()
        guard url.path.hasPrefix(directory.path + "/") else { throw RecorderError.storage("Una fuente apunta fuera de la sesión.") }
        return url
    }

    private static func newOutput(_ path: String) throws -> URL {
        let url = URL(fileURLWithPath: path).resolvingSymlinksInPath()
        guard !url.pathComponents.dropLast().contains(where: { $0.hasSuffix(".stalker") }) else {
            throw RecorderError.storage("El destino de recuperación debe estar fuera de cualquier bundle .stalker.")
        }
        guard !FileManager.default.fileExists(atPath: url.path) else {
            throw RecorderError.storage("El destino ya existe; no se sobreescribe: \(url.path)")
        }
        return url
    }

    // MARK: - Notes

    /// `notes classify` and `notes digest`, on the notes of this run (`NU9VE_ITEMS_DIR` included).
    private static func notes(_ arguments: [String]) async {
        guard let store = StalkerEngineContext.standard().notes() else { fail(NoteError.noFolder.localizedDescription + "\n", code: 1) }
        var options: [String: String] = [:], flags = Set<String>()
        var index = 1
        while index < arguments.count {
            let name = arguments[index]
            switch name {
            case "--dry-run": flags.insert(name)
            case "--since", "--tag", "--format":
                guard index + 1 < arguments.count else { fail(usage, code: 2) }
                options[name] = arguments[index + 1]; index += 1
            default: fail(usage, code: 2)
            }
            index += 1
        }
        switch arguments[0] {
        case "classify" where options.isEmpty: await classify(store, dryRun: flags.contains("--dry-run"))
        case "digest" where flags.isEmpty: digest(store, options)
        default: fail(usage, code: 2)
        }
    }

    /// Runs the router on every note; a note whose tags change gets a new version (`writer.lock`, items §3). nüün's
    /// projects are asked for with a short wait; without nüün, the rest of the vocabulary is enough.
    private static func classify(_ store: VoiceNotes, dryRun: Bool) async {
        let projects = await nuunProjects()
        let vocabulary = NoteVocabulary.current(projects: projects ?? [], defaults: AgentAccess.defaults())
        let apps = NoteVocabulary.installedApps()
        print("Vocabulario: \(apps.count) apps (\(apps.joined(separator: ", "))) · "
            + (projects.map { "\($0.count) proyectos de nüün" } ?? "sin proyectos de nüün")
            + " · \(NoteVocabulary.custom(NoteVocabulary.customText(defaults: AgentAccess.defaults())).terms.count) palabras propias")
        var changed = 0, failed = 0
        var counts: [String: Int] = [:]
        let notes = store.all()
        for (note, _) in notes.reversed() {
            do {
                guard let result = try store.route(id: note.id, vocabulary: vocabulary, dryRun: dryRun) else { continue }
                for tag in result.routing.tags { counts[tag, default: 0] += 1 }
                let when = note.created.formatted(.dateTime.day().month(.abbreviated).hour().minute().locale(Locale(identifier: "es")))
                let excerpt = note.text.map { String($0.replacingOccurrences(of: "\n", with: " ").prefix(70)) } ?? "(sin texto)"
                let mark = result.changed ? (dryRun ? "→" : "✓") : "="
                print("\(mark) \(when) · \(result.tags.isEmpty ? "—" : result.tags.joined(separator: " ")) · \(excerpt)")
                if result.changed { changed += 1 }
            } catch {
                failed += 1
                FileHandle.standardError.write(Data("\(note.id): \(error.localizedDescription)\n".utf8))
            }
        }
        let summary = counts.sorted { ($1.value, $0.key) < ($0.value, $1.key) }.map { "\($0.key) \($0.value)" }.joined(separator: " · ")
        print("\(notes.count) notas · \(changed) " + (dryRun ? "cambiarían (sin escribir: --dry-run)" : "con etiquetas nuevas")
            + (failed > 0 ? " · \(failed) con error" : "") + (summary.isEmpty ? "" : "\nEtiquetas: \(summary)"))
        if failed > 0 { exit(1) }
    }

    /// nüün's project names, or nil when nüün is not at hand within a few seconds.
    private static func nuunProjects() async -> [String]? {
        let script = NuunBackend.locate()
        guard !script.isEmpty else { return nil }
        return try? await ArchivedSessions.projects(script: script, timeout: 8)
    }

    private static func digest(_ store: VoiceNotes, _ options: [String: String]) {
        let since = options["--since"].map { text -> Date in
            guard let date = NoteDigest.since(text) else { fail("--since no se entiende: usa 12h, 1d, 2w, 2026-12-14 o una fecha RFC 3339.\n", code: 2) }
            return date
        }
        let format = options["--format"] ?? "md"
        guard ["md", "json"].contains(format) else { fail("--format es md o json.\n", code: 2) }
        let notes = store.all().map(\.note).filter { since == nil || $0.created >= since! }
        let groups = NoteDigest.groups(notes, tag: options["--tag"])
        let total = options["--tag"] == nil ? notes.count : Set(groups.flatMap { $0.notes.map(\.id) }).count
        if format == "json" {
            FileHandle.standardOutput.write(NoteDigest.json(groups, since: since, total: total).canonicalData + Data([10]))
        } else {
            print(NoteDigest.markdown(groups, since: since, total: total))
        }
    }

    /// nu9ve-registry-v1 §10.3: `<bundle>/Contents/MacOS/stalker-session serve`, lines on stdin and stdout
    /// (nu9ve-engine-v1 §1), by the core's `EngineServer`.
    private static func serve() async {
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
        do { try await StalkerEngine.server(version: version).serve(.lines) } catch { fail("serve: \(error)\n", code: 1) }
    }

    private static func fail(_ message: String, code: Int32) -> Never {
        FileHandle.standardError.write(Data(message.utf8))
        exit(code)
    }
}
