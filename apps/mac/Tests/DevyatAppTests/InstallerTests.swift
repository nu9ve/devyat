import AppKit
import AVFoundation
import DevyatCore
import Nu9veStage
import Nu9veTheme
import SwiftUI
import Testing
@testable import Devyat

/// The self-installer (Installer/DevyatInstaller.swift) with the art of the Windows Setup. The copy itself is proven in the core.
@MainActor
struct InstallerTests {
    static let repo = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    static let art = repo.appendingPathComponent("apps/windows/Devyat.Setup/Assets")
    private let demo = SelfInstall(app: "devyat", source: URL(fileURLWithPath: "/nowhere/devyat.app"), folder: URL(fileURLWithPath: "/Applications"), demo: true)

    @Test func bothStylesHaveTheirArtAndMusic() throws {
        let spec = DevyatInstaller.spec(Self.art)
        #expect(spec.styles.map(\.id) == [DevyatInstaller.modern, DevyatInstaller.poster])
        for style in spec.styles {
            #expect(style.scene() != nil, "\(style.id)")
            let track = try #require(style.track)
            for file in [track.calm, track.full, track.effects] {
                let audio = try AVAudioFile(forReading: file)
                #expect(audio.processingFormat.sampleRate == 44_100)
                let least = file == track.effects ? track.slot * Double(track.names.count - 1) : track.intro + track.loop + 0.3
                #expect(Double(audio.length) / 44_100 >= least, "\(file.lastPathComponent) of \(style.id)")
            }
        }
    }

    /// It opens with the look the person already has.
    @Test func itStartsWithTheIconThatIsChosen() {
        #expect(DevyatInstaller.spec(Self.art, first: .original).first == DevyatInstaller.poster)
        #expect(DevyatInstaller.spec(Self.art).first == DevyatInstaller.modern)
        for style in [DevyatInstaller.modern, DevyatInstaller.poster] {
            #expect(DevyatInstaller.spec(Self.art, first: DevyatInstaller.icon(style)).first == style)
        }
    }

