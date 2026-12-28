using Nu9ve.Theme;

namespace Stalker.Overlays;

/// <summary>How the bubble comes in and goes, in each era.</summary>
internal enum OverlayEntrance
{
    /// <summary>Cristal: rises on the glass spring, and bursts.</summary>
    Spring,
    /// <summary>Macintosh: outlines zoom out of the middle, then the window is there.</summary>
    ZoomRects,
    /// <summary>Terminal: a line that opens into the screen, and closes into a line.</summary>
    Crt,
    /// <summary>Windows 9x: there at once, gone at once.</summary>
    Instant,
    /// <summary>Gótico: looms from a little larger, slowly, and fades.</summary>
    Loom,
}

/// <summary>
/// What the overlays wear (<c>OverlayTheme</c>): the theme of Apariencia, its colors, its type, its shapes and a way in
/// for each skin. Windows has no Liquid Glass and no blur behind a window of any shape, so Cristal is its surface, almost
/// opaque.
/// </summary>
internal sealed record OverlayLook(ThemeRoles Roles)
{
    // Of the bevel of Windows 9x, as SurfaceChrome's.
    static readonly ThemeColor DarkShadow = new(10 / 255.0, 10 / 255.0, 10 / 255.0);

    ThemeSkin Skin => Roles.Skin;
    public bool IsGlass => Skin == ThemeSkin.Glass;

    public OverlayEntrance Entrance => Skin switch
    {
        ThemeSkin.ClassicMac => OverlayEntrance.ZoomRects,
        ThemeSkin.Terminal => OverlayEntrance.Crt,
        ThemeSkin.Win9x => OverlayEntrance.Instant,
        ThemeSkin.Gothic => OverlayEntrance.Loom,
        _ => OverlayEntrance.Spring,
    };

    /// <summary>The waveform: the red of what is live in Cristal, the accent elsewhere.</summary>
    public ThemeColor Signal => IsGlass ? Roles.Danger : Roles.AccentText;

    /// <summary>The camera guide's dashes. In Cristal, white: under them there is any screen, and a dark line behind.</summary>
    public (ThemeColor Color, double Opacity) Outline => Skin switch
    {
        ThemeSkin.Glass => (ThemeColor.White, 0.95),
        ThemeSkin.ClassicMac or ThemeSkin.Win9x => (Roles.Ink, 1),
        _ => (Roles.AccentText, 1),
    };

    /// <summary>Each dash and each gap, in points.</summary>
    public (double Dash, double Gap) Dash => Skin switch
    {
        ThemeSkin.ClassicMac => (4, 4),
        ThemeSkin.Win9x => (1, 1),
        ThemeSkin.Terminal => (2, 4),
        _ => (8, 6),
    };

    /// <summary>The marching ants of a Macintosh selection, over a solid line.</summary>
    public bool IsMarching => Skin == ThemeSkin.ClassicMac;

    public double BubbleRadius => IsGlass ? 32 : Skin.PanelRadius();
    public double CardRadius => IsGlass ? 22 : Skin.PanelRadius();
    /// <summary>Large means a capsule.</summary>
    public double CapsuleRadius => IsGlass ? 999 : Skin.ControlRadius();

    public string TitleFamily => IsGlass ? Skin.UiFamily() : Skin.DisplayFamily();
    public string BodyFamily => Skin == ThemeSkin.Gothic ? Skin.DisplayFamily() : Skin.UiFamily();
    /// <summary>The period faces run larger.</summary>
    public double BodySize(double size) => Skin is ThemeSkin.Glass or ThemeSkin.Gothic ? size : size - 1;

    /// <summary>The surface an overlay wears (<c>overlaySurface</c>).</summary>
    public SurfaceSpec Surface(double radius)
    {
        var r = Roles;
        return Skin switch
        {
            ThemeSkin.Terminal => new(r.Canvas, 0.94, radius, [Edge.Line(r.AccentText, 1)], r.Ink, false, 0),
            ThemeSkin.ClassicMac => new SurfaceSpec(r.Surface, 1, radius, [Edge.Line(r.Ink, 1)], r.Ink, false, 0) { HardShadow = 2, ShadowColor = r.Ink },
            ThemeSkin.Win9x => new(r.Canvas, 1, radius, [new Edge(r.Raised, DarkShadow, 1), new Edge(r.Surface, r.Line, 1)], r.Ink, false, 0),
            ThemeSkin.Gothic => new(r.Canvas, 0.95, radius,
                [Edge.Line(r.AccentText, 1.5), Edge.Line(r.Canvas, 2.5), Edge.Line(r.AccentText, 1, 0.55)], r.Ink, false, 0),
            _ => new(r.Surface, 0.95, radius, [Edge.Line(r.Line, 1, 0.5)], r.Ink, false, 0),
        };
    }
}

/// <summary>A scale of the bubble, across and down.</summary>
internal readonly record struct Stretch(double X, double Y)
{
    public static readonly Stretch None = new(1, 1);
}

/// <summary>The bubble's way in and out in one era: from where, to where and in how long.</summary>
/// <param name="Delay">Before it is seen: the outlines of Macintosh go first.</param>
/// <param name="Seconds">0 is at once; a spring takes its own time.</param>
internal sealed record BubbleMotion(Stretch From, bool IsSpring, double Delay, double Seconds, Stretch Gone, double GoneSeconds, bool HasRing, bool HasOutlines)
{
    /// <summary>The whole way out, with the ring.</summary>
    public double LeaveSeconds => HasRing ? RingSeconds : HasOutlines ? OutlineSeconds : GoneSeconds;

    public const double RingSeconds = 0.45, RingScale = 1.4, RingOpacity = 0.75, OutlineSeconds = 0.22;
    public const double SpringResponse = 0.38, SpringDamping = 0.6;

    static readonly BubbleMotion AtOnce = new(Stretch.None, false, 0, 0, Stretch.None, 0, false, false);

    /// <param name="moves">False when the person asked Windows for less movement: at once, in every era.</param>
    public static BubbleMotion For(OverlayEntrance entrance, bool moves) => !moves ? AtOnce : entrance switch
    {
        OverlayEntrance.Spring => new(new(0.8, 0.8), true, 0, 0.16, new(1.05, 1.05), 0.16, true, false),
        OverlayEntrance.ZoomRects => new(Stretch.None, false, 0.2, 0, Stretch.None, 0, false, true),
        OverlayEntrance.Crt => new(new(1, 0.02), false, 0, 0.18, new(0.3, 0.02), 0.14, false, false),
        OverlayEntrance.Loom => new(new(1.08, 1.08), false, 0, 0.55, Stretch.None, 0.4, false, false),
        _ => AtOnce,
    };

    /// <summary>
    /// When the outline <paramref name="step"/> of the four grows, in seconds since they start (<c>ZoomRects</c>).
    /// </summary>
    public static (double Delay, double Seconds) Outline(int step) => (step * 0.2 / 1.6 * OutlineSeconds, OutlineSeconds / 1.6);
}
