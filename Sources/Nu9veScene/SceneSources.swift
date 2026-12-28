@preconcurrency import AVFoundation
import CoreGraphics
import CoreMedia
import CoreVideo
import Foundation
@preconcurrency import ScreenCaptureKit

/// The live pictures a scene needs, and nothing else (design §5.1): a `SCStream` of its own per
/// display (apart from any recording, at 30 fps and up to 1080p) and an `AVCaptureSession` per
/// camera, all BGRA. Started only while a scene window shows them; `stop()` ends every one of them.
/// The latest frame of each source is kept; the renderer takes it when it draws.
public final class SceneSources: NSObject, @unchecked Sendable {
    public enum Problem: Error, Equatable, Sendable, CustomStringConvertible {
        case cameraDenied, cameraMissing(String?), cameraUnavailable(String, String), screenUnavailable(String)
        public var description: String {
            switch self {
            case .cameraDenied: "Sin permiso de cámara: concédelo en Ajustes › Privacidad › Cámara."
            case .cameraMissing(let id): id == nil ? "No hay cámara conectada." : "La cámara elegida no está conectada."
            case .cameraUnavailable(let name, let detail): "No se pudo abrir \(name): \(detail)"
            case .screenUnavailable(let detail): "No se pudo mostrar la pantalla: \(detail)"
            }
        }
    }

    private let lock = NSLock()
    private var frames: [SceneSourceRef: CVPixelBuffer] = [:]
    private var streams: [SceneSourceRef: SCStream] = [:]
    private var sessions: [SceneSourceRef: AVCaptureSession] = [:]
    private var outputs: [ObjectIdentifier: SceneSourceRef] = [:]
    private let sampleQueue = DispatchQueue(label: "nu9ve.scene.sources", qos: .userInteractive)
    /// Bundle id of the app that shows the scene: its own windows never enter the screen picture.
    private let excludedBundleID: String?
    private var problems: [SceneSourceRef: Problem] = [:]
    private var defaultCamera: String?

    /// The camera a layer without `uniqueID` uses; nil is the system's. A running default camera stops,
    /// so the next `run` opens the new one.
    public func setDefaultCamera(_ uniqueID: String?) {
        let changed = lock.withLock { () -> Bool in
            defer { defaultCamera = uniqueID }
            return defaultCamera != uniqueID
        }
        if changed, running.contains(.camera(uniqueID: nil)) { stop(.camera(uniqueID: nil)) }
    }

    public init(excludingBundleID: String? = Bundle.main.bundleIdentifier) {
        excludedBundleID = excludingBundleID
    }

    /// The newest picture of each running source.
    public func latest() -> [SceneSourceRef: CVPixelBuffer] {
        lock.withLock { frames }
    }

    public var running: Set<SceneSourceRef> {
        lock.withLock { Set(streams.keys).union(sessions.keys) }
    }

    public var hasCamera: Bool { running.contains { $0.isCamera } }

    /// Starts what `wanted` needs and stops the rest. Backgrounds need nothing. Returns the problems,
    /// by source; a failing source does not stop the others.
    @discardableResult
    public func run(_ wanted: Set<SceneSourceRef>) async -> [SceneSourceRef: Problem] {
        for source in running where !wanted.contains(source) { stop(source) }
        var problems: [SceneSourceRef: Problem] = [:]
        for source in wanted where !running.contains(source) {
            switch source {
            case .screen(let display):
                if let problem = await startScreen(source, display: display) { problems[source] = problem }
            case .camera(let uniqueID):
                if let problem = await startCamera(source, uniqueID: uniqueID) { problems[source] = problem }
            case .background:
                break
            }
        }
        lock.withLock { self.problems = problems }
        return problems
    }

    public func stop() { for source in running { stop(source) } }

    private func stop(_ source: SceneSourceRef) {
        let (stream, session) = lock.withLock { () -> (SCStream?, AVCaptureSession?) in
            frames.removeValue(forKey: source)
            outputs = outputs.filter { $0.value != source }
            return (streams.removeValue(forKey: source), sessions.removeValue(forKey: source))
        }
        if let stream { Task { try? await stream.stopCapture() } }
        session?.stopRunning()
    }

    // MARK: Screen

