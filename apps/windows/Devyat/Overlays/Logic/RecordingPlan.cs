using Devyat.Core;

namespace Devyat.Overlays;

internal enum RecordingOverlayKind { None, Clock, Guide }

/// <summary>What the status pill says, in the clock and in the guide.</summary>
internal sealed record RecordingStatus(RecordingPhase Phase, int Countdown, string Clock, int Markers, string? Warning)
{
    public static RecordingStatus From(DevyatState state) => new(state.Phase, state.Recording.Countdown, state.ShortClock,
        state.Recording.Markers, state.Recording.Issues.Count > 0 ? state.Recording.Issues[^1] : null);

    public string Text => Phase switch
    {
        RecordingPhase.Countdown => $"Empieza en {Countdown}",
        RecordingPhase.Preparing => "Preparando…",
        RecordingPhase.Stopping => "Guardando…",
        _ => Clock,
    };

    /// <summary>For a screen reader: the time alone says nothing.</summary>
    public string SpokenText
    {
        get
        {
            if (Phase != RecordingPhase.Recording) return Text;
            var markers = Markers switch { 0 => "", 1 => ", 1 marcador", _ => $", {Markers} marcadores" };
            return $"Grabando, {Clock}{markers}{(Warning is null ? "" : $". Aviso: {Warning}")}";
        }
    }
}

internal static class RecordingPlan
{
    /// <summary>
    /// How many bars of the voice fit beside the time in that width, in points: all, a few or none, since a small camera frame
    /// has less room.
    /// </summary>
    public static int WaveBarsIn(double room, RecordingStatus status)
    {
        // The edges, the beat and the time; what is beside them only sometimes.
        var taken = 104 + (status.Text.Length > 5 ? 16 : 0) + (status.Markers > 0 ? 42 : 0) + (status.Warning is null ? 0 : 22);
        foreach (var count in new[] { WaveBars.OfRecording, 6 })
            if (room >= taken + count * WaveBarWidth) return count;
        return 0;
    }

    public const double WaveBarWidth = 4;

    /// <summary>What is seen in this phase. A window has no guide: Clipper puts the camera over a screen.</summary>
    /// <param name="hidden">The person put the guide away until the next recording.</param>
    public static RecordingOverlayKind Kind(RecordingPhase phase, OverlayMode mode, CaptureMode capture, bool hidden) =>
        phase == RecordingPhase.Idle || mode == OverlayMode.None || hidden ? RecordingOverlayKind.None
        : mode == OverlayMode.Camera && capture != CaptureMode.Window ? RecordingOverlayKind.Guide
        : RecordingOverlayKind.Clock;
}

/// <summary>What is recorded of the desktop, for the guide.</summary>
/// <param name="Pixels">Its place on the desktop.</param>
/// <param name="Video">The pixels the video has.</param>
internal sealed record RecordedArea(RectD Pixels, SizeD Video, OverlayDisplay Display)
{
    /// <summary>The part of it that the taskbar does not cover: where the card goes.</summary>
    public RectD Visible => Display.WorkArea.Intersect(Pixels) ?? Pixels;

    /// <summary>
    /// What the engine says it records or, before it starts, what the preset asks for. Null for a window, or without the
    /// preset's display.
    /// </summary>
    public static RecordedArea? Of(RecordingPreset preset, RecordedScreen? recorded, IReadOnlyList<OverlayDisplay> displays)
    {
        if (preset.CaptureMode == CaptureMode.Window) return null;
        if (recorded is { Bounds.IsEmpty: false })
        {
            var display = displays.FirstOrDefault(one => one.Id == recorded.DisplayId) ?? DisplayChoice.At(displays, recorded.Bounds.Center);
            return display is null ? null : new(recorded.Bounds, Size(recorded.Bounds, preset), display);
        }
        if (DisplayChoice.ById(displays, preset.DisplayId) is not { } chosen) return null;
        var pixels = preset.CaptureMode == CaptureMode.Region ? chosen.Frame.ToPixels(preset.Region.Rect) : chosen.Frame.Pixels;
        return pixels.IsEmpty ? null : new(pixels, Size(pixels, preset), chosen);
    }

    static SizeD Size(RectD pixels, RecordingPreset preset) => CameraGuideMath.VideoSize(pixels.Size, preset.MaximumDimension);
}

