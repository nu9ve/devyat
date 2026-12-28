using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Stalker.Platform;
using Stalker.Settings;
using System.ComponentModel;

namespace Stalker.IconPanel;

/// <summary>
/// What the panel shows, the Mac's in its order (<c>RecorderMenu</c> of <c>Views.swift</c>): the state and the main button,
/// what is going to be recorded, the project, the messages, the notes and the way to the rest. It reads
/// <see cref="StalkerState"/> while it is on screen and holds nothing of its own but what somebody is typing.
/// </summary>
sealed class PanelView
{
    /// <summary>The names of the projects come from nüün, which takes its time.</summary>
    static readonly TimeSpan ProjectsAge = TimeSpan.FromMinutes(5);
    static TimeSpan? projectsAskedAt;

    readonly AppServices services;
    readonly RecentNotes notes;
    readonly PresetEditor editor;
    readonly SourcesList sources;

    readonly FontIcon phaseIcon = UI.Icon("\uE7C8", 16);
    readonly TextBlock phase = UI.Text("", TextRole.Heading, 15);
    readonly TextBlock clock = UI.Text("", TextRole.Heading, 15);
    readonly ComboBox presets = new() { HorizontalAlignment = HorizontalAlignment.Stretch };
    readonly TextBlock source = UI.Text("", TextRole.Muted, 13);
    readonly ProjectFields project;
    readonly CheckBox systemAudio = new() { Content = "Audio de la computadora", MinHeight = 0 };
    readonly TextBlock systemAudioDetail = UI.Text("", TextRole.Muted, 12);
    readonly CheckBox microphone = new() { MinHeight = 0 };
    readonly ComboBox devices = new() { HorizontalAlignment = HorizontalAlignment.Stretch };
    readonly TextBlock voice = UI.Text("", TextRole.Muted, 12);
    readonly TextBlock input = UI.Text("", TextRole.Muted, 12);
    readonly LevelRow voiceLevel = new("Voz");
    readonly LevelRow systemLevel = new("Computadora");
    readonly StackPanel levels;
    readonly StackPanel issues = UI.Column(6);
    readonly NuBanner error = new() { Role = BannerRole.Danger, CanClose = true, Visibility = Visibility.Collapsed };
    readonly NuBanner notice = new() { Role = BannerRole.Info, CanClose = true, Visibility = Visibility.Collapsed };
    readonly NuButton reset;
    readonly NuButton start;
    readonly NuButton stop;
    readonly NuButton marker;
    readonly TextBlock hint = UI.Text("", TextRole.Muted, 12);
    readonly FontIcon spaceIcon = UI.Icon("\uEDA2", 12, "muted");
    readonly TextBlock space = UI.Text("", TextRole.Muted, 12);
    readonly FrameworkElement spaceRow;
    readonly NotesSection notesSection;
    readonly NuButton reveal;
    readonly NuButton unfinished;

    IDisposable? listening;
    IReadOnlyList<string> shownIssues = [];
    string shownPresets = "", shownDevices = "";
    bool isOnScreen, isWriting, isQueued;

