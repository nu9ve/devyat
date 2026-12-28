import AppKit
import Nu9veAccount
import Nu9vePeriod
import SwiftUI

/// Configuración › Cuenta: the suite account through the agent (nu9ve-agent-v1 §5.2). Shown only when the agent
/// announces `cloud_v1`; Stalker never holds a token or a key. Logging in opens the system browser; the agent's module
/// does the rest. The same screen as nüün's Ajustes › Cuenta, in Stalker's grouped form.
struct AccountSettings: View {
    @Environment(\.stalkerPalette) private var palette
    @Bindable var store: SuiteAccountStore
    @State private var renaming: String?
    @State private var newName = ""
    @State private var revoking: AccountDevice?

    var body: some View {
        Form {
            Section {
                if let notice = store.notice { banner(notice) }
                switch store.phase {
                case .unknown: ProgressView().controlSize(.small)
                case .signedOut: signedOut
                case .waiting(let w): waiting(w)
                case .signedIn: signedIn
                }
            } header: {
                Text("Cuenta de la suite")
            } footer: {
                Text("La cuenta la guarda el agente de la suite. Stalker nunca guarda una contraseña, un token ni una llave.")
                    .font(.caption).foregroundStyle(palette.muted)
            }
            if store.phase == .signedIn { machines }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
        .disabled(store.busy)
        .task { await store.refresh() }
        .confirmationDialog(revoking.map { "¿Revocar «\($0.name)»?" } ?? "",
                            isPresented: Binding(get: { revoking != nil }, set: { if !$0 { revoking = nil } }),
                            titleVisibility: .visible, presenting: revoking) { device in
            Button(device.current ? "Revocar y salir de la cuenta" : "Revocar", role: .destructive) {
                Task { await store.revoke(device) }
            }
            Button("Cancelar", role: .cancel) {}
        } message: { device in
            Text(device.current ? "Esta máquina sale de la cuenta: se borran aquí su llave y su sesión. Para volver, hay que entrar de nuevo."
                 : "Esa máquina sale de la cuenta y tendrá que volver a entrar.")
        }
    }

    @ViewBuilder private func banner(_ notice: SuiteAccountStore.Notice) -> some View {
        switch notice {
        case .revoked:
            Nu9veBanner(.warning, message: "La cuenta quitó esta máquina: vuelve a entrar.")
        case .loginFailed(let message):
            Nu9veBanner(.danger, message: message.isEmpty ? "No se pudo entrar." : "No se pudo entrar: \(message)")
        case .offline:
            Nu9veBanner(.warning, message: "Sin conexión con la cuenta.",
                        action: Nu9veInlineAction("Reintentar") { Task { await store.refresh() } })
        case .message(let message):
            // A cloud_error is the cloud's text: shown as is, nothing more.
            Nu9veBanner(.danger, message: message)
        }
    }

    private var signedOut: some View {
        Nu9veEmptyState("Esta máquina no ha entrado a la cuenta de la suite.", systemImage: "person.crop.circle.badge.questionmark",
                        action: Nu9veInlineAction("Entrar") { Task { await store.login() } }, compact: true)
    }

    private func waiting(_ w: AccountLoginWaiting) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("Esperando a que termines en el navegador…")
            }
            Text("Si el navegador no se abrió, abre esta dirección:").font(.caption).foregroundStyle(palette.muted)
            Text(verbatim: w.url.absoluteString).font(.caption.monospaced()).textSelection(.enabled).lineLimit(3)
            HStack {
                Button("Abrir en el navegador") { NSWorkspace.shared.open(w.url) }
                Button("Copiar") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(w.url.absoluteString, forType: .string)
                }
                Button("Cancelar") { Task { await store.cancelLogin() } }
            }
        }
    }

    @ViewBuilder private var signedIn: some View {
        LabeledContent("Cuenta") { Text(verbatim: store.state?.principal ?? "—").textSelection(.enabled) }
        LabeledContent("Esta máquina") { Text(verbatim: store.thisMachine?.name ?? "—") }
        HStack {
            Text("Salir cierra la sesión en esta máquina; la máquina sigue en la cuenta. Revocarla la saca de la cuenta.")
                .font(.caption).foregroundStyle(palette.muted)
            Spacer()
            Button("Salir") { Task { await store.logout() } }
        }
    }

    private var machines: some View {
        Section {
            if store.devices.isEmpty {
                Nu9veEmptyState("La cuenta no tiene máquinas que mostrar.", systemImage: "desktopcomputer", compact: true)
            }
            ForEach(store.devices) { device in row(device) }
        } header: {
            Nu9veSectionHeader("Máquinas de la cuenta", count: store.devices.count, loading: store.busy) {
                Button("Volver a consultar") { Task { await store.refresh() } }
            }
        }
    }

    @ViewBuilder private func row(_ device: AccountDevice) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: device.platform == "windows" ? "pc" : device.platform == "linux" ? "server.rack" : "laptopcomputer")
                .foregroundStyle(device.current ? palette.accent : palette.muted)
            if renaming == device.id {
                TextField("Nombre", text: $newName).frame(maxWidth: 220)
                    .onSubmit { commitRename(device) }
                Button("Guardar") { commitRename(device) }
                    .disabled(newName.trimmingCharacters(in: .whitespaces).isEmpty)
                Button("Cancelar") { renaming = nil }
            } else {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(verbatim: device.name).fontWeight(.medium)
                        if device.current {
                            Text("Esta máquina").font(.caption).padding(.horizontal, 6).padding(.vertical, 1)
                                .background(palette.accentSoft, in: palette.control)
                        }
                    }
                    Text(verbatim: details(device)).font(.caption).foregroundStyle(palette.muted)
                }
                Spacer()
                Button("Renombrar") { newName = device.name; renaming = device.id }
                Button("Revocar…") { revoking = device }
            }
        }
    }

    private func commitRename(_ device: AccountDevice) {
        let name = newName
        renaming = nil
        Task { await store.rename(device, to: name) }
    }

    private func details(_ device: AccountDevice) -> String {
        let seen = device.lastSeenAt.flatMap { try? Date($0, strategy: .iso8601) }
            .map { "visto \($0.formatted(.relative(presentation: .named)))" }
        return [device.platform.isEmpty ? nil : device.platform, seen].compactMap { $0 }.joined(separator: " · ")
    }
}
