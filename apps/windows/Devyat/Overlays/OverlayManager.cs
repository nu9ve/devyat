using System.ComponentModel;
using Microsoft.UI.Dispatching;
using Devyat.Core;

namespace Devyat.Overlays;

/// <summary>
/// What devyat shows over the screens: the time or the camera guide while it records, and the bubble of a voice note. It
/// follows the state and decides alone; a window is only made the first time it is needed. On the interface's thread.
/// </summary>
public sealed class OverlayManager : IDisposable
{
    readonly AppServices services;
    ClockOverlay? clock;
    GuideOverlay? guide;
    NoteBubbleOverlay? note;
    readonly WaveBars voice = new(WaveBars.OfRecording, VoiceBars.RecordingTop);
    IDisposable? listening;
    IReadOnlyList<OverlayDisplay> displays = [];
    /// <summary>The preset this recording started with: another can be chosen meanwhile.</summary>
    RecordingPreset? recorded;
    bool isQueued, isStale = true, isGuideDismissed, isDisposed;

    public OverlayManager(AppServices services)
    {
        this.services = services;
        services.State.PropertyChanged += OnState;
        OverlayUi.Theme.Changed += OnTheme;
        EngineDisplays.Changed += OnDisplays;
        Queue();
    }

    DevyatState State => services.State;

    void OnState(object? sender, PropertyChangedEventArgs args)
    {
        switch (args.PropertyName)
        {
            // The time goes on four times a second: only its text.
            case nameof(DevyatState.ShortClock):
                if (clock is null && guide is null) return;
                var status = RecordingStatus.From(State);
                clock?.Update(status);
                guide?.Update(status);
                break;
            case null or "" or nameof(DevyatState.Recording) or nameof(DevyatState.Phase) or nameof(DevyatState.Settings)
                or nameof(DevyatState.Notes) or nameof(DevyatState.Library) or nameof(DevyatState.Preset) or nameof(DevyatState.IsConnected):
                Queue();
                break;
        }
    }

    /// <summary>One look for all that one state changes.</summary>
    void Queue()
    {
        if (isQueued || isDisposed) return;
        isQueued = services.Dispatcher.TryEnqueue(DispatcherQueuePriority.Normal, () =>
        {
            isQueued = false;
            if (!isDisposed) Refresh();
        });
    }

    void OnTheme(bool skinChanged)
    {
        clock?.Restyle();
        guide?.Restyle();
        note?.Restyle();
    }

    void OnDisplays()
    {
        if (isDisposed) return;
        isStale = true;
        note?.Relocate(Displays());
        Refresh();
    }

    IReadOnlyList<OverlayDisplay> Displays()
    {
        if (!isStale) return displays;
        isStale = false;
        // For the next look: this one does not wait.
        if (State.IsConnected) _ = EngineDisplays.LearnAsync(services.Client);
        return displays = EngineDisplays.Now();
    }

    void Refresh()
    {
        ShowRecording();
        ShowNote();
    }

    void ShowRecording()
    {
        var phase = State.Phase;
        if (phase == RecordingPhase.Idle)
        {
            // The next one looks at the displays again.
            (isGuideDismissed, isStale, recorded) = (false, true, null);
        }
        else recorded ??= State.Preset;
        if (phase != RecordingPhase.Recording) guide?.EndSession();
        var preset = recorded ?? State.Preset;
        var kind = RecordingPlan.Kind(phase, State.Settings.Overlay, preset.CaptureMode, isGuideDismissed);
        var area = kind == RecordingOverlayKind.Guide ? RecordedArea.Of(preset, State.Recording.Screen, Displays()) : null;
        // Without its display there is nothing to put the guide on; the time still is.
        if (kind == RecordingOverlayKind.Guide && area is null) kind = RecordingOverlayKind.Clock;
        var status = RecordingStatus.From(State);
        var isCapturing = OverlayCapture.IsCapturing(phase);

        if (kind == RecordingOverlayKind.Guide)
        {
            if (guide is null)
            {
                guide = new(services);
                guide.Dismissed += () => isGuideDismissed = true;
            }
            guide.Show(area!, status, isCapturing);
        }
        else guide?.Hide();

        if (kind == RecordingOverlayKind.Clock && ClockDisplay(preset) is { } display)
            (clock ??= new(services)).Show(display, status, isCapturing);
        else clock?.Hide();
        Listen(kind != RecordingOverlayKind.None && phase == RecordingPhase.Recording && preset.MicrophoneEnabled);
    }

    /// <summary>The level of the voice, only while there is something to draw it on.</summary>
    void Listen(bool on)
    {
        if (on == listening is not null) return;
        if (on)
        {
            listening = services.Levels.Subscribe(now =>
            {
                voice.Push(now.MicrophoneDb);
                clock?.Hear(voice.Values);
                guide?.Hear(voice.Values);
            });
            return;
        }
        listening?.Dispose();
        listening = null;
        voice.Clear();
        clock?.Hear(null);
        guide?.Hear(null);
    }

    /// <summary>The display that is recorded, or the one with the window that is.</summary>
    OverlayDisplay? ClockDisplay(RecordingPreset preset)
    {
        var all = Displays();
        if (State.Recording.Screen is { Bounds.IsEmpty: false } screen)
            return all.FirstOrDefault(one => one.Id == screen.DisplayId) ?? DisplayChoice.At(all, screen.Bounds.Center);
        if (preset.CaptureMode == CaptureMode.Window)
            return DisplayChoice.At(all, OverlayNative.WindowCenter(preset.WindowTitle) ?? OverlayNative.Pointer);
        return DisplayChoice.ById(all, preset.DisplayId) ?? DisplayChoice.At(all, OverlayNative.Pointer);
    }

    void ShowNote()
    {
        if (note is null)
        {
            // The first note does not wait for the wave to compile.
            if (State.IsConnected && State.Settings is { NotesBubble: true, NotesBlur: true }) _ = SweepShader.CodeAsync();
            if (State.Notes.Phase == NotePhase.Idle) return;
            note = new(services);
            // The time and the guide of the recording stay in view.
            note.CoversScreen += () =>
            {
                clock?.Raise();
                guide?.Raise();
            };
        }
        note.Refresh();
    }

    public void Dispose()
    {
        if (isDisposed) return;
        isDisposed = true;
        listening?.Dispose();
        services.State.PropertyChanged -= OnState;
        OverlayUi.Theme.Changed -= OnTheme;
        guide?.EndSession();
        clock?.Dispose();
        guide?.Dispose();
        note?.Dispose();
        EngineDisplays.Changed -= OnDisplays;
        EngineDisplays.Close();
    }
}
