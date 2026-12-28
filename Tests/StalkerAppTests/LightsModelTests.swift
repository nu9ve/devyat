import Foundation
import StalkerCore
import Testing
@testable import Stalker

@MainActor
@Test(arguments: [false, true])
func lightsUseTheRegistryUnderStalkersHome(qa: Bool) throws {
    let productionHome = URL(fileURLWithPath: "/Users/someone", isDirectory: true)
    let qaRoot = "/tmp/stalker-qa"
    let environment = qa ? [StalkerPaths.qaVariable: qaRoot] : [:]
    let paths = StalkerPaths(environment: environment, realHome: productionHome)
    let client = try #require(LightsModel(paths: paths, environment: environment).client)
    let expectedHome = qa ? qaRoot : productionHome.path
    #expect(client.engines.path == expectedHome + "/Library/Application Support/nu9ve/engines")
}

@MainActor
@Test(arguments: ["/tmp/stalker-fake-agent/engines", "relative/engines", ""])
func qaLightsHonorTheExplicitRegistry(override: String) {
    let environment = [StalkerPaths.qaVariable: "/tmp/stalker-qa", "NU9VE_ENGINES_DIR": override]
    let paths = StalkerPaths(environment: environment)
    let client = LightsModel(paths: paths, environment: environment).client
    #expect(client?.engines.path == (override.hasPrefix("/") ? override : nil))
}

/// With `NU9VE_AGENT_DIR` and no registry the core gives none: QA names both, so Luces still finds its agent.
@MainActor
@Test func qaLightsFindTheRegistryNextToAnAgentGivenFromOutside() {
    let environment = [StalkerPaths.qaVariable: "/tmp/stalker-qa", "NU9VE_AGENT_DIR": "/tmp/other/agent"]
    let client = LightsModel(paths: StalkerPaths(environment: environment), environment: environment).client
    #expect(client?.engines.path == "/tmp/stalker-qa/Library/Application Support/nu9ve/engines")
}
