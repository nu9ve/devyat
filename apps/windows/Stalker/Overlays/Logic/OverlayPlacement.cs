using Stalker.Core;

namespace Stalker.Overlays;

// Everything in Logic\ is without WinUI, with the numbers of Overlays.swift and GlassSweep.swift, so it can be tested
// apart. Lengths are in points unless a name says pixels; the desktop is always in physical pixels.

/// <summary>A display of the desktop, as the overlays need it.</summary>
/// <param name="Id">The engine's <c>display_id</c>, which goes in a preset's <c>displayUUID</c>.</param>
/// <param name="WorkArea">What the taskbar leaves, in pixels of the desktop.</param>
internal sealed record OverlayDisplay(nint Handle, string Id, DisplayFrame Frame, RectD WorkArea, bool IsPrimary);

/// <summary>Which display each overlay goes on.</summary>
internal static class DisplayChoice
{
    public static OverlayDisplay? Primary(IReadOnlyList<OverlayDisplay> displays) =>
        displays.FirstOrDefault(display => display.IsPrimary) ?? displays.FirstOrDefault();

    /// <summary>The one with this id; null is the main one. A saved one that is not connected gives none.</summary>
    public static OverlayDisplay? ById(IReadOnlyList<OverlayDisplay> displays, string? id) =>
        id is null ? Primary(displays) : displays.FirstOrDefault(display => display.Id == id);

    /// <summary>The one under a pixel of the desktop, or the main one.</summary>
    public static OverlayDisplay? At(IReadOnlyList<OverlayDisplay> displays, PointD pixel) =>
        displays.FirstOrDefault(display => Holds(display.Frame.Pixels, pixel)) ?? Primary(displays);

    // The far edges belong to the display beside it.
    static bool Holds(RectD bounds, PointD pixel) =>
        pixel.X >= bounds.X && pixel.X < bounds.Right && pixel.Y >= bounds.Y && pixel.Y < bounds.Bottom;
}

/// <summary>Where the clock and the note's bubble go (<c>OverlayLayout</c>).</summary>
internal static class OverlayPlacement
{
    public static readonly SizeD ClockWindow = new(260, 56);
    /// <summary>The bubble's window; the room around the bubble is for its way in and out.</summary>
    public static readonly SizeD BubbleWindow = new(560, 360);
    public static readonly SizeD Bubble = new(460, 250);
    /// <summary>Room around the camera guide, so it can swell in the hand without being cut.</summary>
    public const double GuideMargin = 10;
    /// <summary>The clock's opacity with the pointer near it.</summary>
    public const double NearOpacity = 0.18;
    const double ClockGap = 8;

    /// <summary>Top center of the work area, in pixels.</summary>
    /// <param name="textScale">Windows' text size, 1 to 2.25: the window grows with it.</param>
    public static RectD ClockFrame(OverlayDisplay display, double textScale = 1)
    {
        var scale = display.Frame.Scale;
        double width = Round(ClockWindow.Width * textScale * scale), height = Round(ClockWindow.Height * textScale * scale);
        return new RectD(Round(display.WorkArea.MidX - width / 2), Round(display.WorkArea.Y + ClockGap * scale), width, height);
    }

    /// <summary>Where the pointer makes the clock fade.</summary>
    public static RectD ClockZone(RectD frame, double scale) =>
        new(frame.X + 40 * scale, frame.Y - 24 * scale, frame.Width - 80 * scale, frame.Height + 48 * scale);

    /// <summary>Centered, a little above the middle, where the eyes go first; in pixels.</summary>
    public static RectD BubbleFrame(DisplayFrame display, double textScale = 1)
    {
        var area = display.Pixels;
        double width = Math.Min(area.Width, Round(BubbleWindow.Width * textScale * display.Scale));
        double height = Math.Min(area.Height, Round(BubbleWindow.Height * textScale * display.Scale));
        return new RectD(Round(area.MidX - width / 2), Round(area.MidY - height / 2 - area.Height * 0.06), width, height)
            .MovedInside(area);
    }

    static double Round(double value) => Math.Round(value, MidpointRounding.AwayFromZero);
}

/// <summary>How a window stays out of what captures the screen.</summary>
internal enum CaptureShield
{
    /// <summary>It is captured like any other.</summary>
    None,
    /// <summary>Its content is not, but a black box is seen in its place.</summary>
    Black,
    Excluded,
}

internal static class OverlayCapture
{
    /// <summary>The screen is being captured, or about to.</summary>
    public static bool IsCapturing(RecordingPhase phase) =>
        phase is RecordingPhase.Preparing or RecordingPhase.Recording or RecordingPhase.Stopping;

    /// <summary>
    /// Whether an overlay may be on screen. While it records, only one that Windows leaves out of the video for sure, or
    /// one that the person wants in it: a black box is as bad as the overlay.
    /// </summary>
    public static bool MayShow(CaptureShield shield, bool belongsInVideo, bool isCapturing) =>
        !isCapturing || belongsInVideo || shield == CaptureShield.Excluded;
}
