import AppKit
import SwiftUI
import NuMacShell
import Nu9vePeriod
import Nu9veTheme
import DevyatCore

// nu9ve-theme-v1 §2–§8 in devyat. Copied and trimmed from nüün (`n-creator-utils`
// native/Nuun/Sources/Nuun/Appearance.swift and SkinChrome.swift, 2026-11-26): the palette, the
// window probe, the button and field styles and `SkinnedWindow` live in nüün, not in the core
// (§10). The period bars, bevels, grow box, scanlines and skin cards are the core's (`NuMacShell`, `Nu9vePeriod`).

// MARK: - Stored choice

/// Where the theme is stored: the app's defaults, or a separate domain in QA mode so a QA run
/// never touches production preferences (macos-app-v1 §10). A catalog capture has its own, empty each time.
enum ThemeStore {
    nonisolated(unsafe) static let defaults: UserDefaults = DevyatScreens.isRunning ? DevyatScreens.defaults : DevyatPaths.current.qaRoot == nil
        ? .standard : (UserDefaults(suiteName: "app.nu9ve.devyat.qa") ?? .standard)
    /// The whole Apariencia (theme §4), one record. Reading it the first time moves the loose keys of build 23.
    static let key = DevyatAppearanceRecord.key

    static var record: AppearanceRecord { DevyatAppearanceRecord.load(from: defaults) }
    /// nu9ve-icon-v1 §5: `icon` of the record, Bender or Original.
    static var icon: AppIconStyle { record.icon }

    static func save(_ record: AppearanceRecord) { defaults.set(record.data, forKey: key) }
}

// MARK: - Palette

/// The common roles resolved by `ThemeRoles`, plus the skin's shapes and display type.
struct DevyatPalette: Sendable {
    let roles: ThemeRoles
    let skin: ThemeSkin

    init(_ record: AppearanceRecord, systemDark: Bool) {
        skin = record.themeSkin
        roles = record.roles(systemDark: systemDark)
            ?? ThemeRoles(skin: .glass, dark: record.isDark(systemDark: systemDark), base: record.base, era: record.era)
    }

    static func ns(_ color: ThemeColor) -> NSColor { NSColor(srgbRed: color.red, green: color.green, blue: color.blue, alpha: 1) }
    static func color(_ color: ThemeColor) -> Color { Color(.sRGB, red: color.red, green: color.green, blue: color.blue, opacity: 1) }
    var dark: Bool { roles.dark }
    var canvasNS: NSColor { Self.ns(roles.canvas) }
    var canvas: Color { Self.color(roles.canvas) }
    var surface: Color { Self.color(roles.surface) }
    var raised: Color { Self.color(roles.raised) }
    var line: Color { Self.color(roles.line).opacity(dark ? skin.lineOpacity.dark : skin.lineOpacity.light) }
    var ink: Color { Self.color(roles.ink) }
    var muted: Color { Self.color(roles.muted) }
    var accent: Color { Self.color(roles.accent) }
    var onAccent: Color { Self.color(roles.onAccent) }
    var accentText: Color { Self.color(roles.accentText) }
    var accentSoft: Color { Self.color(roles.accentSoft) }
    var danger: Color { Self.color(roles.danger) }
    var warning: Color { Self.color(roles.warning) }

    var control: AnyShape { AnyShape(RoundedRectangle(cornerRadius: skin.controlRadius, style: .continuous)) }
    var panel: AnyShape { AnyShape(RoundedRectangle(cornerRadius: skin.panelRadius, style: .continuous)) }
    var periodColors: PeriodBarColors { PeriodBarColors(roles) }

    /// «Девять» on Cristal: a condensed heavy grotesque, the constructivist poster. Period skins
    /// keep their era's type.
    func display(_ size: CGFloat) -> Font {
        switch skin {
        case .glass: .system(size: size, weight: .heavy).width(.condensed)
        case .classicMac: .custom("Silom", size: size)
        case .terminal: .custom("Menlo-Bold", size: size)
        case .win9x: .custom("Tahoma Bold", size: size)
        case .gothic: .custom("Luminari", size: size)
        }
    }

