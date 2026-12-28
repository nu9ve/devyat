import Combine
import Foundation
import Nu9veLights
import OSLog
import StalkerCore

/// The suite's lights in Stalker (L1-Stalker): follows the agent with `LightsClient.watch()`, keeps the
/// snapshot the actions and the pads read, and sends what an action asks for. Nothing here talks to a
/// bridge: the agent is the only owner (contract §8). Without an agent that serves `lights_v1` (0.4.0) the
/// snapshot is nil and Settings shows no Lights.
@MainActor
final class LightsModel: ObservableObject {
    @Published private(set) var snapshot: LightsSnapshot?
    /// The agent is there and serves lights.
    @Published private(set) var available = false
    @Published var problem: String?
    /// Pairing in progress: the bridge, and what to tell the person.
    @Published private(set) var pairing: (bridge: String, message: String)?
    /// A library layer that the agent says is not valid (§5).
    @Published private(set) var libraryProblems: [String: String] = [:]

    /// «EN EL AIRE»: the look held while recording; nil, none.
    @Published var onAirLook: String? {
        didSet { onAirLook == nil ? defaults.removeObject(forKey: Self.onAirKey) : defaults.set(onAirLook, forKey: Self.onAirKey) }
    }
    static let onAirKey = "lights.onAirLook"

    let client: LightsClient?
    private let defaults: UserDefaults
    private var recording = false
    /// Stalker put the hold and has not released it.
    private var holding = false
    /// Puts and releases go in order.
    private var onAirTask: Task<Void, Never>?
    /// A change the pads and the catalog must see.
    var onChange: (() -> Void)?
    private var watchTask: Task<Void, Never>?
    private var pairTask: Task<Void, Never>?
    private let log = Logger(subsystem: "app.nu9ve.stalker", category: "lights")

    init(paths: StalkerPaths = .current,
         environment: [String: String] = ProcessInfo.processInfo.environment,
         defaults: UserDefaults = ThemeStore.defaults) {
        client = LightsClient.enginesFolder(environment: SuiteAgent.environment(paths: paths, base: environment), home: paths.home)
            .map { LightsClient(engines: $0) }
        self.defaults = defaults
        onAirLook = defaults.string(forKey: Self.onAirKey)
    }

    /// Starts following the agent. `watch()` waits in the agent, so no timer runs while nothing changes.
    func start() {
        guard watchTask == nil, let client else { return }
        watchTask = Task { [weak self] in
            for await update in client.watch(retry: .seconds(5)) {
                guard let self else { return }
                await self.received(update)
            }
        }
    }

    func stop() { watchTask?.cancel(); watchTask = nil; pairTask?.cancel(); pairTask = nil }

    private func received(_ update: LightsUpdate) async {
        switch update {
        case .inventory(let inventory):
            available = true
            var next = LightsSnapshot(inventory: inventory, view: snapshot?.view, lastLook: snapshot?.lastLook)
            next.view = await readView() ?? next.view
            set(next)
            syncOnAir()
        case .events(let events):
            guard var next = snapshot else { return }
            next.apply(events)
            set(next)
        case .unavailable(let error):
            // An agent before 0.4.0, or none: no Lights (§8), quietly.
            available = client?.isAvailable ?? false
            if snapshot != nil { set(nil) }
            if let error, error.code != "engine_unavailable", error.code != "not_supported" {
                log.info("luces: \(error.code, privacy: .public)")
            }
        }
    }

    private func set(_ next: LightsSnapshot?) {
        guard next != snapshot else { return }
        snapshot = next
        onChange?()
    }

    private func readView() async -> LightsView? {
        guard let client else { return nil }
        do {
            let view = try await client.looks(app: LightsRunner.app)
            return view
        } catch {
            problem = "No se pudieron leer los looks: \(Self.describe(error))"
            return nil
        }
    }

    /// Re-reads the looks after the library changed.
    func reloadLooks() async {
        guard var next = snapshot, let view = await readView() else { return }
        next.view = view
        set(next)
    }

    // MARK: - Actions

