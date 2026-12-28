namespace Stalker.Core;

/// <summary>What the pointer holds of a region: a corner, a side, the whole, or nothing of it (a new one starts).</summary>
public enum RegionHandle { None, Move, TopLeft, Top, TopRight, Right, BottomRight, Bottom, BottomLeft, Left }

/// <summary>
/// The region selector's geometry (<c>RegionSelector.swift</c>), in points of the display from its top left, as the
/// preset keeps it. The Mac draws a region in one gesture; the handles and the snapping to the edges are of Windows.
/// </summary>
public static class RegionMath
{
    /// <summary>The smallest side the engine records, in points.</summary>
    public const double MinimumSide = 16;
    /// <summary>How near a handle the pointer takes it.</summary>
    public const double HandleReach = 8;
    /// <summary>How near an edge of the display a side sticks to it.</summary>
    public const double SnapDistance = 8;

    /// <summary>The region dragged from <paramref name="anchor"/> to <paramref name="point"/>, cut to the display.</summary>
    public static RectD Draw(PointD anchor, PointD point, SizeD display, double snap = SnapDistance)
    {
        var bounds = Bounds(display);
        return RectD.Between(Snapped(Clamped(anchor, bounds), bounds, snap), Snapped(Clamped(point, bounds), bounds, snap));
    }

    /// <summary>Whether it can be recorded.</summary>
    public static bool IsValid(RectD region) => region.Width >= MinimumSide && region.Height >= MinimumSide;

    /// <summary>What confirming gives: whole points inside the display; null when it is too small.</summary>
    public static RectD? Confirmed(RectD region, SizeD display) =>
        IsValid(region) && region.Integral().Intersect(Bounds(display)) is { } whole && IsValid(whole) ? whole : null;

    /// <summary>The handles' centers, clockwise from the top left.</summary>
    public static IReadOnlyList<(RegionHandle Handle, PointD Center)> Handles(RectD region) =>
    [
        (RegionHandle.TopLeft, new(region.X, region.Y)),
        (RegionHandle.Top, new(region.MidX, region.Y)),
        (RegionHandle.TopRight, new(region.Right, region.Y)),
        (RegionHandle.Right, new(region.Right, region.MidY)),
        (RegionHandle.BottomRight, new(region.Right, region.Bottom)),
        (RegionHandle.Bottom, new(region.MidX, region.Bottom)),
        (RegionHandle.BottomLeft, new(region.X, region.Bottom)),
        (RegionHandle.Left, new(region.X, region.MidY)),
    ];

    /// <summary>What the pointer takes at <paramref name="point"/>. A corner wins over a side, and a side over the inside.</summary>
    public static RegionHandle HitTest(RectD region, PointD point, double reach = HandleReach)
    {
        if (region.IsEmpty) return RegionHandle.None;
        bool left = Math.Abs(point.X - region.X) <= reach, right = Math.Abs(point.X - region.Right) <= reach;
        bool top = Math.Abs(point.Y - region.Y) <= reach, bottom = Math.Abs(point.Y - region.Bottom) <= reach;
        // In a region smaller than two reaches, the nearest side.
        if (left && right) { left = point.X < region.MidX; right = !left; }
        if (top && bottom) { top = point.Y < region.MidY; bottom = !top; }
        var isAcross = point.X >= region.X - reach && point.X <= region.Right + reach;
        var isAlong = point.Y >= region.Y - reach && point.Y <= region.Bottom + reach;
        if (!isAcross || !isAlong) return RegionHandle.None;
        return (left, top, right, bottom) switch
        {
            (true, true, _, _) => RegionHandle.TopLeft,
            (_, true, true, _) => RegionHandle.TopRight,
            (_, _, true, true) => RegionHandle.BottomRight,
            (true, _, _, true) => RegionHandle.BottomLeft,
            (true, _, _, _) => RegionHandle.Left,
            (_, true, _, _) => RegionHandle.Top,
            (_, _, true, _) => RegionHandle.Right,
            (_, _, _, true) => RegionHandle.Bottom,
            _ => RegionHandle.Move,
        };
    }

