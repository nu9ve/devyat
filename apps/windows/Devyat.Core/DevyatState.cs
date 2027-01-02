using System.ComponentModel;
using System.Text.Json.Nodes;
using Nu9ve.Engine;

namespace Devyat.Core;

/// <summary>What devyat's icon shows; the app has a picture for each.</summary>
public enum TrayIcon
{
    Idle,
    /// <summary>A note alone: the microphone, in red.</summary>
    Note,
    Countdown,
    Preparing,
    Recording,
    /// <summary>It records with some problem.</summary>
    Warning,
    Stopping,
}

/// <summary>What the main button does now.</summary>
public enum PrimaryAction { None, Start, CancelCountdown, Stop }

/// <summary>
/// The engine's state for the views: it changes by differences, so an unchanged part keeps its object and does not notify,
/// and says in words what every view needs. Everything here runs in the interface's thread: <see cref="Attach"/> brings the
/// engine's events to it. The app calls <see cref="Tick"/> about four times a second while it records.
/// </summary>
public sealed class DevyatState : INotifyPropertyChanged
{
    /// <summary>The longest tooltip of an icon in the notification area.</summary>
    const int TooltipLimit = 127;

    /// <summary>The sections of the state, and how each goes from the new one to the one shown.</summary>
    static readonly (string Key, string Property, Func<EngineState, EngineState, EngineState> Keep)[] Sections =
    [
        ("recording", nameof(Recording), (next, shown) => next with { Recording = shown.Recording }),
        ("library", nameof(Library), (next, shown) => next with { Library = shown.Library }),
        ("project", nameof(Project), (next, shown) => next with { Project = shown.Project }),
        ("last_session", nameof(LastSession), (next, shown) => next with { LastSession = shown.LastSession }),
        ("unfinished", nameof(Unfinished), (next, shown) => next with { Unfinished = shown.Unfinished }),
        ("message", nameof(Message), (next, shown) => next with { Message = shown.Message }),
        ("monitor", nameof(Monitor), (next, shown) => next with { Monitor = shown.Monitor }),
        ("notes", nameof(Notes), (next, shown) => next with { Notes = shown.Notes }),
        ("scene", nameof(Scene), (next, shown) => next with { Scene = shown.Scene }),
        ("controller", nameof(Controller), (next, shown) => next with { Controller = shown.Controller }),
        ("lights", nameof(Lights), (next, shown) => next with { Lights = shown.Lights }),
        ("settings", nameof(Settings), (next, shown) => next with { Settings = shown.Settings }),
    ];

    /// <summary>What is worked out from the rest: compared after each change, to notify only what is another.</summary>
    static readonly (string Property, Func<DevyatState, object?> Read)[] Derived =
    [
        (nameof(IsConnected), state => state.IsConnected),
        (nameof(Phase), state => state.Phase),
        (nameof(PhaseText), state => state.PhaseText),
        (nameof(IsBusy), state => state.IsBusy),
        (nameof(IsRecording), state => state.IsRecording),
        (nameof(IsCapturingNote), state => state.IsCapturingNote),
        (nameof(CanRecord), state => state.CanRecord),
        (nameof(Primary), state => state.Primary),
        (nameof(PrimaryText), state => state.PrimaryText),
        (nameof(ToggleMenuText), state => state.ToggleMenuText),
        (nameof(MarkerMenuText), state => state.MarkerMenuText),
        (nameof(CanToggleNote), state => state.CanToggleNote),
        (nameof(NoteMenuText), state => state.NoteMenuText),
        (nameof(SceneMenuText), state => state.SceneMenuText),
        (nameof(Clock), state => state.Clock),
        (nameof(ShortClock), state => state.ShortClock),
        (nameof(PanelClock), state => state.PanelClock),
        (nameof(Icon), state => state.Icon),
        (nameof(IconTitle), state => state.IconTitle),
        (nameof(IconTooltip), state => state.IconTooltip),
        (nameof(Preset), state => state.Preset),
        (nameof(SystemAudioText), state => state.SystemAudioText),
        (nameof(InputText), state => state.InputText),
        (nameof(Face), state => state.Face),
        (nameof(SpaceText), state => state.SpaceText),
        (nameof(IsSpaceLow), state => state.IsSpaceLow),
        (nameof(RoomText), state => state.RoomText),
        (nameof(UnfinishedText), state => state.UnfinishedText),
        (nameof(ErrorText), state => state.ErrorText),
        (nameof(Obstacle), state => state.Obstacle),
        (nameof(NoticeText), state => state.NoticeText),
    ];