    public PanelView(AppServices services, RecentNotes notes, ITrayActions actions, Action askRetitle)
    {
        this.services = services;
        this.notes = notes;
        editor = PresetEditor.Of(services);
        sources = SourcesList.Of(services);
        project = new ProjectFields(services, askRetitle);
        notesSection = new NotesSection(services, notes, actions);
        var shell = services.Shell;

        phase.TextWrapping = clock.TextWrapping = TextWrapping.NoWrap;
        AutomationProperties.SetLiveSetting(phase, AutomationLiveSetting.Polite);
        Named(presets, "Preset");
        presets.SelectionChanged += (_, _) =>
        {
            if (!isWriting && presets.SelectedItem is ComboBoxItem { Tag: string id } && id != services.State.Library.SelectedPresetId)
                editor.Then(client => client.PresetSelectAsync(id));
        };
        source.MaxLines = systemAudioDetail.MaxLines = 2;
        source.TextTrimming = systemAudioDetail.TextTrimming = TextTrimming.CharacterEllipsis;
        Named(systemAudio, "Audio de la computadora");
        systemAudio.Click += (_, _) => editor.Edit(preset => preset with { SystemAudioEnabled = systemAudio.IsChecked == true });
        microphone.Click += (_, _) => editor.Edit(preset => preset with { MicrophoneEnabled = microphone.IsChecked == true });
        Named(devices, "Micrófono");
        devices.SelectionChanged += (_, _) =>
        {
            if (isWriting || devices.SelectedItem is not ComboBoxItem { Tag: string id }) return;
            var chosen = id.Length == 0 ? null : id;
            if (chosen != editor.Preset.MicrophoneId) editor.Edit(preset => preset with { MicrophoneId = chosen });
        };
        foreach (Control one in new Control[] { presets, systemAudio, microphone, devices }) one.FontFamily = ThemeService.Current.UiFont;

        levels = UI.Column(6, voiceLevel.Root, systemLevel.Root);
        error.Closed += (_, _) => Dismiss(isError: true);
        error.ActionInvoked += (_, _) => services.Host.RetryNow();
        notice.Closed += (_, _) => Dismiss(isError: false);
        reset = UI.Button("Restablecer presets conservando copia", () => services.Run(client => client.LibraryResetPresetsAsync()));
        start = Wide(UI.Button("Iniciar grabación", () => shell.TogglePrimary(ActionSources.Panel), prominent: true));
        stop = Wide(UI.Button("Detener y guardar", () => shell.TogglePrimary(ActionSources.Panel), destructive: true));
        marker = Wide(UI.Button("Poner marcador", () => services.Run(client => client.MarkerAddAsync(ActionSources.Panel))));
        space.TextWrapping = TextWrapping.NoWrap;
        space.TextTrimming = TextTrimming.CharacterEllipsis;
        spaceRow = UI.Columns((spaceIcon, GridLength.Auto), (space, new GridLength(1, GridUnitType.Star)));
        ((Grid)spaceRow).ColumnSpacing = 6;
        reveal = UI.Button("Mostrar sesión", () => shell.Reveal(services.State.LastSession?.Path ?? ""));
        reveal.HorizontalAlignment = HorizontalAlignment.Right;
        unfinished = Wide(UI.Button("Revisar sesiones incompletas…", RevealUnfinished));

        clock.HorizontalAlignment = HorizontalAlignment.Right;
        Root = UI.Column(12,
            UI.Columns((UI.Row(8, phaseIcon, phase), new GridLength(1, GridUnitType.Star)), (clock, GridLength.Auto)),
            UI.Column(6, presets, source),
            project.Root,
            UI.Column(6, systemAudio, systemAudioDetail, microphone, devices, voice, input),
            levels, issues, error, notice, reset,
            UI.Column(6, start, stop, marker, hint, spaceRow),
            UI.Rule(),
            notesSection.Root,
            UI.Rule(),
            UI.Columns((UI.Button("Configuración…", () => shell.OpenSettings()), GridLength.Auto), (reveal, new GridLength(1, GridUnitType.Star))),
            unfinished,
            UI.Button("Salir de Stalker", shell.Quit));
        Root.Padding = new Thickness(16);
        Update(isOpening: true);
    }

    public StackPanel Root { get; }

    // On screen

    public void Shown()
    {
        if (isOnScreen) return;
        isOnScreen = true;
        services.State.PropertyChanged += OnState;
        editor.Changed += Queue;
        sources.Changed += Queue;
        notes.Changed += notesSection.Fill;
        Update(isOpening: true);
        notesSection.Fill();
        // What may have changed outside while it was closed.
        if (!services.State.IsConnected) return;
        sources.Refresh();
        services.Run(client => client.RecoveryRefreshAsync());
        AskProjects(services);
    }

    /// <summary>Without nüün there are no suggestions, and nobody asked for them: it says nothing.</summary>
    public static async void AskProjects(AppServices services)
    {
        if (projectsAskedAt is { } at && GlobalHotKeys.Now - at < ProjectsAge) return;
        projectsAskedAt = GlobalHotKeys.Now;
        try { await services.Client.ProjectsRefreshAsync(); }
        catch (OperationCanceledException) { }
        catch (Nu9ve.Engine.EngineException) { }
    }

    public void Hidden()
    {
        if (!isOnScreen) return;
        isOnScreen = false;
        services.State.PropertyChanged -= OnState;
        editor.Changed -= Queue;
        sources.Changed -= Queue;
        notes.Changed -= notesSection.Fill;
        Listen(false);
    }

    public Task FlushAsync() => project.FlushAsync();

    /// <summary>The main button, or the first thing that can be used.</summary>
    public void Focus(FocusState how)
    {
        if (start is { Visibility: Visibility.Visible, IsEnabled: true }) start.Focus(how);
        else if (stop is { Visibility: Visibility.Visible, IsEnabled: true }) stop.Focus(how);
        else reveal.Focus(how);
    }

