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
        for (look, icon) in [("moderno", AppIconStyle.bender), ("cartel", .original)] {
            for (name, still) in [("inicio", StageInstaller.Still.welcome), ("instalando", .installing(0.6)), ("listo", .done), ("error", .failed("No hay espacio suficiente en el disco."))] {
                let picture = try #require(StageInstaller.picture(demo, DevyatInstaller.spec(Self.art, first: icon), still))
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

/// The app at the left, Aplicaciones at the right, and the light of the open case behind.
private struct DiskWindow: View {
    let name: CGImage
    private func color(_ hex: UInt32, _ opacity: Double = 1) -> Color {
        Color(.sRGB, red: Double(hex >> 16 & 0xFF) / 255, green: Double(hex >> 8 & 0xFF) / 255, blue: Double(hex & 0xFF) / 255, opacity: opacity)
    }
    var body: some View {
        ZStack(alignment: .topLeading) {
            LinearGradient(colors: [color(0x2B2E31), color(0x17191B)], startPoint: .top, endPoint: .bottom)
            Canvas { context, size in
                let from = CGPoint(x: 360, y: 236)
                for i in 0..<24 {
                    let a = Double(i) / 24 * 2 * .pi, wide = .pi / 48.0 * 1.05
                    var ray = Path()
                    ray.addLines([from, CGPoint(x: from.x + 700 * cos(a - wide), y: from.y + 700 * sin(a - wide)), CGPoint(x: from.x + 700 * cos(a + wide), y: from.y + 700 * sin(a + wide))])
                    context.fill(ray, with: .radialGradient(Gradient(colors: [color(0xFFB45C, 0.42), color(0xFFB45C, 0.05)]), center: from, startRadius: 0, endRadius: 420))
                }
                context.fill(Path(CGRect(origin: .zero, size: size)), with: .radialGradient(Gradient(colors: [color(0xFFB45C, 0.35), .clear]), center: from, startRadius: 0, endRadius: 190))
                context.fill(Path(CGRect(x: 0, y: 320, width: size.width, height: 120)), with: .linearGradient(Gradient(colors: [.clear, color(0x141618, 0.9)]), startPoint: CGPoint(x: 0, y: 320), endPoint: CGPoint(x: 0, y: 372)))
                // The two plates: a flat tone where Finder's black or white names are both read (nu9ve_dmg.py --check).
                for x in [170.0, 550.0] {
                    let plate = Path(roundedRect: CGRect(x: x - 104, y: 160, width: 208, height: 172), cornerRadius: 8)
                    context.drawLayer { $0.addFilter(.blur(radius: 9)); $0.fill(plate.offsetBy(dx: 0, dy: 5), with: .color(.black.opacity(0.7))) }
                    context.fill(plate, with: .color(color(0x74787B)))
                    context.stroke(plate, with: .color(color(0xA9AEB2)), lineWidth: 1.5)
                    for corner in [(-92.0, 172.0), (92, 172), (-92, 320), (92, 320)] {
                        let screw = CGRect(x: x + corner.0 - 4, y: corner.1 - 4, width: 8, height: 8)
                        context.fill(Path(ellipseIn: screw), with: .color(color(0x3A3E41)))
                        context.stroke(Path(ellipseIn: screw), with: .color(color(0xB9BEC2)), lineWidth: 1)
                    }
                }
                for i in 0..<3 {
                    let x = 318 + Double(i) * 30
                    var arrow = Path()
                    arrow.addLines([CGPoint(x: x, y: 208), CGPoint(x: x + 26, y: 236), CGPoint(x: x, y: 264), CGPoint(x: x + 14, y: 264), CGPoint(x: x + 40, y: 236), CGPoint(x: x + 14, y: 208)])
                    arrow.closeSubpath()
                    context.fill(arrow, with: .color(color(0xE23030, 0.6 + 0.2 * Double(i))))
                }
            }
            Image(decorative: name, scale: 1).resizable().interpolation(.high).frame(width: 366, height: 101).shadow(color: .black.opacity(0.6), radius: 4, x: 1, y: 4).offset(x: 177, y: 22)
            VStack(spacing: 5) {
                Text("Abre devyat y se instala con música").font(.system(size: 17, weight: .bold)).foregroundStyle(color(0xF1EFEA))
                Text("o arrástrala a Aplicaciones, como siempre").font(.system(size: 14)).foregroundStyle(color(0xFFC9A0))
            }
            .frame(width: 720).offset(y: 346)
        }
        .frame(width: 720, height: 440)
    }
}
