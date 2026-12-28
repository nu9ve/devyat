using System.Text.Json;
using System.Text.Json.Serialization;

namespace Stalker.Core;

[JsonConverter(typeof(WireEnumConverter<VideoCodec>))]
public enum VideoCodec
{
    [JsonStringEnumMemberName("h264")] H264,
    [JsonStringEnumMemberName("hevc")] Hevc,
}

[JsonConverter(typeof(WireEnumConverter<CaptureMode>))]
public enum CaptureMode
{
    [JsonStringEnumMemberName("display")] Display,
    [JsonStringEnumMemberName("window")] Window,
    [JsonStringEnumMemberName("region")] Region,
}

[JsonConverter(typeof(WireEnumConverter<SystemAudioScope>))]
public enum SystemAudioScope
{
    [JsonStringEnumMemberName("all")] All,
    [JsonStringEnumMemberName("onlyApps")] OnlyApps,
    /// <summary>On Windows, one app at most.</summary>
    [JsonStringEnumMemberName("excludeApps")] ExcludeApps,
}

[JsonConverter(typeof(WireEnumConverter<KeyboardCapture>))]
public enum KeyboardCapture
{
    [JsonStringEnumMemberName("off")] Off,
    [JsonStringEnumMemberName("shortcuts")] Shortcuts,
    [JsonStringEnumMemberName("all")] All,
}

[JsonConverter(typeof(WireEnumConverter<ClipboardCapture>))]
public enum ClipboardCapture
{
    [JsonStringEnumMemberName("off")] Off,
    [JsonStringEnumMemberName("names")] Names,
    [JsonStringEnumMemberName("preview")] Preview,
}

[JsonConverter(typeof(WireEnumConverter<VoiceLevelMode>))]
public enum VoiceLevelMode
{
    [JsonStringEnumMemberName("off")] Off,
    [JsonStringEnumMemberName("manual")] Manual,
    [JsonStringEnumMemberName("auto")] Auto,
}

[JsonConverter(typeof(WireEnumConverter<MicrophonePurpose>))]
public enum MicrophonePurpose
{
    [JsonStringEnumMemberName("voice")] Voice,
    [JsonStringEnumMemberName("syncReference")] SyncReference,
}

/// <summary>A region of a display, in its points from the top left.</summary>
public sealed record CaptureRegion
{
    [JsonPropertyName("x")] public double X { get; init; }
    [JsonPropertyName("y")] public double Y { get; init; }
    [JsonPropertyName("width")] public double Width { get; init; } = 1280;
    [JsonPropertyName("height")] public double Height { get; init; } = 720;
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }

    [JsonIgnore] public RectD Rect => new(X, Y, Width, Height);
    public static CaptureRegion From(RectD rect) => new() { X = rect.X, Y = rect.Y, Width = rect.Width, Height = rect.Height };
}

/// <summary>A named crop over the primary screen, in 0…1 from its top left («vista»). Metadata only.</summary>
public sealed record PresetCanvas
{
    /// <summary>A preset has at most this many.</summary>
    public const int Maximum = 12;

    [JsonPropertyName("id")] public string Id { get; init; } = "";
    [JsonPropertyName("name")] public string Name { get; init; } = "Vista";
    [JsonPropertyName("x")] public double X { get; init; }
    [JsonPropertyName("y")] public double Y { get; init; }
    [JsonPropertyName("width")] public double Width { get; init; } = 0.5;
    [JsonPropertyName("height")] public double Height { get; init; } = 0.5;
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }
}

/// <summary>The opt-in input log. Each signal is turned on separately.</summary>
public sealed record InputCaptureSettings
{
    [JsonPropertyName("keyboard")] public KeyboardCapture Keyboard { get; init; }
    [JsonPropertyName("clicks")] public bool Clicks { get; init; }
    [JsonPropertyName("scroll")] public bool Scroll { get; init; }
    [JsonPropertyName("cursor")] public bool Cursor { get; init; }
    [JsonPropertyName("clipboard")] public ClipboardCapture Clipboard { get; init; }
    /// <summary>Nothing is logged while one of these apps is in front.</summary>
    [JsonPropertyName("excludedBundleIDs")] public IReadOnlyList<string> ExcludedApps { get; init; } = [];
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }

    [JsonIgnore] public bool Mouse => Clicks || Scroll || Cursor;
    [JsonIgnore] public bool IsEnabled => Keyboard != KeyboardCapture.Off || Mouse || Clipboard != ClipboardCapture.Off;
}

/// <summary>How the voice file is rendered from the microphone's sources, which are never processed.</summary>
public sealed record VoiceProcessing
{
    public const double MinimumGainDb = -12, MaximumGainDb = 36, MinimumTargetDb = -24, MaximumTargetDb = -6;

    /// <summary>Device input rendered as mono, from 0; null keeps every channel.</summary>
    [JsonPropertyName("channel")] public int? Channel { get; init; }
    [JsonPropertyName("level")] public VoiceLevelMode Level { get; init; }
    [JsonPropertyName("gainDB")] public double GainDb { get; init; }
    [JsonPropertyName("targetDB")] public double TargetDb { get; init; } = -12;
    [JsonPropertyName("limiter")] public bool Limiter { get; init; } = true;
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }

    /// <summary>Whether the voice file differs from a plain copy of the source.</summary>
    [JsonIgnore] public bool IsActive => Channel is not null || Level != VoiceLevelMode.Off;
}

