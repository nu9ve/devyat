namespace Stalker.Core;

/// <summary>
/// The render's frame, and the screen and the camera in it, in pixels of the canvas. Null in what a layout does not show.
/// </summary>
public readonly record struct GuideComposition(SizeD Canvas, RectD? Screen, RectD? Camera, bool IsCameraOnTop);

/// <summary>
/// Clipper's geometry, the same as <c>CameraGuide.swift</c> and <c>stalker_scene::guide</c>, and the overlay's own: where
/// the frame and the card go on the screen, and the corner a drag lands on.
/// </summary>
public static class CameraGuideMath
{
    /// <summary>A drag shorter than this, in points, is a click.</summary>
    public const double MinimumDrag = 3;
    /// <summary>The card's width for the layouts that are not a camera in a corner, in points.</summary>
    public const double CardWidth = 300;
    /// <summary>The card's distance to the edges of the work area.</summary>
    public const double CardInset = 16;
    /// <summary>A frame with less than this inside the screen is not cut to it.</summary>
    const double MinimumShown = 40;
    const double CameraShape = 16.0 / 9;

    /// <summary>What Clipper can draw on a frame of this shape.</summary>
    public static IReadOnlyList<GuideLayout> Available(double width, double height) =>
        WireNames<GuideLayout>.All.Where(layout => width > height || !layout.IsLandscapeOnly()).ToArray();

    /// <summary>The edit's frame for a screen recorded at <paramref name="screen"/> pixels.</summary>
    public static SizeD CanvasSize(this CameraGuide guide, SizeD screen) => guide.Canvas switch
    {
        GuideCanvas.Source => new(Even(screen.Width), Even(screen.Height)),
        GuideCanvas.Hd1080p => new(1920, 1080),
        _ => new(1440, 1080),
    };

    /// <summary>The camera in a corner, in pixels of the canvas: <c>hd_pip_size</c> and <c>legacy_pip_origin</c>.</summary>
    public static RectD PipRect(this CameraGuide guide, SizeD canvas)
    {
        var height = BaseHeight(guide.Aspect, guide.Size) * canvas.Height / 1080;
        double pipWidth = Even(height * Ratio(guide.Aspect)), pipHeight = Even(height);
        // safe_area: 4 % of each side, at least 14 px.
        double safeX = Math.Max(14, Round(canvas.Width * 0.04)), safeY = Math.Max(14, Round(canvas.Height * 0.04));
        // clock_font_size: 14, plus 12 in hd_1080p; padding at least 16 px.
        var clock = guide.Canvas == GuideCanvas.Hd1080p ? 26 : 14;
        var cushion = safeY + clock + Math.Max(16, Round(canvas.Height * 0.03));
        var x = guide.Corner.IsLeft() ? safeX : canvas.Width - pipWidth - safeX;
        var y = guide.Corner.IsTop() ? cushion : canvas.Height - pipHeight - cushion;
        return new RectD(x, y, pipWidth, pipHeight).MovedInside(new RectD(0, 0, canvas.Width, canvas.Height));
    }

    /// <summary>
    /// Screen and camera in the render. Approximate where Clipper reads the camera itself: its shape (16:9 here), the face
    /// it follows, and the turn of the doors, which are drawn flat.
    /// </summary>
    public static GuideComposition Composition(this CameraGuide guide, SizeD screen)
    {
        var canvas = guide.CanvasSize(screen);
        double w = canvas.Width, h = canvas.Height;
        var full = new RectD(0, 0, w, h);
        var right = guide.IsCameraOnRight;
        RectD Mirrored(RectD rect) => right ? rect with { X = w - rect.Right } : rect;
        var whole = Contain(screen, full);
        switch (guide.Layout)
        {
            case GuideLayout.Pip:
                return new(canvas, whole, guide.PipRect(canvas), true);
            case GuideLayout.PipCenter:
            {
                var width = Math.Min(w * 0.94, Math.Sqrt(w * h * 0.5 * 16 / 9));
                var height = width * 9 / 16;
                if (height > h * 0.94) { height = h * 0.94; width = height * 16 / 9; }
                return new(canvas, whole, new RectD((w - width) / 2, (h - height) / 2, width, height), true);
            }
            case GuideLayout.SplitFocus or GuideLayout.SplitEqual:
            {
                var ratio = guide.Layout == GuideLayout.SplitEqual ? 0.5 : 1.0 / 3;
                var cameraWidth = Round(w * ratio / 2) * 2;
                var panel = w - cameraWidth;
                var slot = new RectD(right ? 0 : cameraWidth, 0, panel, h).Inset(Math.Max(0, Round(32 * h / 1080)));
                return new(canvas, Contain(screen, slot), new RectD(right ? panel : 0, 0, cameraWidth, h), true);
            }
            case GuideLayout.CineRail:
                return new(canvas, Mirrored(Contain(screen, new RectD(w * 0.275, h * 0.07, w * 0.69, h * 0.86))),
                    Mirrored(new RectD(w * 0.035, h * 0.065, w * 0.21, h * 0.87)), true);
            case GuideLayout.Diptych:
                return new(canvas, Mirrored(Contain(screen, new RectD(w * 0.42, h * 0.07, w * 0.545, h * 0.86))),
                    Mirrored(new RectD(w * 0.035, h * 0.115, w * 0.35, h * 0.77)), true);
            case GuideLayout.Doors:
            {
                // The first card on the left, the second on the right and over it.
                RectD first = new(w * 0.01, h * 0.06, w * 0.84, h * 0.88), second = new(w * 0.15, h * 0.06, w * 0.84, h * 0.88);
                return new(canvas, Contain(screen, right ? first : second),
                    Contain(new SizeD(CameraShape, 1), right ? second : first), right);
            }
            case GuideLayout.Screen:
                return new(canvas, whole, null, true);
            default:
                return new(canvas, null, full, true);
        }
    }

