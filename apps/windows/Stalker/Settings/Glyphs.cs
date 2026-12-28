namespace Stalker.Settings;

/// <summary>The Segoe Fluent Icons of Configuración.</summary>
static class Glyphs
{
    public const string Info = "\uE946", Add = "\uE710", Remove = "\uE738", Delete = "\uE74D", Copy = "\uE8C8", Refresh = "\uE72C",
        Folder = "\uE8B7", Region = "\uE7A8", Warning = "\uE7BA", Error = "\uE783", Check = "\uE73E", Play = "\uE768", Disk = "\uEDA2",
        App = "\uECAA", Archive = "\uE7B8", View = "\uE7B5",
        Stop = "\uE71A", Star = "\uE734", StarOn = "\uE735", More = "\uE712", Undo = "\uE7A7", Light = "\uE706",
        Camera = "\uE722", Note = "\uE720", Sample = "\uE8D6", Agent = "\uE99A";

    /// <summary>The picture of a page in the sidebar.</summary>
    public static string Page(string key) => key switch
    {
        "recording" => "\uE7C8",
        "audio" => "\uE767",
        "input" => "\uE765",
        "video" => "\uE714",
        "notes" => "\uE720",
        "camera" => "\uE722",
        "scene" => "\uE8A9",
        "lights" => "\uEA80",
        "controls" => "\uE9E9",
        "samples" => "\uE8D6",
        "storage" => Disk,
        "startup" => "\uE7E8",
        "appearance" => "\uE790",
        "account" => "\uE910",
        _ => "\uE713",
    };
}
