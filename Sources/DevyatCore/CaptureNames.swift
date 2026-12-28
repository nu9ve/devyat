import Foundation

/// The names a session carries on disk. The app was called Stalker until 0.5: what it recorded then keeps its
/// name (`.stalker`, `producer: "stalker"`, `stalker-events/1`…) and opens the same; what is written now says devyat.
public enum CaptureNames {
    /// The producer of new sessions, first, and the earlier one.
    public static let producers = ["devyat", "stalker"]
    public static let producer = producers[0]

    public static func isProducer(_ value: String) -> Bool { producers.contains(value) }

    /// Whether `name` is a session folder's, by its extension.
    public static func isBundle(_ name: String) -> Bool { producers.contains { name.hasSuffix(".\($0)") } }

    /// Whether `value` is `<producer>-<contract>`, such as `events/1`.
    public static func isSchema(_ value: String?, _ contract: String) -> Bool {
        producers.contains { value == "\($0)-\(contract)" }
    }
}