    /// <summary>
    /// The camera over the recorded screen, in 0…1 of the screen; null when the layout shows only one of them. It may pass
    /// the screen's edges, over the bands.
    /// </summary>
    public static RectD? CameraOverScreen(this CameraGuide guide, SizeD screen)
    {
        var composition = guide.Composition(screen);
        if (composition.Screen is not { IsEmpty: false } area || composition.Camera is not { } camera) return null;
        return new RectD((camera.X - area.X) / area.Width, (camera.Y - area.Y) / area.Height,
            camera.Width / area.Width, camera.Height / area.Height);
    }

    /// <summary>The camera in a corner over the recorded screen, in 0…1, whatever the layout: the guide's frame.</summary>
    public static RectD Frame(this CameraGuide guide, SizeD screen) =>
        (guide with { Layout = GuideLayout.Pip }).CameraOverScreen(screen) ?? default;

    /// <summary>The corners' radius, as a fraction of the screen's height.</summary>
    public static double RadiusFraction(this CameraGuide guide, SizeD screen)
    {
        if (screen.IsEmpty) return 0;
        var canvas = guide.CanvasSize(screen);
        var area = Contain(screen, new RectD(0, 0, canvas.Width, canvas.Height));
        return guide.Radius * Math.Min(canvas.Width, canvas.Height) / 1080 / area.Height;
    }

    /// <summary>The corner nearest to a point in 0…1 of the screen.</summary>
    public static GuideCorner NearestCorner(PointD point) => (point.Y < 0.5, point.X < 0.5) switch
    {
        (true, true) => GuideCorner.TopLeft,
        (true, false) => GuideCorner.TopRight,
        (false, true) => GuideCorner.BottomLeft,
        (false, false) => GuideCorner.BottomRight,
    };

    // The overlay, in any one unit: that of `area`, what is being recorded on the desktop.

    /// <summary>
    /// The pixels of the video for a screen of this size: whole, up to the preset's longest side.
    /// </summary>
    public static SizeD VideoSize(SizeD pixels, int maximumDimension)
    {
        var longest = Math.Max(pixels.Width, pixels.Height);
        return maximumDimension > 0 && longest > maximumDimension
            ? new SizeD(pixels.Width * maximumDimension / longest, pixels.Height * maximumDimension / longest)
            : pixels;
    }

    /// <summary>
    /// The frame over <paramref name="area"/>, for a video of <paramref name="screen"/> pixels. What passes the area is cut
    /// off, unless too little would be left.
    /// </summary>
    public static RectD OverlayFrame(this CameraGuide guide, RectD area, SizeD screen)
    {
        var frame = guide.Frame(screen);
        var over = new RectD(area.X + frame.X * area.Width, area.Y + frame.Y * area.Height,
            frame.Width * area.Width, frame.Height * area.Height);
        return over.Intersect(area) is { Width: >= MinimumShown, Height: >= MinimumShown } cut ? cut.Integral() : over;
    }

    /// <summary>The radius of that frame.</summary>
    public static double OverlayRadius(this CameraGuide guide, RectD area, SizeD screen) => guide.RadiusFraction(screen) * area.Height;

