using System.Text.Json;
using System.Text.Json.Serialization;

namespace Devyat.Core;

// The reply of `state` (docs/windows-engine-api.md §5.1).

[JsonConverter(typeof(WireEnumConverter<RecordingPhase>))]
public enum RecordingPhase
{
    [JsonStringEnumMemberName("idle")] Idle,
    [JsonStringEnumMemberName("countdown")] Countdown,
    [JsonStringEnumMemberName("preparing")] Preparing,
    [JsonStringEnumMemberName("recording")] Recording,
    [JsonStringEnumMemberName("stopping")] Stopping,
}

[JsonConverter(typeof(WireEnumConverter<NotePhase>))]
public enum NotePhase
{
    [JsonStringEnumMemberName("idle")] Idle,
    [JsonStringEnumMemberName("capturing")] Capturing,
    [JsonStringEnumMemberName("saving")] Saving,
}

[JsonConverter(typeof(WireEnumConverter<NoteMode>))]
public enum NoteMode
{
    [JsonStringEnumMemberName("toggle")] Toggle,
    /// <summary>Taken while a key or a pad is held.</summary>
    [JsonStringEnumMemberName("hold")] Hold,
}

[JsonConverter(typeof(WireEnumConverter<SceneCorner>))]
public enum SceneCorner
{
    [JsonStringEnumMemberName("topLeft")] TopLeft,
    [JsonStringEnumMemberName("topRight")] TopRight,
    [JsonStringEnumMemberName("bottomRight"), UnknownName] BottomRight,
    [JsonStringEnumMemberName("bottomLeft")] BottomLeft,
}

[JsonConverter(typeof(WireEnumConverter<ControllerMode>))]
public enum ControllerMode
{
    [JsonStringEnumMemberName("off")] Off,
    [JsonStringEnumMemberName("direct")] Direct,
    /// <summary>The suite's agent has the controller and devyat only answers it.</summary>
    [JsonStringEnumMemberName("agent")] Agent,
    /// <summary>The agent went away and may come back in a moment, as when it is updated.</summary>
    [JsonStringEnumMemberName("waiting")] Waiting,
}

/// <summary>What stays on the screen while recording.</summary>
[JsonConverter(typeof(WireEnumConverter<OverlayMode>))]
public enum OverlayMode
{
    [JsonStringEnumMemberName("camera")] Camera,
    [JsonStringEnumMemberName("clock")] Clock,
    [JsonStringEnumMemberName("none")] None,
}

public sealed record EngineState
{
    public long Revision { get; init; }
    public RecordingState Recording { get; init; } = new();
    public LibraryState Library { get; init; } = new();
    public ProjectState Project { get; init; } = new();
    /// <summary>The last session of this run or found in the library; null without one.</summary>
    public LastSession? LastSession { get; init; }
    /// <summary>Folders of recordings that were cut.</summary>
    public IReadOnlyList<string> Unfinished { get; init; } = [];
    public MessageState Message { get; init; } = new();
    public MonitorState Monitor { get; init; } = new();
    public NotesState Notes { get; init; } = new();
    public SceneState Scene { get; init; } = new();
    public ControllerState Controller { get; init; } = new();
    public LightsState Lights { get; init; } = new();
    public EngineSettings Settings { get; init; } = new();
    /// <summary>The last 32 one-shot events, read through <see cref="OneShotEvents"/>.</summary>
    public IReadOnlyList<EngineEvent> Events { get; init; } = [];
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }
}

public sealed record RecordingState
{
    public RecordingPhase Phase { get; init; }
    /// <summary>Seconds left before it starts.</summary>
    public int Countdown { get; init; }
    public double ElapsedS { get; init; }
    /// <summary>The session's time 0, in µs since 1970; null when it does not record.</summary>
    public long? EpochUs { get; init; }
    public string? SessionId { get; init; }
    public string? SessionPath { get; init; }
    public int Markers { get; init; }
    public IReadOnlyList<string> Issues { get; init; } = [];
    /// <summary>The next press of the shortcut records with little space.</summary>
    public bool ConfirmingLowSpace { get; init; }
    /// <summary>Who asked for that one, of <see cref="ActionSources"/>.</summary>
    public string? ConfirmingSource { get; init; }
    public RecordedScreen? Screen { get; init; }
    public bool MicrophoneReceived { get; init; }
    public bool SystemAudioReceived { get; init; }
    /// <summary>An app of the suite records or counts down to it: <see cref="EngineSettings.SoundPolicy"/> rules.</summary>
    public bool WantsQuiet { get; init; }
    /// <summary>A sound of devyat would be in the video.</summary>
    public bool HearsDevyat { get; init; }
}

/// <summary>What is being recorded, or a display that can be: its place on the desktop in physical pixels, and the display's scale.</summary>
public sealed record RecordedScreen
{
    public string? DisplayId { get; init; }
    public double X { get; init; }
    public double Y { get; init; }
    public double Width { get; init; }
    public double Height { get; init; }
    public double Scale { get; init; } = 1;

    [JsonIgnore] public RectD Bounds => new(X, Y, Width, Height);
}

