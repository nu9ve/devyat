import DevyatCore
import SwiftUI

/// A made-up desk for the captures: a course slide in a window under a menu bar, and devyat's real views over it.
/// Everything on it is drawn here; nothing comes from this Mac's screen.
struct ScreenStage<Content: View>: View {
    let recording: String?
    let place: Alignment
    /// The bubble of a note blurs the screen behind it.
    var blurred = false
    let content: () -> Content

    var body: some View {
        VStack(spacing: 0) {
            menuBar
            ZStack(alignment: place) {
                LinearGradient(colors: [Color(red: 0.20, green: 0.36, blue: 0.42), Color(red: 0.86, green: 0.62, blue: 0.44)],
                               startPoint: .topLeading, endPoint: .bottomTrailing)
                slide.padding(.leading, 24).padding(.trailing, 70).padding(.vertical, 26).blur(radius: blurred ? 7 : 0)
                if blurred { Color.black.opacity(0.2) }
                content().padding(.top, 8).padding(.trailing, 14).padding(.bottom, 14)
            }
        }
        .frame(width: ScreenStage<EmptyView>.width, height: ScreenStage<EmptyView>.height)
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
    }

    private var menuBar: some View {
        HStack(spacing: 14) {
            Text("Presentación").fontWeight(.bold)
            Text("Archivo"); Text("Edición")
            Spacer()
            HStack(spacing: 5) {
                if recording == nil, let icon = DevyatIcon.menuBar { Image(nsImage: icon) }
                else { Image(systemName: recording == nil ? "record.circle" : "stop.circle.fill").foregroundStyle(recording == nil ? Color.white : .red) }
                if let recording { Text(recording).monospacedDigit() }
            }
            Text("10:24")
        }
        .font(.system(size: 13)).foregroundStyle(.white)
        .padding(.horizontal, 16).frame(height: 28)
        .background(Color(red: 0.11, green: 0.20, blue: 0.24))
    }

    private var slide: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 7) {
                ForEach([Color.red, .yellow, .green].indices, id: \.self) { [Color.red, .yellow, .green][$0].frame(width: 11, height: 11).clipShape(Circle()) }
                Text(ScreenStage<EmptyView>.document).font(.system(size: 12, weight: .semibold)).foregroundStyle(.black.opacity(0.6)).padding(.leading, 6)
            }
            .padding(12)
            VStack(alignment: .leading, spacing: 26) {
                Text("Centrar\nel barro").font(.system(size: 40, weight: .heavy, design: .serif))
                Pot().fill(LinearGradient(colors: [Color(red: 0.80, green: 0.45, blue: 0.30), Color(red: 0.52, green: 0.25, blue: 0.17)],
                                          startPoint: .leading, endPoint: .trailing)).frame(width: 140, height: 168)
            }
            .foregroundStyle(Color(red: 0.24, green: 0.16, blue: 0.12))
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading).padding(.horizontal, 26)
        }
        .background(Color(red: 0.98, green: 0.95, blue: 0.90))
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .shadow(color: .black.opacity(0.3), radius: 14, y: 6)
    }
}

extension ScreenStage where Content == EmptyView {
    static var width: CGFloat { 640 }
    static var height: CGFloat { 480 }
    static var document: String { "Lección 3 · El torno" }

    /// The bubble of a note being dictated.
    struct Note: View {
        @StateObject private var state: NoteBubbleState = {
            let state = NoteBubbleState()
            state.theme = .current()
            state.title = "Nota en la grabación"
            state.live = "Repetir esta parte con más luz y acercar la cámara a las manos"
            state.input = "Micrófono USB"
            state.hint = "⌘⇧8 o un clic para terminar · la grabación sigue"
            state.arrived = true
            for step in 0..<36 { state.take(ScreenStage<EmptyView>.level(step), elapsed: 6) }
            return state
        }()
        var body: some View { NoteBubbleView(state: state).frame(width: 500, height: 290) }
    }

    /// Where the camera will go, with the clock.
    struct Guide: View {
        @StateObject private var state: RecordingClockState = {
            let state = RecordingClockState()
            state.theme = .current()
            state.phase = .recording
            state.guide.corner = .bottomRight
            state.started = Date().addingTimeInterval(-252)
            for step in 0..<14 { state.voice.take(ScreenStage<EmptyView>.level(step) - 14) }
            return state
        }()
        var body: some View { CameraGuideView(state: state).frame(width: 210, height: 280).padding(.trailing, 6).padding(.bottom, 6) }
    }

    /// A voice that comes and goes, in dBFS.
    static func level(_ step: Int) -> Float { -34 + 20 * abs(sin(Float(step) * 0.9)) * (0.55 + 0.45 * cos(Float(step) * 0.31)) }
}

/// The silhouette of a clay pot.
private struct Pot: Shape {
    func path(in r: CGRect) -> Path {
        func p(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: r.minX + x * r.width, y: r.minY + y * r.height) }
        var path = Path()
        path.move(to: p(0.30, 0))
        path.addLine(to: p(0.70, 0))
        path.addCurve(to: p(0.95, 0.55), control1: p(0.58, 0.18), control2: p(0.95, 0.28))
        path.addCurve(to: p(0.70, 1), control1: p(0.95, 0.80), control2: p(0.80, 0.94))
        path.addLine(to: p(0.30, 1))
        path.addCurve(to: p(0.05, 0.55), control1: p(0.20, 0.94), control2: p(0.05, 0.80))
        path.addCurve(to: p(0.30, 0), control1: p(0.05, 0.28), control2: p(0.42, 0.18))
        return path
    }
}