/// <summary>Where the guide is and how: the dashed frame over the camera's place, or the card in a corner.</summary>
/// <param name="Frame">In pixels of the desktop.</param>
/// <param name="Radius">In pixels; only of the frame, the card has its skin's.</param>
internal readonly record struct GuidePlace(bool IsCard, RectD Frame, double Radius)
{
    /// <summary>With less than this, in points, the frame has no room for its controls: a small region.</summary>
    static readonly SizeD Smallest = new(200, 104);

    public static GuidePlace Of(CameraGuide guide, RecordedArea area)
    {
        if (guide.Layout == GuideLayout.Pip)
        {
            var frame = guide.OverlayFrame(area.Pixels, area.Video);
            var points = area.Display.Frame.ToPoints(frame);
            if (points.Width >= Smallest.Width && points.Height >= Smallest.Height)
                return new(false, frame, guide.OverlayRadius(area.Pixels, area.Video));
        }
        var (_, card) = guide.CardFrame(area.Display.Frame.ToPoints(area.Visible), area.Video);
        return new(true, area.Display.Frame.ToPixels(card), 0);
    }
}

/// <summary>What the guide's controls have open: the layouts, the shapes or the sizes, each one a click away.</summary>
internal enum GuidePicker { None, Layout, Aspect, Size }

internal static class GuideText
{
    public const string DropHint = "Suelta cerca de una esquina";
    /// <summary>With the pointer over it. A tooltip would be a window of its own, and would be seen in the video.</summary>
    public const string HoverHint = "Arrástralo a una esquina · no sale en el video";

    public static string Name(CameraGuide guide) => guide.Layout == GuideLayout.Pip
        ? $"Recuadro de la cámara, {guide.Corner.Title()}" : $"Recuadro de la cámara: {guide.Layout.Title()}";

    public static string Help(CameraGuide guide)
    {
        if (guide.Layout == GuideLayout.Pip)
            return $"Donde Clipper pondrá la cámara en multicam ({guide.Corner.Title()}). Arrástralo a otra esquina o elige una en la cuadrícula; no sale en el video.";
        var side = guide.Layout.HasSide() ? guide.IsCameraOnRight ? ", cámara a la derecha" : ", cámara a la izquierda" : "";
        return $"Cómo quedará en Clipper: {guide.Layout.Title().ToLowerInvariant()}{side}. Arrastra la tarjeta o usa la cuadrícula; no sale en el video.";
    }

    /// <summary>A cell of the corner grid. With a layout that has sides, the column is the side.</summary>
    public static string Corner(GuideCorner corner, bool hasSide)
    {
        if (hasSide) return corner.IsLeft() ? "Cámara a la izquierda" : "Cámara a la derecha";
        var title = corner.Title();
        return char.ToUpperInvariant(title[0]) + title[1..];
    }

    public static bool IsOn(GuideCorner cell, CameraGuide guide) =>
        guide.Layout.HasSide() ? cell.IsLeft() == guide.Corner.IsLeft() : cell == guide.Corner;
}

/// <summary>The layout as a glyph: where the camera is in a frame, in 0…1; null when there is none.</summary>
internal static class GuideGlyph
{
    public static readonly RectD ScreenOnly = new(0.2, 0.3, 0.6, 0.4);

    public static RectD? Camera(GuideLayout layout, bool right) => layout switch
    {
        GuideLayout.Pip => new(right ? 0.6 : 0.08, 0.15, 0.32, 0.4),
        GuideLayout.PipCenter => new(0.25, 0.25, 0.5, 0.5),
        GuideLayout.SplitFocus => new(right ? 2.0 / 3 : 0, 0, 1.0 / 3, 1),
        GuideLayout.SplitEqual => new(right ? 0.5 : 0, 0, 0.5, 1),
        GuideLayout.CineRail => new(right ? 0.72 : 0.06, 0.12, 0.22, 0.76),
        GuideLayout.Diptych => new(right ? 0.58 : 0.06, 0.18, 0.36, 0.64),
        GuideLayout.Doors => new(right ? 0.45 : 0.08, 0.2, 0.47, 0.6),
        GuideLayout.Screen => null,
        _ => new(0, 0, 1, 1),
    };
}

/// <summary>The grid of layouts, which fills the width it has (<c>LazyVGrid</c> with adaptive columns).</summary>
internal static class GuideGrid
{
    public const double Gap = 6;
    const double Narrowest = 58, Widest = 96;

    public static (int Columns, double Width) For(double available, int count)
    {
        var columns = Math.Clamp((int)Math.Floor((available + Gap) / (Narrowest + Gap)), 1, Math.Max(1, count));
        return (columns, Math.Clamp((available - Gap * (columns - 1)) / columns, 1, Widest));
    }

    /// <summary>The largest size of this shape that fits.</summary>
    public static SizeD Fit(SizeD shape, SizeD room)
    {
        if (shape.IsEmpty || room.IsEmpty) return default;
        var scale = Math.Min(room.Width / shape.Width, room.Height / shape.Height);
        return new(shape.Width * scale, shape.Height * scale);
    }
}