    void OnState(object? sender, PropertyChangedEventArgs change) => Queue();

    /// <summary>One change of the engine notifies many times, and one drawing is enough.</summary>
    void Queue()
    {
        if (isQueued) return;
        isQueued = services.Dispatcher.TryEnqueue(() =>
        {
            isQueued = false;
            if (isOnScreen) Update(isOpening: false);
        });
    }

    void Update(bool isOpening)
    {
        var state = services.State;
        isWriting = true;
        try
        {
            if (phase.Text != state.PhaseText)
            {
                phase.Text = state.PhaseText;
                if (!isOpening) Announce(phase);
            }
            phaseIcon.Foreground = ThemeService.Current.Brush(state.IsRecording ? "danger" : "ink");
            Write(clock, state.PanelClock);
            AutomationProperties.SetName(clock, state.Phase == RecordingPhase.Countdown ? $"Empieza en {state.PanelClock} s" : $"Tiempo grabado: {state.PanelClock}");
            UpdatePreset(state);
            project.Update(isOpening);
            UpdateLevels(state);
            UpdateMessages(state, isOpening);
            UpdateButtons(state);
            notesSection.Update();
        }
        finally { isWriting = false; }
    }

    void UpdatePreset(StalkerState state)
    {
        var library = state.Library;
        var names = string.Join('\n', library.Presets.Select(one => $"{one.Id}\t{one.Name}"));
        if (names != shownPresets)
        {
            shownPresets = names;
            presets.Items.Clear();
            foreach (var one in library.Presets) presets.Items.Add(new ComboBoxItem { Content = one.Name, Tag = one.Id });
        }
        Select(presets, library.SelectedPresetId);
        presets.IsEnabled = editor.CanEdit && presets.Items.Count > 0;
        Write(source, state.SourceText);

        var preset = editor.Preset;
        systemAudio.IsChecked = preset.SystemAudioEnabled;
        Write(systemAudioDetail, preset.SystemAudioEnabled ? state.SystemAudioText : null);
        microphone.IsChecked = preset.MicrophoneEnabled;
        var title = $"Micrófono · {(preset.MicrophonePurpose == MicrophonePurpose.SyncReference ? "referencia de sync" : "voz")}";
        if (microphone.Content as string != title)
        {
            microphone.Content = title;
            Named(microphone, title);
        }
        UpdateDevices(preset);
        Write(voice, preset.MicrophoneEnabled ? state.VoiceText : null);
        Write(input, state.InputText);
        systemAudio.IsEnabled = microphone.IsEnabled = devices.IsEnabled = editor.CanEdit;
    }

    void UpdateDevices(RecordingPreset preset)
    {
        var choices = new List<(string Id, string Name)> { ("", "Predeterminado del sistema") };
        var known = sources.Current.Microphones;
        if (preset.MicrophoneId is { Length: > 0 } saved && known.All(one => one.Id != saved))
            choices.Add((saved, sources.IsLoading ? "Entrada guardada" : "Entrada guardada · no disponible"));
        choices.AddRange(known.Select(one => (one.Id, one.Name)));
        var names = string.Join('\n', choices.Select(one => $"{one.Id}\t{one.Name}"));
        if (names != shownDevices)
        {
            shownDevices = names;
            devices.Items.Clear();
            foreach (var (id, name) in choices) devices.Items.Add(new ComboBoxItem { Content = name, Tag = id });
        }
        Select(devices, preset.MicrophoneId ?? "");
        Show(devices, preset.MicrophoneEnabled);
    }

    void UpdateLevels(StalkerState state)
    {
        var preset = state.Preset;
        Show(voiceLevel.Root, preset.MicrophoneEnabled);
        Show(systemLevel.Root, preset.SystemAudioEnabled);
        voiceLevel.Detail = state.MicrophoneDetail;
        systemLevel.Detail = state.SystemAudioDetail;
        var isMeasuring = state.IsRecording && (preset.MicrophoneEnabled || preset.SystemAudioEnabled);
        Show(levels, isMeasuring);
        Listen(isMeasuring && isOnScreen);
    }

    /// <summary>The engine sends the levels only while somebody looks at them.</summary>
    void Listen(bool on)
    {
        if (on == listening is not null) return;
        if (on)
        {
            listening = services.Levels.Subscribe(now =>
            {
                voiceLevel.Push(now.MicrophoneDb);
                systemLevel.Push(now.SystemDb);
            });
            return;
        }
        listening?.Dispose();
        listening = null;
        voiceLevel.Push(null);
        systemLevel.Push(null);
    }