    /// Runs a command; the pad's LED follows the agent's expected state, which comes back as an event.
    func run(_ command: LightsCommand) {
        guard let client else { return }
        Task {
            do {
                let result = try await LightsRunner.run(command, with: client)
                if !result.skipped.isEmpty {
                    problem = LightsRunner.skippedProblem(result.skipped, names: snapshot)
                } else if !result.unreachable.isEmpty {
                    problem = "Sin alcance ahora (se manda al volver): " + result.unreachable.joined(separator: ", ")
                } else {
                    problem = nil
                }
            } catch {
                problem = Self.describe(error)
            }
        }
    }

    // MARK: - «EN EL AIRE» (§6)

    /// The recording started or stopped.
    func recordingChanged(_ recording: Bool) {
        guard recording != self.recording else { return }
        self.recording = recording
        syncOnAir()
    }

    private func syncOnAir() {
        guard let client else { return }
        let agentHolds = snapshot?.inventory.holds[OnAirLights.hold] != nil
        let step = OnAirLights.step(recording: recording, look: onAirLook, holding: holding || agentHolds)
        guard step != .none else { return }
        holding = step != .release
        let previous = onAirTask
        onAirTask = Task { [weak self] in
            await previous?.value
            do {
                if let skipped = try await OnAirLights.run(step, with: client)?.skipped, !skipped.isEmpty {
                    self?.problem = "EN EL AIRE: " + LightsRunner.skippedProblem(skipped, names: self?.snapshot)
                }
            } catch {
                if case .put = step { self?.holding = false }
                self?.problem = "EN EL AIRE: \(Self.describe(error))"
            }
        }
    }

    // MARK: - Pairing (§9)

    /// Pairs a bridge the agent found. The person presses its button: `link_button` means not yet, so it
    /// tries again every 2 s for 30 s.
    func pair(bridge: String) {
        guard let client, pairTask == nil else { return }
        pairing = (bridge, "Pulsa el botón del puente Hue…")
        pairTask = Task { [weak self] in
            let deadline = ContinuousClock.now + .seconds(30)
            var outcome: String?
            while ContinuousClock.now < deadline, !Task.isCancelled {
                do {
                    try await client.pair(bridge: bridge)
                    outcome = nil
                    break
                } catch let error as LightsError where error.code == "link_button" {
                    outcome = "No se pulsó el botón a tiempo. Vuelve a intentar."
                    try? await Task.sleep(for: .seconds(2))
                } catch {
                    outcome = "No se pudo emparejar: \(Self.describe(error))"
                    break
                }
            }
            guard let self else { return }
            self.pairing = nil
            self.pairTask = nil
            self.problem = outcome
        }
    }

    func cancelPairing() { pairTask?.cancel(); pairTask = nil; pairing = nil }

    // MARK: - Library (§5): the agent writes it, Stalker sends the whole layer.

    func library(_ layer: LightsLayer) async -> [String: Any]? {
        guard let client else { return nil }
        do {
            let (document, problem) = try await client.library(layer)
            libraryProblems[Self.key(layer)] = problem
            return document.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
        } catch {
            problem = Self.describe(error)
            return nil
        }
    }

    /// Reads a layer, changes it and writes it back, then reads the looks again.
    func editLibrary(_ layer: LightsLayer, _ change: (inout [String: Any]) -> Void) async {
        guard let client else { return }
        var document = await library(layer) ?? LightsLibraryEdit.empty(layer)
        change(&document)
        do {
            try await client.writeLibrary(layer, document: JSONSerialization.data(withJSONObject: document))
            problem = nil
            await reloadLooks()
        } catch {
            problem = "No se pudo guardar el look: \(Self.describe(error))"
        }
    }

    private static func key(_ layer: LightsLayer) -> String {
        switch layer {
        case .suite: "suite"
        case .app(let app): app
        case .profile(let profile, let app): "\(profile)/\(app)"
        }
    }

    static func describe(_ error: Error) -> String {
        if let error = error as? LightsError {
            return switch error.code {
            case "engine_unavailable": "el agente no está corriendo"
            case "not_supported": "este agente no sirve luces (hace falta el 0.4.0)"
            case "unreachable": "el puente no contesta"
            case "needs_pairing": "falta emparejar el puente"
            case "pin_mismatch": "el puente presentó otro certificado; empareja de nuevo"
            case "unsupported": "ese aparato no se puede controlar todavía (Kasa con KLAP)"
            case "rejected": "el aparato no aceptó el cambio"
            default: error.message.isEmpty ? error.code : error.message
            }
        }
        return error.localizedDescription
    }
}
