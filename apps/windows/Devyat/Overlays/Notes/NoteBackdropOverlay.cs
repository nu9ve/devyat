using Microsoft.Graphics.Canvas;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Devyat.Core;

namespace Devyat.Overlays;

/// <summary>
/// The screen behind a note. A wave leaves the bubble and softens the screen as it goes; when the note ends, another
/// leaves it as it was. Where it cannot (no transparency or animations in Windows, energy saver, no graphics), a flat
/// veil. A click on it ends the note.
/// </summary>
internal sealed class NoteBackdropOverlay : IDisposable
{
    /// <summary>The most a note waits for the picture of the screen: past it, the veil.</summary>
    static readonly TimeSpan PictureWait = TimeSpan.FromMilliseconds(400);
    const double VeilOpacity = 0.55, VeilSeconds = 0.35, FadeSeconds = 0.14, SlowFadeSeconds = 0.3;

    readonly AppServices services;
    readonly OverlayWindow window = new("Fondo de la nota de voz");
    readonly Grid root = new();
    readonly OverlayDelay goodbye;
    SweepPainter? painter;
    DisplayCapture? live;
    OverlayDisplay? display;
    NoteBackdrop kind;
    bool isLeaving;
    NoteInVideo inVideo;
    /// <summary>Which showing this is: what was started by one before no longer counts.</summary>
    int turn;

    public NoteBackdropOverlay(AppServices services)
    {
        this.services = services;
        goodbye = new(services.Dispatcher);
        window.Content = root;
        // The bubble has the same action with a name; this is a shortcut of the pointer.
        OverlayUi.Silent(root);
        root.Tapped += (_, _) => Clicked?.Invoke();
        window.DisplaysChanged += () =>
        {
            // It also says so when it goes to a display with another scale. The picture is only of one that is the same.
            if (window.IsShown && !EngineDisplays.Now().Contains(display!)) HideNow();
        };
    }

    public event Action? Clicked;
    /// <summary>It is over the screen, and over what was there.</summary>
    public event Action? Covered;

    public bool IsShown => window.IsShown && !isLeaving;

    /// <summary>
    /// Covers <paramref name="on"/> with it. Ends when the bubble may rise: at once, or as the wave leaves its place.
    /// </summary>
    /// <param name="center">The bubble's middle, in pixels of the display.</param>
    public async Task ShowAsync(OverlayDisplay on, PointD center, NoteBackdrop what, bool isCapturing, NoteInVideo inVideo)
    {
        HideNow();
        var mine = turn;
        if (what == NoteBackdrop.None) return;
        (display, this.inVideo) = (on, inVideo);
        window.Place(on.Frame.Pixels);
        root.RequestedTheme = OverlayUi.Theme.ElementTheme;
        kind = what;
        if (what != NoteBackdrop.Veil)
        {
            // Its first picture is of before this window: it is taken now, and the window comes after.
            var isReady = await PrepareAsync(on, mine);
            if (mine != turn) return;
            if (!isReady)
            {
                Drop();
                kind = NoteBackdrop.Veil;
            }
        }
        var isVeil = kind == NoteBackdrop.Veil;
        // Transparent still takes the clicks, which none would not.
        root.Background = isVeil ? new SolidColorBrush(OverlayUi.Theme.Brush("canvas").Color) { Opacity = VeilOpacity } : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        var hasWave = painter is { HasWave: true };
        OverlayAnimation.SetOpacity(root, hasWave ? 1 : 0);
        if (!window.TryShow(isCapturing, inVideo.Sweep))
        {
            HideNow();
            return;
        }
        Covered?.Invoke();
        // A window that is captured would be behind itself: only the picture there is.
        if (window.Shield != CaptureShield.Excluded && live is not null) StopLive();
        if (!hasWave)
        {
            painter?.Rest(softened: true);
            OverlayAnimation.Fade(root, 1, VeilSeconds);
            return;
        }
        var run = new SweepRun(painter!.Style, SweepDirection.Reveal, center, on.Frame.Pixels.Size, on.Frame.Scale);
        painter.Play(run, () => { });
        await Task.Delay(TimeSpan.FromSeconds(run.BubbleDelay));
    }

    /// <summary>A recording began or ended during the note, or what goes into its video is another.</summary>
    public void Follow(bool isCapturing, NoteInVideo inVideo)
    {
        if (!IsShown) return;
        // From here on the pictures of the screen would have the note: the last one stays.
        if (inVideo.IsPictured) StopLive();
        this.inVideo = inVideo;
        if (!window.TryShow(isCapturing, inVideo.Sweep)) HideNow();
    }

