import DevyatCore
import Nu9veControls
import Nu9veFormat
import Nu9veScene
import SwiftUI

/// The numbers Settings adjusts with the suite's controls (nu9ve-controls-v1 §3), declared once: the limits are the
/// preset's and the scene's own, and a reset goes back to what devyat starts with.
enum Adjustment {
    static let voiceGain = ParamSpec(id: "voice.gain", label: "Ganancia", min: VoiceProcessing.gainRange.lowerBound,
                                     max: VoiceProcessing.gainRange.upperBound, step: 0.5, defaultValue: VoiceProcessing().gainDB,
                                     origin: 0, unit: "dB", fractionDigits: 1)

    static let pipSize = share("pip.size", "Tamaño", 0.12...0.5, usual: pip?.rect.width)
    static let pipCorners = share("pip.corners", "Esquinas", 0.02...0.5, usual: pip?.radius)
    static let pipFeather = share("pip.feather", "Borde suave", SceneLayer.featherRange, usual: pip?.feather)
    static let pipShadow = share("pip.shadow", "Sombra", SceneLayer.shadowRange, usual: pip?.shadow)

    /// The PiP of the scenes devyat comes with.
    private static let pip = SceneStore.defaults.scenes.lazy.compactMap { $0.layers.first { $0.role == .pip } }.first

    /// A share of one, shown in percent. The scene keeps any fraction, so the step is only how far an arrow or a point
    /// of the track goes; ⌥ and the figure reach between the steps.
    private static func share(_ id: String, _ label: String, _ range: ClosedRange<Double>, usual: Double?) -> ParamSpec {
        let low = range.lowerBound * 100, high = range.upperBound * 100
        return ParamSpec(id: id, label: label, min: low, max: high, step: 0.5,
                         defaultValue: min(high, max(low, (usual ?? range.lowerBound) * 100)), unit: "%", fractionDigits: 1)
    }

    /// The same share, as its control takes it.
    static func percent(_ share: Binding<Double>) -> Binding<Double> {
        Binding(get: { share.wrappedValue * 100 }, set: { share.wrappedValue = $0 / 100 })
    }
}

/// A row of a form with its name, the slider and the figure. The value changes live; `editing` says when a gesture
/// starts and ends, and also ends it if the row goes away or is turned off halfway.
struct AdjustmentRow: View {
    let spec: ParamSpec
    @Binding var value: Double
    var fieldWidth: CGFloat = 56
    let editing: (Bool) -> Void
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        LabeledContent(spec.label) {
            Nu9veSliderRow(value: $value, spec: spec, labelWidth: nil, fieldWidth: fieldWidth, editing: editing)
        }
        .onChange(of: enabled) { _, now in if !now { editing(false) } }
        .onDisappear { editing(false) }
    }
}

/// Writes once things rest, and never in the middle of a gesture: a slider held still is not finished.
@MainActor final class SettledSave {
    private let delay: Duration
    private let write: () -> Void
    private var task: Task<Void, Never>?
    private var adjusting = false
    private(set) var isPending = false

    init(after delay: Duration, write: @escaping () -> Void) {
        self.delay = delay
        self.write = write
    }

    func changed() {
        isPending = true
        schedule()
    }

    func editing(_ now: Bool) {
        adjusting = now
        schedule()
    }

    /// Writes now what is waiting, whatever is under way.
    func flush() {
        let waiting = isPending
        cancel()
        if waiting { write() }
    }

    /// Someone else writes it.
    func cancel() {
        task?.cancel()
        adjusting = false
        isPending = false
    }

    private func schedule() {
        task?.cancel()
        guard isPending, !adjusting else { return }
        task = Task { [weak self, delay] in
            do { try await Task.sleep(for: delay) } catch { return }
            self?.flush()
        }
    }
}
