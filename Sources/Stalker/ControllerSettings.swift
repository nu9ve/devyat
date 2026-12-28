import Nu9veAgentOffer
import Nu9veMIDI
import Nu9vePeriod
import StalkerCore
import SwiftUI

/// Configuración → Controles (design §2.7): the controller, its map with the lights it shows now,
/// and one row per action of Stalker's catalog with «Aprender».
struct ControllerSettings: View {
    @ObservedObject var model: AppModel
    @ObservedObject var controller: ControllerModel
    @Environment(\.stalkerPalette) private var palette

    var body: some View {
        Form {
            agent
            device
            if controller.enabled, controller.portName != nil {
                if let profile = controller.profile, profile.layout != nil { ControllerMap(profile: profile, controller: controller) }
                learningBanner
                ForEach(groups, id: \.self) { group in
                    Section(group) {
                        ForEach(rows(group), id: \.id) { row in actionRow(row) }
                    }
                }
            }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
    }

    // MARK: The suite agent (nu9ve-agent-v1 §5)

    /// What the agent is, from the binary Stalker carries: the offer to install it or «Actualizar» when the person wants,
    /// never in silence. Stalker works without it; with it the controller and the suite page go through the agent.
    @ViewBuilder private var agent: some View {
        let agent = model.agent
        Section("Agente de la suite") {
            LabeledContent("Estado") {
                switch agent.state {
                case "running": Text("Corriendo · \(agent.installedVersion)")
                case "installed": Text("Instalado (\(agent.installedVersion)) pero no corre")
                case "outdated": Text("\(agent.installedVersion) · Stalker trae \(agent.bundledVersion)")
                case "absent": Text("No está instalado")
                default: Text(agent.problem.isEmpty ? "Esta build no trae el agente" : agent.problem).foregroundStyle(.secondary)
                }
            }
            // Also after «Ahora no», and until the page closes once it is activated: it says how it went.
            if let offer = model.agentOffer, agent.offersInstall || offer.phase == .activated {
                AgentOfferInline(offer: offer)
            }
            if agent.offersUpdate {
                HStack {
                    Text("Stalker trae una versión más nueva del agente.").font(.callout).foregroundStyle(.secondary)
                    Spacer()
                    Button("Actualizar") { model.updateAgent() }.disabled(model.agentBusy)
                }
            }
            if agent.offersStart {
                HStack {
                    Text("El agente está instalado pero no corre.").font(.callout).foregroundStyle(.secondary)
                    Spacer()
                    Button("Arrancar") { model.startInstalledAgent() }.disabled(model.agentBusy)
                }
            }
            if let notice = model.agentNotice {
                Nu9veBanner(AppModel.agentNoticeIsFailure(notice) ? .danger : .info, message: notice,
                            onClose: { model.agentNotice = nil })
            }
        }
    }

    // MARK: Device

    private var device: some View {
        Section {
            Toggle("Usar un controlador MIDI", isOn: Binding(get: { controller.enabled }, set: { controller.setEnabled($0) }))
            // Surface §12.3: the suite page reaches Stalker with this off too; on, Stalker also has its own page.
            if !controller.enabled, controller.suiteLinked {
                Text("La página de la suite del controlador ya puede grabar y tomar notas con Stalker. Enciende esto para tener además la página de Stalker en el controlador.")
                    .font(.callout).foregroundStyle(.secondary)
            }
            if controller.enabled {
                LabeledContent("Quién lo maneja") {
                    switch controller.surfaceMode {
                    case .agent?: Text(controller.pages.isEmpty ? "El agente de la suite · otra app tiene la página" : "El agente de la suite · Stalker tiene la página")
                    case .waiting?: Text("Esperando al agente de la suite…")
                    default: Text("Stalker, directo (sin agente)")
                    }
                }
                if let port = controller.portName {
                    LabeledContent("Conectado", value: port)
                    LabeledContent("Perfil", value: controller.profile.map { "\($0.vendor) \($0.name)\($0.feedback == nil ? " · sin LEDs" : " · con LEDs")" }
                                   ?? "Genérico, sin LEDs")
                } else {
                    LabeledContent("Conectado", value: "Ningún controlador")
                }
                let others = controller.sources.filter { $0 != controller.portName && !$0.isEmpty }
                if !others.isEmpty, !controller.agentMode {
                    Picker("Usar otro", selection: Binding(get: { "" }, set: { if !$0.isEmpty { controller.use($0) } })) {
                        Text("—").tag("")
                        ForEach(others, id: \.self) { Text($0).tag($0) }
                    }
                }
                if let message = controller.lastMessage {
                    LabeledContent("Último mensaje") { Text(message).font(.system(.caption, design: .monospaced)) }
                }
                if controller.portName != nil {
                    HStack {
                        Button("Probar LEDs") { controller.testLights() }.disabled(controller.profile?.feedback == nil || controller.agentMode)
                        Button("Volver a fábrica…") { confirmFactory() }.disabled(model.isBusy)
                    }
                    .buttonStyle(StalkerButtonStyle())
                }
            }
            if let problem = controller.problem {
                Nu9veBanner(.danger, message: problem)
            }
        } header: {
            SectionHeader("Controlador MIDI", info: "Apagado, Stalker no abre CoreMIDI. Encendido, sólo escucha: no hay sondeo y los mensajes llegan por eventos. Con el agente de la suite, el aparato sirve a varias apps: la página sigue a la app que está al frente y, mientras Stalker graba, «Record» y «Click» siguen siendo suyos. «Aprender» sólo lee el aparato; las luces las pinta el agente.")
        }
    }

    private func confirmFactory() {
        let alert = NSAlert()
        alert.messageText = "¿Volver a las asignaciones de fábrica?"
        alert.informativeText = "Se reemplazan las de \(controller.portName ?? "este controlador")."
        alert.addButton(withTitle: "Volver a fábrica")
        alert.addButton(withTitle: "Cancelar")
        if alert.runModal() == .alertFirstButtonReturn { controller.restoreFactory() }
    }

    // MARK: Learning

    @ViewBuilder private var learningBanner: some View {
        switch controller.learning {
        case .idle: EmptyView()
        case .baseline(let action, let argument):
            Section { banner("No toques nada…", detail: "Buscando controles que se mueven solos, para \(controller.title(action, argument)).") }
        case .listening(let action, let argument):
            Section { banner("Pulsa o mueve el control para «\(controller.title(action, argument))»", detail: "Esc cancela. Se cancela solo a los 15 s.") }
        case .found(let action, let argument, _, let label, let displaces):
            Section {
                VStack(alignment: .leading, spacing: 6) {
                    Text("\(label) → \(controller.title(action, argument))").font(.headline)
                    if let displaces { Nu9veBanner(.warning, message: "Le quita «\(displaces)».") }
                    HStack {
                        Button("Asignar") { controller.confirmLearning() }.buttonStyle(StalkerButtonStyle(prominent: true))
                            .keyboardShortcut(.defaultAction)
                        Button("Cancelar") { controller.cancelLearning() }.buttonStyle(StalkerButtonStyle())
                            .keyboardShortcut(.cancelAction)
                    }
                }
            }
        }
    }

    private func banner(_ title: String, detail: String) -> some View {
        HStack(alignment: .firstTextBaseline) {
            ProgressView().controlSize(.small)
            VStack(alignment: .leading) {
                Text(title).font(.headline)
                Text(detail).font(.caption).foregroundStyle(palette.muted)
            }
            Spacer()
            Button("Cancelar") { controller.cancelLearning() }.buttonStyle(StalkerButtonStyle()).keyboardShortcut(.cancelAction)
        }
    }

    // MARK: Rows

    private struct Row: Identifiable {
        let action: StalkerAction
        let argument: String?
        var id: String { action.id + (argument ?? "") }
    }

    private var groups: [String] {
        var seen: [String] = []
        for action in StalkerAction.catalog(lights: model.lights.snapshot != nil) where !seen.contains(action.group) { seen.append(action.group) }
        return seen
    }

    private func rows(_ group: String) -> [Row] {
        StalkerAction.catalog(lights: model.lights.snapshot != nil).filter { $0.group == group }.flatMap { action -> [Row] in
            model.actionContext.arguments(action).map { Row(action: action, argument: $0) }
        }
    }

    private func actionRow(_ row: Row) -> some View {
        let mapping = controller.mapping(row.action.id, argument: row.argument)
        let state = model.actionContext.state(row.action.id, argument: row.argument)
        let learning = controller.learning != .idle
        return HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(controller.title(row.action.id, row.argument))
                    if let keys = row.action.keys {
                        Text(keys).font(.caption.monospaced()).padding(.horizontal, 4)
                            .background(palette.raised, in: palette.control).overlay(palette.control.stroke(palette.line))
                    }
                }
                Text(mapping.map(controller.label) ?? "Sin asignar").font(.caption)
                    .foregroundStyle(mapping == nil ? palette.muted : palette.ink)
            }
            Spacer()
            StateBadge(state: state)
            IconButton("Aprender: pulsa el control que hará esta acción", systemImage: "dot.radiowaves.left.and.right") {
                controller.learn(row.action.id, argument: row.argument)
            }.disabled(learning || model.isBusy || !controller.canLearn)
            IconButton("Quitar la asignación", systemImage: "xmark.circle", role: .destructive) {
                controller.remove(row.action.id, argument: row.argument)
            }.disabled(mapping == nil || learning || model.isBusy)
        }
        .buttonStyle(StalkerButtonStyle())
        .controlSize(.small)
        .accessibilityElement(children: .contain)
    }
}