/// <summary>
/// A preset with the keys of <c>presets.json</c>, those of the Mac. It goes back to the engine whole
/// (<c>preset_update</c>), so what this version does not know, at any level, travels in <c>Extra</c>.
/// </summary>
public sealed record RecordingPreset
{
    /// <summary>The seconds a recording may wait before it starts.</summary>
    public static IReadOnlyList<int> CountdownChoices { get; } = [0, 3, 5, 10];
    public static IReadOnlyList<int> FrameRates { get; } = [24, 25, 30, 50, 60];
    public const int MaximumAdditionalDisplays = 3;

    [JsonPropertyName("id")] public string Id { get; init; } = "";
    [JsonPropertyName("name")] public string Name { get; init; } = "";
    [JsonPropertyName("captureMode")] public CaptureMode CaptureMode { get; init; }
    /// <summary>The <c>display_id</c> of <c>sources</c>; null is the main display.</summary>
    [JsonPropertyName("displayUUID")] public string? DisplayId { get; init; }
    [JsonPropertyName("additionalDisplayUUIDs")] public IReadOnlyList<string> AdditionalDisplayIds { get; init; } = [];
    /// <summary>The <c>app_id</c> of the window's app.</summary>
    [JsonPropertyName("windowApplicationBundleID")] public string? WindowAppId { get; init; }
    [JsonPropertyName("windowTitle")] public string? WindowTitle { get; init; }
    [JsonPropertyName("region")] public CaptureRegion Region { get; init; } = new();
    [JsonPropertyName("canvases")] public IReadOnlyList<PresetCanvas> Canvases { get; init; } = [];
    [JsonPropertyName("microphoneEnabled")] public bool MicrophoneEnabled { get; init; } = true;
    /// <summary>Null is the system's default input.</summary>
    [JsonPropertyName("microphoneDeviceID")] public string? MicrophoneId { get; init; }
    [JsonPropertyName("microphonePurpose")] public MicrophonePurpose MicrophonePurpose { get; init; }
    [JsonPropertyName("voice")] public VoiceProcessing Voice { get; init; } = new();
    [JsonPropertyName("systemAudioEnabled")] public bool SystemAudioEnabled { get; init; } = true;
    [JsonPropertyName("systemAudioScope")] public SystemAudioScope SystemAudioScope { get; init; }
    [JsonPropertyName("systemAudioBundleIDs")] public IReadOnlyList<string> SystemAudioApps { get; init; } = [];
    [JsonPropertyName("codec")] public VideoCodec Codec { get; init; }
    [JsonPropertyName("framesPerSecond")] public int FramesPerSecond { get; init; } = 30;
    [JsonPropertyName("maximumDimension")] public int MaximumDimension { get; init; } = 3840;
    [JsonPropertyName("videoBitrateMbps")] public int VideoBitrateMbps { get; init; } = 24;
    [JsonPropertyName("showsCursor")] public bool ShowsCursor { get; init; } = true;
    [JsonPropertyName("showsMouseClicks")] public bool ShowsMouseClicks { get; init; }
    [JsonPropertyName("input")] public InputCaptureSettings Input { get; init; } = new();
    /// <summary>ALAC on the Mac; Windows keeps it and does not show it.</summary>
    [JsonPropertyName("compressAudioBackups")] public bool CompressAudioBackups { get; init; }
    [JsonPropertyName("backupAllInputs")] public bool BackupAllInputs { get; init; }
    [JsonPropertyName("countdownSeconds")] public int CountdownSeconds { get; init; }
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }

    /// <summary>Extra displays that are recorded: they stay in the preset, but only a display recording uses them.</summary>
    [JsonIgnore]
    public IReadOnlyList<string> ActiveAdditionalDisplays => CaptureMode == CaptureMode.Display ? AdditionalDisplayIds : [];

    /// <summary>The preset with a source of <c>sources</c>; null goes back to the main display, or to no window.</summary>
    public RecordingPreset WithSource(SourceChoice? source) => CaptureMode == CaptureMode.Window
        ? this with { WindowAppId = source?.AppId, WindowTitle = source?.WindowTitle }
        : this with
        {
            DisplayId = source?.DisplayId,
            AdditionalDisplayIds = AdditionalDisplayIds.Where(id => id != source?.DisplayId).ToArray(),
        };

    /// <summary>Adds or takes away an extra display; past the maximum, nothing is added.</summary>
    public RecordingPreset WithAdditionalDisplay(string id, bool on)
    {
        var rest = AdditionalDisplayIds.Where(other => other != id).ToList();
        if (on && rest.Count < MaximumAdditionalDisplays) rest.Add(id);
        return this with { AdditionalDisplayIds = rest };
    }

    /// <summary>The preset recording <paramref name="region"/>, from the region selector.</summary>
    public RecordingPreset WithRegion(RectD region) =>
        this with { CaptureMode = CaptureMode.Region, Region = CaptureRegion.From(region) with { Extra = Region.Extra } };

    /// <summary>Uses the gain the last test measured as the fixed one, to the nearest half decibel.</summary>
    public RecordingPreset WithSuggestedGain(double gainDb) => this with
    {
        Voice = Voice with { Level = VoiceLevelMode.Manual, GainDb = Math.Round(gainDb * 2, MidpointRounding.AwayFromZero) / 2 },
    };

    /// <summary>With one more view, up to the maximum.</summary>
    public RecordingPreset AddingCanvas() => Canvases.Count >= PresetCanvas.Maximum ? this : this with
    {
        Canvases = [.. Canvases, new PresetCanvas { Id = Guid.NewGuid().ToString().ToUpperInvariant(), Name = $"Vista {Canvases.Count + 1}" }],
    };
}
