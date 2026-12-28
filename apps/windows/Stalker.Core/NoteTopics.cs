namespace Stalker.Core;

/// <summary>
/// The person's words that classify the notes (<see cref="SettingKeys.NotesTopics"/>), a line each, as the engine reads them:
/// «orden y caos», «cliente = cliente, la marca» or «app:kyu = cu, kiu». After <c>#</c>, a comment.
/// </summary>
public static class NoteTopics
{
    /// <summary>A longer tag is not one.</summary>
    const int MaximumTag = 64;

    /// <summary>The lines the engine takes, and the ones nobody understands.</summary>
    public static (IReadOnlyList<string> Lines, IReadOnlyList<string> Wrong) Read(string text)
    {
        var lines = new List<string>();
        var wrong = new List<string>();
        foreach (var raw in text.Split(['\r', '\n'], StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
            (IsRight(raw) ? lines : wrong).Add(raw);
        return (lines, wrong);
    }

    static bool IsRight(string line)
    {
        var said = line.Split('#', 2)[0].Trim();
        // Only a comment.
        if (said.Length == 0) return true;
        var parts = said.Split('=', 2);
        return parts[0].Trim().Length <= MaximumTag - "tema:".Length && HasWords(parts[0]) && parts[^1].Split(',').Any(HasWords);
    }

    static bool HasWords(string text) => text.Any(char.IsLetterOrDigit);
}