    var shellColors: ShellColors {
        ShellColors(background: canvas, text: ink, secondaryText: muted, accent: accentText, isDark: dark)
    }
}

private struct PaletteKey: EnvironmentKey {
    static let defaultValue = DevyatPalette(DevyatAppearanceRecord.defaults, systemDark: false)
}

extension EnvironmentValues {
    var devyatPalette: DevyatPalette {
        get { self[PaletteKey.self] }
        set { self[PaletteKey.self] = newValue }
    }
}

extension ThemeSkin {
    var name: String {
        switch self {
        case .glass: "Cristal"
        case .terminal: "Terminal"
        case .classicMac: "Macintosh"
        case .win9x: "Windows 9x"
        case .gothic: "Gótico"
        }
    }

    var summary: String {
        switch self {
        case .glass: "Nativo y tranquilo. El de todos los días."
        case .terminal: "Fósforo sobre negro, letra monoespaciada y líneas de monitor."
        case .classicMac: "Un bit, rayas en la barra y el anillo del botón por defecto."
        case .win9x: "Biseles, barra de título con degradado y Tahoma."
        case .gothic: "Negro profundo y carmesí, con marco doble."
        }
    }
}

// MARK: - Window chrome

/// Puts the palette on the window itself: appearance, background and a transparent title bar,
/// so the bar is the theme's and not the system's gray (macos-app-v1 §3).
@MainActor private final class ThemeWindowProbe: NSView {
    var palette = PaletteKey.defaultValue
    var followsSystem = false
    override func viewDidMoveToWindow() { super.viewDidMoveToWindow(); apply() }
    func apply() {
        guard let window else { return }
        window.appearance = followsSystem ? nil : NSAppearance(named: palette.dark ? .darkAqua : .aqua)
        window.backgroundColor = palette.canvasNS
        window.titlebarAppearsTransparent = true
        (window as? ShellWindow)?.usesSquareCorners = palette.skin.usesSquareWindow
    }
}

private struct WindowTheme: NSViewRepresentable {
    let palette: DevyatPalette
    let followsSystem: Bool
    func makeNSView(context: Context) -> ThemeWindowProbe {
        let view = ThemeWindowProbe(); view.palette = palette; view.followsSystem = followsSystem; return view
    }
    func updateNSView(_ view: ThemeWindowProbe, context: Context) {
        view.palette = palette; view.followsSystem = followsSystem
        // Square corners change the window's style mask: never inside a SwiftUI update.
        DispatchQueue.main.async { view.apply() }
    }
}

/// The single entry point: every devyat window and the menu bar panel wear it.
struct DevyatAppearance: ViewModifier {
    @Environment(\.colorScheme) private var systemScheme
    @AppStorage(ThemeStore.key, store: ThemeStore.defaults) private var stored: Data?
    /// The panel draws its own surface and has no window chrome to theme.
    var themesWindow = true

    func body(content: Content) -> some View {
        let choice = DevyatAppearanceRecord.read(stored)
        let palette = DevyatPalette(choice, systemDark: systemScheme == .dark)
        content
            .buttonStyle(DevyatButtonStyle())
            .tint(palette.accentText)
            .foregroundStyle(palette.ink)
            .fontDesign(palette.skin == .terminal ? .monospaced : nil)
            // Static, drawn once; never animates while recording.
            .overlay { if palette.skin == .terminal { Scanlines().ignoresSafeArea() } }
            .background { if themesWindow { palette.canvas.ignoresSafeArea() } }
            .background { if themesWindow { WindowTheme(palette: palette, followsSystem: choice.followsSystem) } }
            .environment(\.devyatPalette, palette)
            // The frame of the skin cards and any floating bar control (theme §8) take the window's colors.
            .environment(\.skinSurface, SkinSurface(skin: palette.skin, roles: palette.roles))
            // Nu9veBanner, Nu9veEmptyState and Nu9veSectionHeader (theme §8) draw with the skin's controls.
            .environment(\.skinControls, SkinControlColors(skin: palette.skin, roles: palette.roles))
            .preferredColorScheme(choice.followsSystem ? nil : palette.dark ? .dark : .light)
    }
}

