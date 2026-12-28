using Nu9ve.Theme;
using Stalker.Core;

namespace Stalker.Overlays;

/// <summary>
/// How the wave of a note crosses the screen in one skin (<c>SweepStyle</c>). Lengths are in points; directions go down
/// as the desktop does.
/// </summary>
internal sealed record SweepStyle
{
    /// <summary>Null is a ring out of the bubble; otherwise a straight band that crosses the screen this way.</summary>
    public PointD? Band { get; init; }

    /// <summary>The front, the crest and the wake.</summary>
    public required ThemeColor Front { get; init; }
    public required ThemeColor Core { get; init; }
    public required ThemeColor Wake { get; init; }
    public double WakeStrength { get; init; } = 0.45;
    /// <summary>The pale line at the front.</summary>
    public double Line { get; init; } = 0.55;
    /// <summary>How far the screen is pushed along the crest, as by a lens; 0 for a flat era.</summary>
    public double Bend { get; init; } = 0.5;
    /// <summary>Hard edges and flat color, for the 1-bit and 9x eras.</summary>
    public bool Hard { get; init; }

    // The screen behind.
    public double Blur { get; init; } = 11;
    public double Dim { get; init; } = 0.2;
    /// <summary>The 50 % pattern of the period dialogs.</summary>
    public bool Dither { get; init; }
    /// <summary>A phosphor tint, with its scanlines.</summary>
    public ThemeColor? Phosphor { get; init; }
    /// <summary>The side of its big pixels; 0 for none.</summary>
    public double Pixelate { get; init; }
    public bool Gray { get; init; }
    /// <summary>The hard grays of a 1-bit screen.</summary>
    public bool OneBit { get; init; }

    /// <summary>How long the crest takes to cross, in seconds.</summary>
    public double Run { get; init; } = 0.95;
    /// <summary>How far the screen leans in before; 0, not at all.</summary>
    public double Lean { get; init; } = 0.28;
    /// <summary>How far the front strays from a circle, its light around it, and the colors it splits.</summary>
    public double Wobble { get; init; }
    public double Bloom { get; init; }
    public double Prism { get; init; }

    public static SweepStyle For(ThemeRoles roles)
    {
        var accent = roles.Accent;
        switch (roles.Skin)
        {
            case ThemeSkin.Terminal:
            {
                var phosphor = roles.AccentText;
                return new()
                {
                    Band = new(0, 1), Front = phosphor.Mixed(ThemeColor.White, 0.6), Core = phosphor, Wake = phosphor.Mixed(ThemeColor.Black, 0.65),
                    WakeStrength = 0.6, Line = 0.9, Bend = 0.15, Blur = 5, Dim = 0.5, Pixelate = 6, Phosphor = phosphor, Run = 0.7, Lean = 0, Bloom = 0.5,
                };
            }
            case ThemeSkin.ClassicMac:
                return new()
                {
                    Front = ThemeColor.White, Core = ThemeColor.Black, Wake = ThemeColor.Black, WakeStrength = 0, Line = 1, Bend = 0, Hard = true,
                    Blur = 6, Dim = 0, Pixelate = 3, OneBit = true, Dither = true, Run = 0.6, Lean = 0,
                };
            case ThemeSkin.Win9x:
                return new()
                {
                    Band = new(1, 0), Front = accent.Mixed(ThemeColor.White, 0.45), Core = accent, Wake = accent.Mixed(ThemeColor.Black, 0.2),
                    WakeStrength = 0.7, Line = 0, Bend = 0, Hard = true, Blur = 7, Dim = 0.2, Gray = true, Dither = true, Run = 0.7, Lean = 0,
                };
            case ThemeSkin.Gothic:
                return new()
                {
                    Front = accent.Mixed(ThemeColor.White, 0.35), Core = accent, Wake = accent.Mixed(ThemeColor.Black, 0.7), WakeStrength = 0.7,
                    Line = 0.3, Bend = 0.7, Blur = 14, Dim = 0.45, Run = 1.25, Lean = 0.35, Wobble = 0.05, Bloom = 0.35,
                };
            default:
            {
                // The accent at the crest, paler at the front, its neighbor hue deeper in the wake.
                var (hue, saturation, value) = accent.Hsv;
                return new()
                {
                    Front = accent.Mixed(ThemeColor.White, 0.55), Core = accent,
                    Wake = ThemeColor.FromHsv((hue + 0.08) % 1, Math.Min(1, saturation * 1.1), value * 0.7),
                    Dim = roles.Dark ? 0.2 : 0.1, Line = 0.35, Wobble = 0.09, Bloom = 0.55, Prism = 0.35,
                };
            }
        }
    }
}

/// <summary>The way in softens the screen behind the wave; the way out leaves it sharp.</summary>
internal enum SweepDirection { Reveal, Restore }

/// <summary>The wave at an instant, in pixels.</summary>
/// <param name="Radius">How far the crest is from its origin.</param>
/// <param name="Lean">How far the screen leans in, 0 for not at all.</param>
/// <param name="HasCrest">False while the screen only leans, before the wave leaves the point.</param>
internal readonly record struct SweepFrame(double Radius, double Width, double Strength, double Lean, bool HasCrest);

/// <summary>One crossing of the screen, from the bubble.</summary>
/// <param name="Center">The bubble's middle, in pixels of the display.</param>
internal sealed record SweepRun(SweepStyle Style, SweepDirection Direction, PointD Center, SizeD Extent, double Scale)
{
    const double LeanSeconds = 0.24, LetGoSeconds = 0.3, CrestDelay = 0.16;

    RectD Area => new(0, 0, Extent.Width, Extent.Height);
    double Delay => Direction == SweepDirection.Reveal && Style.Lean > 0 ? CrestDelay : 0;
    double Crossing => Direction == SweepDirection.Reveal ? Style.Run : Style.Run * 0.85;

    public double Seconds => Delay + Crossing;

    /// <summary>When the bubble rises out of the wave.</summary>
    public double BubbleDelay => Style.Lean > 0 ? CrestDelay + 0.08 : 0.1;

    /// <summary>The bubble, or the middle of the side a band comes from.</summary>
    public PointD Origin => Style.Band is not { } way ? Center : new(
        way.X > 0 ? 0 : way.X < 0 ? Extent.Width : Extent.Width / 2, way.Y > 0 ? 0 : way.Y < 0 ? Extent.Height : Extent.Height / 2);

    double Reach => Style.Band is { } way
        ? Math.Abs(way.X) * Extent.Width + Math.Abs(way.Y) * Extent.Height : OverlayMotion.Reach(Center, Area);

    public SweepFrame At(double t)
    {
        var k = Math.Max(0, (t - Delay) / Crossing);
        var radius = OverlayMotion.Crest(k) * (Reach + 260 * Scale);
        var width = (34 + 0.09 * radius / Scale) * Scale;
        var lean = 0.0;
        if (Direction == SweepDirection.Reveal && Style.Lean > 0)
            lean = Style.Lean * (t < LeanSeconds ? OverlayMotion.Lean(t / LeanSeconds) : Math.Pow(Math.Max(0, 1 - (t - LeanSeconds) / LetGoSeconds), 2));
        return new(radius, width, 0.15 + 0.85 * OverlayMotion.Fade(k), lean, t >= Delay);
    }
}
