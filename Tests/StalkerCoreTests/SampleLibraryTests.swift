import AVFoundation
import Foundation
import Testing
@testable import StalkerCore

/// A temporary library with a sine tone of `seconds` written as WAV.
private struct Fixture {
    let root: URL
    let library: SampleLibrary

    init() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("stalker-samples-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        library = SampleLibrary(library: root.appendingPathComponent("Library", isDirectory: true))
    }

    func tone(_ name: String, seconds: Double, rate: Double = 48_000, channels: AVAudioChannelCount = 2) throws -> URL {
        let url = root.appendingPathComponent(name)
        let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: channels)!
        let file = try AVAudioFile(forWriting: url, settings: [
            AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: rate, AVNumberOfChannelsKey: channels,
            AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false,
        ], commonFormat: .pcmFormatFloat32, interleaved: false)
        let frames = AVAudioFrameCount(seconds * rate)
        let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frames)!
        buffer.frameLength = frames
        for channel in 0..<Int(channels) {
            for frame in 0..<Int(frames) { buffer.floatChannelData![channel][frame] = Float(sin(Double(frame) * 0.05)) * 0.3 }
        }
        try file.write(from: buffer)
        return url
    }

    func cleanUp() { try? FileManager.default.removeItem(at: root) }
}

@Test func aShortFileIsCopiedWhole() throws {
    let fixture = try Fixture(); defer { fixture.cleanUp() }
    let source = try fixture.tone("Golpe fuerte.wav", seconds: 1.5)
    guard case .added(let entry) = try fixture.library.add(source) else { Issue.record("not added"); return }

    #expect(entry.name == "Golpe fuerte")
    #expect(entry.file.hasSuffix(".wav") && entry.file.hasPrefix("Golpe-fuerte-"))
    #expect(abs(entry.duration - 1.5) < 0.001)
    #expect(entry.channels == 2 && entry.sampleRate == 48_000)
    #expect(entry.origin == nil)
    #expect(entry.sha256 == (try SampleLibrary.sha256(of: source)))
    #expect(try SampleLibrary.sha256(of: fixture.library.url(of: entry)) == entry.sha256)

    let index = try fixture.library.load()
    #expect(index.contract == "stalker-samples/1")
    #expect(index.samples == [entry])
    // Nothing temporary stays in the folder.
    let files = try FileManager.default.contentsOfDirectory(atPath: fixture.library.folder.path).sorted()
    #expect(files == [entry.file, "samples.json"].sorted())
}

@Test func theSameAudioIsNotCopiedTwice() throws {
    let fixture = try Fixture(); defer { fixture.cleanUp() }
    let source = try fixture.tone("a.wav", seconds: 1)
    guard case .added(let first) = try fixture.library.add(source) else { Issue.record("not added"); return }
    let copy = fixture.root.appendingPathComponent("b.wav")
    try FileManager.default.copyItem(at: source, to: copy)
    #expect(try fixture.library.add(copy) == .duplicate(first))
    #expect(try fixture.library.load().samples.count == 1)
}

@Test func aLongFileKeepsOnlyACut() throws {
    let fixture = try Fixture(); defer { fixture.cleanUp() }
    let source = try fixture.tone("toma larga.wav", seconds: 40, rate: 8_000, channels: 1)
    #expect(try SampleLibrary.probe(source).needsCut)

    guard case .added(let cut) = try fixture.library.add(source, cut: (start: 12, duration: 4)) else { Issue.record("not added"); return }
    #expect(cut.file.hasSuffix(".caf"))
    #expect(abs(cut.duration - 4) < 0.001)
    #expect(cut.channels == 1 && cut.sampleRate == 8_000)
    #expect(cut.origin?.path == source.path)
    #expect(cut.origin?.sha256 == (try SampleLibrary.sha256(of: source)))
    #expect(cut.origin?.start == 12 && cut.origin?.duration == 4)
    #expect(cut.sha256 != cut.origin?.sha256)

    // Without a cut, the first 30 s.
    guard case .added(let first) = try fixture.library.add(source) else { Issue.record("not added"); return }
    #expect(abs(first.duration - SampleLibrary.maxDuration) < 0.001)
    #expect(first.origin?.start == 0)
    // The same cut again is a duplicate; another stretch is not.
    #expect(try fixture.library.add(source, cut: (start: 12, duration: 4)) == .duplicate(cut))
    #expect(try fixture.library.load().samples.count == 2)
}

