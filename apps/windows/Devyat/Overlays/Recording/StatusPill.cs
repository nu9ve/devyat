using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;
using Nu9ve.WinUI.Controls;
using Devyat.Core;

namespace Devyat.Overlays;

/// <summary>What the recording is doing, for the clock and the guide: the phase, the time, the voice, the markers and a warning.</summary>
internal sealed class StatusPill
{
    readonly Ellipse beat = new() { Width = 10, Height = 10, VerticalAlignment = VerticalAlignment.Center };
    readonly FontIcon record = OverlayUi.Icon(OverlayUi.Record, 14, "danger"), waiting = OverlayUi.Icon(OverlayUi.Hourglass, 14),
        warning = OverlayUi.Icon(OverlayUi.Warning, 13, "warning");
    readonly TextBlock text = OverlayUi.Text("", 15, isStrong: true), markers = OverlayUi.Text("", 12, isStrong: true, role: "muted");
    readonly NuButton cancel;
    /// <summary>That the microphone hears: a flat line is silence. Made the first time there is a level.</summary>
    readonly ContentControl voice = new() { IsTabStop = false, Visibility = Visibility.Collapsed };
    readonly double room;
    RecordingStatus? status;
    int bars;
    bool beats, hears, isHeard;

    /// <param name="onCancel">Cancels the countdown.</param>
    /// <param name="room">The width there is for it, in points.</param>
    public StatusPill(Action onCancel, double room = double.PositiveInfinity)
    {
        this.room = room;
        cancel = OverlayUi.Command("Cancelar", onCancel);
        AutomationProperties.SetHelpText(cancel, "No empieza a grabar");
        beat.Fill = OverlayUi.Role("danger");
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        foreach (UIElement piece in new UIElement[] { beat, record, waiting, text, voice, markers, warning, cancel }) row.Children.Add(piece);
        // The pill says it all in one sentence.
        foreach (UIElement piece in new UIElement[] { beat, record, waiting, text, voice, markers, warning }) OverlayUi.Silent(piece);
        Root = OverlayUi.Capsule(row, new Thickness(14, 6, 14, 6));
        Root.HorizontalAlignment = HorizontalAlignment.Left;
        Root.VerticalAlignment = VerticalAlignment.Top;
    }

    public NuSurface Root { get; }

    /// <summary>The voice while it records; null without a microphone.</summary>
    public void Hear(IReadOnlyList<double>? levels)
    {
        var before = (hears, isHeard);
        (hears, isHeard) = (levels is not null, levels?.Any(level => level > 0.1) == true);
        ShowVoice();
        if (levels is not null && voice.Content is Waveform wave) wave.Show(levels);
        if (before != (hears, isHeard)) Name();
    }

    void ShowVoice()
    {
        var next = hears && status is { Phase: RecordingPhase.Recording } now ? RecordingPlan.WaveBarsIn(room, now) : 0;
        if (next == bars) return;
        bars = next;
        Show(voice, bars > 0);
        if (bars == 0) { voice.Content = null; return; }
        var wave = new Waveform(bars, 18) { Width = bars * RecordingPlan.WaveBarWidth };
        wave.Paint(isLive: true);
        voice.Content = wave;
    }

    void Name()
    {
        if (status is not { } now) return;
        var words = hears && now.Phase == RecordingPhase.Recording ? $". Micrófono: {(isHeard ? "se oye" : "en silencio")}" : "";
        AutomationProperties.SetName(Root, now.SpokenText + words);
    }

    public void Update(RecordingStatus status)
    {
        this.status = status;
        ShowVoice();
        var isRecording = status.Phase is RecordingPhase.Recording or RecordingPhase.Idle;
        Show(beat, isRecording);
        Show(record, status.Phase is RecordingPhase.Countdown or RecordingPhase.Preparing);
        record.Opacity = status.Phase == RecordingPhase.Preparing ? 0.6 : 1;
        Show(waiting, status.Phase == RecordingPhase.Stopping);
        Show(cancel, status.Phase == RecordingPhase.Countdown);
        Show(markers, isRecording && status.Markers > 0);
        Show(warning, isRecording && status.Warning is not null);
        text.Text = status.Text;
        markers.Text = $"◆ {status.Markers}";
        Name();
        if (beats == isRecording) return;
        beats = isRecording;
        OverlayAnimation.Pulse(beat, 0.35, 1, beats);
    }

    /// <summary>Before its window hides: nothing keeps beating.</summary>
    public void Rest()
    {
        beats = false;
        OverlayAnimation.Pulse(beat, 0.35, 1, false);
    }

    static void Show(UIElement element, bool on) => element.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
}
