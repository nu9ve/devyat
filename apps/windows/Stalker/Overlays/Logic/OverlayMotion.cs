using Stalker.Core;

namespace Stalker.Overlays;

/// <summary>The curves of the motion (<c>GlassMotion</c>).</summary>
internal static class OverlayMotion
{
    /// <summary>
    /// The spring a pane rises on: from 0 to 1, past it by about 9 % at a quarter of a second, settled by 0.6 s.
    /// </summary>
    public static double Spring(double t, double response = 0.38, double damping = 0.6)
    {
        if (t <= 0) return 0;
        var omega = 2 * Math.PI / response;
        var decay = damping * omega;
        var damped = omega * Math.Sqrt(1 - damping * damping);
        return 1 - Math.Exp(-decay * t) * (Math.Cos(damped * t) + decay / damped * Math.Sin(damped * t));
    }

    /// <summary>How far in the screen leans towards the point, 0…1.</summary>
    public static double Lean(double p)
    {
        p = Math.Clamp(p, 0, 1);
        return p * p * (3 - 2 * p) * p;
    }

    /// <summary>Where the crest is along its run, 0…1: fast out of the point, slow at the edges.</summary>
    public static double Crest(double k) => 1 - Math.Pow(1 - Math.Clamp(k, 0, 1), 2.4);

    /// <summary>How strong the wave still is.</summary>
    public static double Fade(double k) => Math.Pow(1 - Math.Clamp(k, 0, 1), 1.2);

    /// <summary>From a point to the farthest corner: how far the crest goes to leave the screen.</summary>
    public static double Reach(PointD point, RectD rect) =>
        double.Hypot(Math.Max(Math.Abs(point.X - rect.X), Math.Abs(point.X - rect.Right)),
            Math.Max(Math.Abs(point.Y - rect.Y), Math.Abs(point.Y - rect.Bottom)));

    /// <summary>A rectangle on its way to another.</summary>
    public static RectD Between(RectD from, RectD to, double p)
    {
        double Mix(double a, double b) => a + (b - a) * p;
        return new RectD(Mix(from.X, to.X), Mix(from.Y, to.Y), Mix(from.Width, to.Width), Mix(from.Height, to.Height));
    }
}

/// <summary>Whether to draw at a refresh of the screen: at most 60 times a second, whatever the screen's rate.</summary>
internal sealed class FramePace(double framesPerSecond)
{
    double? last;

    public bool Take(double now)
    {
        // A refresh that comes a hair early still counts, or 60 Hz would draw every other one.
        if (last is { } before && now >= before && now - before < 0.9 / framesPerSecond) return false;
        last = now;
        return true;
    }
}

/// <summary>The camera guide landing in its corner: past it a little, and back.</summary>
internal sealed record GuideLanding(RectD From, RectD To)
{
    public const double Seconds = 0.75;

    public RectD At(double t) => t >= Seconds ? To : OverlayMotion.Between(From, To, OverlayMotion.Spring(t, 0.42, 0.62));
}