@Test func aCutMustFitTheFile() throws {
    let fixture = try Fixture(); defer { fixture.cleanUp() }
    let source = try fixture.tone("x.wav", seconds: 2, rate: 8_000, channels: 1)
    #expect(throws: SampleError.badCut) { try fixture.library.add(source, cut: (start: 3, duration: 1)) }
    #expect(throws: SampleError.badCut) { try fixture.library.add(source, cut: (start: 0, duration: 31)) }
    #expect(throws: SampleError.badCut) { try fixture.library.add(source, cut: (start: 0, duration: 0.01)) }
    // A cut past the end is shortened to the end.
    guard case .added(let tail) = try fixture.library.add(source, cut: (start: 1.5, duration: 5)) else { Issue.record("not added"); return }
    #expect(abs(tail.duration - 0.5) < 0.001)
    // The whole file asked as a cut is a plain copy.
    guard case .added(let whole) = try fixture.library.add(source, cut: (start: 0, duration: 2)) else { Issue.record("not added"); return }
    #expect(whole.file.hasSuffix(".wav") && whole.origin == nil)
}

@Test func onlyAudioFilesAreAccepted() throws {
    let fixture = try Fixture(); defer { fixture.cleanUp() }
    let text = fixture.root.appendingPathComponent("notas.txt")
    try Data("hola".utf8).write(to: text)
    #expect(throws: SampleError.unsupported("txt")) { try fixture.library.add(text) }
    let fake = fixture.root.appendingPathComponent("roto.wav")
    try Data("no es audio".utf8).write(to: fake)
    #expect(throws: SampleError.unreadable("roto.wav")) { try fixture.library.add(fake) }
    #expect(!FileManager.default.fileExists(atPath: fixture.library.indexURL.path))
}

@Test func editingKeepsTheFileAndRemovingDiscardsIt() throws {
    let fixture = try Fixture(); defer { fixture.cleanUp() }
    guard case .added(let entry) = try fixture.library.add(try fixture.tone("a.wav", seconds: 1)) else { Issue.record("not added"); return }

    let edited = try fixture.library.update(entry.id) { sample in
        sample.name = "Aplauso"; sample.mode = .loop; sample.gain = 40; sample.tags = ["risa"]
        sample.file = "../fuera.wav"; sample.sha256 = "x"
    }
    #expect(edited.name == "Aplauso" && edited.mode == .loop && edited.tags == ["risa"])
    #expect(edited.gain == 12)
    #expect(edited.file == entry.file && edited.sha256 == entry.sha256)
    #expect(try fixture.library.load().samples == [edited])

    var discarded: [URL] = []
    try fixture.library.remove(entry.id) { discarded.append($0) }
    #expect(discarded == [fixture.library.url(of: entry)])
    #expect(try fixture.library.load().samples.isEmpty)
    #expect(throws: SampleError.notFound(entry.id)) { try fixture.library.remove(entry.id) { _ in } }
}

@Test func theIndexRoundTripsWithItsContract() throws {
    let entry = SampleEntry(id: "s1", name: "Bombo", file: "Bombo-s1.wav", sha256: "ab", duration: 0.4, channels: 1, sampleRate: 44_100,
                            mode: .hold, origin: .init(app: "soundbender", id: "k1", sha256: "cd"), added: Date(timeIntervalSince1970: 0))
    let data = try AtomicJSON.encode(SampleIndex(samples: [entry]))
    let json = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
    #expect(json["contract"] as? String == "stalker-samples/1")
    let sample = try #require((json["samples"] as? [[String: Any]])?.first)
    #expect(sample["mode"] as? String == "hold")
    #expect(sample["sampleRate"] as? Double == 44_100)
    let decoder = JSONDecoder(); decoder.dateDecodingStrategy = .iso8601
    #expect(try decoder.decode(SampleIndex.self, from: data).samples == [entry])
}
