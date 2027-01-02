using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.Windows.AppLifecycle;
using Nu9ve.Engine;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Devyat.Core;
using Devyat.Overlays;
using Devyat.IconPanel;
using Devyat.Platform;
using Devyat.Settings;
using System.ComponentModel;
using System.Reflection;
using TrayIcon = Devyat.Platform.TrayIcon;

namespace Devyat;

/// <summary>
/// devyat's life (windows-app-v1 §8): an icon in the notification area and no window until somebody asks for one. It joins
/// the engine's state with the pieces of Windows (icon, shortcuts, notices, sounds, the end of the session) and does what
/// they ask. It records nothing: the engine does, and it outlives a window that fails.
/// </summary>
public partial class App : Application, IShell, ITrayActions
{
    /// <summary>The base color of devyat, «Красный».</summary>
    const string BaseColor = "#C8102E";
    const string UnfinishedFile = "unfinished-seen.txt";
    /// <summary>A second click just after the one that stopped a recording is the same gesture, not another.</summary>
    static readonly TimeSpan SameGesture = TimeSpan.FromMilliseconds(600);
    /// <summary>For a long recording to be written before devyat closes; then the engine ends by itself.</summary>
    static readonly TimeSpan SaveLimit = TimeSpan.FromMinutes(2);

    readonly HotKeyNoteGesture gesture = new();
    AppServices services = null!;
    MessageWindow messages = null!;
    SessionEnd sessionEnd = null!;
    RecentNotes notes = null!;
    DispatcherQueueTimer ticking = null!;
    IDisposable? attached;
    OverlayManager? overlays;
    TrayIcon? tray;
    PanelWindow? panel;
    /// <summary>The steps of the note, one after another: letting the key go never gets ahead of pressing it.</summary>
    Task noteTurn = Task.CompletedTask;
    bool isNoteStarting;
    TimeSpan stoppedAt = TimeSpan.MinValue;
    bool wasConfirmingLowSpace;
    /// <summary>What is being recorded is the first session of this library.</summary>
    bool isFirstSession;
    /// <summary>The errors are of something that happened with devyat open, not of before.</summary>
    bool isFollowing;
    string? toldError;
    bool isArriving, isQuitting, isLeaving;

    public App()
    {
        InitializeComponent();
        UnhandledException += (_, e) =>
        {
            // What is being recorded is in the engine: the app goes on, and the error is kept for diagnosis.
            e.Handled = true;
            Storage.Write("last-ui-error.txt", $"{DateTimeOffset.UtcNow:O}\n{e.Exception}\n");
        };
    }

