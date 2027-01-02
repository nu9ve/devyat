using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Devyat.Core;

namespace Devyat.Overlays;

/// <summary>
/// The time, at the top of the screen. The pointer goes through it, and it fades when the pointer comes near; only during
/// the countdown it takes clicks, to cancel it.
/// </summary>
internal sealed class ClockOverlay : IDisposable
{
    const double TopRoom = 4;
    static readonly TimeSpan Look = TimeSpan.FromSeconds(0.5);

    readonly AppServices services;
    readonly OverlayWindow window = new("Tiempo de la grabación");
    readonly Grid root = new();
    readonly DispatcherQueueTimer near;
    readonly OverlayDelay goodbye;
    StatusPill pill;
    RecordingStatus? status;
    OverlayDisplay? display;
    bool isLeaving, isNear;

    public ClockOverlay(AppServices services)
    {
        this.services = services;
        window.Content = root;
        goodbye = new(services.Dispatcher);
        near = services.Dispatcher.CreateTimer();
        near.Interval = Look;
        near.Tick += (_, _) => LookForPointer();
        pill = Build();
    }

    public void Show(OverlayDisplay on, RecordingStatus now, bool isCapturing)
    {
        (display, status) = (on, now);
        pill.Update(now);
        var isAsking = now.Phase == RecordingPhase.Countdown;
        window.Place(OverlayPlacement.ClockFrame(on, OverlayUi.TextScale));
        window.SetClickThrough(!isAsking);
        Shape();
        var isNew = !window.IsShown || isLeaving;
        if (!window.TryShow(isCapturing))
        {
            Rest();
            return;
        }
        if (isNew)
        {
            isLeaving = false;
            goodbye.Stop();
            OverlayAnimation.SetScale(pill.Root, new(0.6, 0.6));
            OverlayAnimation.SpringScale(pill.Root, Stretch.None, 0.42, 0.68);
            OverlayAnimation.SetOpacity(pill.Root, OverlayAnimation.Moves ? 0 : 1);
            OverlayAnimation.Fade(pill.Root, 1, 0.2);
        }
        if (isAsking)
        {
            near.Stop();
            SetNear(false);
        }
        else if (!near.IsRunning) near.Start();
    }

    /// <summary>The time went on: only the text changes.</summary>
    public void Update(RecordingStatus now)
    {
        if (!window.IsShown || isLeaving) return;
        status = now;
        pill.Update(now);
    }

    /// <summary>The voice, beside the time.</summary>
    public void Hear(IReadOnlyList<double>? levels) => pill.Hear(levels);

    /// <summary>Over the softened screen of a note.</summary>
    public void Raise() => window.Raise();

    public void Hide()
    {
        if (!window.IsShown || isLeaving) return;
        isLeaving = true;
        near.Stop();
        window.SetClickThrough(true);
        if (!OverlayAnimation.Moves)
        {
            Rest();
            return;
        }
        OverlayAnimation.Fade(pill.Root, 0, 0.25, easesIn: true);
        OverlayAnimation.Scale(pill.Root, new(0.6, 0.6), 0.25, easesIn: true);
        goodbye.Start(TimeSpan.FromMilliseconds(320), Rest);
    }

    /// <summary>Another skin, or other colors.</summary>
    public void Restyle()
    {
        pill.Rest();
        pill = Build();
    }

    public void Dispose()
    {
        near.Stop();
        goodbye.Stop();
        window.Close();
    }

    void Rest()
    {
        isLeaving = false;
        near.Stop();
        goodbye.Stop();
        pill.Rest();
        SetNear(false);
        window.HideNow();
    }

    StatusPill Build()
    {
        var next = new StatusPill(() => services.Run(client => client.RecordingCancelCountdownAsync()));
        next.Root.HorizontalAlignment = HorizontalAlignment.Center;
        next.Root.Margin = new Thickness(0, TopRoom, 0, 0);
        next.Root.SizeChanged += (_, _) => Shape();
        OverlayAnimation.ScaleFromCenter(next.Root);
        root.RequestedTheme = OverlayUi.Theme.ElementTheme;
        root.Children.Clear();
        root.Children.Add(next.Root);
        if (status is { } now && window.IsShown) next.Update(now);
        return next;
    }

    /// <summary>While it takes clicks, only the pill does: around it they go to what is under.</summary>
    void Shape()
    {
        if (display is not { } on || status?.Phase != RecordingPhase.Countdown || pill.Root.ActualWidth <= 0)
        {
            window.SetShape(null);
            return;
        }
        // With room for the spring, which goes a little past its size.
        const double room = 6;
        double scale = on.Frame.Scale, width = pill.Root.ActualWidth + 2 * room, height = pill.Root.ActualHeight + 2 * room;
        var area = new RectD((window.Frame.Width / scale - width) / 2, TopRoom - room, width, height);
        window.SetShape((new RectD(area.X * scale, area.Y * scale, area.Width * scale, area.Height * scale), 0));
    }

    void LookForPointer()
    {
        if (display is not { } on || !window.IsShown) return;
        SetNear(OverlayPlacement.ClockZone(window.Frame, on.Frame.Scale).Contains(OverlayNative.Pointer));
    }

    void SetNear(bool next)
    {
        if (next == isNear) return;
        isNear = next;
        // On the root, since the pill has its own way in and out.
        OverlayAnimation.Fade(root, isNear ? OverlayPlacement.NearOpacity : 1, 0.45);
    }
}
