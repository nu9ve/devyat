import Nu9vePeriod
import SwiftUI

/// An icon-only button that still says what it does: the name goes to the tooltip and to VoiceOver
/// (macos-app-v1 §8).
struct IconButton: View {
    let title: String
    let systemImage: String
    var role: ButtonRole?
    let action: () -> Void

    init(_ title: String, systemImage: String, role: ButtonRole? = nil, action: @escaping () -> Void) {
        self.title = title; self.systemImage = systemImage; self.role = role; self.action = action
    }

    var body: some View {
        Button(role: role, action: action) { Image(systemName: systemImage) }
            .buttonStyle(.borderless)
            .help(title)
            .accessibilityLabel(title)
    }
}

/// A section title with its ⓘ and, on the right, the section's own small actions. With a count (a list), the title is
/// the core's `Nu9veSectionHeader` (nu9ve-theme-v1 §8, «Secciones»): its count in the skin's badge and a loading
/// mark; the ⓘ stays beside it, as in every other section.
struct SectionHeader<Trailing: View>: View {
    let title: String
    var info: String?
    var count: Int?
    var loading = false
    @ViewBuilder var trailing: Trailing

    init(_ title: String, count: Int? = nil, loading: Bool = false, info: String? = nil, @ViewBuilder trailing: () -> Trailing) {
        self.title = title; self.count = count; self.loading = loading; self.info = info; self.trailing = trailing()
    }

    var body: some View {
        HStack(spacing: 6) {
            if count != nil || loading {
                Nu9veSectionHeader(verbatim: title, count: count, loading: loading).fixedSize()
            } else {
                Text(title)
            }
            if let info { Nu9veInfoButton(verbatim: info) }
            Spacer(minLength: 8)
            trailing
        }
    }
}

extension SectionHeader where Trailing == EmptyView {
    init(_ title: String, count: Int? = nil, loading: Bool = false, info: String? = nil) {
        self.init(title, count: count, loading: loading, info: info) { EmptyView() }
    }
}

/// A page in two columns: the options on the left and, on the right, what they produce live (preview,
/// meters). Each column scrolls on its own, so the live side stays in view.
struct TwoColumnPage<Main: View, Side: View>: View {
    var sideWidth: CGFloat = 300
    @ViewBuilder var main: Main
    @ViewBuilder var side: Side

    var body: some View {
        HStack(alignment: .top, spacing: 0) {
            Form { main }.formStyle(.grouped).scrollContentBackground(.hidden)
            Form { side }.formStyle(.grouped).scrollContentBackground(.hidden)
                .frame(width: sideWidth)
        }
    }
}

/// A list inside a form row with its own scroll: long lists (apps, actions) keep the page short.
struct BoundedList<Content: View>: View {
    var rows: Int
    var maxHeight: CGFloat = 168
    @ViewBuilder var content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 6) { content }
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .frame(height: min(maxHeight, CGFloat(rows) * 26))
    }
}
