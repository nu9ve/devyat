import AppKit
import Nu9vePeriod
import Nu9veSettings
import SwiftUI
import DevyatCore

/// How a note reads in a list: its time, its length and the start of what was said.
enum NoteRow {
    static func title(_ note: VoiceNote) -> String {
        let time = note.created.formatted(date: Calendar.current.isDateInToday(note.created) ? .omitted : .abbreviated, time: .shortened)
        let text = note.text.map { NotesModel.excerpt($0, 48) } ?? (note.transcribed ? "Sin texto" : "Sin transcripción")
        return "\(time) · \(NotesModel.clock(note.duration)) · \(text)"
    }

    /// Asks first: the note leaves the list and its folder goes to the Trash.
    @MainActor
    static func confirmDelete(_ note: VoiceNote, delete: @escaping () -> Void) {
        let alert = NSAlert()
        alert.messageText = "¿Borrar esta nota?"
        alert.informativeText = "Sale de la lista de devyat y de las demás apps de la suite, y su texto se quita del registro de notas. La carpeta con el audio va a la Papelera."
        alert.addButton(withTitle: "Borrar")
        alert.addButton(withTitle: "Cancelar")
        alert.buttons.first?.hasDestructiveAction = true
        NSApp.activate()
        if alert.runModal() == .alertFirstButtonReturn { delete() }
    }
}

/// The notes in the menu bar panel: take one, the last ones, and what happened to the last.
struct NotesSection: View {
    @ObservedObject var notes: NotesModel

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Button {
                    notes.perform(argument: NoteMode.toggle.rawValue, value: nil, trigger: "menu")
                } label: {
                    Label(notes.isCapturing ? "Terminar nota" : "Nota de voz", systemImage: notes.isCapturing ? "stop.circle.fill" : "mic.circle")
                }
                .disabled(notes.phase == .saving || notes.store == nil)
                .tint(notes.isCapturing ? .red : nil)
                Spacer()
                Text("⌘⇧8: toca o mantén").font(.caption).foregroundStyle(.secondary)
            }
            if notes.isCapturing {
                Text(notes.live.isEmpty ? (NotesModel.transcriptionAvailable ? "Escuchando…" : "Grabando sin transcripción (macOS 26)") : "«\(NotesModel.excerpt(notes.live, 160))»")
                    .font(.caption).foregroundStyle(.secondary).lineLimit(3)
            } else if let status = notes.status {
                Text(status).font(.caption).foregroundStyle(.secondary).lineLimit(3).textSelection(.enabled)
            }
            ForEach(notes.recent.prefix(3)) { note in
                NoteLine(note: note, notes: notes, compact: true)
            }
        }
    }
}

struct NoteLine: View {
    let note: VoiceNote
    @ObservedObject var notes: NotesModel
    var compact = false

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            VStack(alignment: .leading, spacing: 1) {
                Text(note.text ?? (notes.transcribing.contains(note.id) ? "Transcribiendo…" : note.transcribed ? "Sin texto" : "Sin transcripción"))
                    .lineLimit(compact ? 1 : 3).foregroundStyle(note.text == nil ? .secondary : .primary)
                Text(meta).font(.caption2).foregroundStyle(.secondary)
            }
            Spacer(minLength: 4)
            Button { notes.reveal(note) } label: { Image(systemName: "folder") }
                .buttonStyle(.borderless).help("Mostrar en Finder")
            Button { NoteRow.confirmDelete(note) { notes.delete(note) } } label: { Image(systemName: "trash") }
                .buttonStyle(.borderless).help("Borrar la nota")
        }
        .font(compact ? .caption : .callout)
    }

    private var meta: String {
        let time = note.created.formatted(date: Calendar.current.isDateInToday(note.created) ? .omitted : .abbreviated, time: .shortened)
        return [time, note.typed ? "escrita" : NotesModel.clock(note.duration), note.language,
                note.trigger == "mcp" ? "por un asistente" : nil, note.session == nil ? nil : "en una sesión",
                note.tags.isEmpty ? nil : note.tags.joined(separator: " ")]
            .compactMap { $0 }.joined(separator: " · ")
    }
}