/// One filled primary per view; each skin draws the button of its era with the same roles.
struct DevyatButtonStyle: ButtonStyle {
    @Environment(\.devyatPalette) private var palette
    @Environment(\.isEnabled) private var enabled
    @Environment(\.controlSize) private var size
    var prominent = false

    func makeBody(configuration: Configuration) -> some View {
        let small = size == .small || size == .mini, large = size == .large
        let pressed = configuration.isPressed
        let destructive = configuration.role == .destructive
        let shape = palette.control
        let label = configuration.label
            .fontWeight(prominent ? .semibold : .regular)
            .padding(.horizontal, small ? 8 : large ? 14 : 11).padding(.vertical, small ? 3 : large ? 10 : 5)
            .contentShape(shape)
        return Group {
            switch palette.skin {
            case .classicMac:
                label
                    .foregroundStyle(pressed ? Color.white : destructive ? palette.danger : (prominent ? palette.accentText : palette.ink))
                    .background(pressed ? palette.ink : palette.surface, in: shape)
                    .overlay(shape.stroke(palette.ink, lineWidth: 1))
                    .padding(prominent ? 3 : 0)
                    .overlay { if prominent { RoundedRectangle(cornerRadius: palette.skin.controlRadius + 3).stroke(palette.ink, lineWidth: 2) } }
            case .win9x:
                label
                    .foregroundStyle(destructive ? palette.danger : palette.ink)
                    .offset(x: pressed ? 1 : 0, y: pressed ? 1 : 0)
                    .background(palette.canvas)
                    .overlay(Win9xBevel(isRaised: !pressed))
                    .overlay { if prominent { Rectangle().stroke(Color.black, lineWidth: 1).padding(-1) } }
            case .gothic:
                label
                    .foregroundStyle(destructive ? palette.danger : (prominent ? palette.onAccent : palette.ink))
                    .background(prominent ? palette.accent : (pressed ? palette.raised : palette.surface), in: shape)
                    .overlay(shape.stroke(prominent ? palette.ink.opacity(0.35) : palette.line, lineWidth: 1))
                    .opacity(pressed ? 0.8 : 1)
            case .terminal:
                let lit = prominent || pressed
                label
                    .foregroundStyle(destructive ? palette.danger : (lit ? palette.onAccent : palette.ink))
                    .background(lit ? palette.accent : palette.canvas, in: shape)
                    .overlay(shape.stroke(prominent ? palette.accent : palette.line, lineWidth: 1))
            case .glass:
                label
                    .foregroundStyle(destructive ? palette.danger : (prominent ? palette.onAccent : palette.ink))
                    .background {
                        shape.fill(prominent ? palette.accent : (pressed ? palette.raised : palette.dark ? palette.ink.opacity(0.1) : palette.surface.opacity(0.75)))
                        // Light from above gives the main button its body, instead of an outline.
                        if prominent {
                            shape.fill(LinearGradient(colors: [.white.opacity(0.22), .clear, .black.opacity(0.1)], startPoint: .top, endPoint: .bottom))
                        }
                    }
                    .overlay { if !prominent { shape.stroke(palette.line.opacity(0.5), lineWidth: 1) } }
                    .shadow(color: .black.opacity(prominent ? 0.18 : 0), radius: 3, y: 1)
                    .opacity(pressed ? 0.8 : 1)
            }
        }
        .opacity(enabled ? 1 : 0.4)
    }
}