    /// <summary>
    /// The region after dragging <paramref name="handle"/> by <paramref name="dx"/>, <paramref name="dy"/> since the drag
    /// began at <paramref name="start"/>. It stays in the display, sticks to its edges and never gets smaller than
    /// <see cref="MinimumSide"/>: a side that reaches the other one stops there.
    /// </summary>
    public static RectD Drag(RectD start, RegionHandle handle, double dx, double dy, SizeD display, double snap = SnapDistance)
    {
        var bounds = Bounds(display);
        if (handle == RegionHandle.None) return start;
        if (handle == RegionHandle.Move) return Move(start.Offset(dx, dy), bounds, snap);
        double left = start.X, top = start.Y, right = start.Right, bottom = start.Bottom;
        if (handle is RegionHandle.TopLeft or RegionHandle.Left or RegionHandle.BottomLeft)
            left = Side(left + dx, bounds.X, right - MinimumSide, bounds.X, snap);
        if (handle is RegionHandle.TopRight or RegionHandle.Right or RegionHandle.BottomRight)
            right = Side(right + dx, left + MinimumSide, bounds.Right, bounds.Right, snap);
        if (handle is RegionHandle.TopLeft or RegionHandle.Top or RegionHandle.TopRight)
            top = Side(top + dy, bounds.Y, bottom - MinimumSide, bounds.Y, snap);
        if (handle is RegionHandle.BottomLeft or RegionHandle.Bottom or RegionHandle.BottomRight)
            bottom = Side(bottom + dy, top + MinimumSide, bounds.Bottom, bounds.Bottom, snap);
        return RectD.FromEdges(left, top, right, bottom);
    }

    /// <summary>Moved with the arrows, a point at a time or ten with Shift; it does not snap, or it could not leave an edge.</summary>
    public static RectD Nudge(RectD region, double dx, double dy, SizeD display) => region.Offset(dx, dy).MovedInside(Bounds(display));

    /// <summary>
    /// A region saved for another display, or before its resolution changed, brought inside this one. The engine refuses
    /// one that sticks out by more than a point.
    /// </summary>
    public static RectD Fitted(RectD region, SizeD display)
    {
        var bounds = Bounds(display);
        var width = Math.Min(Math.Max(region.Width, MinimumSide), bounds.Width);
        var height = Math.Min(Math.Max(region.Height, MinimumSide), bounds.Height);
        return new RectD(region.X, region.Y, width, height).MovedInside(bounds);
    }

    /// <summary>
    /// Where the label with the size goes: under the region on its left, or above it when there is no room, always in the
    /// display.
    /// </summary>
    public static PointD LabelOrigin(RectD region, SizeD label, SizeD display)
    {
        const double gap = 6;
        var below = region.Bottom + gap;
        var y = below + label.Height <= display.Height ? below : region.Y - gap - label.Height;
        return new RectD(region.X, y, label.Width, label.Height).MovedInside(Bounds(display)).Origin;
    }

    static RectD Bounds(SizeD display) => new(0, 0, display.Width, display.Height);

    static PointD Clamped(PointD point, RectD bounds) =>
        new(Math.Max(bounds.X, Math.Min(point.X, bounds.Right)), Math.Max(bounds.Y, Math.Min(point.Y, bounds.Bottom)));

    static PointD Snapped(PointD point, RectD bounds, double snap) =>
        new(Snapped(point.X, bounds.X, bounds.Right, snap), Snapped(point.Y, bounds.Y, bounds.Bottom, snap));

    static double Snapped(double value, double low, double high, double snap) =>
        Math.Abs(value - low) <= snap ? low : Math.Abs(value - high) <= snap ? high : value;

    static double Side(double value, double low, double high, double edge, double snap)
    {
        var side = Math.Max(low, Math.Min(value, high));
        // The minimum wins over the edge.
        return Math.Abs(side - edge) <= snap && edge >= low && edge <= high ? edge : side;
    }

    static RectD Move(RectD moved, RectD bounds, double snap)
    {
        var inside = moved.MovedInside(bounds);
        double x = inside.X, y = inside.Y;
        if (Math.Abs(x - bounds.X) <= snap) x = bounds.X;
        else if (Math.Abs(inside.Right - bounds.Right) <= snap) x = bounds.Right - inside.Width;
        if (Math.Abs(y - bounds.Y) <= snap) y = bounds.Y;
        else if (Math.Abs(inside.Bottom - bounds.Bottom) <= snap) y = bounds.Bottom - inside.Height;
        return inside with { X = x, Y = y };
    }
}