    readonly Action<Action> post;
    readonly Func<TimeSpan> clock;
    readonly OneShotEvents events = new();
    readonly object?[] shown = new object?[Derived.Length];
    IReadOnlyDictionary<string, string> appNames = new Dictionary<string, string>();
    JsonObject? raw;
    TimeSpan receivedAt;
    string? localError;
    /// <summary>The code of <see cref="localError"/>, when it has a fix.</summary>
    string? localObstacle;
    bool isSessionUnseen;
    string? shortcutProblem;
    EngineException? hostProblem;
    string? recordKeys = DevyatShortcuts.Record.Text;

    /// <param name="post">Runs something in the interface's thread (<c>DispatcherQueue.TryEnqueue</c>).</param>
    /// <param name="clock">Any clock that only goes forward; null is the machine's.</param>
    public DevyatState(Action<Action> post, Func<TimeSpan>? clock = null)
    {
        this.post = post;
        this.clock = clock ?? (() => GlobalHotKeys.Now);
        for (var index = 0; index < Derived.Length; index++) shown[index] = Derived[index].Read(this);
    }

    public event PropertyChangedEventHandler? PropertyChanged;
    /// <summary>Something that happened once: play it, show it, open it. After the state it came with.</summary>
    public event Action<EngineEvent>? Happened;

    // What the engine says

    /// <summary>The whole state, with whatever it brings that is not here.</summary>
    public EngineState Engine { get; private set; } = new();
    public RecordingState Recording => Engine.Recording;
    public LibraryState Library => Engine.Library;
    public ProjectState Project => Engine.Project;
    public LastSession? LastSession => Engine.LastSession;
    public IReadOnlyList<string> Unfinished => Engine.Unfinished;
    public MessageState Message => Engine.Message;
    public MonitorState Monitor => Engine.Monitor;
    public NotesState Notes => Engine.Notes;
    public SceneState Scene => Engine.Scene;
    public ControllerState Controller => Engine.Controller;
    public LightsState Lights => Engine.Lights;
    public EngineSettings Settings => Engine.Settings;

    // What the views need of it

    /// <summary>There is an engine and its state has arrived.</summary>
    public bool IsConnected => raw is not null;
    public RecordingPhase Phase => Recording.Phase;
    public string PhaseText => IsConnected ? DevyatText.Phase(Phase) : "Conectando…";
    /// <summary>From the countdown until the session is saved: the preset cannot change.</summary>
    public bool IsBusy => Phase != RecordingPhase.Idle;
    public bool IsRecording => Phase == RecordingPhase.Recording;
    public bool IsCapturingNote => Notes.Phase == NotePhase.Capturing;
    public PanelFace Face => IsBusy ? PanelFace.Recording : isSessionUnseen && LastSession?.Summary is not null ? PanelFace.Saved : PanelFace.Ready;
    /// <summary>A recording can start now.</summary>
    public bool CanRecord => Primary == PrimaryAction.Start;

    /// <summary>What the main button, the shortcut and the menu do; <see cref="PrimaryAction.None"/> disables them.</summary>
    public PrimaryAction Primary => !IsConnected || !Library.Available ? PrimaryAction.None : Phase switch
    {
        RecordingPhase.Idle => PrimaryAction.Start,
        RecordingPhase.Countdown => PrimaryAction.CancelCountdown,
        RecordingPhase.Recording => PrimaryAction.Stop,
        _ => PrimaryAction.None,
    };

    public string PrimaryText => Phase switch
    {
        RecordingPhase.Recording => "Detener y guardar",
        RecordingPhase.Countdown => $"Cancelar ({Recording.Countdown})",
        RecordingPhase.Idle => Preset.CountdownSeconds > 0 ? $"Grabar en {Preset.CountdownSeconds} s" : "Grabar",
        _ => PhaseText,
    };

