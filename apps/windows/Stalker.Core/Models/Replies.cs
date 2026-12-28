using System.Text.Json;
using System.Text.Json.Serialization;

namespace Stalker.Core;

// The replies of the other methods (docs/windows-engine-api.md §5). The scene, the controller, the lights and
// nüün are in Devices.cs and Archive.cs.

public sealed record MeterLevels
{
    public double? MicrophoneDb { get; init; }
    public double? SystemDb { get; init; }
}

/// <summary>The peaks since the last request, in dBFS; null in what does not run.</summary>
public sealed record EngineLevels
{
    public double? MicrophoneDb { get; init; }
    public double? SystemDb { get; init; }
    public double? NoteDb { get; init; }
    public MeterLevels? Monitor { get; init; }
}

/// <summary>Something the preset can record: a display or a window.</summary>
public sealed record SourceChoice
{
    public string Id { get; init; } = "";
    public string Label { get; init; } = "";
    public string? DisplayId { get; init; }
    public string? AppId { get; init; }
    public string? WindowTitle { get; init; }
    /// <summary>Where a display is, in physical pixels, and its scale; null for a window.</summary>
    public RecordedScreen? Screen { get; init; }

    /// <summary>Whether this is what <paramref name="preset"/> records.</summary>
    public bool IsOf(RecordingPreset preset) => preset.CaptureMode == CaptureMode.Window
        ? AppId is not null && AppId == preset.WindowAppId && WindowTitle == preset.WindowTitle
        : DisplayId is not null && DisplayId == preset.DisplayId;
}

public sealed record MicrophoneChoice
{
    public string Id { get; init; } = "";
    public string Name { get; init; } = "";
    public int InputChannels { get; init; } = 1;
    public double SampleRate { get; init; }
}

public sealed record AppChoice
{
    public string Id { get; init; } = "";
    public string Name { get; init; } = "";
}

public sealed record CaptureSources
{
    public IReadOnlyList<SourceChoice> Sources { get; init; } = [];
    public IReadOnlyList<SourceChoice> Displays { get; init; } = [];
    public IReadOnlyList<MicrophoneChoice> Microphones { get; init; } = [];
    public IReadOnlyList<AppChoice> Apps { get; init; } = [];
}

/// <summary>A picture of what the preset would record, or of the scene.</summary>
public sealed record PreviewImage
{
    [JsonPropertyName("jpeg_base64")] public byte[] Jpeg { get; init; } = [];
    public int Width { get; init; }
    public int Height { get; init; }
    /// <summary>x, y, width and height of the part that is recorded, in 0…1 of the picture; null when it is all of it.</summary>
    public IReadOnlyList<double>? Highlight { get; init; }

    [JsonIgnore]
    public RectD? HighlightRect => Highlight is { Count: 4 } sides ? new RectD(sides[0], sides[1], sides[2], sides[3]) : null;
}

/// <summary>A voice note, or one written by an assistant.</summary>
public sealed record VoiceNote
{
    /// <summary>The audio of a note, in its folder.</summary>
    const string AudioFile = "audio.m4a";

    public string Id { get; init; } = "";
    public string? CreatedAt { get; init; }
    public double Seconds { get; init; }
    public string? Text { get; init; }
    public string? Language { get; init; }
    /// <summary>Written instead of said.</summary>
    public bool Typed { get; init; }
    public bool ByAssistant { get; init; }
    public IReadOnlyList<string> Tags { get; init; } = [];
    public string? Topic { get; init; }
    public string? TopicTitle { get; init; }
    public SessionProjectName? Project { get; init; }
    /// <summary>The app and the device it comes from, when it is only shown here: «Navi · iPhone». Null for one of this Stalker.</summary>
    public string? Origin { get; init; }
    /// <summary>Its audio, or the folder it is in.</summary>
    public string? Path { get; init; }
    /// <summary>Its folder.</summary>
    public string? Bundle { get; init; }
    public bool HasAudio { get; init; }
    /// <summary>The id of the session it was taken in.</summary>
    public string? Session { get; init; }
    public bool Transcribing { get; init; }
    /// <summary>It was heard. Without <see cref="Text"/>, nothing was said in it.</summary>
    public bool Transcribed { get; init; }
    public bool CanDelete { get; init; } = true;
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }

    [JsonIgnore]
    public string? Folder => Bundle is { Length: > 0 } ? Bundle
        : Path is not { Length: > 0 } ? null
        : IsFile(Path) ? System.IO.Path.GetDirectoryName(Path) : Path;

    /// <summary>The file that is heard; null without one.</summary>
    [JsonIgnore]
    public string? Audio => !HasAudio ? null
        : Path is { Length: > 0 } && IsFile(Path) ? Path
        : Folder is { } folder ? System.IO.Path.Combine(folder, AudioFile) : null;

    /// <summary>The folder of a note is its id, without an extension.</summary>
    static bool IsFile(string path) => System.IO.Path.GetExtension(path).ToLowerInvariant() is ".m4a" or ".wav" or ".caf" or ".aac" or ".mp3";
}

public sealed record NotesClassified
{
    /// <summary>How many notes have other tags now.</summary>
    public int Classified { get; init; }
}

/// <summary>Something an assistant did with the notes, which the person can undo.</summary>
public sealed record AgentChange
{
    public string Id { get; init; } = "";
    public string? At { get; init; }
    /// <summary>The assistant.</summary>
    public string? Client { get; init; }
    public string? Tool { get; init; }
    public string Summary { get; init; } = "";
    public bool CanUndo { get; init; }
    public bool Undone { get; init; }
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }
}

[JsonConverter(typeof(WireEnumConverter<SampleMode>))]
public enum SampleMode
{
    [JsonStringEnumMemberName("one_shot")] OneShot,
    [JsonStringEnumMemberName("loop")] Loop,
    [JsonStringEnumMemberName("hold")] Hold,
}

/// <summary>The stretch that was kept of a longer file.</summary>
public sealed record SampleCut
{
    public string File { get; init; } = "";
    public double StartS { get; init; }
    public double DurationS { get; init; }
}

/// <summary>A sample of the library.</summary>
public sealed record Sample
{
    /// <summary>Longer than this, a file needs a cut (<see cref="StalkerErrorCodes.NeedsCut"/>).</summary>
    public const double MaximumSeconds = 30;
    public const double MinimumSeconds = 0.1;
    public const double MinimumGainDb = -24, MaximumGainDb = 12;

    public string Id { get; init; } = "";
    public string Name { get; init; } = "";
    /// <summary>Relative to the <c>Samples</c> folder.</summary>
    public string File { get; init; } = "";
    public string Path { get; init; } = "";
    public double Seconds { get; init; }
    public int Channels { get; init; }
    public double SampleRate { get; init; }
    public SampleCut? Cut { get; init; }
    public SampleMode Mode { get; init; }
    public double GainDb { get; init; }
    /// <summary>One of <see cref="LedColors"/>.</summary>
    public string? Color { get; init; }
    /// <summary>Its file was moved or deleted outside Stalker.</summary>
    public bool Missing { get; init; }
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }
}

public sealed record SampleLibrary
{
    public IReadOnlyList<Sample> Samples { get; init; } = [];
    public string? Folder { get; init; }
}