/// An action's state with a dot and its word: never color alone (nu9ve-controls-v1 §2).
private struct StateBadge: View {
    let state: ActionState
    @Environment(\.stalkerPalette) private var palette
    var body: some View {
        HStack(spacing: 4) {
            Circle().fill(color).frame(width: 7, height: 7)
            Text(state.title).font(.caption).foregroundStyle(palette.muted)
        }
        .frame(width: 104, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
    private var color: Color {
        switch state {
        case .off: palette.line
        case .available: palette.muted
        case .active: palette.accent
        case .warning: palette.warning
        }
    }
}

/// The controller's face, from the profile's `grid`: each control with the light it shows now.
private struct ControllerMap: View {
    let profile: MIDIProfile
    @ObservedObject var controller: ControllerModel
    @Environment(\.stalkerPalette) private var palette

    var body: some View {
        Section {
            let columns = profile.layout?.first ?? 10, rows = profile.layout?.last ?? 10
            let cells = Dictionary(profile.controls.compactMap { c in c.grid.map { ($0, c) } }.map { ("\($0.0[0]),\($0.0[1])", $0.1) },
                                   uniquingKeysWith: { a, _ in a })
            Grid(horizontalSpacing: 4, verticalSpacing: 4) {
                ForEach(0..<rows, id: \.self) { row in
                    GridRow {
                        ForEach(0..<columns, id: \.self) { column in
                            if let control = cells["\(column),\(row)"] { cell(control) } else { Color.clear.frame(width: 22, height: 22) }
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity)
        } header: {
            SectionHeader("Mapa de \(profile.name)", info: "Lo que muestra el controlador ahora. Pasa el puntero sobre un control para ver su acción; se asignan abajo con el botón de aprender.")
        }
    }

    private func cell(_ control: MIDIControl) -> some View {
        let light = controller.lights[control.id] ?? .off
        let assigned = controller.currentDevice?.mappings.first { $0.control == control.id }
        let round = control.kind == .cc
        let shape = round ? AnyShape(Circle()) : AnyShape(RoundedRectangle(cornerRadius: 4))
        return shape.fill(light.color.map { Self.swatch($0).opacity(light.dim ? 0.45 : 1) } ?? palette.surface)
            .overlay(shape.stroke(light.motion == .solid ? palette.line : palette.ink, style: StrokeStyle(lineWidth: 1, dash: light.motion == .solid ? [] : [2, 2])))
            .frame(width: 22, height: 22)
            .help(assigned.map { "\(control.label): \(controller.title($0.action, $0.argument))" } ?? control.label)
            .accessibilityLabel(Text(assigned.map { "\(control.label), \(controller.title($0.action, $0.argument))" } ?? "\(control.label), sin asignar"))
    }

    /// Colors as the controller shows them: a live display, not a theme role.
    static func swatch(_ color: MIDIColor) -> Color {
        switch color {
        case .red: Color(red: 0.95, green: 0.15, blue: 0.12)
        case .orange: Color(red: 1, green: 0.5, blue: 0.1)
        case .yellow: Color(red: 1, green: 0.85, blue: 0.1)
        case .green: Color(red: 0.2, green: 0.85, blue: 0.3)
        case .cyan: Color(red: 0.1, green: 0.85, blue: 0.9)
        case .blue: Color(red: 0.2, green: 0.4, blue: 1)
        case .purple: Color(red: 0.6, green: 0.3, blue: 1)
        case .pink: Color(red: 1, green: 0.35, blue: 0.7)
        case .white: Color(white: 0.92)
        }
    }
}
