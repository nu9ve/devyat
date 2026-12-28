import AppKit
import NuMacShell
import SwiftUI
import StalkerCore

/// Stalker never shows a menu bar of its own (`LSUIElement`), but AppKit still routes key
/// equivalents through `NSApp.mainMenu` while the panel or a window is key. Without an Edit
/// menu ⌘C, ⌘V, ⌘X, ⌘Z and ⌘A never reach a text field such as the project name.
@MainActor
enum AppMenu {
    static func install(about: Selector, settings: Selector, scene: Selector, target: AnyObject) {
        let main = NSMenu()

        let app = NSMenu(title: "Stalker")
        app.addItem(item("Acerca de Stalker", about, target: target))
        app.addItem(.separator())
        app.addItem(item("Configuración…", settings, ",", target: target))
        app.addItem(.separator())
        let services = NSMenuItem(title: "Servicios", action: nil, keyEquivalent: "")
        services.submenu = NSMenu(title: "Servicios")
        NSApp.servicesMenu = services.submenu
        app.addItem(services)
        app.addItem(.separator())
        app.addItem(item("Ocultar Stalker", #selector(NSApplication.hide(_:)), "h"))
        app.addItem(item("Ocultar otras", #selector(NSApplication.hideOtherApplications(_:)), "h", [.command, .option]))
        app.addItem(item("Mostrar todo", #selector(NSApplication.unhideAllApplications(_:))))
        app.addItem(.separator())
        // terminate(_:) goes through applicationShouldTerminate, which saves a recording first.
        app.addItem(item("Salir de Stalker", #selector(NSApplication.terminate(_:)), "q"))
        main.addItem(submenu(app))

        let edit = NSMenu(title: "Edición")
        edit.addItem(item("Deshacer", Selector(("undo:")), "z"))
        edit.addItem(item("Rehacer", Selector(("redo:")), "z", [.command, .shift]))
        edit.addItem(.separator())
        edit.addItem(item("Cortar", #selector(NSText.cut(_:)), "x"))
        edit.addItem(item("Copiar", #selector(NSText.copy(_:)), "c"))
        edit.addItem(item("Pegar", #selector(NSText.paste(_:)), "v"))
        edit.addItem(item("Seleccionar todo", #selector(NSText.selectAll(_:)), "a"))
        main.addItem(submenu(edit))

        let window = NSMenu(title: "Ventana")
        window.addItem(item("Minimizar", #selector(NSWindow.performMiniaturize(_:)), "m"))
        window.addItem(item("Zoom", #selector(NSWindow.performZoom(_:))))
        window.addItem(item("Cerrar", #selector(NSWindow.performClose(_:)), "w"))
        window.addItem(.separator())
        window.addItem(item("Ventana de escena", scene, "0", [.command, .shift], target: target))
        window.addItem(.separator())
        window.addItem(item("Traer todo al frente", #selector(NSApplication.arrangeInFront(_:))))
        NSApp.windowsMenu = window
        main.addItem(submenu(window))

        NSApp.mainMenu = main
    }

    private static func item(_ title: String, _ action: Selector, _ key: String = "",
                             _ modifiers: NSEvent.ModifierFlags = .command, target: AnyObject? = nil) -> NSMenuItem {
        let entry = NSMenuItem(title: title, action: action, keyEquivalent: key)
        entry.keyEquivalentModifierMask = modifiers
        entry.target = target
        return entry
    }

    private static func submenu(_ menu: NSMenu) -> NSMenuItem {
        let entry = NSMenuItem(title: menu.title, action: nil, keyEquivalent: "")
        entry.submenu = menu
        return entry
    }
}

/// "Acerca de Stalker" (macos-app-v1 §5), with NuMacShell's view in the theme's colors and the
/// «Девять» wordmark as its one ornament (nu9ve-theme-v1 §7).
@MainActor
final class AboutWindowController {
    static let identity = AppIdentity(
        name: "Stalker",
        tagline: "Grabador local de pantalla, audio y eventos para editar en Clipper."
    )
    private var window: ShellWindow?

    func show() {
        if window == nil {
            let title = "Acerca de Stalker"
            let window = ShellWindow(contentRect: NSRect(x: 0, y: 0, width: 360, height: 420),
                                     styleMask: [.titled, .closable, .fullSizeContentView], backing: .buffered, defer: false)
            window.title = title
            window.isUserResizable = false
            window.isRestorable = false
            window.isReleasedWhenClosed = false
            let hosting = NSHostingController(rootView: SkinnedWindow(title: title, resizable: false) { ThemedAbout() }
                .modifier(StalkerAppearance()))
            hosting.sizingOptions = [.preferredContentSize]
            window.contentViewController = hosting
            window.center()
            self.window = window
        }
        let wasOnScreen = window?.isVisible == true
        NSApp.activate()
        window?.makeKeyAndOrderFront(nil)
        if !wasOnScreen { StalkerSounds.shared.play(.windowOpened) }
    }
}

private struct ThemedAbout: View {
    @Environment(\.stalkerPalette) private var palette
    var body: some View {
        VStack(spacing: 0) {
            about
            // Only the bundle has it (scripts/build-app.sh).
            if let notices = Bundle.main.url(forResource: "ThirdParty", withExtension: "txt") {
                Button("Licencias de terceros") { NSWorkspace.shared.open(notices) }.padding(.bottom, 16)
            }
        }
        .buttonStyle(StalkerButtonStyle())
        .padding(.top, palette.skin.usesSquareWindow ? 8 : 28)
        // A fixed width lets the tagline wrap instead of sizing the window to one truncated line.
        .frame(width: 360)
        .fixedSize(horizontal: false, vertical: true)
    }

    private var about: some View {
        AboutView(identity: AboutWindowController.identity, colors: palette.shellColors, drawsBackground: false,
                  systemButtonStyle: false) {
            VStack(spacing: 6) {
                Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 72, height: 72)
                    .accessibilityHidden(true)
                Text(AboutWindowController.identity.name).font(palette.display(22))
                HStack(spacing: 6) {
                    Diagonal().fill(palette.accent).frame(width: 28, height: 4)
                    Text(verbatim: "\(StalkerTheme.identityName) · \(StalkerTheme.identityTranscription)")
                        .font(.caption).foregroundStyle(palette.muted)
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(Text(verbatim: "Identidad Dévyat', nueve en ruso"))
            }
        }
    }
}