    // The icon's menu
    public string ToggleMenuText => Phase switch
    {
        RecordingPhase.Recording => "Detener y guardar",
        RecordingPhase.Countdown => "Cancelar cuenta regresiva",
        _ => "Grabar",
    };
    public string MarkerMenuText => Recording.Markers > 0 ? $"Poner marcador ({Recording.Markers})" : "Poner marcador";
    public bool CanToggleNote => IsConnected && Notes.Phase != NotePhase.Saving;
    public string NoteMenuText => IsCapturingNote ? "Terminar nota de voz" : "Nota de voz";
    public string SceneMenuText => Scene.WindowOpen ? "Cerrar ventana de escena" : "Ventana de escena";

    // The time

    /// <summary>Seconds recorded, going on between two states.</summary>
    public double ElapsedSeconds =>
        IsRecording ? Recording.ElapsedS + Math.Max(0, (clock() - receivedAt).TotalSeconds) : Recording.ElapsedS;
    /// <summary>«00:12:05».</summary>
    public string Clock => DevyatText.Clock(ElapsedSeconds);
    /// <summary>«12:05», over the screen.</summary>
    public string ShortClock => DevyatText.ShortClock(ElapsedSeconds);
    /// <summary>The time, or what is left of the countdown.</summary>
    public string PanelClock => Phase == RecordingPhase.Countdown ? $"{Recording.Countdown}" : Clock;

    // The icon

    public TrayIcon Icon => Phase switch
    {
        RecordingPhase.Idle => IsCapturingNote ? TrayIcon.Note : TrayIcon.Idle,
        RecordingPhase.Countdown => TrayIcon.Countdown,
        RecordingPhase.Preparing => TrayIcon.Preparing,
        RecordingPhase.Recording => Recording.Issues.Count == 0 ? TrayIcon.Recording : TrayIcon.Warning,
        _ => TrayIcon.Stopping,
    };

    /// <summary>
    /// The words the Mac puts beside its icon: the clock, a note, a camera that is on. Windows has no room for them there;
    /// they are for the tooltip, the taskbar and a screen reader. Empty at rest.
    /// </summary>
    public string IconTitle
    {
        get
        {
            var words = new List<string>(3);
            switch (Icon)
            {
                case TrayIcon.Note: words.Add(Notes.Flash ?? "Nota"); break;
                case TrayIcon.Countdown: words.Add($"{Recording.Countdown}"); break;
                case TrayIcon.Recording or TrayIcon.Warning: words.Add(Clock); break;
                case TrayIcon.Stopping: words.Add("Guardando"); break;
            }
            if (Icon != TrayIcon.Note)
            {
                if (IsCapturingNote) words.Add("nota");
                else if (Notes.Flash is { Length: > 0 } flash) words.Add(flash);
            }
            var title = string.Join(" · ", words);
            return Scene.CameraOn ? $"{title} ●".TrimStart() : title;
        }
    }

    public string IconTooltip
    {
        get
        {
            var keys = RecordKeys is { } text ? $" ({text})" : "";
            var camera = Scene.CameraOn ? "\nCámara encendida" : "";
            var lines = IsRecording
                ? $"Clic para detener y guardar{keys}" + (Recording.Issues.Count > 0 ? $"\n⚠ {Recording.Issues[^1]}" : "") + camera
                : (RecordKeys is { } record ? $"devyat · {record} para grabar" : "devyat") + camera;
            if (lines.Length <= TooltipLimit) return lines;
            var end = TooltipLimit - 1;
            return lines[..(char.IsHighSurrogate(lines[end - 1]) ? end - 1 : end)] + "…";
        }
    }

    // The preset

    /// <summary>The selected one, or a new one until there is any.</summary>
    public RecordingPreset Preset => Library.SelectedPreset ?? NoPreset;
    static readonly RecordingPreset NoPreset = new();
    public string? SystemAudioText => DevyatText.SystemAudio(Preset, id => appNames.GetValueOrDefault(id));
    public string? InputText => DevyatText.Input(Preset.Input);

    // The library and the project

