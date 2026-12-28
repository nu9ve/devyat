import Foundation
import Nu9veAgentOffer
import Nu9vePeriod
import StalkerCore
import SwiftUI

/// The suite agent offered at first use (nu9ve-agent-v1 §3.2), with the core's `AgentOffer`.
enum StalkerAgentOffer {
    /// What the agent enables here. Not Cuenta: the agent Stalker carries has no account module.
    static let text = AgentOfferText(appName: "Stalker", enables: "Configuración › Controles y Luces.", language: .es)

    /// A QA run gives the agent its own folders: it never reaches the person's.
    @MainActor static func make(binary: URL, paths: StalkerPaths = .current,
                                defaults: UserDefaults = ThemeStore.defaults) -> AgentOffer {
        AgentOffer(app: SuiteAgent.app, binary: binary, text: text, defaults: defaults,
                   environment: paths.isQA ? SuiteAgent.environment(paths: paths) : nil)
    }
}

extension View {
    /// The offer's sheet over this view; nothing without the binary. Behind it, so the title's font of the sheet does
    /// not change the headers of the page.
    func stalkerAgentOffer(_ offer: AgentOffer?, when allowed: Bool, headingFont: Font) -> some View {
        background {
            if let offer {
                Color.clear.agentOfferSheet(offer, when: allowed).environment(\.skinHeadingFont, headingFont)
            }
        }
    }
}
