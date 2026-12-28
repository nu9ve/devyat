import AppKit
import AVFoundation
import CoreAudio
import StalkerCore

/// Computer audio from a Core Audio process tap (macOS 14.2+): all apps except a
/// list, or only a list. It does not depend on the captured display or window and
/// excludes Stalker itself. Buffers arrive on a real-time thread; the handler gets
/// a copied CMSampleBuffer stamped on the host clock.
public final class SystemAudioTap: @unchecked Sendable {
    public typealias Handler = @Sendable (CMSampleBuffer, CMTime) -> Void

    public let format: AudioStreamBasicDescription
    public var embeddedFormat: EmbeddedAudioFormat { EmbeddedAudioFormat(sampleRate: format.mSampleRate, channels: Int(format.mChannelsPerFrame)) }
    private var tapID: AudioObjectID
    private var aggregateID: AudioObjectID = kAudioObjectUnknown
    private var procID: AudioDeviceIOProcID?
    private let formatDescription: CMAudioFormatDescription
    private let handler: Handler
    private var running = false

    /// Resolves bundle IDs to audio process objects now. Apps that have not opened
    /// any audio yet have no process object; `onlyApps` fails explicitly in that case.
    public init(scope: SystemAudioScope, bundleIDs: [String], handler: @escaping Handler) throws {
        self.handler = handler
        let own = Self.processObject(pid: getpid())
        let matched = Self.processObjects(matching: bundleIDs)
        let description: CATapDescription
        switch scope {
        case .onlyApps:
            guard !matched.isEmpty else {
                throw RecorderError.capture("Ninguna de las apps elegidas tiene audio activo. Ábrelas y reproduce algo una vez antes de grabar.")
            }
            description = CATapDescription(stereoMixdownOfProcesses: matched)
        case .all, .excludeApps:
            description = CATapDescription(stereoGlobalTapButExcludeProcesses: matched + (own.map { [$0] } ?? []))
        }
        description.name = "Stalker"
        description.uuid = UUID()
        description.isPrivate = true
        description.muteBehavior = .unmuted
        var tap = AudioObjectID(kAudioObjectUnknown)
        var status = AudioHardwareCreateProcessTap(description, &tap)
        guard status == noErr, tap != kAudioObjectUnknown else {
            throw RecorderError.capture("macOS no permitió capturar el audio por app (\(status)). Revisa Privacidad → Grabación de audio del sistema.")
        }
        tapID = tap
        do {
            var asbd = AudioStreamBasicDescription()
            try Self.read(tap, kAudioTapPropertyFormat, into: &asbd)
            guard asbd.mSampleRate > 0, asbd.mChannelsPerFrame > 0, asbd.mFormatID == kAudioFormatLinearPCM else {
                throw RecorderError.capture("El tap de audio entregó un formato inválido.")
            }
            format = asbd
            var formatOut: CMAudioFormatDescription?
            status = CMAudioFormatDescriptionCreate(allocator: kCFAllocatorDefault, asbd: &asbd, layoutSize: 0, layout: nil,
                magicCookieSize: 0, magicCookie: nil, extensions: nil, formatDescriptionOut: &formatOut)
            guard status == noErr, let formatOut else { throw RecorderError.capture("No se pudo describir el audio del tap.") }
            formatDescription = formatOut
            let outputUID = try Self.defaultOutputUID()
            let aggregate: [String: Any] = [
                kAudioAggregateDeviceNameKey: "Stalker Tap",
                kAudioAggregateDeviceUIDKey: "app.stalker.tap.\(UUID().uuidString)",
                kAudioAggregateDeviceMainSubDeviceKey: outputUID,
                kAudioAggregateDeviceIsPrivateKey: true,
                kAudioAggregateDeviceIsStackedKey: false,
                kAudioAggregateDeviceTapAutoStartKey: true,
                kAudioAggregateDeviceSubDeviceListKey: [[kAudioSubDeviceUIDKey: outputUID]],
                kAudioAggregateDeviceTapListKey: [[kAudioSubTapDriftCompensationKey: true, kAudioSubTapUIDKey: description.uuid.uuidString]]
            ]
            var device = AudioObjectID(kAudioObjectUnknown)
            status = AudioHardwareCreateAggregateDevice(aggregate as CFDictionary, &device)
            guard status == noErr else { throw RecorderError.capture("No se pudo preparar el dispositivo de captura de audio (\(status)).") }
            aggregateID = device
        } catch {
            if aggregateID != kAudioObjectUnknown { AudioHardwareDestroyAggregateDevice(aggregateID) }
            AudioHardwareDestroyProcessTap(tap)
            throw error
        }
    }

    deinit { stop() }