public sealed record LibraryState
{
    public IReadOnlyList<RecordingPreset> Presets { get; init; } = [];
    public string? SelectedPresetId { get; init; }
    public string OutputDirectory { get; init; } = "";
    /// <summary>The same folder, short, to show.</summary>
    public string OutputDisplay { get; init; } = "";
    public bool RevealAfterRecording { get; init; }
    /// <summary>False when <c>presets.json</c> could not be read: nothing is recorded nor saved over it.</summary>
    public bool Available { get; init; } = true;
    public string? Problem { get; init; }
    public SpaceState? Space { get; init; }

    [JsonIgnore]
    public RecordingPreset? SelectedPreset =>
        Presets.FirstOrDefault(preset => string.Equals(preset.Id, SelectedPresetId, StringComparison.OrdinalIgnoreCase)) ?? Presets.FirstOrDefault();
}

public sealed record SpaceState
{
    public long? AvailableBytes { get; init; }
    public double? EstimatedMinutes { get; init; }
    public bool IsLow { get; init; }
}

/// <summary>The project a session is of, with the keys of the manifest.</summary>
public sealed record SessionProject
{
    public string Name { get; init; } = "";
    public string Country { get; init; } = "";
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }
}

public sealed record ProjectState
{
    public string Name { get; init; } = "";
    public string Country { get; init; } = "";
    /// <summary>The folder name the session would take.</summary>
    public string? Preview { get; init; }
    public SessionProject? Last { get; init; }
    public IReadOnlyList<string> Suggestions { get; init; } = [];
}

public sealed record LastSession
{
    public string Path { get; init; } = "";
    public bool Completed { get; init; }
    public SessionProject? Project { get; init; }
    public bool CanRetitle { get; init; }
    /// <summary>What it has; null until it closes.</summary>
    public SessionSummary? Summary { get; init; }
}

public sealed record MessageState
{
    public string? Error { get; init; }
    /// <summary>The code of <see cref="Error"/>, one of <see cref="RecordingObstacles"/>, when the person can fix it from the panel.</summary>
    public string? Obstacle { get; init; }
    public string? Notice { get; init; }
}

public sealed record MonitorState
{
    public bool Running { get; init; }
    /// <summary>The person hears their own microphone.</summary>
    public bool Listening { get; init; }
    public IReadOnlyList<string> Notes { get; init; } = [];
    public bool Testing { get; init; }
    public string? TestResult { get; init; }
    public double? SuggestedGainDb { get; init; }
}

public sealed record NotesState
{
    public const string TranscriptionUnavailable = "unavailable";

    public NotePhase Phase { get; init; }
    public string? Id { get; init; }
    public NoteMode? Mode { get; init; }
    public double? StartedMsAgo { get; init; }
    public string LiveText { get; init; } = "";
    /// <summary>What started it, one of <see cref="NoteTriggers"/>.</summary>
    public string? Trigger { get; init; }
    public string? Problem { get; init; }
    /// <summary>One of <see cref="NoteProblemKinds"/>, beside <see cref="Problem"/>.</summary>
    public string? ProblemKind { get; init; }
    /// <summary>Why the last note was not kept, until the next one.</summary>
    public string? Discarded { get; init; }
    /// <summary>The microphones there are, only with a problem of one.</summary>
    public IReadOnlyList<NoteInput> Inputs { get; init; } = [];
    /// <summary>A short word beside the icon («Nota guardada»).</summary>
    public string? Flash { get; init; }
    public string? Status { get; init; }
    public string? InputName { get; init; }
    public string Language { get; init; } = "es";
    /// <summary>Where it comes from, in words («de la suite»); empty when it is not known.</summary>
    public string LanguageOrigin { get; init; } = "";
    /// <summary>It was set for devyat, and can go back to what it inherits.</summary>
    public bool LanguageIsOwn { get; init; }
    public IReadOnlyList<string> LanguageProblems { get; init; } = [];
    /// <summary>«after_saving», or <see cref="TranscriptionUnavailable"/>. Nothing writes the words while they are said.</summary>
    public string Transcription { get; init; } = TranscriptionUnavailable;
    public SpeechState Speech { get; init; } = new();
    [JsonIgnore] public bool GetsText => Transcription != TranscriptionUnavailable;
    /// <summary>Goes up when the lists of notes and of what assistants did change, also by an assistant.</summary>
    public long ListChanges { get; init; }
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }
}

public static class SpeechStates
{
    public const string NoAgent = "no_agent", OldAgent = "old_agent", Failed = "failed", Unsupported = "unsupported", Missing = "missing",
        Installing = "installing", Ready = "ready";
}

/// <summary>What turns the notes into text, in this computer.</summary>
public sealed record SpeechState
{
    /// <summary>One of <see cref="SpeechStates"/>.</summary>
    public string State { get; init; } = SpeechStates.NoAgent;
    /// <summary>The model that hears the notes; null when there is none.</summary>
    public string? Model { get; init; }
    public string? Installing { get; init; }
    /// <summary>Bytes of the installation.</summary>
    public long Done { get; init; }
    public long? Total { get; init; }
    public string? Problem { get; init; }
    public IReadOnlyList<SpeechModel> Models { get; init; } = [];
}