    /// <summary>The card of the other layouts, in points: the small picture's height and the whole card in its corner.</summary>
    public static (double Picture, RectD Card) CardFrame(this CameraGuide guide, RectD workArea, SizeD screen)
    {
        var canvas = guide.CanvasSize(screen);
        var picture = Math.Min(180, Math.Max(150, (CardWidth - 20) * canvas.Height / canvas.Width));
        var height = Round(picture + 108);
        var x = guide.Corner.IsLeft() ? workArea.X + CardInset : workArea.Right - CardInset - CardWidth;
        var y = guide.Corner.IsTop() ? workArea.Y + CardInset : workArea.Bottom - CardInset - height;
        return (picture, new RectD(x, y, CardWidth, height).Integral());
    }

    /// <summary>The guide after letting go of its panel at <paramref name="panel"/>: it lands on the nearest corner.</summary>
    public static CameraGuide Dropped(this CameraGuide guide, RectD panel, RectD area) => area.IsEmpty ? guide : guide with
    {
        Corner = NearestCorner(new PointD((panel.MidX - area.X) / area.Width, (panel.MidY - area.Y) / area.Height)),
    };

    static double Ratio(GuideAspect aspect) => aspect switch
    {
        GuideAspect.Portrait => 3.0 / 4,
        GuideAspect.Square => 1,
        GuideAspect.Classic => 4.0 / 3,
        _ => 16.0 / 9,
    };

    /// <summary>Clipper's heights at 1080.</summary>
    static double BaseHeight(GuideAspect aspect, GuideSize size) => (aspect switch
    {
        GuideAspect.Portrait => new[] { 400, 460, 500, 540 },
        GuideAspect.Square => [300, 360, 420, 460],
        GuideAspect.Classic => [300, 360, 432, 480],
        _ => [270, 300, 340, 380],
    })[(int)size];

    /// <summary>Truncated to an even number, at least 2.</summary>
    static double Even(double value) => Math.Max(2, Math.Floor(Math.Truncate(value) / 2) * 2);
    static double Round(double value) => Math.Round(value, MidpointRounding.AwayFromZero);

    /// <summary>Scaled to fit the slot, centered in it.</summary>
    static RectD Contain(SizeD size, RectD slot)
    {
        if (size.IsEmpty) return slot;
        var scale = Math.Min(slot.Width / size.Width, slot.Height / size.Height);
        double width = size.Width * scale, height = size.Height * scale;
        return new RectD(slot.X + (slot.Width - width) / 2, slot.Y + (slot.Height - height) / 2, width, height);
    }
}

/// <summary>
/// One <c>camera_guide_set</c> per gesture (<c>CameraGuideSettler</c>): a change is sent once the guide has held still for
/// <see cref="Delay"/>, with how long ago it landed. The first, the state at the start, waits the same: a change in its
/// first moments replaces it and keeps its time. Times are any one clock's.
/// </summary>
public sealed class CameraGuideSettler
{
    /// <param name="At">When it landed.</param>
    /// <param name="IsStart">The state at the start of the recording, not a change of the person's.</param>
    public sealed record Line(CameraGuide Guide, TimeSpan At, bool IsStart)
    {
        /// <summary>What goes in <c>settled_ms_ago</c>.</summary>
        public double SettledMsAgo(TimeSpan now) => Math.Max(0, (now - At).TotalMilliseconds);
    }

    public static readonly TimeSpan Delay = TimeSpan.FromMilliseconds(300);

    CameraGuide? logged;
    TimeSpan moved;

    public bool IsActive { get; private set; }
    public Line? Pending { get; private set; }
    /// <summary>When the pending one is due.</summary>
    public TimeSpan? Due => Pending is null ? null : moved + Delay;

    /// <summary>The recording starts with this guide.</summary>
    public void Begin(CameraGuide guide, TimeSpan now)
    {
        IsActive = true;
        logged = null;
        moved = now;
        Pending = new Line(guide, now, IsStart: true);
    }

    /// <summary>The recording is over: what has not settled is dropped.</summary>
    public void End()
    {
        IsActive = false;
        logged = null;
        Pending = null;
    }

    /// <summary>The guide lands somewhere. Nothing is sent yet.</summary>
    public void Propose(CameraGuide guide, TimeSpan now)
    {
        if (!IsActive) return;
        moved = now;
        if (Pending is { IsStart: true } first) Pending = first with { Guide = guide };
        else Pending = guide == logged ? null : new Line(guide, now, IsStart: false);
    }

    /// <summary>What to send, if the guide has held still.</summary>
    public Line? Settle(TimeSpan now)
    {
        if (Pending is not { } line || now - moved < Delay) return null;
        Pending = null;
        if (line.Guide == logged) return null;
        logged = line.Guide;
        return line;
    }
}