/// Settings → Notas de voz: the language they are heard in (not the interface's), the shortcut and the list.
struct NotesSettings: View {
    @ObservedObject var notes: NotesModel
    @AppStorage(OverlayPreferences.noteBubbleKey, store: ThemeStore.defaults) private var bubble = true
    @AppStorage(OverlayPreferences.noteBlurKey, store: ThemeStore.defaults) private var blur = true
    @AppStorage(OverlayPreferences.noteLiveKey, store: ThemeStore.defaults) private var live = true
    @AppStorage(OverlayPreferences.noteBubbleInVideoKey, store: ThemeStore.defaults) private var bubbleInVideo = OverlayPreferences.noteInVideo.bubble
    @AppStorage(OverlayPreferences.noteSweepInVideoKey, store: ThemeStore.defaults) private var sweepInVideo = OverlayPreferences.noteInVideo.sweep
    @AppStorage(NotesModel.trimKey, store: ThemeStore.defaults) private var trim = true
    @AppStorage(AgentAccess.notesTextKey, store: ThemeStore.defaults) private var agentsReadText = false
    @AppStorage(NoteVocabulary.customKey, store: ThemeStore.defaults) private var vocabulary = ""
    @State private var installedApps: [String] = []
    @State private var allChanges = false

    /// What the picker offers; `auto` asks the engine for the system's language.
    static let languages: [(tag: String, title: String)] = [
        ("es", "Español"), ("en", "Inglés"), ("pt", "Portugués"), ("fr", "Francés"), ("de", "Alemán"), ("it", "Italiano"),
        ("auto", "El del sistema"),
    ]