/// The menu bar panel's surface (§8: own popovers follow the skin). Cristal keeps the system
/// material the panel always had; the other skins use their surface and frame.
struct PanelSurface: ViewModifier {
    @Environment(\.devyatPalette) private var palette
    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: palette.skin == .glass ? 12 : palette.skin.panelRadius)
        switch palette.skin {
        case .glass:
            // The theme's canvas tints the glass, so the text keeps its contrast over any screen, and the light from
            // above gives it an edge.
            content
                .background(LinearGradient(colors: [palette.surface.opacity(0.75), palette.canvas.opacity(0.65)], startPoint: .top, endPoint: .bottom), in: shape)
                .background(.regularMaterial, in: shape)
                .overlay(shape.strokeBorder(LinearGradient(colors: [.white.opacity(palette.dark ? 0.22 : 0.7), .white.opacity(0.02)],
                                                           startPoint: .top, endPoint: .bottom), lineWidth: 1))
                .clipShape(shape)
        case .win9x:
            content.background(palette.canvas).overlay(Win9xBevel()).clipShape(shape)
        case .classicMac:
            content.background(palette.surface, in: shape).overlay(shape.stroke(palette.ink, lineWidth: 1)).clipShape(shape)
        default:
            content.background(palette.surface, in: shape).overlay(shape.strokeBorder(palette.line, lineWidth: 1)).clipShape(shape)
        }
    }
}