    public func start() throws {
        guard !running else { return }
        let formatDescription = self.formatDescription
        let handler = self.handler
        let bytesPerFrame = format.mBytesPerFrame
        let rate = format.mSampleRate
        var proc: AudioDeviceIOProcID?
        var status = AudioDeviceCreateIOProcIDWithBlock(&proc, aggregateID, nil) { _, input, inputTime, _, _ in
            let list = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input))
            guard let firstBuffer = list.first, bytesPerFrame > 0,
                  inputTime.pointee.mFlags.contains(.hostTimeValid) else { return }
            // mBytesPerFrame is per channel buffer when non-interleaved, so this holds for both layouts.
            let frames = Int(firstBuffer.mDataByteSize / bytesPerFrame)
            guard frames > 0 else { return }
            let pts = CMClockMakeHostTimeFromSystemUnits(inputTime.pointee.mHostTime)
            var timing = CMSampleTimingInfo(duration: CMTime(value: 1, timescale: CMTimeScale(rate)),
                presentationTimeStamp: pts, decodeTimeStamp: .invalid)
            var sample: CMSampleBuffer?
            guard CMSampleBufferCreate(allocator: kCFAllocatorDefault, dataBuffer: nil, dataReady: false, makeDataReadyCallback: nil,
                refcon: nil, formatDescription: formatDescription, sampleCount: frames, sampleTimingEntryCount: 1,
                sampleTimingArray: &timing, sampleSizeEntryCount: 0, sampleSizeArray: nil, sampleBufferOut: &sample) == noErr,
                  let sample,
                  // Copies the device's buffers; the real-time thread keeps ownership of its memory.
                  CMSampleBufferSetDataBufferFromAudioBufferList(sample, blockBufferAllocator: kCFAllocatorDefault,
                    blockBufferMemoryAllocator: kCFAllocatorDefault, flags: 0, bufferList: input) == noErr else { return }
            handler(sample, pts)
        }
        guard status == noErr, let proc else { throw RecorderError.capture("No se pudo abrir el audio del tap (\(status)).") }
        procID = proc
        status = AudioDeviceStart(aggregateID, proc)
        guard status == noErr else {
            AudioDeviceDestroyIOProcID(aggregateID, proc); procID = nil
            throw RecorderError.capture("No se pudo iniciar el audio del tap (\(status)). Revisa el permiso de grabación de audio del sistema.")
        }
        running = true
    }

    public func stop() {
        if let procID {
            if running { AudioDeviceStop(aggregateID, procID) }
            AudioDeviceDestroyIOProcID(aggregateID, procID)
            self.procID = nil
        }
        running = false
        if aggregateID != kAudioObjectUnknown { AudioHardwareDestroyAggregateDevice(aggregateID); aggregateID = kAudioObjectUnknown }
        if tapID != kAudioObjectUnknown { AudioHardwareDestroyProcessTap(tapID); tapID = kAudioObjectUnknown }
    }

    // MARK: - Process discovery

    /// Helpers (e.g. `com.google.Chrome.helper`) match their app's bundle ID prefix.
    static func processObjects(matching bundleIDs: [String]) -> [AudioObjectID] {
        guard !bundleIDs.isEmpty else { return [] }
        return allProcessObjects().filter { object in
            guard let bundle = try? readString(object, kAudioProcessPropertyBundleID) else { return false }
            return bundleIDs.contains { bundle == $0 || bundle.hasPrefix($0 + ".") }
        }
    }

    static func allProcessObjects() -> [AudioObjectID] {
        var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyProcessObjectList,
            mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size) == noErr, size > 0 else { return [] }
        var objects = [AudioObjectID](repeating: kAudioObjectUnknown, count: Int(size) / MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &objects) == noErr else { return [] }
        return objects
    }

    static func processObject(pid: pid_t) -> AudioObjectID? {
        var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyTranslatePIDToProcessObject,
            mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        var pid = pid
        var object = AudioObjectID(kAudioObjectUnknown)
        var size = UInt32(MemoryLayout<AudioObjectID>.size)
        let status = AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address,
            UInt32(MemoryLayout<pid_t>.size), &pid, &size, &object)
        return status == noErr && object != kAudioObjectUnknown ? object : nil
    }

    private static func defaultOutputUID() throws -> String {
        var device = AudioObjectID(kAudioObjectUnknown)
        try read(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDefaultSystemOutputDevice, into: &device)
        return try readString(device, kAudioDevicePropertyDeviceUID)
    }

    private static func read<T: BitwiseCopyable>(_ object: AudioObjectID, _ selector: AudioObjectPropertySelector, into value: inout T) throws {
        var address = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        var size = UInt32(MemoryLayout<T>.size)
        let status = AudioObjectGetPropertyData(object, &address, 0, nil, &size, &value)
        guard status == noErr else { throw RecorderError.capture("Core Audio no respondió (\(status)).") }
    }

    private static func readString(_ object: AudioObjectID, _ selector: AudioObjectPropertySelector) throws -> String {
        var address = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        var size = UInt32(MemoryLayout<CFString?>.size)
        var value: Unmanaged<CFString>?
        let status = AudioObjectGetPropertyData(object, &address, 0, nil, &size, &value)
        guard status == noErr, let value else { throw RecorderError.capture("Core Audio no respondió (\(status)).") }
        return value.takeRetainedValue() as String
    }
}
