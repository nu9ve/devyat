using System.Text.Json;
using System.Text.Json.Serialization;

namespace Stalker.Core;

// The scene, the controller and the lights (docs/windows-engine-api.md §5.8): their part of `state` and their replies.

// The scene

[JsonConverter(typeof(WireEnumConverter<SceneMask>))]
public enum SceneMask
{
    [JsonStringEnumMemberName("rectangle")] Rectangle,
    [JsonStringEnumMemberName("rounded")] Rounded,
    [JsonStringEnumMemberName("circle")] Circle,
}

/// <summary>The picture in picture of the scene that is on.</summary>
public sealed record SceneLayer
{
    // What the engine admits, as the Mac's.
    public const double MinimumSize = 0.12, MaximumSize = 0.5, MaximumFeather = 0.25, MaximumShadow = 1, MinimumRadius = 0.02, MaximumRadius = 0.5;

    public SceneMask Mask { get; init; }
    /// <summary>Of its corners, as a share of its shorter side. Only <see cref="SceneMask.Rounded"/> shows it.</summary>
    public double Radius { get; init; }
    public double Feather { get; init; }
    public double Shadow { get; init; }
    /// <summary>Its share of the scene.</summary>
    public double Size { get; init; } = 0.25;
    public bool Mirror { get; init; }
}

public sealed record SceneCamera
{
    public string Id { get; init; } = "";
    public string Name { get; init; } = "";
    /// <summary>It was chosen and is not connected.</summary>
    public bool Missing { get; init; }
}

[JsonConverter(typeof(WireEnumConverter<CameraPermission>))]
public enum CameraPermission
{
    [JsonStringEnumMemberName("unknown")] Unknown,
    [JsonStringEnumMemberName("allowed")] Allowed,
    [JsonStringEnumMemberName("denied")] Denied,
}

public sealed record SceneCameras
{
    public IReadOnlyList<SceneCamera> Cameras { get; init; } = [];
    /// <summary>Null, the system's.</summary>
    public string? Selected { get; init; }
    public CameraPermission Access { get; init; }
}

/// <summary>What <c>scene_layer_edit</c> can change; null leaves it as it is.</summary>
public sealed record SceneLayerEdit
{
    public SceneMask? Mask { get; init; }
    public double? Radius { get; init; }
    public double? Feather { get; init; }
    public double? Shadow { get; init; }
    public double? Size { get; init; }
    public bool? Mirror { get; init; }

    /// <summary>This one, with what the next one changes.</summary>
    public SceneLayerEdit With(SceneLayerEdit next) => new()
    {
        Mask = next.Mask ?? Mask, Radius = next.Radius ?? Radius, Feather = next.Feather ?? Feather, Shadow = next.Shadow ?? Shadow,
        Size = next.Size ?? Size, Mirror = next.Mirror ?? Mirror,
    };
}

/// <summary>A file or a folder for the interface to open.</summary>
public sealed record OpenedPath
{
    public string Path { get; init; } = "";
}

// The controller

[JsonConverter(typeof(WireEnumConverter<ControlKind>))]
public enum ControlKind
{
    [JsonStringEnumMemberName("note")] Note,
    /// <summary>A knob or a fader.</summary>
    [JsonStringEnumMemberName("cc")] ControlChange,
    [JsonStringEnumMemberName("pitch")] Pitch,
}

/// <summary>A pad, a button or a knob of a controller.</summary>
public sealed record ControllerControl
{
    public string Id { get; init; } = "";
    public string Label { get; init; } = "";
    public ControlKind Kind { get; init; }
    /// <summary>Column and row, from 0; null when it has no place in the map.</summary>
    public IReadOnlyList<int>? Grid { get; init; }

    [JsonIgnore] public (int Column, int Row)? Place => Grid is [>= 0 and var column, >= 0 and var row] ? (column, row) : null;
}

public sealed record ControllerProfile
{
    public string Id { get; init; } = "";
    public string Name { get; init; } = "";
    public string? Vendor { get; init; }
    /// <summary>Columns and rows; null in one without a map.</summary>
    public IReadOnlyList<int>? Layout { get; init; }
    public IReadOnlyList<ControllerControl> Controls { get; init; } = [];
}

