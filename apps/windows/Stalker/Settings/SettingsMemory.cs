using System.Text.Json;
using Nu9ve.WinUI;

namespace Stalker.Settings;

/// <summary>What Configuración remembers between two times: its page and its place, in physical pixels.</summary>
sealed record SettingsMemory
{
    const string FileName = "settings-window.json";

    public string? Page { get; init; }
    public int X { get; init; }
    public int Y { get; init; }
    /// <summary>0 without a place: the first time.</summary>
    public int Width { get; init; }
    public int Height { get; init; }
    public bool IsMaximized { get; init; }

    public static SettingsMemory Load()
    {
        if (Storage.Read(FileName) is not { } text) return new();
        try { return JsonSerializer.Deserialize<SettingsMemory>(text) ?? new(); }
        catch (JsonException) { return new(); }
    }

    public void Save() => Storage.Write(FileName, JsonSerializer.Serialize(this));
}
