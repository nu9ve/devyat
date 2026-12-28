namespace Stalker.Core;

// Rectangles without WinUI, from the top left, in the unit each function says: physical pixels, points (pixels divided by
// the display's scale, WinUI's DIPs) or 0…1.

public readonly record struct PointD(double X, double Y);

public readonly record struct SizeD(double Width, double Height)
{
    public bool IsEmpty => !(Width > 0 && Height > 0);
}

public readonly record struct RectD(double X, double Y, double Width, double Height)
{
    public double Right => X + Width;
    public double Bottom => Y + Height;
    public double MidX => X + Width / 2;
    public double MidY => Y + Height / 2;
    public PointD Origin => new(X, Y);
    public PointD Center => new(MidX, MidY);
    public SizeD Size => new(Width, Height);
    public bool IsEmpty => Size.IsEmpty;

    public static RectD FromEdges(double left, double top, double right, double bottom) => new(left, top, right - left, bottom - top);

    /// <summary>The rectangle with these opposite corners, in any order.</summary>
    public static RectD Between(PointD a, PointD b) =>
        new(Math.Min(a.X, b.X), Math.Min(a.Y, b.Y), Math.Abs(a.X - b.X), Math.Abs(a.Y - b.Y));

    public bool Contains(PointD point) => point.X >= X && point.X <= Right && point.Y >= Y && point.Y <= Bottom;
    public RectD Offset(double dx, double dy) => this with { X = X + dx, Y = Y + dy };
    public RectD Inset(double by) => new(X + by, Y + by, Width - 2 * by, Height - 2 * by);

    /// <summary>What both share; null when they do not touch.</summary>
    public RectD? Intersect(RectD other)
    {
        double left = Math.Max(X, other.X), top = Math.Max(Y, other.Y);
        double right = Math.Min(Right, other.Right), bottom = Math.Min(Bottom, other.Bottom);
        return right > left && bottom > top ? FromEdges(left, top, right, bottom) : null;
    }

    /// <summary>
    /// The smallest rectangle of whole numbers around it, as <c>CGRect.integral</c>; a side that is whole but for the
    /// arithmetic counts as whole.
    /// </summary>
    public RectD Integral() =>
        FromEdges(Math.Floor(X + Whole), Math.Floor(Y + Whole), Math.Ceiling(Right - Whole), Math.Ceiling(Bottom - Whole));
    const double Whole = 1e-6;

    /// <summary>Moved, not resized, to stay in <paramref name="bounds"/>; at its top left when it does not fit.</summary>
    public RectD MovedInside(RectD bounds) => this with
    {
        X = Math.Max(bounds.X, Math.Min(X, bounds.Right - Width)),
        Y = Math.Max(bounds.Y, Math.Min(Y, bounds.Bottom - Height)),
    };
}

/// <summary>
/// A display: its place on the desktop in physical pixels, and its scale (1.5 at 150 %). Each display has its own points,
/// from its top left: those of the preset's region.
/// </summary>
public readonly record struct DisplayFrame(RectD Pixels, double Scale)
{
    double Factor => Scale > 0 ? Scale : 1;

    /// <summary>Its size in points, from 0,0.</summary>
    public RectD Points => new(0, 0, Pixels.Width / Factor, Pixels.Height / Factor);

    /// <summary>From a pixel of the desktop to the display's points.</summary>
    public PointD ToPoints(PointD pixel) => new((pixel.X - Pixels.X) / Factor, (pixel.Y - Pixels.Y) / Factor);
    public RectD ToPoints(RectD pixels) =>
        new((pixels.X - Pixels.X) / Factor, (pixels.Y - Pixels.Y) / Factor, pixels.Width / Factor, pixels.Height / Factor);

    /// <summary>From the display's points to pixels of the desktop, unrounded.</summary>
    public PointD ToPixels(PointD point) => new(Pixels.X + point.X * Factor, Pixels.Y + point.Y * Factor);
    /// <summary>
    /// The pixels the engine records of a region in points: each side rounded, as in <c>stalker_capture::sources</c>, and
    /// cut to the display.
    /// </summary>
    public RectD ToPixels(RectD points)
    {
        var factor = Factor;
        double Round(double value) => Math.Round(value * factor, MidpointRounding.AwayFromZero);
        var rect = new RectD(Pixels.X + Round(points.X), Pixels.Y + Round(points.Y), Round(points.Width), Round(points.Height));
        return rect.Intersect(Pixels) ?? new RectD(rect.X, rect.Y, 0, 0);
    }
}