    var body: some View {
        Form {
            Section {
                Picker("Idioma en que hablas", selection: Binding(get: { notes.language.value }, set: { notes.setLanguage($0) })) {
                    ForEach(Self.options(current: notes.language.value), id: \.tag) { Text($0.title).tag($0.tag) }
                }
                HStack {
                    Text("Valor \(SpeechLanguageSetting.origin(notes.language.layer)) (speech.language)")
                        .font(.caption).foregroundStyle(.secondary)
                    Spacer()
                    if notes.language.layer == .app {
                        Button("Usar el heredado") { notes.setLanguage(nil) }.buttonStyle(.link).font(.caption)
                    }
                }
                ForEach(notes.language.problems, id: \.self) { problem in
                    Nu9veBanner(.warning, message: problem)
                }
                if !NotesModel.transcriptionAvailable {
                    Nu9veBanner(.info, message: "Este sistema no transcribe en vivo (hace falta macOS 26): las notas se guardan sólo con audio.")
                }
            } header: {
                SectionHeader("Voz a texto", info: "El idioma de las notas es distinto del de la interfaz. Se guarda como speech.language en ~/Library/Application Support/nu9ve/settings/apps/devyat.json; si devyat no dice uno, se hereda el de esta Mac y luego el de la suite (español). La transcripción corre en tu Mac con el motor de voz de Apple; la primera vez en un idioma, macOS baja su modelo.")
            }
            Section {
                LabeledContent("Atajo", value: "⌘⇧8: un toque empieza y otro termina; mantenido, graba hasta soltar")
                LabeledContent("Controlador", value: "«Nota de voz» en Controles, en sus dos formas: alternar o mantener para hablar")
                Toggle("Burbuja en pantalla mientras hablas", isOn: $bubble)
                Toggle("Desenfocar lo de atrás", isOn: $blur).disabled(!bubble)
                Toggle(isOn: $live) {
                    HStack(spacing: 6) {
                        Text("Lo de atrás sigue en movimiento")
                        Nu9veInfoButton(verbatim: "Encendido, la pantalla sigue viva bajo el desenfoque mientras hablas. Apagado, se queda quieta desde que empieza la nota: menos cosas que se mueven mientras piensas qué decir. La ola de entrada y de salida, y cómo se ve lo de atrás, cambian con el tema de Apariencia.")
                    }
                }.disabled(!bubble || !blur)
                Toggle(isOn: $bubbleInVideo) {
                    HStack(spacing: 6) {
                        Text("Grabar la burbuja en el video")
                        Nu9veInfoButton(verbatim: "Al grabar la pantalla, la nota se ve igual que siempre en tu pantalla. Encendido, su burbuja también queda en screen.mov, con lo que se oye escrito. Apagado, queda sólo en tu pantalla.")
                    }
                }.disabled(!bubble)
                Toggle(isOn: $sweepInVideo) {
                    HStack(spacing: 6) {
                        Text("Grabar la transición en el video")
                        Nu9veInfoButton(verbatim: "Encendido, la ola de entrada y de salida y el desenfoque quedan en screen.mov. Apagado, el video sigue nítido mientras tú los ves en tu pantalla. Va aparte de la burbuja.")
                    }
                }.disabled(!bubble || !blur)
                Toggle(isOn: $trim) {
                    HStack(spacing: 6) {
                        Text("Quitar el silencio del principio y del final")
                        Nu9veInfoButton(verbatim: "Al guardar, el audio empieza poco antes de la primera palabra y termina poco después de la última (un margen de 0,2 s), y los tiempos de la transcripción se mueven con él. Si el recorte falla, la nota se guarda entera.")
                    }
                }
                if let problem = notes.keyProblem {
                    Nu9veBanner(.warning, message: problem)
                }
            } header: {
                SectionHeader("Tomar una nota", info: "Graba el micrófono del preset con su entrada, ganancia y limitador, como mic.wav, y la guarda en AAC. Si devyat está grabando, la nota toma la voz de la sesión sin abrir otra captura y queda ligada a su instante. Si la app se cierra a mitad de una nota, se termina al volver a abrirla. Al empezar se revisa el micrófono: si no hay, si el del preset no está o si no llega señal, la burbuja lo dice y ofrece otra entrada o Configuración › Audio; una voz muy baja sólo se avisa. Una nota de menos de 0,7 s, sin señal, o sin voz ni texto no se guarda: así un toque sin querer del pad no deja notas vacías. La burbuja aparece en la pantalla del mouse con lo que se oye y el nivel de la voz; un clic en ella o en el fondo termina la nota. Mientras devyat graba la pantalla se ve igual, y la burbuja y la transición quedan en el video si sus interruptores están encendidos.")
            }
            Section {
                if notes.recent.isEmpty {
                    Nu9veEmptyState("Todavía no hay notas.", systemImage: "mic", compact: true)
                }
                ForEach(notes.recent) { note in NoteLine(note: note, notes: notes) }
            } header: {
                SectionHeader("Notas", count: notes.recent.count, info: "Cada nota es una carpeta en Notes/ de la biblioteca de sesiones, con audio.m4a y transcript.json, y un elemento «note» en ~/Library/Application Support/nu9ve/items/devyat/, que nüün y nove leen. Borrar escribe la versión borrada del elemento y manda la carpeta a la Papelera.") {
                    Button("Abrir carpeta") { notes.revealFolder() }.buttonStyle(.link)
                }
            }
            Section {
                Text("Al terminar de transcribir, cada nota toma etiquetas por cómo empieza: «Tarea: …», «Hay que…» o «Idea…» dan tipo:tarea o tipo:idea; «En curado, …» o «Para devyat…», app:curado o app:devyat; «Claude, revisa…», para:claude; el nombre de un proyecto de nüün, proyecto:…")
                    .font(.caption).foregroundStyle(.secondary)
                LabeledContent("Apps de la suite", value: installedApps.isEmpty ? "ninguna instalada" : installedApps.joined(separator: ", "))
                VStack(alignment: .leading, spacing: 4) {
                    Text("Tus palabras, una por línea")
                    TextEditor(text: $vocabulary)
                        .font(.system(.callout, design: .monospaced))
                        .frame(minHeight: 64)
                        .scrollContentBackground(.hidden)
                        .padding(4)
                        .background(RoundedRectangle(cornerRadius: 6).fill(.quaternary.opacity(0.5)))
                    Text("orden y caos  ·  cliente = cliente, la marca  ·  app:kyu = cu, kiu")
                        .font(.caption.monospaced()).foregroundStyle(.secondary)
                }
                ForEach(NoteVocabulary.custom(vocabulary).problems, id: \.self) { line in
                    Nu9veBanner(.warning, message: "No se entiende «\(line)»: escribe una palabra, o etiqueta = palabras separadas por comas.")
                }
                HStack {
                    Spacer()
                    Button("Clasificar las notas que ya hay") { notes.classifyAll() }.disabled(notes.store == nil)
                }
            } header: {
                SectionHeader("Clasificar", info: "Sin modelo y sin salir de tu Mac: devyat compara la primera frase de la nota, sin mayúsculas ni acentos, con las apps instaladas de la suite (y lo que la transcripción hace con sus nombres: «Non» o «Nun» es nüün), los proyectos de nüün, los tipos y tus palabras. Una palabra sin etiqueta da tema:<palabra>; con «etiqueta = palabras», esa etiqueta. Las etiquetas van en la nota (sus tags), para revisarlas en la Bandeja o con devyat-session notes digest; las que devyat no puso se quedan. Reclasificar las recalcula con el vocabulario de ahora.")
            }
            Section {
                Toggle("Los asistentes leen el texto de tus notas", isOn: $agentsReadText)
                Text(agentsReadText
                     ? "Un asistente conectado con nu9ve mcp (Claude Code) ve lo que dijiste o escribiste en cada nota."
                     : "Un asistente ve sólo cuántas notas hay y sus fechas; su texto, no.")
                    .font(.caption).foregroundStyle(.secondary)
                if notes.changes.isEmpty {
                    Nu9veEmptyState("Ningún asistente ha escrito notas.", systemImage: "sparkles", compact: true)
                }
                ForEach(Array(notes.changes.prefix(allChanges ? notes.changes.count : 5).enumerated()), id: \.element.change.id) { _, row in
                    HStack(alignment: .firstTextBaseline) {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(row.change.summary).foregroundStyle(row.undone ? .secondary : .primary)
                            Text(Self.changeMeta(row.change, undone: row.undone)).font(.caption2).foregroundStyle(.secondary)
                        }
                        Spacer()
                        if row.canUndo { Button("Deshacer") { notes.undo(row.change) } }
                    }
                }
                if notes.changes.count > 5 {
                    Button(allChanges ? "Ver menos" : "Ver todos (\(notes.changes.count))") { allChanges.toggle() }.buttonStyle(.link)
                }
            } header: {
                SectionHeader("Asistentes", info: "Con el agente nu9ve, un asistente como Claude Code lee tus notas y escribe notas nuevas de texto mientras devyat está abierta (claude mcp add nu9ve -- nu9ve mcp). Las notas son personales: sin este interruptor sólo ve su forma. Escribir pide tu permiso la primera vez en cada sesión del asistente; cada nota que escribe queda aquí y se deshace, lo que la borra. Nada de esto graba ni borra grabaciones.")
            }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
        .onAppear {
            notes.refreshLanguage(); notes.reload(); notes.reloadChanges()
            installedApps = NoteVocabulary.installedApps().map(Self.appName)
        }
    }

    /// How the suite writes its apps' names.
    static func appName(_ app: String) -> String {
        ["nuun": "nüün", "soundbender": "SoundBender", "stalker": "devyat", "fractos": "Fractos", "neuf": "Neuf", "kyu": "Kyu"][app] ?? app
    }

    static func changeMeta(_ change: AgentChanges.Change, undone: Bool) -> String {
        let date = VoiceNotes.date(change.at)
        let when = date.map { $0.formatted(date: Calendar.current.isDateInToday($0) ? .omitted : .abbreviated, time: .shortened) }
        return [when, change.agent, undone ? "deshecho" : nil].compactMap { $0 }.joined(separator: " · ")
    }

    /// The list, plus the current value when it is another tag (written by hand or by another app).
    static func options(current: String) -> [(tag: String, title: String)] {
        languages.contains { $0.tag == current } ? languages : languages + [(current, current)]
    }
}