[JsonConverter(typeof(WireEnumConverter<LedMotion>))]
public enum LedMotion
{
    [JsonStringEnumMemberName("solid")] Solid,
    [JsonStringEnumMemberName("blink")] Blink,
    [JsonStringEnumMemberName("pulse")] Pulse,
}

/// <summary>How a control is lit now.</summary>
public sealed record ControlLight
{
    /// <summary>One of <see cref="LedColors"/>; null when it is off.</summary>
    public string? Color { get; init; }
    public LedMotion Motion { get; init; }
    public bool Dim { get; init; }
}

[JsonConverter(typeof(WireEnumConverter<LearningStep>))]
public enum LearningStep
{
    /// <summary>It looks at what moves by itself: nothing should be touched.</summary>
    [JsonStringEnumMemberName("baseline")] Baseline,
    [JsonStringEnumMemberName("listening")] Listening,
    /// <summary>A control moved, and the person confirms it.</summary>
    [JsonStringEnumMemberName("found")] Found,
}

public sealed record ControllerLearning
{
    public LearningStep Step { get; init; }
    public string Action { get; init; } = "";
    public string? Argument { get; init; }
    public string Title { get; init; } = "";
    /// <summary>The control that was found.</summary>
    public string? Label { get; init; }
    /// <summary>What that control did until now.</summary>
    public string? Displaces { get; init; }
    public double? ExpiresMs { get; init; }
}

public sealed record ControllerState
{
    public bool Enabled { get; init; }
    public ControllerMode Mode { get; init; }
    public string? Port { get; init; }
    public ControllerProfile? Profile { get; init; }
    public ControllerLearning? Learning { get; init; }
    public string? Problem { get; init; }
    /// <summary>By the id of the control.</summary>
    public IReadOnlyDictionary<string, ControlLight> Lights { get; init; } = new Dictionary<string, ControlLight>();
    /// <summary>The controller's suite page sends actions to Stalker, also with the controls off.</summary>
    public bool SuiteLinked { get; init; }
    /// <summary>In <see cref="ControllerMode.Agent"/>: the controller is showing Stalker's page.</summary>
    public bool HasPage { get; init; }
    /// <summary>Its LEDs can be lit.</summary>
    public bool HasFeedback { get; init; }
    public string? LastMessage { get; init; }
    public bool CanLearn { get; init; }
    /// <summary>The names of what is connected.</summary>
    public IReadOnlyList<string> Sources { get; init; } = [];
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }
}

public sealed record ControllerPorts
{
    public IReadOnlyList<string> Ports { get; init; } = [];
    public string? Current { get; init; }
}

/// <summary>What a control does.</summary>
public sealed record ControllerMapping
{
    public string Action { get; init; } = "";
    public string? Argument { get; init; }
    public string Label { get; init; } = "";
    /// <summary>The id of the control in its profile.</summary>
    public string? Control { get; init; }
}

[JsonConverter(typeof(WireEnumConverter<ActionState>))]
public enum ActionState
{
    [JsonStringEnumMemberName("off")] Off,
    [JsonStringEnumMemberName("available")] Available,
    [JsonStringEnumMemberName("active")] Active,
    [JsonStringEnumMemberName("warning")] Warning,
}

/// <summary>Something Stalker does and a control can ask for.</summary>
public sealed record ActionRow
{
    public string Action { get; init; } = "";
    public string? Argument { get; init; }
    public string Title { get; init; } = "";
    /// <summary>Its shortcut, as it is written.</summary>
    public string? Keys { get; init; }
    public ActionState State { get; init; }
    public string? StateTitle { get; init; }
    /// <summary>The control it has; null without one.</summary>
    public string? Mapping { get; init; }
}

public sealed record ActionGroup
{
    public string Title { get; init; } = "";
    public IReadOnlyList<ActionRow> Rows { get; init; } = [];
}

public sealed record ActionsCatalog
{
    public IReadOnlyList<ActionGroup> Groups { get; init; } = [];
}

/// <summary>A color of a LED: data of the controller, not of the theme.</summary>
public sealed record LedColor(string Name, string Title, byte Red, byte Green, byte Blue);