/// The caption strip of a skin, also the preview on a skin card.
struct SkinBarBackground: View {
    @Environment(\.devyatPalette) private var palette
    let skin: ThemeSkin
    var body: some View {
        Group {
            if let era = PeriodEra(skin) {
                PeriodBarBackground(era: era, colors: palette.periodColors)
            } else if skin == .gothic {
                LinearGradient(colors: [palette.surface, palette.canvas], startPoint: .top, endPoint: .bottom)
            } else {
                palette.canvas
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// A window's content with its skin's bar when the skin draws its own window: the core's period
/// bar for Macintosh, Windows 9x and Terminal, a plain caption with the suite's controls for
/// Gótico, and the system bar (transparent, on the canvas) for Cristal.
struct SkinnedWindow<Content: View>: View {
    @Environment(\.devyatPalette) private var palette
    let title: String
    var resizable = true
    let content: Content

    init(title: String, resizable: Bool = true, @ViewBuilder content: () -> Content) {
        self.title = title; self.resizable = resizable; self.content = content()
    }

    var body: some View {
        if let era = PeriodEra(palette.skin) {
            VStack(spacing: 0) {
                PeriodWindowBar(title: title, era: era, colors: palette.periodColors, zoomEnabled: resizable, showsRow: false) {
                    EmptyView()
                }
                content.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .overlay(alignment: .bottomTrailing) { if resizable { PeriodGrowBox(era: era, colors: palette.periodColors) } }
            .overlay { if era == .classicMac { Rectangle().strokeBorder(palette.periodColors.rule, lineWidth: 1).allowsHitTesting(false) } }
            .ignoresSafeArea()
        } else if palette.skin.usesSquareWindow {
            VStack(spacing: 0) {
                GothicCaption(title: title, resizable: resizable)
                content.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .ignoresSafeArea()
        } else {
            content
        }
    }
}

/// Gótico's caption: × − + as framed tiles with the suite's actions and labels.
private struct GothicCaption: View {
    @Environment(\.devyatPalette) private var palette
    let title: String
    let resizable: Bool
    @State private var handle = WindowHandle()

    var body: some View {
        ZStack {
            SkinBarBackground(skin: .gothic)
            HStack(spacing: 5) {
                ForEach(PeriodWindowControl.allCases, id: \.self) { control in
                    let enabled = control != .zoom || resizable
                    Button {
                        guard let window = handle.window else { return }
                        control.perform(on: window, option: NSEvent.modifierFlags.contains(.option))
                    } label: {
                        Text(verbatim: control.sign).font(.system(size: 11, weight: .black))
                            .foregroundStyle(control == .close ? palette.onAccent : palette.ink)
                            .frame(width: 15, height: 15)
                            .background(control == .close ? palette.accent : palette.raised, in: Rectangle())
                            .overlay(Rectangle().stroke(palette.line, lineWidth: 1))
                            .contentShape(Rectangle())
                            .opacity(enabled ? 1 : 0.4)
                    }
                    .buttonStyle(.plain)
                    .disabled(!enabled)
                    .accessibilityLabel(Text(LocalizedStringKey(control.label)))
                    .help(Text(LocalizedStringKey(control.help)))
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, PeriodEra.inset)
            Text(verbatim: title).font(.system(size: 12, weight: .semibold)).foregroundStyle(palette.ink).allowsHitTesting(false)
        }
        .frame(height: CGFloat(ThemeSkin.gothic.barHeight))
        .background(TitleBarDragArea())
        .background(WindowHandleReader(handle: handle))
    }
}

// MARK: - Apariencia

struct AppearanceSettings: View {
    @Environment(\.devyatPalette) private var palette
    @AppStorage(ThemeStore.key, store: ThemeStore.defaults) private var stored: Data?

    private var choice: AppearanceRecord { DevyatAppearanceRecord.read(stored) }

    /// One field of the record, read and written whole: the fields devyat does not show and the unknown keys stay.
    private func field<Value>(_ path: WritableKeyPath<AppearanceRecord, Value>) -> Binding<Value> {
        Binding(get: { choice[keyPath: path] }, set: { value in
            var record = choice
            record[keyPath: path] = value
            stored = record.data
        })
    }
    private var mode: Binding<AppearanceMode> { field(\.mode) }
    private var era: Binding<ThemeEra> { field(\.era) }
    private var icon: Binding<AppIconStyle> { field(\.icon) }
    private func choose(skin: ThemeSkin) { field(\.skin).wrappedValue = skin.rawValue }
    private func choose(base hex: String) { if let color = ThemeColor(hex: hex) { field(\.base).wrappedValue = color } }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Text(verbatim: DevyatTheme.identityName).font(palette.display(30)).foregroundStyle(palette.accentText)
                    .accessibilityLabel(Text(verbatim: "Dévyat', nueve en ruso"))
                Text("«nueve» en ruso · de ahí el nombre devyat").font(.callout).foregroundStyle(palette.muted)
            }
            .overlay(alignment: .bottomLeading) { Diagonal().fill(palette.accent).frame(width: 120, height: 4).offset(y: 8).accessibilityHidden(true) }
            .padding(.bottom, 6)

            Picker("Modo", selection: mode) {
                Text("Sistema").tag(AppearanceMode.system)
                Text("Claro").tag(AppearanceMode.light)
                Text("Oscuro").tag(AppearanceMode.dark)
            }
            .pickerStyle(.segmented).fixedSize()
            .disabled(choice.themeSkin.forcedDark(era: choice.era) != nil)
            if let forced = choice.themeSkin.forcedDark(era: choice.era) {
                Text(forced ? "\(choice.themeSkin.name) siempre es oscuro; tu modo vuelve al elegir otro skin."
                            : "\(choice.themeSkin.name) siempre es claro; tu modo vuelve al elegir otro skin.")
                    .font(.caption).foregroundStyle(palette.muted)
            }

            VStack(alignment: .leading, spacing: 8) {
                Text("Color").font(.headline)
                Text("Coordina fondo, superficies, controles y barra de título. El ícono de la barra de menús no cambia: rojo al grabar, naranja con problemas.")
                    .font(.caption).foregroundStyle(palette.muted).fixedSize(horizontal: false, vertical: true)
                HStack(spacing: 8) {
                    ForEach(DevyatTheme.presets) { preset in
                        let selected = choice.base.hex == preset.hex
                        Button { choose(base: preset.hex) } label: {
                            HStack(spacing: 6) {
                                RoundedRectangle(cornerRadius: 3).fill(DevyatPalette.color(preset.color)).frame(width: 16, height: 16)
                                    .overlay(RoundedRectangle(cornerRadius: 3).stroke(palette.line, lineWidth: 1))
                                Text(verbatim: DevyatTheme.name(preset))
                            }
                            .padding(.horizontal, 8).padding(.vertical, 4)
                            .background(selected ? palette.accentSoft : .clear, in: palette.control)
                            .contentShape(palette.control)
                        }
                        .buttonStyle(.plain)
                        .help(Text(verbatim: "\(DevyatTheme.label(preset)) · \(preset.hex)"))
                        .accessibilityLabel(Text(verbatim: DevyatTheme.label(preset)))
                        .accessibilityAddTraits(selected ? .isSelected : [])
                    }
                    ColorPicker("Otro", selection: Binding(
                        get: { DevyatPalette.color(choice.base) },
                        set: { color in
                            if let rgb = NSColor(color).usingColorSpace(.sRGB) {
                                choose(base: ThemeColor(Double(rgb.redComponent), Double(rgb.greenComponent), Double(rgb.blueComponent)).hex)
                            }
                        }), supportsOpacity: false)
                    .fixedSize()
                }
            }

            VStack(alignment: .leading, spacing: 8) {
                Text("Skin").font(.headline)
                Text("Cristal es el de todos los días. Los demás cambian la ventana completa: barra, controles y letra de títulos. Terminal es el de estilo Matrix.")
                    .font(.caption).foregroundStyle(palette.muted).fixedSize(horizontal: false, vertical: true)
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 140), spacing: 10)], alignment: .leading, spacing: 10) {
                    ForEach(ThemeSkin.allCases) { option in
                        let selected = option == choice.themeSkin
                        let preview = { var record = choice; record.skin = option.rawValue; return record }()
                        let look = DevyatPalette(preview, systemDark: palette.dark)
                        SkinCard(LocalizedStringKey(option.name), skin: option, roles: look.roles, selected: selected,
                                 summary: LocalizedStringKey(option.summary), titleFont: look.display(15)) {
                            choose(skin: option)
                        }
                    }
                }
            }

            if choice.themeSkin.hasEra {
                Picker("Época", selection: era) {
                    Text("Original").tag(ThemeEra.original)
                    Text("Con tu color").tag(ThemeEra.tinted)
                }
                .pickerStyle(.segmented).fixedSize()
            }

            SoundSettingsSection()

            VStack(alignment: .leading, spacing: 8) {
                Text("Ícono").font(.headline)
                Picker("Ícono", selection: icon) {
                    ForEach(AppIconStyle.allCases, id: \.id) { style in Text(verbatim: style.title).tag(style) }
                }
                .pickerStyle(.segmented).fixedSize().labelsHidden()
                Text("Bender es ScreenBender, el de la suite; Original es «devyat». Cambia el de Acerca de y el de las ventanas mientras devyat corre; con la app cerrada, Finder muestra el Bender. La barra de menús sigue igual.")
                    .font(.caption).foregroundStyle(palette.muted).fixedSize(horizontal: false, vertical: true)
            }
            .onChange(of: choice.icon) { _, value in DevyatIcon.apply(value) }

            Button("Restaurar «\(DevyatTheme.identityName)»") {
                stored = choice.reset(to: DevyatAppearanceRecord.defaults).data
            }
            .disabled(choice == choice.reset(to: DevyatAppearanceRecord.defaults))
        }
    }
}

