import AppKit
import DevyatCore
import Nu9vePeriod
import Nu9veUpdates
import SwiftUI

/// Finding out there is a newer devyat (nu9ve-updates-v1 §1.1): once a day it reads the public releases on GitHub, which
/// is the same request for everyone, and says so in the panel. It downloads nothing: «Descargar…» opens the releases
/// page, and the disk of the new version installs over this copy. Never while something is being recorded.
enum AppUpdates {
    static let downloads = URL(string: "https://github.com/nu9ve/devyat/releases")!
    static let fileName = "updates.json"
    static let feed = GitHubFeed(owner: "nu9ve", repo: "devyat", product: "devyat")
    static var installed: String { Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0" }

    /// Only the app asks alone: not `swift run`, a QA root nor the copy that shows its screens.
    static func asksAlone(bundle: String?, paths: DevyatPaths, showsScreens: Bool) -> Bool {
        bundle == "app.nu9ve.devyat" && !paths.isQA && !showsScreens
    }

    @MainActor static func checker() -> UpdateChecker {
        let real = asksAlone(bundle: Bundle.main.bundleIdentifier, paths: .current, showsScreens: DevyatScreens.isRunning)
        return UpdateChecker(installed: installed, file: real ? DevyatPaths.current.support.appendingPathComponent(fileName) : nil, automatic: real) {
            await feed.fetch()
        }
    }

    static func title(_ release: AvailableRelease) -> String { "devyat \(release.version) está lista." }

    /// What a check the person asked for said; nil before one.
    static func said(_ phase: UpdateChecker.Phase, installed: String) -> String? {
        switch phase {
        case .upToDate: "Tienes la última versión, la \(installed)."
        case .failed: "No se pudo buscar una versión nueva. Revisa tu conexión e inténtalo otra vez."
        case .idle, .checking, .available: nil
        }
    }
}

/// In the panel, before choosing what to record, and it stops nothing. «Después» brings it back in three days.
struct UpdateNotice: View {
    let updates: UpdateChecker

    var body: some View {
        if let release = updates.notice {
            VStack(alignment: .leading, spacing: 8) {
                Nu9veBanner(.info, message: AppUpdates.title(release))
                HStack(spacing: 8) {
                    Button("Descargar…") { updates.later(); NSWorkspace.shared.open(AppUpdates.downloads) }
                    Button("Después") { updates.later() }
                    Button("Omitir") { updates.skip() }.help("Omitir esta versión").accessibilityLabel("Omitir esta versión")
                }
            }
        }
    }
}

/// Acerca de and Configuración › Inicio: the newer version known, also when its notice was put off, or what the last
/// check said.
struct UpdateLine: View {
    let updates: UpdateChecker
    /// Centered in Acerca de, and to the side in Configuración.
    var centered = true
    @Environment(\.devyatPalette) private var palette

    var body: some View {
        VStack(alignment: centered ? .center : .leading, spacing: 6) {
            if let release = updates.available {
                text(AppUpdates.title(release)).foregroundStyle(palette.ink)
                Button("Descargar…") { NSWorkspace.shared.open(AppUpdates.downloads) }
                    .help("Abre la página de descargas. El disco nuevo se instala sobre esta copia.")
            } else {
                if let said = AppUpdates.said(updates.phase, installed: updates.installed) { text(said).foregroundStyle(palette.muted) }
                Button(updates.phase == .checking ? "Buscando…" : "Buscar actualizaciones") { Task { await updates.check() } }
                    .disabled(updates.phase == .checking)
                    .help("Lee la lista pública de versiones en GitHub. No se manda nada tuyo.")
            }
        }
        .accessibilityIdentifier("about.updates")
    }

    private func text(_ text: String) -> some View {
        Text(text).font(.callout).multilineTextAlignment(centered ? .center : .leading).fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, centered ? 20 : 0)
    }
}

/// Configuración › Inicio: whether devyat asks alone, and asking now.
struct UpdatesSection: View {
    let updates: UpdateChecker

    var body: some View {
        Section {
            Toggle("Avisar cuando haya una versión nueva", isOn: Binding(get: { updates.automatic }, set: { updates.automatic = $0 }))
            UpdateLine(updates: updates, centered: false)
        } header: {
            SectionHeader("Versiones", info: "devyat pregunta a GitHub una vez al día, sin mandar nada tuyo, y nunca mientras grabas. No descarga ni instala por su cuenta.")
        }
    }
}