public sealed record SpeechModel
{
    public string Id { get; init; } = "";
    public string Title { get; init; } = "";
    /// <summary>What is left to download, with the program that runs it.</summary>
    public long DownloadBytes { get; init; }
    public bool Default { get; init; }
    public bool Installed { get; init; }
}

public static class NoteProblemKinds
{
    public const string NoDevice = "no_device", MissingChosen = "missing_chosen", Silent = "silent", Quiet = "quiet";
}

public sealed record NoteInput
{
    public string Id { get; init; } = "";
    public string Name { get; init; } = "";
}

public sealed record SceneChoice
{
    public string Id { get; init; } = "";
    public string Name { get; init; } = "";
    /// <summary>Its layers in one line, for the person.</summary>
    public string Summary { get; init; } = "";
}

public sealed record SceneState
{
    public string? Id { get; init; }
    public IReadOnlyList<SceneChoice> Scenes { get; init; } = [];
    public bool WindowOpen { get; init; }
    /// <summary>Whether its picture in picture is shown; null in a scene without one.</summary>
    public bool? Pip { get; init; }
    public SceneCorner Corner { get; init; } = SceneCorner.BottomRight;
    public bool CameraOn { get; init; }
    /// <summary>The camera of the scene; null, the system's.</summary>
    public SceneCamera? Camera { get; init; }
    /// <summary>How the picture in picture is drawn; null in a scene without one.</summary>
    public SceneLayer? Layer { get; init; }
    /// <summary>Whether the camera is seen as in a mirror; null when no scene has one.</summary>
    public bool? Mirror { get; init; }
    /// <summary>False while <c>scenes.json</c> cannot be read: nothing is written over it.</summary>
    public bool CanEdit { get; init; } = true;
    public IReadOnlyList<string> Problems { get; init; } = [];
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }
}

/// <summary>What the person chooses and is not in a preset (<c>settings.json</c>), with what each key is when missing.</summary>
public sealed record EngineSettings
{
    public const string KeepPlaying = "keep_playing";
    /// <summary>Only the results and the notices sound.</summary>
    public const string QuietInterface = "quiet_interface";
    public const string QuietAll = "quiet_all";
    /// <summary>The name <see cref="QuietAll"/> had.</summary>
    const string Quiet = "quiet";

    public OverlayMode Overlay { get; init; }
    public CameraGuide CameraGuide { get; init; } = new();
    public bool NotesBubble { get; init; } = true;
    public bool NotesBlur { get; init; } = true;
    public bool NotesLiveBackground { get; init; } = true;
    public bool NotesBubbleInVideo { get; init; } = true;
    public bool NotesSweepInVideo { get; init; } = true;
    public bool NotesTrim { get; init; } = true;
    public IReadOnlyList<string> NotesTopics { get; init; } = [];
    /// <summary>Whether assistants may read the text of the notes.</summary>
    public bool AgentsNotesText { get; init; }
    /// <summary>As the engine gives it; <see cref="SoundPolicy"/> is one of the three.</summary>
    public string SoundsWhileRecording { get; init; } = KeepPlaying;
    public string? OnAirLook { get; init; }
    public string? DefaultCamera { get; init; }
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }

    [JsonIgnore]
    public string SoundPolicy => SoundsWhileRecording switch
    {
        QuietAll or Quiet => QuietAll,
        QuietInterface => QuietInterface,
        _ => KeepPlaying,
    };
}

/// <summary>The keys of <c>settings_set</c>.</summary>
public static class SettingKeys
{
    public const string Overlay = "overlay";
    public const string CameraGuide = "camera_guide";
    public const string NotesBubble = "notes_bubble";
    public const string NotesBlur = "notes_blur";
    public const string NotesLiveBackground = "notes_live_background";
    public const string NotesBubbleInVideo = "notes_bubble_in_video";
    public const string NotesSweepInVideo = "notes_sweep_in_video";
    public const string NotesTrim = "notes_trim";
    public const string NotesTopics = "notes_topics";
    public const string AgentsNotesText = "agents_notes_text";
    public const string SoundsWhileRecording = "sounds_while_recording";
    public const string OnAirLook = "on_air_look";
    public const string DefaultCamera = "default_camera";
}

/// <summary>Something that happened once, with the fields of its <see cref="Type"/>.</summary>
public sealed record EngineEvent
{
    public const string Sound = "sound", Saved = "saved", Open = "open", FlashText = "flash";

    public long Seq { get; init; }
    public string Type { get; init; } = "";
    /// <summary><c>sound</c>: see <see cref="DevyatSounds"/>.</summary>
    public string? Cue { get; init; }
    /// <summary><c>saved</c>: the session's folder.</summary>
    public string? Path { get; init; }
    public bool Failed { get; init; }
    public string? Detail { get; init; }
    /// <summary><c>saved</c>: show it in the Explorer.</summary>
    public bool Reveal { get; init; }
    /// <summary><c>open</c>: a page of Settings (<see cref="SettingsPages"/>).</summary>
    public string? Page { get; init; }
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; init; }
}