    /// <summary>Null until the engine has looked at the disk.</summary>
    public string? SpaceText => Library.Space is { } space ? DevyatText.Space(Library.OutputDisplay, space) : null;
    public bool IsSpaceLow => Library.Space?.IsLow == true;
    /// <summary>«Caben ≈ 31 h»; null without an estimate.</summary>
    public string? RoomText => Library.Space is { } space && DevyatText.Room(space) is { } room ? (space.IsLow ? $"Queda poco: {room}" : $"Caben {room}") : null;
    /// <summary>Null when no recording was cut.</summary>
    public string? UnfinishedText => Unfinished.Count switch
    {
        0 => null,
        1 => "Revisar 1 sesión incompleta…",
        var count => $"Revisar {count} sesiones incompletas…",
    };

    // The messages

    /// <summary>What went wrong: here, in the library, in the engine's words, or with the engine itself.</summary>
    public string? ErrorText => localError ?? Message.Error ?? Library.Problem
        ?? (hostProblem is { } problem ? DevyatErrors.Text(problem) : null);
    /// <summary>What <see cref="ErrorText"/> is about, one of <see cref="RecordingObstacles"/>; null when it has no fix here.</summary>
    public string? Obstacle => localError is null ? Message.Obstacle : localObstacle;
    /// <summary>What the person should know: the engine's notice, or a shortcut Windows did not give.</summary>
    public string? NoticeText => Message.Notice ?? shortcutProblem;

    /// <summary>The shortcut that records, as it is written; null when Windows did not give it.</summary>
    public string? RecordKeys
    {
        get => recordKeys;
        set
        {
            if (recordKeys == value) return;
            recordKeys = value;
            Notify(nameof(RecordKeys));
            Refresh();
        }
    }

    /// <summary>Follows an engine until the result is disposed. Its events come through <c>post</c>.</summary>
    public IDisposable Attach(EngineHost host)
    {
        var isAttached = true;
        // What was already on its way when it is detached does nothing.
        void Run(Action action) => post(() => { if (Volatile.Read(ref isAttached)) action(); });
        void Updated(EngineUpdate update) => Run(() => Apply(update));
        void Crashed(EngineCrash crash) => Run(() => ApplyCrash(crash));
        void Status(EngineHostStatus status) => Run(() => ApplyStatus(status));
        host.Feed.Updated += Updated;
        host.Crashed += Crashed;
        host.StatusChanged += Status;
        return new Detach(() =>
        {
            Volatile.Write(ref isAttached, false);
            host.Feed.Updated -= Updated;
            host.Crashed -= Crashed;
            host.StatusChanged -= Status;
        });
    }

    /// <summary>A new state: notifies the sections that are another and what follows from them, and then the new events.</summary>
    public void Apply(EngineUpdate update)
    {
        var next = update.State;
        var changed = new List<string>();
        foreach (var (key, property, keep) in Sections)
        {
            if (raw is not null && JsonNode.DeepEquals(raw[key], update.Raw[key])) next = keep(next, Engine);
            else changed.Add(property);
        }
        if (raw is null || changed.Contains(nameof(Recording))) receivedAt = clock();
        // Another preset, or this one changed: what stopped the recording may be fixed, and the next one says if not.
        if (localObstacle is not null && raw?["library"] is { } before && update.Raw["library"] is { } after
            && !(JsonNode.DeepEquals(before["presets"], after["presets"]) && JsonNode.DeepEquals(before["selected_preset_id"], after["selected_preset_id"])))
            localError = localObstacle = null;
        raw = update.Raw;
        Engine = next;
        hostProblem = null;
        var happened = events.Take(next.Events, update.IsFirst);
        if (happened.Any(one => one.Type == EngineEvent.Saved)) isSessionUnseen = true;
        if (IsBusy) isSessionUnseen = false;
        foreach (var property in changed) Notify(property);
        if (changed.Count > 0) Notify(nameof(Engine));
        Refresh();
        foreach (var one in happened) Happened?.Invoke(one);
    }

    /// <summary>The engine is gone: nothing records any more, and the rest stays as it was until another one answers.</summary>
    public void ApplyCrash(EngineCrash crash)
    {
        if (crash.WasRecording) (localError, localObstacle) = (DevyatText.Crash(crash), null);
        Disconnect();
    }