    /// <summary>The first picture, and the wave ready to paint. False when it cannot be done in time.</summary>
    async Task<bool> PrepareAsync(OverlayDisplay on, int mine)
    {
        var limit = Task.Delay(PictureWait);
        var shader = SweepShader.CodeAsync();
        SweepPainter made;
        try
        {
            var device = CanvasDevice.GetSharedDevice();
            // The compiler takes longer than the picture the first time; without it in time, the screen softens by a fade.
            await Task.WhenAny(shader, limit);
            if (mine != turn) return false;
            made = new SweepPainter(device, on, SweepStyle.For(OverlayUi.Theme.Roles), shader.IsCompletedSuccessfully ? shader.Result : null);
        }
        // Without a graphics card, or with one that cannot.
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or ArgumentException or DllNotFoundException or TypeInitializationException)
        {
            return false;
        }
        painter = made;
        made.Lost += () =>
        {
            if (painter == made) services.Dispatcher.TryEnqueue(() => { if (painter == made) HideNow(); });
        };
        var first = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var isLive = kind == NoteBackdrop.Live;
        if (!await StartCaptureAsync(on, made, isLive, first, mine)) return false;
        await Task.WhenAny(first.Task, Task.Delay(PictureWait));
        if (mine != turn || !first.Task.IsCompleted) return false;
        made.Rest(softened: false);
        root.Children.Clear();
        root.Children.Add(made.Panel);
        return painter == made;
    }

    async Task<bool> StartCaptureAsync(OverlayDisplay on, SweepPainter into, bool staysOpen, TaskCompletionSource first, int mine)
    {
        DisplayCapture? capture = null;
        var hasFirst = false;
        capture = await DisplayCapture.StartAsync(on, CanvasDevice.GetSharedDevice(), services.Dispatcher, picture =>
        {
            if (hasFirst && !staysOpen) return;
            hasFirst = true;
            into.Take(picture);
            first.TrySetResult();
            if (!staysOpen) services.Dispatcher.TryEnqueue(() => End(capture));
        });
        if (capture is null) return false;
        if (mine != turn)
        {
            capture.Dispose();
            return false;
        }
        live?.Dispose();
        live = capture;
        return true;
    }

    void End(DisplayCapture? capture)
    {
        if (capture is not null && live == capture) StopLive();
    }

    /// <summary>The note is over: the screen comes back out of the bubble's place.</summary>
    /// <param name="center">The bubble's middle, in pixels of the display.</param>
    public async void Hide(PointD center)
    {
        if (!IsShown || display is not { } on) return;
        isLeaving = true;
        window.SetClickThrough(true);
        if (painter is not { HasWave: true } glass || !OverlayAnimation.Moves)
        {
            Leave(SlowFadeSeconds);
            return;
        }
        var mine = turn;
        if (live is null && !inVideo.IsPictured && window.Shield == CaptureShield.Excluded)
        {
            // What was behind can have changed: the wave uncovers the screen of now.
            var first = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            _ = StartCaptureAsync(on, glass, staysOpen: false, first, mine);
            await Task.WhenAny(first.Task, Task.Delay(PictureWait / 2));
            if (mine != turn) return;
        }
        glass.Play(new SweepRun(glass.Style, SweepDirection.Restore, center, on.Frame.Pixels.Size, on.Frame.Scale), () =>
        {
            if (mine == turn) Leave(FadeSeconds);
        });
    }

    void Leave(double seconds)
    {
        if (!OverlayAnimation.Moves)
        {
            HideNow();
            return;
        }
        OverlayAnimation.Fade(root, 0, seconds);
        goodbye.Start(TimeSpan.FromSeconds(seconds + 0.08), HideNow);
    }

    public void HideNow()
    {
        turn++;
        goodbye.Stop();
        isLeaving = false;
        window.HideNow();
        window.SetClickThrough(false);
        Drop();
    }

    /// <summary>A whole display in memory several times over: only while it is seen.</summary>
    void Drop()
    {
        StopLive();
        root.Children.Clear();
        painter?.Dispose();
        painter = null;
    }

    void StopLive()
    {
        live?.Dispose();
        live = null;
    }

    public void Dispose()
    {
        HideNow();
        window.Close();
    }
}
