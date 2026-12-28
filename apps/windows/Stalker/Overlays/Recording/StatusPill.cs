using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;
using Nu9ve.WinUI.Controls;
using Stalker.Core;

namespace Stalker.Overlays;

/// <summary>What the recording is doing, for the clock and the guide: the phase, the time, the markers and a warning.</summary>
internal sealed class StatusPill
{
    readonly Ellipse beat = new() { Width = 10, Height = 10, VerticalAlignment = VerticalAlignment.Center };
    readonly FontIcon record = OverlayUi.Icon(OverlayUi.Record, 14, "danger"), waiting = OverlayUi.Icon(OverlayUi.Hourglass, 14),
        warning = OverlayUi.Icon(OverlayUi.Warning, 13, "warning");
    readonly TextBlock text = OverlayUi.Text("", 15, isStrong: true), markers = OverlayUi.Text("", 12, isStrong: true, role: "muted");
    readonly NuButton cancel;
    bool beats;

    /// <param name="onCancel">Cancels the countdown.</param>
    public StatusPill(Action onCancel)
    {
        cancel = OverlayUi.Command("Cancelar", onCancel);
        AutomationProperties.SetHelpText(cancel, "No empieza a grabar");
        beat.Fill = OverlayUi.Role("danger");
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        foreach (UIElement piece in new UIElement[] { beat, record, waiting, text, markers, warning, cancel }) row.Children.Add(piece);
        // The pill says it all in one sentence.
        foreach (UIElement piece in new UIElement[] { beat, record, waiting, text, markers, warning }) OverlayUi.Silent(piece);
        Root = OverlayUi.Capsule(row, new Thickness(14, 6, 14, 6));
        Root.HorizontalAlignment = HorizontalAlignment.Left;
        Root.VerticalAlignment = VerticalAlignment.Top;
    }

    public NuSurface Root { get; }

    public void Update(RecordingStatus status)
    {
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
        AutomationProperties.SetName(Root, status.SpokenText);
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
