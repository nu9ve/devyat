import Foundation
import DevyatCore
import Testing
@testable import Devyat

@MainActor
@Test(arguments: [false, true])
func lightsUseTheRegistryUnderDevyatsHome(qa: Bool) throws {
    let productionHome = URL(fileURLWithPath: "/Users/someone", isDirectory: true)
    let qaRoot = "/tmp/devyat-qa"
    let environment = qa ? [DevyatPaths.qaVariable: qaRoot] : [:]
    let paths = DevyatPaths(environment: environment, realHome: productionHome)
    let client = try #require(LightsModel(paths: paths, environment: environment).client)
    let expectedHome = qa ? qaRoot : productionHome.path
    #expect(client.engines.path == expectedHome + "/Library/Application Support/nu9ve/engines")
}

@MainActor
@Test(arguments: ["/tmp/devyat-fake-agent/engines", "relative/engines", ""])
func qaLightsHonorTheExplicitRegistry(override: String) {
    let environment = [DevyatPaths.qaVariable: "/tmp/devyat-qa", "NU9VE_ENGINES_DIR": override]
    let paths = DevyatPaths(environment: environment)
    let client = LightsModel(paths: paths, environment: environment).client
    #expect(client?.engines.path == (override.hasPrefix("/") ? override : nil))
}

/// With `NU9VE_AGENT_DIR` and no registry the core gives none: QA names both, so Luces still finds its agent.
@MainActor
@Test func qaLightsFindTheRegistryNextToAnAgentGivenFromOutside() {
    let environment = [DevyatPaths.qaVariable: "/tmp/devyat-qa", "NU9VE_AGENT_DIR": "/tmp/other/agent"]
    let client = LightsModel(paths: DevyatPaths(environment: environment), environment: environment).client
    #expect(client?.engines.path == "/tmp/devyat-qa/Library/Application Support/nu9ve/engines")
}
