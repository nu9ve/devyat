import Foundation
import Nu9veMIDI
import Testing
@testable import StalkerCore

@Suite struct MIDISessionLogs {
    private func folder() throws -> URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("stalker-midi-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    private func lines(_ url: URL) throws -> [[String: Any]] {
        try String(contentsOf: url, encoding: .utf8).split(separator: "\n").map {
            try #require(JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any])
        }
    }

    @Test func nothingPlayedNoFile() throws {
        let session = try folder()
        defer { try? FileManager.default.removeItem(at: session) }
        let log = MIDISessionLog(session: session)
        log.close()
        #expect(!FileManager.default.fileExists(atPath: log.url.path), "a session nobody played has no midi.ndjson")
    }

    /// Decision of 2026-11-28: only if a device was used, only the changes, without clock nor channel pressure.
    @Test func onlyTheChangesOfAPlayedDevice() throws {
        let session = try folder()
        defer { try? FileManager.default.removeItem(at: session) }
        let log = MIDISessionLog(session: session)
        let pad = MIDIKey(kind: .note, channel: 0, number: 0x51), fader = MIDIKey(kind: .cc, channel: 1, number: 7)
        #expect(try log.record(MIDIMessage(key: pad, value: 127), t: 1_000, device: "Launchpad Pro", profile: "novation-launchpad-pro"))
        #expect(try log.record(MIDIMessage(key: pad, value: 0), t: 1_200, device: "Launchpad Pro", profile: "novation-launchpad-pro"))
        #expect(try log.record(MIDIMessage(key: fader, value: 64), t: 2_000, device: "Launchpad Pro", profile: "novation-launchpad-pro"))
        #expect(try !log.record(MIDIMessage(key: fader, value: 64), t: 2_010, device: "Launchpad Pro", profile: "novation-launchpad-pro"),
                "the same value again is not a change")
        #expect(try log.record(MIDIMessage(key: MIDIKey(kind: .pitchBend, channel: 0, number: 0), value: 8192), t: 3_000,
                               device: "DDJ-SB", profile: nil))
        log.close()
        let all = try lines(log.url)
        #expect(all.count == 6)
        #expect(all[0]["device"] as? String == "Launchpad Pro" && all[0]["profile"] as? String == "novation-launchpad-pro")
        #expect(all[1]["k"] as? String == "note" && all[1]["n"] as? Int == 0x51 && all[1]["v"] as? Int == 127 && all[1]["ch"] as? Int == 1)
        #expect(all[2]["v"] as? Int == 0 && all[2]["t"] as? Int == 1_200)
        #expect(all[3]["k"] as? String == "cc" && all[3]["ch"] as? Int == 2)
        #expect(all[4]["device"] as? String == "DDJ-SB" && all[4]["profile"] is NSNull, "another device gets its own line")
        #expect(all[5]["k"] as? String == "pb" && all[5]["v"] as? Int == 8192)
        #expect(log.count == 4)
    }

    /// The clock (0xF8) and channel pressure (0xD0) never become a message, so they never reach the file.
    @Test func clockAndChannelPressureAreNotMessages() {
        #expect(MIDIKind(status: 0xf8) == nil)
        #expect(MIDIKind(status: 0xd0) == nil)
    }
}