    private func startScreen(_ source: SceneSourceRef, display uuid: String?) async -> Problem? {
        do {
            let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
            let display = content.displays.first { uuid != nil && Self.uuid(of: $0.displayID) == uuid }
                ?? content.displays.first { $0.displayID == CGMainDisplayID() } ?? content.displays.first
            guard let display else { return .screenUnavailable("sin pantallas") }
            let excluded = content.applications.filter { $0.bundleIdentifier == excludedBundleID }
            let filter = SCContentFilter(display: display, excludingApplications: excluded, exceptingWindows: [])
            let configuration = SCStreamConfiguration()
            let scale = min(1, 1920 / Double(max(1, display.width)))
            configuration.width = Int(Double(display.width) * scale) & ~1
            configuration.height = Int(Double(display.height) * scale) & ~1
            configuration.minimumFrameInterval = CMTime(value: 1, timescale: 30)
            configuration.pixelFormat = kCVPixelFormatType_32BGRA
            configuration.queueDepth = 3
            configuration.showsCursor = true
            configuration.capturesAudio = false
            let stream = SCStream(filter: filter, configuration: configuration, delegate: nil)
            try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: sampleQueue)
            lock.withLock { streams[source] = stream; outputs[ObjectIdentifier(stream)] = source }
            try await stream.startCapture()
            return nil
        } catch {
            _ = lock.withLock { streams.removeValue(forKey: source) }
            return .screenUnavailable(error.localizedDescription)
        }
    }

    static func uuid(of display: CGDirectDisplayID) -> String? {
        guard let uuid = CGDisplayCreateUUIDFromDisplayID(display)?.takeRetainedValue() else { return nil }
        return CFUUIDCreateString(nil, uuid) as String?
    }

    // MARK: Camera

    /// Cameras the person can pick, by `uniqueID` and name.
    public static func cameras() -> [(id: String, name: String)] {
        AVCaptureDevice.DiscoverySession(deviceTypes: [.builtInWideAngleCamera, .external, .continuityCamera],
                                         mediaType: .video, position: .unspecified)
            .devices.map { ($0.uniqueID, $0.localizedName) }
    }

    /// The largest picture the camera gives, up to 1080p.
    public static func preset(supported: (AVCaptureSession.Preset) -> Bool) -> AVCaptureSession.Preset {
        [.hd1920x1080, .hd1280x720, .high].first(where: supported) ?? .high
    }

    private func startCamera(_ source: SceneSourceRef, uniqueID: String?) async -> Problem? {
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: break
        case .notDetermined:
            guard await AVCaptureDevice.requestAccess(for: .video) else { return .cameraDenied }
        default: return .cameraDenied
        }
        let fallback = uniqueID == nil ? (lock.withLock { defaultCamera }.flatMap(AVCaptureDevice.init(uniqueID:)) ?? AVCaptureDevice.default(for: .video)) : nil
        guard let device = uniqueID.flatMap(AVCaptureDevice.init(uniqueID:)) ?? fallback else { return .cameraMissing(uniqueID) }
        let input: AVCaptureDeviceInput
        do { input = try AVCaptureDeviceInput(device: device) } catch { return .cameraUnavailable(device.localizedName, error.localizedDescription) }
        let session = AVCaptureSession()
        session.beginConfiguration()
        // The input first: an empty session accepts any preset, and then refuses a camera that cannot
        // give it (a 720p FaceTime HD under 1080p).
        guard session.canAddInput(input) else { session.commitConfiguration(); return .cameraMissing(uniqueID) }
        session.addInput(input)
        session.sessionPreset = Self.preset(supported: device.supportsSessionPreset)
        let output = AVCaptureVideoDataOutput()
        output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA]
        output.alwaysDiscardsLateVideoFrames = true
        output.setSampleBufferDelegate(self, queue: sampleQueue)
        guard session.canAddOutput(output) else { return .cameraMissing(uniqueID) }
        session.addOutput(output)
        session.commitConfiguration()
        lock.withLock { sessions[source] = session; outputs[ObjectIdentifier(output)] = source }
        session.startRunning()
        return nil
    }

    private func store(_ sampleBuffer: CMSampleBuffer, from owner: AnyObject) {
        guard let buffer = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
        lock.withLock {
            guard let source = outputs[ObjectIdentifier(owner)] else { return }
            frames[source] = buffer
        }
    }
}

extension SceneSources: SCStreamOutput {
    public func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, sampleBuffer.isValid,
              let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
              let raw = attachments.first?[.status] as? Int, SCFrameStatus(rawValue: raw) == .complete else { return }
        store(sampleBuffer, from: stream)
    }
}

extension SceneSources: AVCaptureVideoDataOutputSampleBufferDelegate {
    public func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        store(sampleBuffer, from: output)
    }
}
