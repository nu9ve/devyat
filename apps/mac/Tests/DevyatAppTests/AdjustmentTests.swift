import AppKit
import AVFoundation
@testable import DevyatCore
import Foundation
import Nu9veControls
import Nu9veFormat
import Nu9vePeriod
import Nu9veScene
import Nu9veSound
import Nu9veSoundUI
import Nu9veTheme
import SwiftUI
import Testing
@testable import Devyat

/// Settings' numbers on the suite's controls (nu9ve-controls-v1 §3): what they allow, when they save and what they
/// leave of the keyboard. Off screen, without recording and without the person's files.
@MainActor @Suite(.serialized) struct AdjustmentTests {
    // MARK: What each one allows

    @Test func theLimitsStepsAndStartsAreDevyats() {
        let gain = Adjustment.voiceGain
        #expect(gain.min == VoiceProcessing.gainRange.lowerBound && gain.max == VoiceProcessing.gainRange.upperBound)
        #expect(gain.step == 0.5 && gain.defaultValue == 0 && gain.origin == 0)
        #expect(gain.text(-12) == "−12,0\u{A0}dB" && gain.stepped(3) == 3.5 && gain.snapped(3.3) == 3.5)

        let shares = [(Adjustment.pipSize, 12.0, 50.0, 25.0), (Adjustment.pipCorners, 2, 50, 8),
                      (Adjustment.pipFeather, 0, 25, 0), (Adjustment.pipShadow, 0, 100, 0)]
        for (spec, low, high, usual) in shares {
            #expect(abs(spec.min - low) < 1e-9 && abs(spec.max - high) < 1e-9 && abs(spec.defaultValue - usual) < 1e-9, "\(spec.id)")
            #expect(spec.step == 0.5, "\(spec.id)")
        }
        for spec in shares.map(\.0) + [gain] { #expect(spec.isValid, "\(spec.id)") }
    }

    /// What the ends write is valid for the preset and for the scene, and a value between steps stays as it was.
    @Test func theEndsAreValidWhereTheyAreSaved() throws {
        for value in [Adjustment.voiceGain.min, Adjustment.voiceGain.max] {
            try VoiceProcessing(level: .manual, gainDB: value).validate()
        }
        for low in [true, false] {
            var document = SceneStore.defaults
            func end(_ spec: ParamSpec) -> Double { (low ? spec.min : spec.max) / 100 }
            for s in document.scenes.indices {
                for l in document.scenes[s].layers.indices where document.scenes[s].layers[l].role == .pip {
                    CameraSettings.resize(&document.scenes[s].layers[l], width: end(Adjustment.pipSize), aspect: 16.0 / 9)
                    document.scenes[s].layers[l].radius = end(Adjustment.pipCorners)
                    document.scenes[s].layers[l].feather = end(Adjustment.pipFeather)
                    document.scenes[s].layers[l].shadow = end(Adjustment.pipShadow)
                }
            }
            try document.validate()
        }
        var share = 0.2571
        let shown = Adjustment.percent(Binding(get: { share }, set: { share = $0 }))
        #expect(Adjustment.pipSize.text(shown.wrappedValue) == "25,7%" && share == 0.2571)
        shown.wrappedValue = 35
        #expect(share == 0.35)
    }

    // MARK: One write

    @Test func aGestureIsWrittenOnceWhenItEnds() async throws {
        var writes = 0
        let save = SettledSave(after: .milliseconds(20)) { writes += 1 }
        save.editing(true)
        for _ in 0..<4 {
            save.changed()
            // Held still longer than the page takes to rest.
            try await Task.sleep(for: .milliseconds(60))
        }
        #expect(writes == 0 && save.isPending)
        save.editing(false)
        #expect(try await eventually { writes == 1 })
        try await Task.sleep(for: .milliseconds(80))
        save.editing(false)
        #expect(writes == 1 && !save.isPending, "nothing left to write")
        save.changed()
        #expect(try await eventually { writes == 2 }, "what is not a gesture saves as always")
    }

    @Test func quittingWritesWhatWaitsAndARecordingThatStartsForgetsIt() async throws {
        var writes = 0
        let save = SettledSave(after: .milliseconds(20)) { writes += 1 }
        save.editing(true)
        save.changed()
        save.flush()
        #expect(writes == 1)
        save.flush()
        #expect(writes == 1)
        save.editing(true)
        save.changed()
        save.cancel()
        try await Task.sleep(for: .milliseconds(60))
        #expect(writes == 1)
        save.changed()
        #expect(try await eventually { writes == 2 }, "a gesture cut short holds nothing back")
    }

    /// The PiP is seen while it moves; `scenes.json` waits for the end.
    @Test func theSceneIsLiveAndItsFileWaits() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("devyat-adjust-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let store = SceneStore(url: folder.appendingPathComponent("scenes.json"))
        let scene = SceneController(store: store)
        func shadow(_ document: SceneDocument) -> Double? { document.scenes.flatMap(\.layers).first { $0.role == .pip }?.shadow }
        scene.adjusting(true)
        scene.editLayers(where: { $0.role == .pip }) { $0.shadow = 0.2 }
        try await Task.sleep(for: .milliseconds(600))
        scene.editLayers(where: { $0.role == .pip }) { $0.shadow = 0.4 }
        #expect(shadow(scene.document) == 0.4)
        #expect(!FileManager.default.fileExists(atPath: store.url.path))
        scene.adjusting(false)
        #expect(try await eventually { shadow(store.load().document) == 0.4 })
    }

    // MARK: The keyboard

    @Observable final class Shown {
        var value = 3.0
        var enabled = true
        var present = true
        @ObservationIgnored var gestures: [Bool] = []
    }

    private struct Page: View {
        @Bindable var shown: Shown
        var body: some View {
            Form {
                if shown.present {
                    AdjustmentRow(spec: Adjustment.voiceGain, value: $shown.value, fieldWidth: 72) { shown.gestures.append($0) }
                        .disabled(!shown.enabled)
                }
            }
            .formStyle(.grouped)
        }
    }

    /// Believes it is the key window, without taking the person's.
    private final class Window: NSWindow {
        override var isKeyWindow: Bool { true }
        override var canBecomeKey: Bool { true }
    }

    private func window(_ view: some View, width: CGFloat, height: CGFloat) -> Window {
        let window = Window(contentRect: NSRect(x: -4000, y: -4000, width: width, height: height), styleMask: [.borderless],
                            backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: view.frame(width: width, height: height))
        window.orderBack(nil)
        window.contentView?.layoutSubtreeIfNeeded()
        return window
    }

    private func key(_ code: UInt16, _ characters: String, _ flags: NSEvent.ModifierFlags = [],
                     types: [NSEvent.EventType] = [.keyDown, .keyUp], in window: NSWindow) throws {
        for type in types {
            window.sendEvent(try #require(NSEvent.keyEvent(
                with: type, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, characters: characters, charactersIgnoringModifiers: characters,
                isARepeat: false, keyCode: code)))
        }
    }

    private static let up = (UInt16(126), String(UnicodeScalar(NSUpArrowFunctionKey)!))

    @Test func theFigureStepsWithTheArrowsTakesWhatIsTypedAndLetsGo() async throws {
        let shown = Shown()
        let window = window(Page(shown: shown), width: 420, height: 160)
        defer { window.close() }
        try await Task.sleep(for: .milliseconds(100))
        let field = try #require(Self.views(window.contentView!, NSTextField.self).first { $0.isEditable })
        #expect(window.makeFirstResponder(field))
        try await Task.sleep(for: .milliseconds(100))
        try key(Self.up.0, Self.up.1, [.function, .numericPad], in: window)
        #expect(try await eventually { shown.value == 3.5 && shown.gestures == [true, false] }, "\(shown.value) \(shown.gestures)")

        let editor = try #require(window.firstResponder as? NSTextView)
        editor.selectAll(nil)
        editor.insertText("-4,5", replacementRange: editor.selectedRange())
        try await Task.sleep(for: .milliseconds(50))
        try key(36, "\r", in: window)
        #expect(try await eventually { shown.value == -4.5 && shown.gestures == [true, false, true, false] }, "\(shown.value) \(shown.gestures)")

        // Esc leaves the figure, and then the window has the keyboard again.
        try key(53, "\u{1B}", in: window)
        #expect(try await eventually { !(window.firstResponder is NSTextView) })
        #expect(shown.value == -4.5)
    }

    /// ⌘ shortcuts are the menu's while a figure has the keyboard: ⌘, and ⌘W are not its own.
    @Test func theMenuKeepsItsShortcuts() async throws {
        let shown = Shown()
        let window = window(Page(shown: shown), width: 420, height: 160)
        defer { window.close() }
        try await Task.sleep(for: .milliseconds(100))
        let field = try #require(Self.views(window.contentView!, NSTextField.self).first { $0.isEditable })
        window.makeFirstResponder(field)
        for (code, letter) in [(UInt16(43), ","), (13, "w"), (28, "8")] {
            let event = try #require(NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: letter == "8" ? [.command, .shift] : .command,
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil,
                characters: letter, charactersIgnoringModifiers: letter, isARepeat: false, keyCode: code))
            #expect(!window.performKeyEquivalent(with: event), "⌘\(letter)")
        }
        #expect(shown.value == 3 && shown.gestures.isEmpty)
    }

    /// A row that goes away or is turned off with an arrow still down (a recording starts) ends its gesture.
    @Test(arguments: [true, false]) func aRowThatGoesEndsItsGesture(_ goes: Bool) async throws {
        let shown = Shown()
        let window = window(Page(shown: shown), width: 420, height: 160)
        defer { window.close() }
        try await Task.sleep(for: .milliseconds(100))
        window.makeFirstResponder(try #require(Self.views(window.contentView!, NSTextField.self).first { $0.isEditable }))
        try await Task.sleep(for: .milliseconds(100))
        try key(Self.up.0, Self.up.1, [.function, .numericPad], types: [.keyDown], in: window)
        #expect(try await eventually { shown.gestures == [true] })
        if goes { shown.present = false } else { shown.enabled = false }
        #expect(try await eventually { shown.gestures == [true, false] }, "\(shown.gestures)")
        #expect(shown.value == 3.5)
    }

    // MARK: The cut of a sample

    private func cut(_ total: Double, url: URL = URL(fileURLWithPath: "/nowhere/largo.wav")) -> SamplesModel.PendingCut {
        SamplesModel.PendingCut(url: url, probe: .init(duration: total, channels: 1, sampleRate: 8000))
    }

    @Test func theTimesOfACutReadAndAreWritten() {
        var cut = cut(3725.4)
        #expect(cut.start == 0 && cut.kept == 30)
        #expect(cut.startSpec.text(3725.1) == "1:02:05.10" && cut.durationSpec.text(5.5) == "0:05.50")
        #expect(cut.startSpec.parsed("1:05") == 65 && cut.startSpec.parsed("1:02:05") == 3725 && cut.startSpec.parsed("90") == 90)
        #expect(cut.startSpec.parsed("1:75") == nil && cut.durationSpec.parsed("45") == 30 && cut.durationSpec.parsed("0") == 0.1)
        cut.start = 62.5678
        cut.kept = 5.5432
        #expect(cut.start == 62.6 && cut.kept == 5.5, "tenths, as always")
    }

    /// Past the end, the figure is what is saved; back from it, what was asked for returns.
    @Test func aCutPastTheEndSaysWhatIsSaved() {
        var cut = cut(95.37)
        cut.start = 90
        #expect(abs(cut.kept - 5.37) < 1e-9 && cut.durationSpec.max == cut.kept && cut.durationSpec.isDefault(cut.kept))
        #expect(cut.durationSpec.parsed("30") == cut.kept)
        cut.start = 10
        #expect(cut.kept == 30)
        cut.start = 90
        cut.kept = cut.durationSpec.stepped(cut.kept, count: -1)
        #expect(abs(cut.kept - 5.3) < 1e-9)
        cut.start = 10
        #expect(abs(cut.kept - 5.3) < 1e-9, "what the person chose stays")
    }

    /// No file leaves a range empty, nor a cut the library would refuse.
    @Test func noFileLeavesARangeEmpty() {
        for total in [30.0006, 30.01, 30.1, 30.15, 30.2, 33.3, 35.7, 40.1, 95.37, 3600] + (0..<200).map({ 30.1 + Double($0) / 10 }) {
            var cut = cut(total)
            #expect(cut.startSpec.isValid && cut.durationSpec.isValid, "\(total)")
            cut.start = .greatestFiniteMagnitude / 100
            #expect(cut.start == cut.startSpec.max && total - cut.start <= 0.21, "\(total)")
            #expect(cut.durationSpec.isValid && cut.kept >= SampleLibrary.minDuration && cut.start + cut.kept <= total + 1e-9, "\(total)")
            #expect(cut.durationSpec.position(of: cut.kept).isFinite, "\(total)")
        }
    }

    /// The library takes the shortest and latest cut of a real file.
    @Test func theLatestCutIsSaved() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("devyat-cut-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let url = folder.appendingPathComponent("largo.wav")
        do {
            let format = try #require(AVAudioFormat(standardFormatWithSampleRate: 8000, channels: 1))
            let buffer = try #require(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 8000 * 33 + 2400))
            buffer.frameLength = buffer.frameCapacity
            try AVAudioFile(forWriting: url, settings: format.settings).write(from: buffer)
        }
        let samples = SamplesModel(libraryPath: { folder.path })
        samples.add([url])
        #expect(samples.pendingCut != nil)
        samples.pendingCut?.start = 1000
        let kept = try #require(samples.pendingCut?.kept)
        samples.confirmCut()
        #expect(try await eventually { samples.samples.count == 1 }, "\(samples.problem ?? "")")
        #expect(abs((samples.samples.first?.duration ?? 0) - kept) < 0.001)
    }

    @Test func returnAndEscAreTheFiguresWhileWriting() async throws {
        let samples = SamplesModel(libraryPath: { "/nowhere" })
        samples.pendingCut = cut(95.37)
        let window = window(CutSheet(samples: samples), width: 420, height: 260)
        defer { window.close() }
        try await Task.sleep(for: .milliseconds(200))
        #expect(!(window.firstResponder is NSTextView), "it opens with Return on Guardar corte")
        let fields = Self.views(window.contentView!, NSTextField.self).filter(\.isEditable)
        #expect(fields.count == 2)
        let from = try #require(fields.first { $0.stringValue == "0:00.00" })

        func write(_ text: String) async throws {
            window.makeFirstResponder(from)
            try await Task.sleep(for: .milliseconds(100))
            let editor = try #require(window.firstResponder as? NSTextView)
            editor.selectAll(nil)
            editor.insertText(text, replacementRange: editor.selectedRange())
            try await Task.sleep(for: .milliseconds(50))
        }
        try await write("1:05")
        try press(36, "\r", in: window)
        #expect(try await eventually { samples.pendingCut?.start == 65 && !(window.firstResponder is NSTextView) })
        try await Task.sleep(for: .milliseconds(100))
        #expect(samples.pendingCut != nil, "the cut is not saved")

        try await write("0:20")
        try press(53, "\u{1B}", in: window)
        #expect(try await eventually { !(window.firstResponder is NSTextView) })
        try await Task.sleep(for: .milliseconds(100))
        #expect(samples.pendingCut?.start == 65, "dropped, and the sheet stays")

        // Out of the figure, both keys are the sheet's again.
        try press(53, "\u{1B}", in: window)
        #expect(try await eventually { samples.pendingCut == nil })
        samples.pendingCut = cut(95.37)
        try await Task.sleep(for: .milliseconds(200))
        try press(36, "\r", in: window)
        #expect(try await eventually { samples.pendingCut == nil && samples.problem != nil }, "it tried to save")
    }

    /// As the application gives a key to its window: first as a shortcut, then to who has the keyboard.
    private func press(_ code: UInt16, _ characters: String, in window: NSWindow) throws {
        let down = try #require(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, characters: characters, charactersIgnoringModifiers: characters,
            isARepeat: false, keyCode: code))
        if window.performKeyEquivalent(with: down) { return }
        try key(code, characters, in: window)
    }

    // MARK: How they look

    private struct Worn<Content: View>: View {
        let palette: DevyatPalette
        let content: Content
        var body: some View {
            content
                .foregroundStyle(palette.ink)
                .fontDesign(palette.skin == .terminal ? .monospaced : nil)
                .background(palette.canvas)
                .environment(\.devyatPalette, palette)
                .environment(\.skinControls, SkinControlColors(skin: palette.skin, roles: palette.roles))
        }
    }

    private func palette(_ skin: ThemeSkin, dark: Bool) -> DevyatPalette {
        var record = DevyatAppearanceRecord.defaults
        record.skin = skin.rawValue
        return DevyatPalette(record, systemDark: dark)
    }

    /// The figures a page shows, whole: inside the page and with room for the longest they may hold.
    private func whole(_ view: some View, width: CGFloat, height: CGFloat, count: Int, longest: String, _ name: String) async throws {
        let window = window(view, width: width, height: height)
        defer { window.close() }
        try await Task.sleep(for: .milliseconds(80))
        let content = try #require(window.contentView)
        let fields = Self.views(content, NSTextField.self).filter(\.isEditable)
        #expect(fields.count == count, "\(name)")
        for field in fields {
            let frame = field.convert(field.bounds, to: content)
            #expect(content.bounds.contains(frame), "\(name): \(frame)")
            let font = try #require(field.font)
            let text = (longest as NSString).size(withAttributes: [.font: font]).width
            #expect(text <= field.bounds.width + 0.5, "\(name): \(text) in \(field.bounds.width)")
        }
        let tops = fields.map { $0.convert($0.bounds, to: content).midY }.sorted()
        for (one, next) in zip(tops, tops.dropFirst()) { #expect(next - one >= 18, "\(name): rows apart") }
        #expect(content.fittingSize.width <= width + 0.5, "\(name)")
    }

    /// Configuración › Apariencia at its narrowest: the general volume and the two of devyat's channels.
    @Test(arguments: ThemeSkin.allCases, [false, true]) func theVolumesAreWholeInEverySkin(_ skin: ThemeSkin, dark: Bool) async throws {
        final class Store { var record = DevyatAppearanceRecord.defaults }
        let store = Store()
        store.record.skin = skin.rawValue
        let sounds = AppSounds(source: .appearance(load: { store.record }, save: { store.record = $0 }, followsDefaults: false),
                               defaults: MemoryDefaults(), playback: .init())
        try await whole(Worn(palette: palette(skin, dark: dark), content: SoundSettingsSection(sounds: sounds)),
                        width: 520, height: 320, count: 3, longest: "100%", "\(skin) \(dark)")
    }

    /// The narrow column of Cámara and the page of Audio.
    @Test(arguments: ThemeSkin.allCases) func theRowsAreWholeInEverySkin(_ skin: ThemeSkin) async throws {
        let palette = palette(skin, dark: true)
        let pip = Form {
            ForEach([Adjustment.pipSize, Adjustment.pipCorners, Adjustment.pipFeather, Adjustment.pipShadow], id: \.id) { spec in
                AdjustmentRow(spec: spec, value: .constant(spec.max)) { _ in }
            }
        }.formStyle(.grouped)
        try await whole(Worn(palette: palette, content: pip), width: 300, height: 260, count: 4, longest: "100,0%", "\(skin) PiP")
        let gain = Form { AdjustmentRow(spec: Adjustment.voiceGain, value: .constant(-12), fieldWidth: 72) { _ in } }.formStyle(.grouped)
        try await whole(Worn(palette: palette, content: gain), width: 284, height: 120, count: 1, longest: "−12,0\u{A0}dB", "\(skin) voz")
    }

    @Observable final class Look {
        var palette: DevyatPalette
        init(_ palette: DevyatPalette) { self.palette = palette }
    }

    @Test(arguments: ThemeSkin.allCases) func theCutIsWholeInEverySkin(_ skin: ThemeSkin) async throws {
        let samples = SamplesModel(libraryPath: { "/nowhere" })
        samples.pendingCut = cut(36_005.5)
        samples.pendingCut?.start = 36_000
        try await whole(Worn(palette: palette(skin, dark: false), content: CutSheet(samples: samples)),
                        width: 420, height: 260, count: 2, longest: "1:02:05.50", "\(skin) corte")
    }

    /// Another color of the theme reaches a slider that is already on screen.
    @Test func theSlidersFollowTheThemeAtOnce() async throws {
        struct Themed: View {
            let look: Look
            var body: some View {
                Worn(palette: look.palette, content: AdjustmentRow(spec: Adjustment.pipShadow, value: .constant(100)) { _ in }.padding(20))
            }
        }
        func painted(_ base: String) -> DevyatPalette {
            var record = DevyatAppearanceRecord.defaults
            record.skin = ThemeSkin.win9x.rawValue
            record.base = ThemeColor(hex: base)!
            return DevyatPalette(record, systemDark: false)
        }
        let look = Look(painted("#C02040"))
        let window = window(Themed(look: look), width: 300, height: 70)
        defer { window.close() }
        let content = try #require(window.contentView)
        /// Pixels of the filled track, by which of the two colors they lean to: the screen's profile moves the exact ones.
        func leaning() throws -> (red: Int, blue: Int) {
            let image = try #require(content.bitmapImageRepForCachingDisplay(in: content.bounds))
            content.cacheDisplay(in: content.bounds, to: image)
            var red = 0, blue = 0
            for y in stride(from: 0, to: image.pixelsHigh, by: 2) {
                for x in stride(from: 0, to: image.pixelsWide, by: 2) {
                    guard let c = image.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                    if c.redComponent - c.blueComponent > 0.3 { red += 1 }
                    if c.blueComponent - c.redComponent > 0.3 { blue += 1 }
                }
            }
            return (red, blue)
        }
        try await Task.sleep(for: .milliseconds(200))
        let before = try leaning()
        #expect(before.red > 50 && before.blue == 0, "\(before) \(look.palette.roles.accent)")
        look.palette = painted("#2050C0")
        try await Task.sleep(for: .milliseconds(200))
        let after = try leaning()
        #expect(after.blue > 50 && after.red == 0, "\(after) \(look.palette.roles.accent)")
    }

    // MARK: -

    private static func views<View: NSView>(_ view: NSView, _ type: View.Type) -> [View] {
        ((view as? View).map { [$0] } ?? []) + view.subviews.flatMap { views($0, type) }
    }

    private func eventually(_ condition: () -> Bool) async throws -> Bool {
        for _ in 0..<200 {
            if condition() { return true }
            try await Task.sleep(for: .milliseconds(10))
        }
        return condition()
    }
}
