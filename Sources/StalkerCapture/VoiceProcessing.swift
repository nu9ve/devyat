import Accelerate
import AVFoundation
import StalkerCore

/// Channel pick + gain + peak limiter for the voice. Used identically by mic.wav
/// rendering, the Settings preview and the live meters, so what you see and hear
/// is what is saved. Stateful (limiter envelope): one instance per stream.
public final class VoiceProcessor {
    public let settings: VoiceProcessing
    private let gain: Float
    private let ceiling: Float
    private let release: Float
    private var reduction: Float = 1
    public private(set) var limitedSamples = 0

    /// - Parameter gainDB: overrides the manual gain (auto mode passes the computed gain).
    public init(settings: VoiceProcessing, sampleRate: Double, gainDB: Double? = nil) {
        self.settings = settings
        let applied = gainDB ?? (settings.level == .manual ? settings.gainDB : 0)
        gain = Float(pow(10, applied / 20))
        ceiling = settings.limiter ? Float(pow(10, VoiceProcessing.ceilingDB / 20)) : .greatestFiniteMagnitude
        // ~80 ms release: fast enough to recover between syllables, slow enough not to pump.
        release = Float(1 - exp(-1 / (0.08 * max(sampleRate, 1))))
    }

    /// Mono signal of the configured input: the channel itself (clamped to what the
    /// buffer has) or the average of every channel.
    public static func mono(_ buffer: AVAudioPCMBuffer, channel: Int?) -> [Float] {
        let frames = Int(buffer.frameLength)
        let channels = Int(buffer.format.channelCount)
        guard frames > 0, channels > 0, let data = buffer.floatChannelData else { return [] }
        let stride = buffer.format.isInterleaved ? channels : 1
        func read(_ index: Int) -> [Float] {
            let base = buffer.format.isInterleaved ? data[0] + index : data[index]
            var out = [Float](repeating: 0, count: frames)
            stridedCopy(base, stride: stride, count: frames, into: &out)
            return out
        }
        if let channel { return read(min(channel, channels - 1)) }
        var sum = read(0)
        for index in 1..<channels { vDSP_vadd(sum, 1, read(index), 1, &sum, 1, vDSP_Length(frames)) }
        if channels > 1 { var scale = 1 / Float(channels); vDSP_vsmul(sum, 1, &scale, &sum, 1, vDSP_Length(frames)) }
        return sum
    }

    /// Same as `mono(_:channel:)` for an interleaved Float32 array.
    public static func mono(interleaved samples: [Float], channels: Int, channel: Int?) -> [Float] {
        guard channels > 1 else { return samples }
        let frames = samples.count / channels
        var out = [Float](repeating: 0, count: frames)
        if let channel {
            samples.withUnsafeBufferPointer { stridedCopy($0.baseAddress! + min(channel, channels - 1), stride: channels, count: frames, into: &out) }
            return out
        }
        var lane = [Float](repeating: 0, count: frames)
        for index in 0..<channels {
            samples.withUnsafeBufferPointer { stridedCopy($0.baseAddress! + index, stride: channels, count: frames, into: &lane) }
            vDSP_vadd(out, 1, lane, 1, &out, 1, vDSP_Length(frames))
        }
        var scale = 1 / Float(channels)
        vDSP_vsmul(out, 1, &scale, &out, 1, vDSP_Length(frames))
        return out
    }

    /// Gain, then an instant-attack limiter: |output| never exceeds the ceiling.
    public func process(_ samples: inout [Float]) {
        var g = gain
        vDSP_vsmul(samples, 1, &g, &samples, 1, vDSP_Length(samples.count))
        guard settings.limiter else { return }
        for index in samples.indices {
            let magnitude = abs(samples[index])
            let target: Float = magnitude > ceiling ? ceiling / magnitude : 1
            if target < reduction { reduction = target } else { reduction += (target - reduction) * release }
            samples[index] *= reduction
            if magnitude * reduction > ceiling { samples[index] = samples[index] > 0 ? ceiling : -ceiling }
            if target < 1 { limitedSamples += 1 }
        }
    }

    /// Cheap meter value for a peak of the selected input, without limiter state.
    public static func meteredPeak(_ peak: Float, settings: VoiceProcessing) -> Float {
        let gain = settings.level == .manual ? Float(pow(10, settings.gainDB / 20)) : 1
        let value = peak * gain
        return settings.limiter ? min(value, Float(pow(10, VoiceProcessing.ceilingDB / 20))) : value
    }
}

/// Speech level estimate: 90th percentile of 50 ms window peaks above -45 dBFS.
/// Robust to silence between phrases and to a few loud plosives.
public struct VoiceLevelAnalyzer {
    private let window: Int
    private var position = 0
    private var currentPeak: Float = 0
    private var peaks: [Float] = []
    private static let floor = Float(pow(10, -45.0 / 20))

    public init(sampleRate: Double) { window = max(1, Int(sampleRate * 0.05)) }

    public mutating func add(_ samples: [Float]) {
        for value in samples {
            currentPeak = max(currentPeak, abs(value))
            position += 1
            if position == window {
                if currentPeak > Self.floor { peaks.append(currentPeak) }
                position = 0; currentPeak = 0
            }
        }
    }

    /// nil when there is less than one second of speech.
    public var speechLevelDB: Double? {
        guard peaks.count >= 20 else { return nil }
        let sorted = peaks.sorted()
        let value = sorted[min(sorted.count - 1, Int(Double(sorted.count) * 0.9))]
        return 20 * log10(Double(value))
    }

    /// Gain that brings the speech level to the target, bounded to a sane range.
    public static func gain(speechDB: Double?, targetDB: Double) -> Double {
        guard let speechDB else { return 0 }
        return min(VoiceProcessing.gainRange.upperBound, max(VoiceProcessing.gainRange.lowerBound, targetDB - speechDB))
    }
}

/// Strided gather (x[i * stride] → y[i]) as a vDSP add of zero.
private func stridedCopy(_ source: UnsafePointer<Float>, stride: Int, count: Int, into destination: inout [Float]) {
    var zero: Float = 0
    vDSP_vsadd(source, stride, &zero, &destination, 1, vDSP_Length(count))
}