    /// An installer in English promises an app in English: it follows what the app declares.
    @Test func itSpeaksWhatTheAppDeclares() {
        for language in StageLanguage.allCases { #expect(DevyatInstaller.spec(Self.art, language: language).language == language) }
        let signal = [RecordingSignal.Session(app: "devyat", sessionID: "x", state: .recording, captures: ["screen"], epoch: nil)]
        #expect(DevyatInstaller.wait(for: signal, .en)?.title == "devyat is recording")
    }

    @Test func onlyTheDemoOffersBothLanguages() throws {
        #expect(DevyatInstaller.spec(Self.art).languagePicker == nil)
        let es = DevyatInstaller.spec(Self.art, demo: true, first: .original, language: .es)
        let en = try #require(es.languagePicker).translate(.en)
        #expect(en.language == .en && en.first == es.first)
        #expect(en.styles.map(\.id) == es.styles.map(\.id))
        #expect(en.styles.last?.open == "Open devyat" && en.departure != nil)
    }

    /// Run the actual departure with the whole page, including the language switch and the Open button.
    @Test func openingRevealsTheAppOnBothTakes() throws {
        let folder = ProcessInfo.processInfo.environment["DEVYAT_INSTALLER_PICTURES"].map { URL(fileURLWithPath: $0, isDirectory: true) }
        for (icon, duration) in [(AppIconStyle.bender, 2.979), (.original, 2.973)] {
            let spec = DevyatInstaller.spec(Self.art, demo: true, first: icon, language: .es)
            let style = try #require(spec.styles.first { $0.id == spec.first })
            let departure = try #require(spec.departure)
            let page = try #require(StageInstaller.picture(demo, spec, .done))
            let scene = AnyView(Image(decorative: page, scale: 2))
            let times = folder == nil ? [0, 0.81, 1.81, 2.4, duration] : [0, 0.81, 0.88, 1.15, 1.5, 1.81, 2.05, 2.4, 2.7, duration]
            for (i, time) in times.enumerated() {
                let renderer = ImageRenderer(content: departure(scene, style, time, duration))
                let image = NSBitmapImageRep(cgImage: try #require(renderer.cgImage))
                #expect(image.pixelsWide == 760 && image.pixelsHigh == 770)
                let center = try #require(image.colorAt(x: 381, y: 506)).alphaComponent
                let corner = try #require(image.colorAt(x: 610, y: 261)).alphaComponent
                if time <= 0.81 { #expect(center > 0.99 && corner > 0.99) }
                if time == 1.81 { #expect(center == 0 && corner > 0.99) }
                let handle = try #require(image.colorAt(x: 380, y: 25)).alphaComponent
                if time == 2.4 && icon == .bender { #expect(center == 0 && handle > 0) }
                if time == duration { #expect(center == 0 && corner == 0 && handle == 0) }
                guard let folder else { continue }
                let url = folder.appendingPathComponent("\(style.id)-exit-\(i).png")
                try #require(image.representation(using: .png, properties: [:])).write(to: url)
            }
        }
    }

    @Test func itWaitsOnlyForADevyatThatRecords() {
        func signal(_ app: String, _ state: RecordingSignal.State) -> [RecordingSignal.Session] {
            [RecordingSignal.Session(app: app, sessionID: UUID().uuidString, state: state, captures: ["screen"], epoch: nil)]
        }
        #expect(DevyatInstaller.wait(for: []) == nil)
        for state in [RecordingSignal.State.preparing, .recording, .finalizing] { #expect(DevyatInstaller.wait(for: signal("devyat", state)) != nil) }
        #expect(DevyatInstaller.wait(for: signal("stalker", .recording)) != nil)
        #expect(DevyatInstaller.wait(for: signal("otra", .recording)) == nil)
    }

    /// `DEVYAT_INSTALLER_PICTURES=<folder>` leaves every page there, to look at them.
    @Test func everyPageIsDrawn() throws {
        let to = ProcessInfo.processInfo.environment["DEVYAT_INSTALLER_PICTURES"].map { URL(fileURLWithPath: $0, isDirectory: true) }
        for (look, icon, language) in [("moderno", AppIconStyle.bender, StageLanguage.es), ("cartel", .original, .es), ("moderno-en", .bender, .en), ("cartel-en", .original, .en)] {
            for (name, still) in [("inicio", StageInstaller.Still.welcome), ("arrastrar", .drag), ("instalando", .installing(0.6)), ("listo", .done), ("error", .failed(language("No hay espacio suficiente en el disco.", "There is not enough space on the disk.")))] {
                let picture = try #require(StageInstaller.picture(demo, DevyatInstaller.spec(Self.art, demo: true, first: icon, language: language), still))
                #expect(picture.width == 1520 && picture.height == 1540)
                guard let to else { continue }
                try #require(NSBitmapImageRep(cgImage: picture).representation(using: .png, properties: [:])).write(to: to.appendingPathComponent("\(look)-\(name).png"))
            }
        }
    }
}

// MARK: - The window of the disk image

extension InstallerTests {
    /// `DEVYAT_WRITE_WINDOW=1` draws again what a person sees when the disk opens (apps/mac/packaging/window).
    @Test func writesTheWindowPicture() throws {
        guard ProcessInfo.processInfo.environment["DEVYAT_WRITE_WINDOW"] != nil else { return }
        let renderer = ImageRenderer(content: DiskWindow(name: try #require(StageArt.layer(Self.art.appendingPathComponent("original"), "nombre"))))
        renderer.scale = 2
        renderer.isOpaque = true
        let image = NSBitmapImageRep(cgImage: try #require(renderer.cgImage))
        try #require(image.representation(using: .png, properties: [:])).write(to: Self.repo.appendingPathComponent("apps/mac/packaging/window/window@2x.png"))
    }
}

/// Only the app, on its plate, and the light of the open case behind: a double click opens the installer.
private struct DiskWindow: View {
    let name: CGImage
    private func color(_ hex: UInt32, _ opacity: Double = 1) -> Color {
        Color(.sRGB, red: Double(hex >> 16 & 0xFF) / 255, green: Double(hex >> 8 & 0xFF) / 255, blue: Double(hex & 0xFF) / 255, opacity: opacity)
    }
    var body: some View {
        ZStack(alignment: .topLeading) {
            LinearGradient(colors: [color(0x2B2E31), color(0x17191B)], startPoint: .top, endPoint: .bottom)
            Canvas { context, size in
                let from = CGPoint(x: 360, y: 226)
                for i in 0..<24 {
                    let a = Double(i) / 24 * 2 * .pi, wide = .pi / 48.0 * 1.05
                    var ray = Path()
                    ray.addLines([from, CGPoint(x: from.x + 700 * cos(a - wide), y: from.y + 700 * sin(a - wide)), CGPoint(x: from.x + 700 * cos(a + wide), y: from.y + 700 * sin(a + wide))])
                    context.fill(ray, with: .radialGradient(Gradient(colors: [color(0xFFB45C, 0.42), color(0xFFB45C, 0.05)]), center: from, startRadius: 0, endRadius: 420))
                }
                context.fill(Path(CGRect(origin: .zero, size: size)), with: .radialGradient(Gradient(colors: [color(0xFFB45C, 0.35), .clear]), center: from, startRadius: 0, endRadius: 190))
                context.fill(Path(CGRect(x: 0, y: 320, width: size.width, height: 120)), with: .linearGradient(Gradient(colors: [.clear, color(0x141618, 0.9)]), startPoint: CGPoint(x: 0, y: 320), endPoint: CGPoint(x: 0, y: 372)))
                // The plate: a flat tone where Finder's black or white name is read (nu9ve_dmg.py --check).
                let place = CGRect(x: 248, y: 132, width: 224, height: 188), plate = Path(roundedRect: place, cornerRadius: 9)
                context.drawLayer { $0.addFilter(.blur(radius: 10)); $0.fill(plate.offsetBy(dx: 0, dy: 6), with: .color(.black.opacity(0.75))) }
                context.fill(plate, with: .color(color(0x74787B)))
                context.stroke(plate, with: .color(color(0xA9AEB2)), lineWidth: 1.5)
                for x in [place.minX + 12, place.maxX - 12] {
                    for y in [place.minY + 12, place.maxY - 12] {
                        let screw = CGRect(x: x - 4, y: y - 4, width: 8, height: 8)
                        context.fill(Path(ellipseIn: screw), with: .color(color(0x3A3E41)))
                        context.stroke(Path(ellipseIn: screw), with: .color(color(0xB9BEC2)), lineWidth: 1)
                    }
                }
            }
            Image(decorative: name, scale: 1).resizable().interpolation(.high).frame(width: 366, height: 101).shadow(color: .black.opacity(0.6), radius: 4, x: 1, y: 4).offset(x: 177, y: 22)
            // One picture for everyone, so it says it in both languages.
            VStack(spacing: 4) {
                Text("Doble clic para instalar").font(.system(size: 22, weight: .bold)).foregroundStyle(color(0xF1EFEA))
                Text("Double click to install").font(.system(size: 16, weight: .medium)).foregroundStyle(color(0xFFC27A))
            }
            .shadow(color: .black.opacity(0.7), radius: 3, y: 1).frame(width: 720).offset(y: 334)
        }
        .frame(width: 720, height: 440)
    }
}
