using System.Numerics;
using Microsoft.UI.Composition;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Hosting;
using Nu9ve.WinUI;
using Stalker.Core;
// Composition has another one.
using CompositionTarget = Microsoft.UI.Xaml.Media.CompositionTarget;

namespace Stalker.Overlays;

/// <summary>
/// The movement of the overlays, by Composition: it runs out of the interface's thread and costs nothing when it ends.
/// Without animations in Windows, every change is at once.
/// </summary>
internal static class OverlayAnimation
{
    /// <summary>«Efectos de animación» of Windows.</summary>
    public static bool Moves => ThemeService.Current.AnimationsEnabled;

    static Visual Of(UIElement element) => ElementCompositionPreview.GetElementVisual(element);

    /// <summary>Its scale grows from the middle, whatever its size.</summary>
    public static void ScaleFromCenter(UIElement element)
    {
        var visual = Of(element);
        var center = visual.Compositor.CreateExpressionAnimation("Vector3(this.Target.Size.X / 2, this.Target.Size.Y / 2, 0)");
        visual.StartAnimation("CenterPoint", center);
    }

    public static void SetOpacity(UIElement element, double value)
    {
        var visual = Of(element);
        visual.StopAnimation("Opacity");
        visual.Opacity = (float)value;
    }

    public static void SetScale(UIElement element, Stretch value)
    {
        var visual = Of(element);
        visual.StopAnimation("Scale");
        visual.Scale = Vector(value);
    }

    /// <summary>To <paramref name="value"/> from wherever it is.</summary>
    public static void Fade(UIElement element, double value, double seconds, double delay = 0, bool easesIn = false)
    {
        if (!Moves || seconds + delay <= 0)
        {
            SetOpacity(element, value);
            return;
        }
        var visual = Of(element);
        var fade = visual.Compositor.CreateScalarKeyFrameAnimation();
        fade.InsertKeyFrame(1, (float)value, Ease(visual.Compositor, easesIn));
        fade.Duration = Time(seconds);
        fade.DelayTime = TimeSpan.FromSeconds(delay);
        visual.StartAnimation("Opacity", fade);
    }

    public static void Scale(UIElement element, Stretch value, double seconds, bool easesIn = false)
    {
        if (!Moves || seconds <= 0)
        {
            SetScale(element, value);
            return;
        }
        var visual = Of(element);
        var grow = visual.Compositor.CreateVector3KeyFrameAnimation();
        grow.InsertKeyFrame(1, Vector(value), Ease(visual.Compositor, easesIn));
        grow.Duration = Time(seconds);
        visual.StartAnimation("Scale", grow);
    }

    /// <summary>On a spring: past it a little, and back. The two numbers are SwiftUI's.</summary>
    public static void SpringScale(UIElement element, Stretch value, double response, double damping)
    {
        if (!Moves)
        {
            SetScale(element, value);
            return;
        }
        var visual = Of(element);
        var spring = visual.Compositor.CreateSpringVector3Animation();
        spring.Period = TimeSpan.FromSeconds(response);
        spring.DampingRatio = (float)damping;
        spring.FinalValue = Vector(value);
        visual.StartAnimation("Scale", spring);
    }

    /// <summary>A slow beat between its full opacity and <paramref name="low"/>, or still.</summary>
    public static void Pulse(UIElement element, double low, double seconds, bool on)
    {
        if (!on || !Moves)
        {
            SetOpacity(element, 1);
            return;
        }
        var visual = Of(element);
        var beat = visual.Compositor.CreateScalarKeyFrameAnimation();
        var ease = visual.Compositor.CreateCubicBezierEasingFunction(new Vector2(0.42f, 0), new Vector2(0.58f, 1));
        beat.InsertKeyFrame(0, 1);
        beat.InsertKeyFrame(0.5f, (float)low, ease);
        beat.InsertKeyFrame(1, 1, ease);
        beat.Duration = Time(seconds);
        beat.IterationBehavior = AnimationIterationBehavior.Forever;
        visual.StartAnimation("Opacity", beat);
    }

    public static CompositionEasingFunction Ease(Compositor compositor, bool easesIn) => easesIn
        ? compositor.CreateCubicBezierEasingFunction(new Vector2(0.42f, 0), Vector2.One)
        : compositor.CreateCubicBezierEasingFunction(Vector2.Zero, new Vector2(0.58f, 1));

    /// <summary>Composition takes nothing shorter than a millisecond.</summary>
    public static TimeSpan Time(double seconds) => TimeSpan.FromSeconds(Math.Max(0.001, seconds));

    static Vector3 Vector(Stretch value) => new((float)value.X, (float)value.Y, 1);
}

/// <summary>
/// Takes a window to its place on a spring. Only Win32 moves a window, so this one follows the refreshes of the screen, at
/// most 60 a second and only while it moves.
/// </summary>
internal sealed class WindowLanding(Action<RectD> move, Action landed)
{
    readonly FramePace pace = new(60);
    GuideLanding? landing;
    TimeSpan started;

    public void Start(RectD from, RectD to)
    {
        Stop();
        if (from == to || !OverlayAnimation.Moves)
        {
            move(to);
            landed();
            return;
        }
        landing = new(from, to);
        started = GlobalHotKeys.Now;
        CompositionTarget.Rendering += OnFrame;
    }

    /// <summary>It stays where it is: the person took it again, or it is gone.</summary>
    public void Stop()
    {
        if (landing is null) return;
        landing = null;
        CompositionTarget.Rendering -= OnFrame;
    }

    void OnFrame(object? sender, object args)
    {
        if (landing is not { } now) return;
        var t = (GlobalHotKeys.Now - started).TotalSeconds;
        var isOver = t >= GuideLanding.Seconds;
        if (!isOver && !pace.Take(t)) return;
        if (isOver) Stop();
        move(now.At(t));
        if (isOver) landed();
    }
}

/// <summary>Something to do in a while, once. Asking again starts the wait over; nothing runs between times.</summary>
internal sealed class OverlayDelay
{
    readonly DispatcherQueueTimer timer;
    Action? action;

    public OverlayDelay(DispatcherQueue queue)
    {
        timer = queue.CreateTimer();
        timer.IsRepeating = false;
        timer.Tick += (_, _) =>
        {
            var now = action;
            action = null;
            now?.Invoke();
        };
    }

    public bool IsWaiting => action is not null;

    public void Start(TimeSpan wait, Action then)
    {
        timer.Stop();
        action = then;
        timer.Interval = wait > TimeSpan.Zero ? wait : TimeSpan.FromMilliseconds(1);
        timer.Start();
    }

    public void Stop()
    {
        timer.Stop();
        action = null;
    }
}