/// The constructivist diagonal: one ornament, on brand surfaces only (§7).
struct Diagonal: Shape {
    func path(in rect: CGRect) -> Path {
        var path = Path()
        path.move(to: CGPoint(x: rect.minX + rect.height * 2, y: rect.minY))
        path.addLine(to: CGPoint(x: rect.maxX, y: rect.minY))
        path.addLine(to: CGPoint(x: rect.maxX - rect.height * 2, y: rect.maxY))
        path.addLine(to: CGPoint(x: rect.minX, y: rect.maxY))
        path.closeSubpath()
        return path
    }
}

/// nu9ve-icon-v1 §6: the original icon is `AppIconOriginal.icns` in the bundle's resources (build-app.sh);
/// the bundle's own icon is the Bender.
@MainActor
enum DevyatIcon {
    static func apply(_ style: AppIconStyle) {
        AppIconSwitcher.apply(style, original: NSImage(named: "AppIconOriginal"))
    }

    /// The Bender's menu bar template (`MenuBarTemplate.png` and `@2x`), monochrome; nil outside the bundle.
    static let menuBar: NSImage? = {
        guard let image = NSImage(named: "MenuBarTemplate") else { return nil }
        image.size = NSSize(width: 18, height: 18)
        image.isTemplate = true
        return image
    }()
}