/// <summary>The nine colors of the controllers, also the ones of a sample's pad; the pictures of the Mac.</summary>
public static class LedColors
{
    public static IReadOnlyList<LedColor> All { get; } =
    [
        new("red", "Rojo", 242, 38, 31),
        new("orange", "Naranja", 255, 128, 26),
        new("yellow", "Amarillo", 255, 217, 26),
        new("green", "Verde", 51, 217, 77),
        new("cyan", "Cian", 26, 217, 230),
        new("blue", "Azul", 51, 102, 255),
        new("purple", "Morado", 153, 77, 255),
        new("pink", "Rosa", 255, 89, 179),
        new("white", "Blanco", 235, 235, 235),
    ];

    public static LedColor? Find(string? name) => All.FirstOrDefault(color => color.Name == name);
}

// The lights

/// <summary>A bridge that waits for its button.</summary>
public sealed record LightsPairing
{
    public string Bridge { get; init; } = "";
    public string? Message { get; init; }
}

public sealed record LightsState
{
    /// <summary>There is an agent that serves lights.</summary>
    public bool Available { get; init; }
    public string? OnAirLook { get; init; }
    public string? Problem { get; init; }
    public LightsPairing? Pairing { get; init; }
    /// <summary>Another one: <see cref="EngineClient.LightsViewAsync"/> gives something else.</summary>
    public long Revision { get; init; }
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }
}

[JsonConverter(typeof(WireEnumConverter<BridgeState>))]
public enum BridgeState
{
    [JsonStringEnumMemberName("paired")] Paired,
    [JsonStringEnumMemberName("needs_pairing")] NeedsPairing,
    [JsonStringEnumMemberName("unreachable"), UnknownName] Unreachable,
}

public sealed record LightBridge
{
    public string Id { get; init; } = "";
    public string Name { get; init; } = "";
    public string? Model { get; init; }
    public BridgeState State { get; init; } = BridgeState.Unreachable;
}

/// <summary>A way to reach lights, and what is wrong with it.</summary>
public sealed record LightProtocol
{
    public string Name { get; init; } = "";
    public string? Error { get; init; }
}

[JsonConverter(typeof(WireEnumConverter<LookOrigin>))]
public enum LookOrigin
{
    /// <summary>A scene of the bridge.</summary>
    [JsonStringEnumMemberName("scene")] Scene,
    /// <summary>Of the suite's library.</summary>
    [JsonStringEnumMemberName("suite")] Suite,
    /// <summary>Stalker's own.</summary>
    [JsonStringEnumMemberName("app")] App,
}

public sealed record LightLook
{
    public const int MaximumTitle = 64;

    public string Id { get; init; } = "";
    public string Title { get; init; } = "";
    /// <summary><c>#rrggbb</c>.</summary>
    public string? Color { get; init; }
    public LookOrigin Origin { get; init; }
    public string? Layer { get; init; }
    public bool Favorite { get; init; }
    public bool Active { get; init; }
}

[JsonConverter(typeof(WireEnumConverter<LightTargetKind>))]
public enum LightTargetKind
{
    [JsonStringEnumMemberName("group")] Group,
    [JsonStringEnumMemberName("fixture")] Fixture,
}

/// <summary>A room or a light.</summary>
public sealed record LightTarget
{
    public string Id { get; init; } = "";
    public string Name { get; init; } = "";
    public string? Detail { get; init; }
    public LightTargetKind Kind { get; init; }
    public bool On { get; init; }
    /// <summary>In percent.</summary>
    public double? Brightness { get; init; }
    public string? Color { get; init; }
    public bool Reachable { get; init; } = true;
}

public sealed record LightsView
{
    public IReadOnlyList<LightBridge> Bridges { get; init; } = [];
    public IReadOnlyList<LightProtocol> Protocols { get; init; } = [];
    public bool LocalNetworkRefused { get; init; }
    public IReadOnlyList<LightLook> Looks { get; init; } = [];
    /// <summary>Favorites that are not there any more.</summary>
    public IReadOnlyList<string> Missing { get; init; } = [];
    public IReadOnlyList<LightTarget> Targets { get; init; } = [];
}

/// <summary>The arguments of the actions of the lights, as <c>LightsArgument.swift</c>.</summary>
public static class LightsArguments
{
    public const string Fast = "fast", Slow = "slow", Cut = "cut";

    /// <param name="transition">Null, the look's own.</param>
    public static string Look(string id, string? transition = null) => transition is null ? id : $"{id}/{transition}";

    /// <summary>A step of 25 % in the brightness of a light.</summary>
    public static string Step(string target, bool up) => target + (up ? "@up" : "@down");
}