    public void ApplyStatus(EngineHostStatus status)
    {
        if (status.Problem is not null) hostProblem = status.Problem;
        if (status.Phase is EngineHostPhase.Running or EngineHostPhase.Stopped) hostProblem = null;
        if (status.Phase != EngineHostPhase.Running) Disconnect();
        else Refresh();
    }

    /// <summary>An error of something the app asked for. The engine does not know it, so <see cref="DismissError"/> clears it.</summary>
    public void ShowError(EngineException error) => ShowError(DevyatErrors.Text(error), error.Code);

    public void ShowError(string text) => ShowError(text, null);

    public void ShowError(string text, string? code)
    {
        (localError, localObstacle) = (text, RecordingObstacles.Has(code) ? code : null);
        Refresh();
    }

    /// <summary>
    /// Clears the error of this side. True when the one shown was the engine's: it is cleared with
    /// <see cref="EngineClient.MessageDismissAsync"/>.
    /// </summary>
    public bool DismissError()
    {
        if (localError is null) return Message.Error is not null;
        localError = localObstacle = null;
        Refresh();
        return false;
    }

    /// <summary>Clears the notice of this side; true when the one shown was the engine's, as <see cref="DismissError"/>.</summary>
    public bool DismissNotice()
    {
        if (Message.Notice is not null) return true;
        shortcutProblem = null;
        Refresh();
        return false;
    }

    /// <summary>The panel tells the last session again. False when it is not known what it has.</summary>
    public bool TellLastSession()
    {
        if (LastSession?.Summary is null) return false;
        isSessionUnseen = true;
        Refresh();
        return true;
    }

    /// <summary>The panel closed, or the person goes on: the session it told is no longer news.</summary>
    public void SeeSession()
    {
        isSessionUnseen = false;
        Refresh();
    }

    /// <summary>What <see cref="GlobalHotKeys.Apply"/> could not register; empty clears it.</summary>
    /// <param name="recordText">The shortcut that records now, for the tooltip; null without one.</param>
    public void ShowShortcuts(IReadOnlyList<HotKeyProblem> problems, string? recordText)
    {
        shortcutProblem = problems.Count == 0 ? null : string.Join('\n', problems.Select(problem => problem.Text));
        recordKeys = problems.Any(problem => problem.Shortcut.Action == DevyatActions.ToggleRecording) ? null : recordText;
        Notify(nameof(RecordKeys));
        Refresh();
    }

    /// <summary>The names of the apps by id, from <see cref="CaptureSources.Apps"/>.</summary>
    public void UseAppNames(IEnumerable<AppChoice> apps)
    {
        var names = new Dictionary<string, string>();
        foreach (var app in apps) names[app.Id] = app.Name;
        appNames = names;
        Refresh();
    }

    /// <summary>Moves the clock.</summary>
    public void Tick() => Refresh();

    void Disconnect()
    {
        raw = null;
        Engine = Engine with
        {
            Recording = new RecordingState(),
            Monitor = new MonitorState(),
            Notes = Engine.Notes with { Phase = NotePhase.Idle, LiveText = "", Flash = null },
            Scene = Engine.Scene with { WindowOpen = false, CameraOn = false },
            Controller = Engine.Controller with { Learning = null, Lights = new Dictionary<string, ControlLight>() },
            Lights = Engine.Lights with { Pairing = null },
        };
        foreach (var property in (string[])[nameof(Recording), nameof(Monitor), nameof(Notes), nameof(Scene), nameof(Controller), nameof(Lights), nameof(Engine)])
            Notify(property);
        Refresh();
    }

    void Refresh()
    {
        for (var index = 0; index < Derived.Length; index++)
        {
            var (property, read) = Derived[index];
            var value = read(this);
            // The preset is compared as an object: its section keeps it while its JSON is the same.
            if (property == nameof(Preset) ? ReferenceEquals(value, shown[index]) : Equals(value, shown[index])) continue;
            shown[index] = value;
            Notify(property);
        }
    }

    void Notify(string property) => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(property));

    sealed class Detach(Action action) : IDisposable
    {
        Action? pending = action;
        public void Dispose() => Interlocked.Exchange(ref pending, null)?.Invoke();
    }
}
