import Foundation
// The signal itself (reader, producer, watcher) is the core's `Nu9veRecording`; re-exported so the
// capture engine and the app keep using `RecordingSignal` and `RecordingSignalPublisher` as before.
@_exported import Nu9veRecording

extension RecordingSignalPublisher {
    /// Stalker's: `NU9VE_RECORDING_DIR`, or the default folder under `StalkerPaths.home` (QA root in QA).
    @MainActor
    public static func forStalker(paths: StalkerPaths = .current,
                                  environment: [String: String] = ProcessInfo.processInfo.environment) -> RecordingSignalPublisher {
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
        return RecordingSignalPublisher(directory: RecordingSignal.directory(environment: environment, home: paths.home),
                                        app: "stalker", appVersion: version)
    }
}

extension RecordingPreset {
    /// What the signal says is captured: the kind of source only, never which one (§6).
    public var signalCaptures: [RecordingSignal.Capture] {
        var captures: [RecordingSignal.Capture] = [.screen]
        if systemAudioEnabled { captures.append(.systemAudio) }
        if microphoneEnabled { captures.append(.microphone) }
        return captures
    }
}