    void UpdateMessages(StalkerState state, bool isOpening)
    {
        IReadOnlyList<string> found = state.IsBusy ? state.Recording.Issues : [];
        if (!found.SequenceEqual(shownIssues))
        {
            shownIssues = [.. found];
            issues.Children.Clear();
            foreach (var one in found) issues.Children.Add(new NuBanner { Role = BannerRole.Warning, Message = one });
        }
        Show(issues, found.Count > 0);
        error.ActionTitle = !state.IsConnected && services.Host.Status.Phase == EngineHostPhase.Waiting ? "Reintentar" : null;
        Tell(error, state.ErrorText, isOpening);
        Tell(notice, state.NoticeText, isOpening);
        Show(reset, state is { IsConnected: true, Library.Available: false });
    }

    static void Tell(NuBanner banner, string? message, bool isOpening)
    {
        Show(banner, message is not null);
        if (message is null || banner.Message == message) return;
        banner.Message = message;
        if (!isOpening) banner.Announce();
    }

    void Dismiss(bool isError)
    {
        var state = services.State;
        if (isError ? state.DismissError() : state.DismissNotice()) services.Run(client => client.MessageDismissAsync(isError));
    }

    void UpdateButtons(StalkerState state)
    {
        var stops = state.Phase == RecordingPhase.Recording;
        var hadFocus = start.FocusState != FocusState.Unfocused || stop.FocusState != FocusState.Unfocused;
        var shown = stops ? stop : start;
        Show(stop, stops);
        Show(start, !stops);
        Name(shown, state.PrimaryText);
        shown.IsEnabled = state.Primary != PrimaryAction.None;
        if (hadFocus && shown.FocusState == FocusState.Unfocused) shown.Focus(FocusState.Programmatic);
        Show(marker, stops);
        Name(marker, state.MarkerMenuText);
        Write(hint, state.RecordKeys is { } keys ? $"{keys} inicia y detiene · grabando, un clic en el ícono detiene" : "Grabando, un clic en el ícono detiene");
        Show(spaceRow, state.SpaceText is not null);
        if (state.SpaceText is { } text && space.Text != text)
        {
            space.Text = text;
            ToolTipService.SetToolTip(space, text);
        }
        var tone = ThemeService.Current.Brush(state.IsSpaceLow ? "warning" : "muted");
        spaceIcon.Glyph = state.IsSpaceLow ? "\uE7BA" : "\uEDA2";
        spaceIcon.Foreground = space.Foreground = tone;
        AutomationProperties.SetName(space, state.IsSpaceLow ? $"Poco espacio: {space.Text}" : space.Text);
        reveal.IsEnabled = state.LastSession is not null;
        Show(unfinished, state.UnfinishedText is not null);
        if (state.UnfinishedText is { } cut) Name(unfinished, cut);
    }

    void RevealUnfinished()
    {
        if (services.State.Unfinished.Count > 0) services.Shell.RevealAll(services.State.Unfinished);
    }

    // Small things

    static void Select(ComboBox box, string? id)
    {
        var item = box.Items.OfType<ComboBoxItem>().FirstOrDefault(one => one.Tag as string == id);
        if (!ReferenceEquals(box.SelectedItem, item)) box.SelectedItem = item;
    }

    static NuButton Wide(NuButton button)
    {
        button.HorizontalAlignment = HorizontalAlignment.Stretch;
        return button;
    }

    static void Name(NuButton button, string text)
    {
        if (button.Content is not TextBlock label || label.Text == text) return;
        label.Text = text;
        Named(button, text);
        ToolTipService.SetToolTip(button, text);
    }

    static void Named(DependencyObject element, string name) => AutomationProperties.SetName(element, name);

    static void Show(UIElement element, bool isShown) => element.Visibility = isShown ? Visibility.Visible : Visibility.Collapsed;

    /// <summary>The text of a line, which is not there without one.</summary>
    internal static void Write(TextBlock line, string? text)
    {
        if (line.Text != (text ?? "")) line.Text = text ?? "";
        Show(line, !string.IsNullOrEmpty(text));
    }

    static void Announce(UIElement element) =>
        (FrameworkElementAutomationPeer.FromElement(element) ?? FrameworkElementAutomationPeer.CreatePeerForElement(element))?
            .RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
}
