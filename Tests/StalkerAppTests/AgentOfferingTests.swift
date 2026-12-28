import AppKit
import Foundation
import Nu9veAgentOffer
import SwiftUI
import Synchronization
import Testing
@testable import Stalker
import StalkerCore

/// Preferences in memory: a test leaves no file behind.
final class MemoryDefaults: UserDefaults {
    private var values: [String: Any] = [:]
    override func object(forKey key: String) -> Any? { values[key] }
    override func string(forKey key: String) -> String? { values[key] as? String }
    override func bool(forKey key: String) -> Bool { values[key] as? Bool ?? false }
    override func set(_ value: Any?, forKey key: String) { values[key] = value }
    override func set(_ value: Bool, forKey key: String) { values[key] = value }
}

/// Where Stalker shows the core's offer: over Settings and never while recording.
@MainActor @Suite(.serialized) struct AgentOfferingTests {
    @Observable final class Gate { var allowed = false }

    struct Root: View {
        let offer: AgentOffer
        let gate: Gate
        var body: some View {
            Color.clear.frame(width: 760, height: 520)
                .stalkerAgentOffer(offer, when: gate.allowed, headingFont: .headline)
                .modifier(StalkerAppearance())
        }
    }

    /// No agent at first; another app of the suite may install it.
    private final class FakeAgent: Sendable {
        private let there = Mutex(false)
        func installedByAnotherApp() { there.withLock { $0 = true } }
        var runner: AgentRunner {
            AgentRunner { arguments in
                let there = self.there.withLock { $0 }
                let reply = arguments == ["agent", "state"]
                    ? #"{"state":"\#(there ? "running" : "absent")"}"#
                    : #"{"auto":"ask_install","action":"install","installed":null,"bundled":{"version":"0.15.1","build":"public"}}"#
                return .init(stdout: Data(reply.utf8))
            }
        }
    }

    private func offer(_ agent: FakeAgent) -> AgentOffer {
        AgentOffer(app: "stalker", runner: agent.runner, text: StalkerAgentOffer.text, defaults: MemoryDefaults()) { nil }
    }

    private func window(_ offer: AgentOffer, _ gate: Gate) -> NSWindow {
        let window = NSWindow(contentRect: NSRect(x: -4000, y: -4000, width: 760, height: 520), styleMask: [.titled],
                              backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentViewController = NSHostingController(rootView: Root(offer: offer, gate: gate))
        window.orderBack(nil)
        return window
    }

    private func eventually(_ condition: () -> Bool) async throws -> Bool {
        for _ in 0..<300 {
            if condition() { return true }
            try await Task.sleep(for: .milliseconds(10))
        }
        return condition()
    }

    @Test func theSheetWaitsForSettingsAndLeavesWhileRecording() async throws {
        let offer = offer(FakeAgent())
        await offer.start()
        #expect(offer.isPresented)
        let gate = Gate()
        let window = window(offer, gate)
        defer { window.close() }
        try await Task.sleep(for: .milliseconds(300))
        #expect(window.attachedSheet == nil, "asked at launch, but Settings is not on screen")

        gate.allowed = true
        #expect(try await eventually { window.attachedSheet != nil })
        gate.allowed = false
        #expect(try await eventually { window.attachedSheet == nil })
        #expect(offer.isPresented && offer.answer == nil, "still waiting for an answer")
        gate.allowed = true
        #expect(try await eventually { window.attachedSheet != nil })
        offer.decline()
        #expect(try await eventually { window.attachedSheet == nil })
        #expect(offer.answer == .declined)
    }

    /// Stalker may run for days before Settings opens.
    @Test func noSheetWhenAnotherAppInstalledTheAgentMeanwhile() async throws {
        let agent = FakeAgent()
        let offer = offer(agent)
        await offer.start()
        #expect(offer.isPresented)
        agent.installedByAnotherApp()
        let gate = Gate()
        gate.allowed = true
        let window = window(offer, gate)
        defer { window.close() }
        #expect(try await eventually { offer.phase == .present })
        #expect(!offer.isPresented && window.attachedSheet == nil && offer.answer == nil)
    }

    /// The real binary, built by scripts/build-app.sh (skipped when it is not there), in a throwaway QA root.
    @Test func theBundledAgentIsOfferedInContextAndInstallsInTheQARoot() async throws {
        let binary = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("agent/target/release/nu9ve")
        guard FileManager.default.isExecutableFile(atPath: binary.path) else { return }
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("stalker-offer-\(UUID().uuidString.prefix(8))")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let paths = StalkerPaths(environment: [StalkerPaths.qaVariable: root.path])
        let offer = StalkerAgentOffer.make(binary: binary, paths: paths, defaults: MemoryDefaults())
        await offer.start()
        #expect(!offer.isPresented && offer.phase == .offered, "QA: no sheet by itself")
        await offer.activate()
        #expect(offer.phase == .activated && offer.answer == .accepted)
        #expect(FileManager.default.fileExists(atPath: root.path + "/Library/Application Support/nu9ve/agent/agent.json"))
        // `installed`, not `running`: it does not see the person's agent.
        let state = await SuiteAgent.state(binary: binary, environment: SuiteAgent.environment(paths: paths))
        #expect(state.state == "installed" && state.installedVersion == state.bundledVersion)
    }
}