    DevyatState State => services.State;
    PanelWindow Panel => panel ??= new PanelWindow(services, notes, this);

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        try { Start(); }
        catch (Exception error)
        {
            // Without an icon nor a window it would stay open where nobody sees it.
            Program.Failed(error);
            tray?.Dispose();
            Environment.Exit(1);
        }
    }

    void Start()
    {
        // Closing the last window does not close devyat: it lives in the notification area.
        DispatcherShutdownMode = DispatcherShutdownMode.OnExplicitShutdown;
        var dispatcher = DispatcherQueue.GetForCurrentThread();
        void Post(Action action) => dispatcher.TryEnqueue(() => action());

        ThemeService.Current.Install(Resources, ThemePreferences.For(BaseColor));
        if (Storage.IsQa && ThemeSkinInfo.FromId(Program.RequestedSkin) is { } skin)
            ThemeService.Current.Update(ThemeService.Current.Preferences.WithSkin(skin));
        ThemeService.Current.Follow(dispatcher);
        // Before anything else opens, so that a click with devyat closed arrives.
        Notifier.Install(target => Post(() => Arrive(new Arrival.Notice(target))));

        var paths = DevyatPaths.Current();
        var host = new EngineHost(paths, options: new EngineHostOptions { AppVersion = Version, IsHidden = Program.Arrival is Arrival.Background });
        services = new AppServices
        {
            Paths = paths, Host = host, State = new DevyatState(Post), Dispatcher = dispatcher,
            Levels = new LevelsFeed(host.Client, Post), HotKeys = new GlobalHotKeys(Post), Shell = this,
        };
        Sounds.Install(State);
        notes = new RecentNotes(services);
        ticking = dispatcher.CreateTimer();
        ticking.Interval = TimeSpan.FromMilliseconds(250);
        ticking.Tick += (_, _) => State.Tick();

        State.PropertyChanged += OnState;
        State.Happened += OnHappened;
        host.StatusChanged += status => Post(() => OnStatus(status));
        host.Crashed += crash => Post(() => OnCrash(crash));
        services.HotKeys.Pressed += OnPressed;
        services.HotKeys.Released += OnReleased;
        AppInstance.GetCurrent().Activated += (_, e) =>
        {
            // Read here: what it brings belongs to the process that is closing.
            var arrival = Activation.Read(e, []);
            Post(() => Arrive(arrival));
        };

        messages = new MessageWindow();
        sessionEnd = new SessionEnd(messages)
        {
            IsWorking = () => IsSaving,
            Save = Quit,
            Finish = async limit => await host.StopAsync(limit).ConfigureAwait(false),
        };
        // QA shows its windows without touching the person's notification area, shortcuts, sounds nor notices.
        if (!Storage.IsQa)
        {
            tray = new TrayIcon(messages, State);
            tray.Clicked += OnTrayClick;
            tray.MenuAsked += (x, y) =>
            {
                if (!isLeaving) TrayMenu.Show(services, notes, this, messages.Handle, x, y);
            };
            State.ShowShortcuts(services.HotKeys.Apply(), DevyatShortcuts.Record.Text);
        }
        overlays = new OverlayManager(services);

        // Before the engine starts: its first state is not lost.
        attached = State.Attach(host);
        _ = StartEngineAsync(host);
        isArriving = true;
        Open(Program.Arrival);
        isArriving = false;
        // The suite's agent: an older one is updated, and without one Configuración offers it.
        SuiteServices.Of(services).Start();
        Updates.Look(State);
    }

    /// <summary>What the project says, for the engine's log and «Acerca de».</summary>
    internal static string Version { get; } =
        typeof(App).Assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion.Split('+')[0] ?? "";

    async Task StartEngineAsync(EngineHost host)
    {
        try { await host.StartAsync(); }
        catch (OperationCanceledException) { }
        catch (EngineException)
        {
            // Why is in the state, until one answers. Whoever opened devyat by hand should see it now.
            if (!isLeaving && Program.Arrival is not (Arrival.AtLogin or Arrival.Background)) OpenPanel();
        }
    }

    // What opens it

    /// <summary>The first arrival. By hand, it shows Configuración; before anything was recorded, its panel. As the Mac's.</summary>
    void Open(Arrival arrival)
    {
        if (Storage.IsQa && Environment.GetEnvironmentVariable("DEVYAT_QA_OPEN") is { Length: > 0 } asked)
        {
            OpenForQa(asked);
            return;
        }
        if (arrival is Arrival.AtLogin or Arrival.Background) return;
        Arrive(arrival);
    }

    /// <summary>Another launch, a link or a notice with devyat open. A plain one shows Configuración, as the Mac's.</summary>
    void Arrive(Arrival arrival)
    {
        if (isLeaving) return;
        switch (arrival)
        {
            case Arrival.AtLogin or Arrival.Background: break;
            case Arrival.Panel: OpenPanel(); break;
            case Arrival.Page page: OpenSettings(page.Key); break;
            case Arrival.Notice notice when SessionNotices.Folder(notice.Target) is { } folder: Reveal(folder); break;
            // One of the panel, or a session that is not there any more.
            case Arrival.Notice: OpenPanel(); break;
            default: Introduce(); break;
        }
    }

    /// <summary>
    /// Somebody opened devyat. The first time, the panel with what to record: Configuración would be a wall of options. Whether
    /// it is, the engine knows; without one, <see cref="StartEngineAsync"/> shows why.
    /// </summary>
    void Introduce()
    {
        if (isArriving && !State.IsConnected)
        {
            WhenConnected(() => { if (!isLeaving && panel?.IsOpen != true) Introduce(); });
            return;
        }
        if (State.IsConnected && State.LastSession is null) OpenPanel();
        else OpenSettings();
    }

    void OpenForQa(string asked)
    {
        switch (asked)
        {
            case "panel": OpenPanel(); break;
            case "about": ShowAbout(); break;
            case "scene": WhenConnected(ToggleSceneWindow); break;
            case "note": WhenConnected(ToggleNote); break;
            case "record": WhenConnected(() => TogglePrimary(ActionSources.Menu)); break;
            case "record-short": WhenConnected(RecordShort); break;
            case "record-note": WhenConnected(() => RecordWithNote(outlives: false)); break;
            case "record-note-after": WhenConnected(() => RecordWithNote(outlives: true)); break;
            default: OpenSettings(SettingsPages.Find(asked)?.Key); break;
        }
    }

    /// <summary>Five seconds, and the panel with what was saved.</summary>
    async void RecordShort()
    {
        TogglePrimary(ActionSources.Menu);
        while (State.Phase != RecordingPhase.Recording)
        {
            if (State.Message.Error is not null) return;
            await Task.Delay(200);
        }
        await Task.Delay(1000);
        OpenPanel();
        await Task.Delay(4000);
        TogglePrimary(ActionSources.Menu);
    }

    /// <summary>
    /// A note in the middle of a recording, to see it in the video. Or one that goes on for three seconds after the
    /// recording stops.
    /// </summary>
    async void RecordWithNote(bool outlives)
    {
        TogglePrimary(ActionSources.Menu);
        while (State.Phase != RecordingPhase.Recording)
        {
            if (State.Message.Error is not null) return;
            await Task.Delay(200);
        }
        await Task.Delay(1000);
        ToggleNote();
        await Task.Delay(4000);
        if (outlives) TogglePrimary(ActionSources.Menu);
        else ToggleNote();
        await Task.Delay(3000);
        if (outlives) ToggleNote();
        else TogglePrimary(ActionSources.Menu);
    }

    void WhenConnected(Action action)
    {
        if (State.IsConnected) { action(); return; }
        State.PropertyChanged += Wait;
        void Wait(object? sender, PropertyChangedEventArgs change)
        {
            if (change.PropertyName != nameof(DevyatState.IsConnected) || !State.IsConnected) return;
            State.PropertyChanged -= Wait;
            action();
        }
    }

    // What the engine says

    void OnState(object? sender, PropertyChangedEventArgs change)
    {
        switch (change.PropertyName)
        {
            case nameof(DevyatState.IsBusy):
                if (State.IsBusy)
                {
                    ticking.Start();
                    isFirstSession = State.LastSession is null;
                    // What records is not the panel: it goes away as it starts, as the Mac's.
                    panel?.Hide();
                }
                else ticking.Stop();
                break;
            case nameof(DevyatState.Notes):
                if (State.IsCapturingNote) isNoteStarting = false;
                break;
            case nameof(DevyatState.Recording):
                // The shortcut asks for a second press when there is little space, and says it only in the panel. A controller
                // says it with its light: it is played with another app in front.
                var isConfirming = State.Recording.ConfirmingLowSpace;
                if (isConfirming && !wasConfirmingLowSpace && State.Recording.ConfirmingSource != ActionSources.Midi) OpenPanel();
                wasConfirmingLowSpace = isConfirming;
                break;
            case nameof(DevyatState.Unfinished):
                TellUnfinished();
                break;
            case nameof(DevyatState.Message):
                TellProblem();
                break;
            case nameof(DevyatState.IsConnected):
                isFollowing = State.IsConnected;
                break;
        }
    }

    /// <summary>
    /// A recording can be asked for with a key or a pad, with nothing of devyat on screen: what stopped it is shown, without
    /// taking the keyboard.
    /// </summary>
    void TellProblem()
    {
        var isNew = State.Message.Error is { } error && error != toldError;
        toldError = State.Message.Error;
        if (isNew && isFollowing && !State.IsBusy && !Win32.AppInFront()) PresentPanel();
    }

    void OnHappened(EngineEvent one)
    {
        switch (one.Type)
        {
            case EngineEvent.Sound:
                Sounds.Play(one.Cue);
                break;
            case EngineEvent.Saved:
                if (SessionNotices.From(one) is { } notice) Notifier.Show(notice);
                if (one.Reveal && one.Path is { Length: > 0 } path && !isLeaving && !sessionEnd.IsEnding) Reveal(path);
                // The first one is shown, so it is known where it went; so is any that ended badly.
                if ((isFirstSession || one.Failed) && !Win32.AppInFront()) PresentPanel();
                break;
            case EngineEvent.Open:
                OpenSettings(one.Page);
                break;
        }
    }

    /// <summary>Each engine starts without the shortcuts, and it needs them to leave them out of what is typed.</summary>
    void OnStatus(EngineHostStatus status)
    {
        if (status.Phase == EngineHostPhase.Running && services.HotKeys.Active is { Count: > 0 } chords)
            services.Run(client => client.HotKeysSetAsync(chords));
    }

    void OnCrash(EngineCrash crash)
    {
        isNoteStarting = false;
        if (!crash.WasRecording || isLeaving) return;
        // It is over, so no setting quiets it.
        Sounds.Play("recording_failed");
        if (crash.SessionPath is { Length: > 0 } path)
        {
            // This one is already told.
            Storage.Write(UnfinishedFile, string.Join('\n', SeenUnfinished().Append(path).Distinct()));
            Notifier.Show("La grabación se cortó", DevyatText.Crash(crash), SessionNotices.Saved(path, true, "").Id);
        }
        else Notifier.Show("La grabación se cortó", DevyatText.Crash(crash), Notifier.Panel);
    }

    static string[] SeenUnfinished() => Storage.Read(UnfinishedFile)?.Split('\n', StringSplitOptions.RemoveEmptyEntries) ?? [];

    /// <summary>A notice for the sessions that were cut, once for each: they stay in the panel until somebody looks at them.</summary>
    void TellUnfinished()
    {
        var found = State.Unfinished;
        if (State.IsBusy || !State.IsConnected) return;
        var isNew = found.Except(SeenUnfinished(), StringComparer.OrdinalIgnoreCase).Any();
        if (!isNew) return;
        Storage.Write(UnfinishedFile, string.Join('\n', found));
        Notifier.Show(found.Count == 1 ? "Hay una sesión incompleta" : $"Hay {found.Count} sesiones incompletas",
            found.Count == 1 ? "Se cortó antes de terminar. Ábrela desde el panel de devyat para revisarla."
                : "Se cortaron antes de terminar. Ábrelas desde el panel de devyat para revisarlas.", Notifier.Panel);
    }

    // The icon and the shortcuts

    void OnTrayClick()
    {
        if (isQuitting) return;
        switch (State.Phase)
        {
            case RecordingPhase.Recording:
                stoppedAt = GlobalHotKeys.Now;
                // Where the icon is, so that the click that stops it does not stay at the end of the video.
                Primary(client => client.RecordingStopAsync(tray?.Bounds));
                break;
            case RecordingPhase.Countdown:
                stoppedAt = GlobalHotKeys.Now;
                Primary(client => client.RecordingCancelCountdownAsync());
                break;
            default:
                if (stoppedAt == TimeSpan.MinValue || GlobalHotKeys.Now - stoppedAt > SameGesture) Panel.Toggle(tray?.Bounds);
                break;
        }
    }

    void OnPressed(string action, TimeSpan at)
    {
        switch (action)
        {
            case DevyatActions.ToggleRecording: TogglePrimary(ActionSources.Keyboard); break;
            case DevyatActions.CaptureNote: Note(gesture.Press(IsCapturing, at)); break;
            case DevyatActions.SceneWindow: ToggleSceneWindow(); break;
        }
    }

    void OnReleased(string action, TimeSpan at)
    {
        if (action == DevyatActions.CaptureNote) Note(gesture.Release(IsCapturing, at));
    }

    /// <summary>Something would be cut if devyat closed now.</summary>
    bool IsSaving => State.IsBusy || State.Notes.Phase is NotePhase.Capturing or NotePhase.Saving;

    bool IsCapturing => State.IsCapturingNote || isNoteStarting;

    void Note(NoteStep step)
    {
        if (step == NoteStep.None || isQuitting) return;
        if (step == NoteStep.Start) isNoteStarting = true;
        noteTurn = After(noteTurn);
        async Task After(Task before)
        {
            await before;
            try
            {
                if (step == NoteStep.Start) await services.Client.NoteToggleAsync(NoteTriggers.HotKey);
                else
                {
                    await services.Client.NoteStopAsync();
                    isNoteStarting = false;
                }
            }
            catch (OperationCanceledException) { isNoteStarting = false; }
            catch (EngineException error)
            {
                isNoteStarting = false;
                Fail(error);
            }
        }
    }

    // ITrayActions

    public void AddMarker() => services.Run(client => client.MarkerAddAsync(ActionSources.Menu));

    public async void ToggleNote()
    {
        try
        {
            if (State.IsCapturingNote) await services.Client.NoteStopAsync();
            else await services.Client.NoteToggleAsync(NoteTriggers.Menu);
        }
        catch (OperationCanceledException) { }
        catch (EngineException error) { Fail(error); }
    }

    public async void ToggleSceneWindow()
    {
        try { await services.Client.SceneWindowAsync(!State.Scene.WindowOpen); }
        catch (OperationCanceledException) { }
        catch (EngineException error) { Fail(error); }
    }

    public async void DeleteNote(VoiceNote note)
    {
        if (!await Panel.ConfirmDeleteAsync()) return;
        try
        {
            await services.Client.NoteDeleteAsync(note.Id);
            services.TellNotesChanged();
        }
        catch (OperationCanceledException) { }
        catch (EngineException error) { Fail(error); }
    }

    public void ShowAbout() => Panel.ShowAbout();

    // IShell

    public void OpenSettings(string? page = null)
    {
        if (isLeaving) return;
        panel?.Hide();
        SettingsWindow.Show(services, page);
    }

    public void OpenPanel()
    {
        if (!isLeaving) Panel.Show(tray?.Bounds);
    }

    /// <summary>Beside the icon without taking the keyboard: nobody asked for it.</summary>
    void PresentPanel()
    {
        if (!isLeaving && !isQuitting && !sessionEnd.IsEnding) Panel.Show(tray?.Bounds, isQuiet: true);
    }

    public async void PickRegion()
    {
        if (State.IsBusy || isQuitting) return;
        // The panel steps aside meanwhile, and comes back.
        var wasOpen = panel?.IsOpen == true;
        panel?.Hide();
        try { await RegionPicker.PickAsync(services); }
        catch (OperationCanceledException) { }
        catch (EngineException error) { Fail(error); }
        if (wasOpen) OpenPanel();
    }

    public void TogglePrimary(string source)
    {
        // The engine decides with its own state, and never fails: with little space it says so and waits for another press.
        if (source == ActionSources.Keyboard) Primary(client => client.RecordingToggleAsync(source));
        else switch (State.Primary)
        {
            case PrimaryAction.Start: Primary(StartAsync); break;
            case PrimaryAction.CancelCountdown: Primary(client => client.RecordingCancelCountdownAsync()); break;
            case PrimaryAction.Stop: Primary(client => client.RecordingStopAsync()); break;
        }
    }

    async Task StartAsync(EngineClient client)
    {
        try { await client.RecordingStartAsync(); }
        catch (EngineException error) when (LowSpace.From(error) is { } space)
        {
            if (await Panel.ConfirmLowSpaceAsync(tray?.Bounds, space)) await client.RecordingStartAsync(lowSpaceConfirmed: true);
        }
    }

    /// <summary>After what was just typed: the project and the preset it uses are the ones on screen.</summary>
    async void Primary(Func<EngineClient, Task> action)
    {
        if (isQuitting) return;
        try
        {
            await FlushAsync();
            await action(services.Client);
        }
        catch (OperationCanceledException) { }
        catch (EngineException error) { Fail(error); }
    }

    async Task FlushAsync()
    {
        await PresetEditor.Of(services).FlushAsync();
        if (panel is not null) await panel.FlushAsync();
    }

    /// <summary>An error of the icon or of a shortcut has no window that shows it: the panel does.</summary>
    void Fail(EngineException error)
    {
        State.ShowError(error);
        if (!Win32.AppInFront()) OpenPanel();
    }

    public void Reveal(string path) => RevealAll([path]);

    public void RevealAll(IReadOnlyList<string> paths)
    {
        if (Explorer.Reveal(paths)) return;
        State.ShowError("Esa carpeta ya no está donde quedó, o su disco no está conectado.");
        if (!Win32.AppInFront()) OpenPanel();
    }

    // The end

    /// <summary>
    /// «Salir», as the Mac: a countdown is cancelled, and a recording stops and is saved before devyat closes. While it
    /// prepares there is nothing to save nor to cancel yet, so it asks to wait; the end of the Windows session does not.
    /// </summary>
    public async void Quit()
    {
        if (isQuitting) return;
        if (State.Phase == RecordingPhase.Preparing && !sessionEnd.IsEnding)
        {
            State.ShowError("Espera a que termine la preparación antes de salir.");
            OpenPanel();
            return;
        }
        isQuitting = true;
        var isForWindows = sessionEnd.IsEnding;
        try { await SaveAsync(); }
        catch (OperationCanceledException) { }
        catch (EngineException error) when (State.IsRecording && State.IsConnected && !isForWindows)
        {
            // It still records: closing now would hide it.
            isQuitting = false;
            Fail(error);
            return;
        }
        // The engine is asked again as it closes, and it saves whatever it has.
        catch (EngineException) { }
        // The person changed their mind about closing Windows, and what they recorded is already saved.
        if (isForWindows && !sessionEnd.IsEnding)
        {
            sessionEnd.Release();
            isQuitting = false;
            return;
        }
        await LeaveAsync();
    }

    async Task SaveAsync()
    {
        try { await FlushAsync(); }
        catch (EngineException) { }
        if (State.Phase == RecordingPhase.Countdown) await services.Client.RecordingCancelCountdownAsync();
        await noteTurn;
        try { if (State.IsCapturingNote) await services.Client.NoteStopAsync(); }
        // The engine ends the note with the recording, or as it closes.
        catch (EngineException) { }
        var until = GlobalHotKeys.Now + SaveLimit;
        var isAsked = false;
        while (State.IsConnected && IsSaving && GlobalHotKeys.Now < until)
        {
            // It may still be preparing when Windows closes: it stops as soon as it records.
            if (State.IsRecording && !isAsked)
            {
                isAsked = true;
                await services.Client.RecordingStopAsync();
            }
            await Task.Delay(100);
        }
    }

    async Task LeaveAsync()
    {
        isLeaving = true;
        try { await CloseAsync(); }
        catch (Exception error) { Storage.Write("last-ui-error.txt", $"{DateTimeOffset.UtcNow:O}\n{error}\n"); }
        finally { Exit(); }
    }

    async Task CloseAsync()
    {
        ticking.Stop();
        services.HotKeys.Dispose();
        SettingsWindow.CloseIfOpen();
        overlays?.Dispose();
        panel?.Close();
        panel = null;
        // The icon stays until the engine is gone, so that a recording that is still being written is not out of sight.
        await services.Host.StopAsync(TimeSpan.FromSeconds(30));
        attached?.Dispose();
        await services.Host.DisposeAsync();
        tray?.Dispose();
        Notifier.Uninstall();
        Sounds.Uninstall();
        sessionEnd.Release();
        messages.Dispose();
    }
}
