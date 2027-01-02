using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Theme;
using Nu9ve.WinUI.Controls;
using Devyat.Core;

namespace Devyat.IconPanel;

/// <summary>From the countdown until the session is written: the time, what it hears, and how to stop it.</summary>
sealed class RecordingFace
{
    readonly AppServices services;
    readonly TextBlock phase = UI.Text("", TextRole.Muted);
    readonly TextBlock clock = UI.Text("", TextRole.Display, 44);
    readonly LevelRow voice = new("Tu voz"), system = new("Lo que suena");
    readonly StackPanel levels, issues = UI.Column(6);
    readonly PanelButton main, marker;
    readonly Border project = new(), note = new();
    IReadOnlyList<string> shownIssues = [];
    IDisposable? listening;

    public RecordingFace(AppServices services)
    {
        this.services = services;
        AutomationProperties.SetLiveSetting(phase, AutomationLiveSetting.Polite);
        AutomationProperties.SetHeadingLevel(clock, AutomationHeadingLevel.None);
        levels = UI.Column(12, voice.Root, system.Root);
        main = new("Detener y guardar", () => services.Shell.TogglePrimary(ActionSources.Panel), isMain: true);
        marker = new("Marcador", () => services.Run(client => client.MarkerAddAsync(ActionSources.Panel)));
        Root = UI.Column(16, UI.Column(4, phase, clock), levels, issues, main.Root, note, marker.Root, project);
    }

    public StackPanel Root { get; }
    /// <summary>Where the project and the notes go while this face shows.</summary>
    public (Border Project, Border Note) Places => (project, note);
    public Control Main => main.Root;

    public void Update(DevyatState state, bool isShown, bool isOpening)
    {
        if (phase.Text != state.PhaseText)
        {
            phase.Text = state.PhaseText;
            if (isShown && !isOpening) PanelUI.Announce(phase);
        }
        if (clock.Text != state.PanelClock)
        {
            clock.Text = state.PanelClock;
            AutomationProperties.SetName(clock, state.Phase == RecordingPhase.Countdown ? $"Empieza en {state.PanelClock} s" : $"Tiempo grabado: {state.PanelClock}");
        }
        PanelUI.Show(voice.Root, state.Preset.MicrophoneEnabled);
        PanelUI.Show(system.Root, state.Preset.SystemAudioEnabled);
        voice.Waiting = state.Recording.MicrophoneReceived ? null : "Sin señal todavía";
        system.Waiting = state.Recording.SystemAudioReceived ? null : "En silencio";
        PanelUI.Show(levels, state.IsRecording && (state.Preset.MicrophoneEnabled || state.Preset.SystemAudioEnabled));
        Listen(isShown && levels.Visibility == Visibility.Visible);
        UpdateIssues(state.Recording.Issues);

        PanelUI.Show(main.Root, state.Primary is PrimaryAction.Stop or PrimaryAction.CancelCountdown);
        main.Title = state.Primary == PrimaryAction.CancelCountdown ? "Cancelar" : "Detener y guardar";
        main.Keys = state.RecordKeys;
        foreach (var one in new UIElement[] { note, marker.Root, project }) PanelUI.Show(one, state.IsRecording);
        marker.Title = state.Recording.Markers > 0 ? $"Marcador ({state.Recording.Markers})" : "Marcador";
    }

    /// <summary>Out of sight: nobody looks at the levels.</summary>
    public void Rest() => Listen(false);

    void UpdateIssues(IReadOnlyList<string> found)
    {
        PanelUI.Show(issues, found.Count > 0);
        if (found.SequenceEqual(shownIssues)) return;
        shownIssues = [.. found];
        issues.Children.Clear();
        foreach (var one in found) issues.Children.Add(new NuBanner { Role = BannerRole.Warning, Message = one });
    }

    /// <summary>The engine sends the levels only while somebody looks at them.</summary>
    void Listen(bool on)
    {
        if (on == listening is not null) return;
        if (on)
        {
            listening = services.Levels.Subscribe(now =>
            {
                voice.Push(now.MicrophoneDb);
                system.Push(now.SystemDb);
            });
            return;
        }
        listening?.Dispose();
        listening = null;
        voice.Push(null);
        system.Push(null);
    }
}
