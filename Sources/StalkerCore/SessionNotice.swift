import Foundation
import Nu9veNotify

/// nu9ve-notifications-v1 in Stalker: its one kind, a session saved. The record in the app (the panel's notice and the
/// session folder) is the truth; the system notification is a copy, queued and bounded by `Nu9veNotify`.
public enum SessionNotice {
    /// The kind, as the queue keeps it (§2).
    public static let kind = "session.saved"
    /// One identifier per session folder (§5): a repeat replaces, never duplicates. The click comes back with it.
    public static let prefix = "session:"

    /// The plan for a saved session: its folder's name on the first line and the detail on the second, both made
    /// safe to show outside the app (§4).
    public static func plan(for folder: URL, failed: Bool, detail: String) -> NotificationPlan {
        let name = NotificationText.clean(folder.lastPathComponent, limit: 80)
        let rest = NotificationText.clean(detail, limit: NotificationPlan.bodyLimit - name.unicodeScalars.count - 1)
        return NotificationPlan(
            id: prefix + folder.path,
            title: failed ? "Sesión guardada con problemas" : "Grabación guardada",
            body: rest.isEmpty ? name : name + "\n" + rest,
            sound: false
        )
    }

    /// The folder a clicked notification names: one of Stalker's identifiers with an absolute path to a folder that
    /// still exists. Anything else opens nothing (§4).
    public static func folder(clicked id: String, fileManager: FileManager = .default) -> URL? {
        NotificationText.activation(id, prefix: prefix) { path in
            var isDirectory: ObjCBool = false
            return path.hasPrefix("/") && fileManager.fileExists(atPath: path, isDirectory: &isDirectory) && isDirectory.boolValue
        }.map { URL(fileURLWithPath: $0, isDirectory: true) }
    }
}
