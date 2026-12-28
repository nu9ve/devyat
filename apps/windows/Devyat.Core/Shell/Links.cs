namespace Devyat.Core;

/// <summary>A page of Settings: its key, which links and the <c>open</c> event use, its title and its group.</summary>
public sealed record SettingsPage(string Key, string Title, string Group);

/// <summary>The pages of Settings, in the order of its sidebar, the Mac's.</summary>
public static class SettingsPages
{
    public const string First = "recording";

    public static IReadOnlyList<SettingsPage> All { get; } =
    [
        new(First, "Grabación", "Grabar"), new("audio", "Audio", "Grabar"), new("input", "Teclado y mouse", "Grabar"),
        new("video", "Video", "Grabar"), new("notes", "Notas de voz", "Grabar"),
        new("camera", "Cámara", "En vivo"), new("scene", "Escena", "En vivo"), new("lights", "Luces", "En vivo"),
        new("controls", "Controles", "En vivo"), new("samples", "Samples", "En vivo"),
        new("storage", "Almacenamiento", "Sistema"), new("startup", "Inicio", "Sistema"),
        new("appearance", "Apariencia", "Sistema"), new("account", "Cuenta", "Sistema"),
    ];

    /// <summary>The page with this key; null when there is none.</summary>
    public static SettingsPage? Find(string? key) => All.FirstOrDefault(page => page.Key == key);

    /// <summary>The page for a key kept from before, or asked by the engine: the first one when it is gone.</summary>
    public static SettingsPage Resolve(string? key) =>
        Find(key is "library" or "nuun" ? "storage" : key) ?? All[0];
}

/// <summary>
/// The <c>devyat://</c> links (nu9ve-surface-v1 §12.2). Any web page can open one, so all they do is show a page of
/// Settings: none records, writes nor carries data, and one with anything else in it does nothing.
/// </summary>
public static class Links
{
    public const string Scheme = "devyat";
    const string Prefix = Scheme + "://";
    /// <summary>The scheme of when the app was called Stalker: a suite page saved then still opens this one.</summary>
    const string FormerPrefix = "stalker://";

    /// <summary>The page <c>devyat://controls</c> names; null for any other text.</summary>
    public static SettingsPage? Page(string? link)
    {
        // Compared as written, not as a parsed URL, which would drop a user, a port or escapes without a word.
        var prefix = new[] { Prefix, FormerPrefix }.FirstOrDefault(known => link?.StartsWith(known, StringComparison.OrdinalIgnoreCase) == true);
        if (link is null || prefix is null) return null;
        var key = link[prefix.Length..];
        // Windows adds the bar when it opens a link that has only a host.
        if (key.EndsWith('/')) key = key[..^1];
        return SettingsPages.Find(key.ToLowerInvariant());
    }

    /// <summary>The page of the first good link in the app's arguments.</summary>
    public static SettingsPage? FromArguments(IEnumerable<string> arguments) =>
        arguments.Select(Page).FirstOrDefault(page => page is not null);

    public static string To(SettingsPage page) => Prefix + page.Key;
}
