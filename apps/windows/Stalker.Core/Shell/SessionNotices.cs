using System.Text;

namespace Stalker.Core;

/// <summary>A system notification: bounded and safe to show outside the app. It has no sound: the end already sounds.</summary>
/// <param name="Id">One per session: a repeat replaces, never doubles. The click brings it back.</param>
/// <param name="Body">The folder's name, and the detail on a second line.</param>
public sealed record SessionNotice(string Id, string Title, string Body);

/// <summary>
/// The one system notification of Stalker, a saved session (nu9ve-notifications-v1), the same as
/// <c>stalker_suite::notices</c>. The session is the truth; this is a copy.
/// </summary>
public static class SessionNotices
{
    /// <summary>The kind, as the app's queue keeps it (§2).</summary>
    public const string Kind = "session.saved";
    const string IdPrefix = "session:";
    // §4 and §8, in Unicode scalars.
    const int NameLimit = 80, BodyLimit = 240;

    /// <summary>The notification of a <c>saved</c> event; null for another event.</summary>
    public static SessionNotice? From(EngineEvent one) =>
        one is { Type: EngineEvent.Saved, Path: { Length: > 0 } path } ? Saved(path, one.Failed, one.Detail ?? "") : null;

    public static SessionNotice Saved(string folder, bool hasFailed, string detail)
    {
        var name = Clean(Path.GetFileName(Path.TrimEndingDirectorySeparator(folder)) is { Length: > 0 } last ? last : folder, NameLimit);
        var rest = Clean(detail, BodyLimit - name.EnumerateRunes().Count() - 1);
        return new SessionNotice(IdPrefix + folder,
            hasFailed ? "Sesión guardada con problemas" : "Grabación guardada",
            rest.Length == 0 ? name : $"{name}\n{rest}");
    }

    /// <summary>The folder a clicked notification names, if it is a session's and still exists; null opens nothing.</summary>
    public static string? Folder(string? id) =>
        id is not null && id.StartsWith(IdPrefix, StringComparison.Ordinal) && id[IdPrefix.Length..] is var folder
            && Path.IsPathFullyQualified(folder) && Directory.Exists(folder) ? folder : null;

    /// <summary>
    /// §4: one line with single spaces, without control or bidi characters, full paths reduced to their last part, and at
    /// most <paramref name="limit"/> characters, the last one <c>…</c> when it is cut.
    /// </summary>
    static string Clean(string text, int limit)
    {
        var shown = new StringBuilder(text.Length);
        foreach (var rune in text.EnumerateRunes())
        {
            if (IsBidi(rune.Value)) continue;
            if (Rune.IsControl(rune) || Rune.IsWhiteSpace(rune)) shown.Append(' ');
            else shown.Append(rune.ToString());
        }
        var joined = string.Join(' ', shown.ToString().Split(' ', StringSplitOptions.RemoveEmptyEntries).Select(LastPart));
        var runes = joined.EnumerateRunes().ToArray();
        if (runes.Length <= limit) return joined;
        return limit <= 0 ? "" : string.Concat(runes.Take(limit - 1).Select(rune => rune.ToString())) + "…";
    }

    static bool IsBidi(int value) => value is 0x61C or 0x200E or 0x200F or (>= 0x202A and <= 0x202E) or (>= 0x2066 and <= 0x2069);

    static string LastPart(string word)
    {
        var hasDrive = word.Length >= 3 && char.IsAsciiLetter(word[0]) && word[1] == ':' && word[2] == '\\';
        if (!hasDrive && !word.StartsWith('/') && !word.StartsWith("~/", StringComparison.Ordinal)
            && !word.StartsWith(@"\\", StringComparison.Ordinal))
            return word;
        return word.Split(['/', '\\'], StringSplitOptions.RemoveEmptyEntries).LastOrDefault() ?? "…";
    }
}
