import AppKit
import Nu9veLights
import Nu9vePeriod
import StalkerCore
import SwiftUI

/// Configuración → Luces (L1-Stalker): the bridges and their pairing, the lights the agent sees, and the
/// looks Stalker shows, with favorites and new looks from what the room shows now. Everything goes through
/// the agent: it is the only one that talks to a bridge and the only writer of the library (§5, §8).
struct LightsSettings: View {
    @ObservedObject var model: AppModel
    @ObservedObject var lights: LightsModel
    @Environment(\.stalkerPalette) private var palette
    @State private var newTitle = ""
    @State private var newInSuite = false

    var body: some View {
        Form {
            if let problem = lights.problem {
                Section { Nu9veBanner(.danger, message: problem, onClose: { lights.problem = nil }) }
            }
            if let snapshot = lights.snapshot {
                if snapshot.inventory.localNetworkRefused {
                    Section {
                        Nu9veBanner(.warning, message: "macOS no deja al agente usar la red local, así que no ve el puente ni los Kasa. En Ajustes del Sistema → Privacidad y seguridad → Red local, activa «nu9ve».",
                                    action: Nu9veInlineAction("Abrir Ajustes") {
                                        NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork")!)
                                    })
                    }
                }
                bridges(snapshot)
                looks(snapshot)
                onAir(snapshot)
                fixtures(snapshot)
            } else {
                Section {
                    Nu9veEmptyState("Leyendo las luces del agente…", systemImage: "lightbulb", compact: true)
                } header: {
                    SectionHeader("Luces", loading: true)
                }
            }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
    }

    // MARK: Bridges (§9)

    @ViewBuilder private func bridges(_ snapshot: LightsSnapshot) -> some View {
        Section {
            if snapshot.inventory.bridges.isEmpty {
                Nu9veEmptyState("El agente no encontró ningún puente Hue en la red.", systemImage: "wifi.slash", compact: true)
            }
            ForEach(snapshot.inventory.bridges, id: \.id) { bridge in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(bridge.name ?? bridge.id)
                        Text([bridge.model, Self.bridgeState(bridge.state)].compactMap { $0 }.joined(separator: " · "))
                            .font(.caption).foregroundStyle(bridge.state == "paired" ? palette.muted : palette.danger)
                    }
                    Spacer()
                    if let pairing = lights.pairing, pairing.bridge == bridge.id {
                        ProgressView().controlSize(.small)
                        Text(pairing.message).font(.caption)
                        Button("Cancelar") { lights.cancelPairing() }
                    } else if bridge.state != "paired" {
                        Button("Emparejar") { lights.pair(bridge: bridge.id) }
                            .buttonStyle(StalkerButtonStyle(prominent: true))
                            .help("Pulsa el botón redondo del puente después de hacer clic; hay 30 segundos.")
                    }
                }
            }
            ForEach(snapshot.inventory.protocols.filter { $0.error != nil && $0.error?.code != "local_network" }, id: \.name) { p in
                Nu9veBanner(.danger, message: "\(p.name): \(p.error?.message ?? p.state)")
            }
        } header: {
            SectionHeader("Puentes", count: snapshot.inventory.bridges.count, loading: lights.pairing != nil)
        }
    }

    static func bridgeState(_ state: String) -> String {
        switch state {
        case "paired": "emparejado"
        case "needs_pairing": "falta emparejar"
        case "unreachable": "no contesta"
        default: state
        }
    }

    // MARK: Looks (§4, §5)

    @ViewBuilder private func looks(_ snapshot: LightsSnapshot) -> some View {
        Section {
            if snapshot.looks.isEmpty {
                Nu9veEmptyState("Todavía no hay looks. Deja el cuarto como lo quieres y guárdalo abajo.", systemImage: "sparkles", compact: true)
            }
            ForEach(snapshot.looks, id: \.id) { look in
                let favorite = snapshot.view?.favorites.contains(look.id) == true
                HStack(spacing: 10) {
                    Circle().fill(look.color.flatMap(Self.color) ?? palette.muted.opacity(0.3)).frame(width: 12, height: 12)
                        .overlay(Circle().stroke(palette.line))
                    VStack(alignment: .leading, spacing: 1) {
                        Text(look.title)
                        Text(Self.origin(look) + (snapshot.lastLook == look.id ? " · puesto" : ""))
                            .font(.caption).foregroundStyle(palette.muted)
                    }
                    Spacer()
                    Button { Task { await lights.editLibrary(.app(LightsRunner.app)) { LightsLibraryEdit.toggleFavorite(look.id, in: &$0) } } } label: {
                        Image(systemName: favorite ? "star.fill" : "star")
                    }
                    .buttonStyle(.plain)
                    .help(favorite ? "Quitar de favoritos" : "Favorito: va primero en Stalker y, en el Launchpad, a la segunda fila de pads")
                    Button("Poner") { model.perform(StalkerAction.selectLook.id, argument: look.id, source: .panel) }
                    Menu("Más") {
                        Button("Poner rápido") { model.perform(StalkerAction.selectLook.id, argument: "\(look.id)/fast", source: .panel) }
                        Button("Poner lento") { model.perform(StalkerAction.selectLook.id, argument: "\(look.id)/slow", source: .panel) }
                        Button("Poner de corte") { model.perform(StalkerAction.selectLook.id, argument: "\(look.id)/cut", source: .panel) }
                        Divider()
                        Button("Borrar", role: .destructive) {
                            let layer: LightsLayer = look.layer == "suite" ? .suite : .app(LightsRunner.app)
                            Task { await lights.editLibrary(layer) { LightsLibraryEdit.removing(look.id, from: &$0) } }
                        }
                    }
                    .fixedSize()
                }
            }
            if let missing = snapshot.view?.missing, !missing.isEmpty {
                Text("Elegidos que ya no existen: " + missing.joined(separator: ", ")).font(.caption).foregroundStyle(palette.muted)
            }
            HStack {
                TextField("Nombre del look nuevo", text: $newTitle)
                Toggle("De la suite", isOn: $newInSuite).toggleStyle(.checkbox)
                    .help("En la suite lo ven todas las apps (nüün también lo edita); si no, sólo Stalker.")
                Button("Guardar lo que hay ahora") { saveCurrent(snapshot) }
                    .disabled(newTitle.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        } header: {
            SectionHeader("Looks", count: snapshot.looks.count, info: "Un look es cómo quedan todas las luces del cuarto. «Poner» lo aplica; ★ lo hace favorito (va primero y, en el Launchpad, a la segunda fila de pads). Las luces van por el agente de la suite: Stalker nunca le habla al puente. Asigna looks, prender o el brillo a un pad en Controles; una escena puede poner un look con `lights` en scenes.json. Mientras grabas, cada cambio va a scene.ndjson.") {
            }
        }
    }

    private func saveCurrent(_ snapshot: LightsSnapshot) {
        let title = String(newTitle.trimmingCharacters(in: .whitespaces).prefix(64))
        let id = LightsLibraryEdit.id(for: title, taken: Set(snapshot.view?.looks.map(\.id) ?? []))
        guard let look = LightsLibraryEdit.look(id: id, title: title, from: snapshot.inventory) else {
            lights.problem = "No hay luces al alcance para guardar."
            return
        }
        let layer: LightsLayer = newInSuite ? .suite : .app(LightsRunner.app)
        newTitle = ""
        Task { await lights.editLibrary(layer) { LightsLibraryEdit.adding(look, to: &$0) } }
    }

    static func origin(_ look: LightsLook) -> String {
        if look.scene != nil { return "escena del puente" }
        return look.layer == "suite" ? "de la suite" : "de Stalker"
    }

    static func color(_ hex: String) -> Color? {
        LightColor.rgb(hex).map { Color(.sRGB, red: $0.r, green: $0.g, blue: $0.b, opacity: 1) }
    }

    // MARK: «EN EL AIRE» (§6)

    @ViewBuilder private func onAir(_ snapshot: LightsSnapshot) -> some View {
        Section {
            Picker("Look mientras grabas", selection: $lights.onAirLook) {
                Text("Ninguno").tag(String?.none)
                ForEach(snapshot.looks, id: \.id) { look in Text(look.title).tag(String?.some(look.id)) }
                if let id = lights.onAirLook, !snapshot.looks.contains(where: { $0.id == id }) {
                    Text("\(id) (ya no existe)").tag(String?.some(id))
                }
            }
        } header: {
            SectionHeader("Al grabar", info: "Al empezar a grabar, Stalker pone este look, como el letrero «EN EL AIRE». Al detener, todo vuelve a como estaba, con transición lenta. Si cambias una luz a mano mientras grabas, se queda como la dejaste.")
        }
    }

    // MARK: Fixtures

    @ViewBuilder private func fixtures(_ snapshot: LightsSnapshot) -> some View {
        Section {
            if snapshot.inventory.groups.isEmpty, snapshot.inventory.fixtures.isEmpty {
                Nu9veEmptyState("El agente no ve ninguna luz.", systemImage: "lightbulb.slash", compact: true)
            }
            ForEach(snapshot.inventory.groups, id: \.id) { group in targetRow(snapshot, id: group.id, name: group.name, detail: "\(group.members.count) luces") }
            ForEach(snapshot.inventory.fixtures, id: \.id) { fixture in
                targetRow(snapshot, id: fixture.id, name: fixture.name,
                          detail: [fixture.model, snapshot.readOnly(fixture) ?? (fixture.reachable ? nil : "sin alcance")]
                            .compactMap { $0 }.joined(separator: " · "))
            }
        } header: {
            SectionHeader("Luces", count: snapshot.inventory.groups.count + snapshot.inventory.fixtures.count, info: "Cada grupo y cada luz que ve el agente. Los botones de sol bajan y suben el brillo de 25 en 25 %; el interruptor la prende o la apaga. Sólo se muestra lo que el aparato confirmó.") {
            }
        }
    }

    private func targetRow(_ snapshot: LightsSnapshot, id: String, name: String, detail: String) -> some View {
        let on = snapshot.isOn(id)
        return HStack(spacing: 10) {
            Circle().fill(snapshot.preview(id).flatMap(Self.color) ?? palette.muted.opacity(0.25)).frame(width: 12, height: 12)
                .overlay(Circle().stroke(palette.line))
            VStack(alignment: .leading, spacing: 1) {
                Text(name)
                Text(detail + (snapshot.brightness(id).map { " · \(Int($0)) %" } ?? "")).font(.caption).foregroundStyle(palette.muted)
            }
            Spacer()
            IconButton("Bajar brillo 25 %", systemImage: "sun.min") {
                model.perform(StalkerAction.lightsBrightness.id, argument: LightsArgument.step(id, up: false), source: .panel)
            }.disabled(!snapshot.isReachable(id))
            IconButton("Subir brillo 25 %", systemImage: "sun.max") {
                model.perform(StalkerAction.lightsBrightness.id, argument: LightsArgument.step(id, up: true), source: .panel)
            }.disabled(!snapshot.isReachable(id))
            Toggle("", isOn: Binding(get: { on }, set: { _ in model.perform(StalkerAction.toggleLights.id, argument: id, source: .panel) }))
                .toggleStyle(.switch).labelsHidden().disabled(!snapshot.isReachable(id))
        }
    }
}
