using System.Globalization;
using Stalker.Core;

namespace Stalker.Overlays;

/// <summary>What a key does to the region.</summary>
internal enum RegionCommand
{
    None, Confirm, Cancel,
    MoveLeft, MoveUp, MoveRight, MoveDown,
    /// <summary>Its right side to the left: narrower.</summary>
    Narrower, Wider, Shorter, Taller,
    /// <summary>A region in the middle, for whoever does not draw it.</summary>
    Create, WholeDisplay, NextDisplay, PreviousDisplay,
}

/// <summary>
/// The region being chosen, on one of the displays: what the pointer and the keys do to it (<c>RegionSelector.swift</c>).
/// Everything is in points of its display, as the preset keeps it.
/// </summary>
internal sealed class RegionSelection
{
    /// <summary>What Shift makes of a step.</summary>
    const int BigStep = 10;

    RegionHandle handle;
    PointD anchor;
    RectD start;
    (int Display, RectD? Region) before;
    bool isDrawing;

    public RegionSelection(IReadOnlyList<OverlayDisplay> displays, int current, RectD? region)
    {
        Displays = displays;
        Current = current;
        Region = region is { } saved ? RegionMath.Fitted(saved, Size) : null;
    }

    public IReadOnlyList<OverlayDisplay> Displays { get; }
    /// <summary>The display the region is on.</summary>
    public int Current { get; private set; }
    /// <summary>Null until one is drawn.</summary>
    public RectD? Region { get; private set; }
    public bool IsDragging => isDrawing || handle != RegionHandle.None;

    public OverlayDisplay Display => Displays[Current];
    SizeD Size => Display.Frame.Points.Size;

    /// <summary>The preset's own region, if it records one, on its display; or none, on the display the person looks at.</summary>
    public static RegionSelection? From(RecordingPreset preset, IReadOnlyList<OverlayDisplay> displays, PointD pointer)
    {
        if (displays.Count == 0) return null;
        var display = DisplayChoice.ById(displays, preset.DisplayId) ?? DisplayChoice.At(displays, pointer) ?? displays[0];
        return new(displays, IndexOf(displays, display), preset.CaptureMode == CaptureMode.Region ? preset.Region.Rect : null);
    }

    static int IndexOf(IReadOnlyList<OverlayDisplay> displays, OverlayDisplay display)
    {
        for (var index = 0; index < displays.Count; index++)
            if (ReferenceEquals(displays[index], display)) return index;
        return 0;
    }

    /// <summary>What the pointer would take at a point of a display.</summary>
    public RegionHandle HitTest(int display, PointD point) =>
        display == Current && Region is { } region ? RegionMath.HitTest(region, point) : RegionHandle.None;

    /// <summary>The button goes down: a handle, the region, or a new one that starts here.</summary>
    public void Press(int display, PointD point)
    {
        before = (Current, Region);
        anchor = point;
        handle = HitTest(display, point);
        if (handle != RegionHandle.None && Region is { } region)
        {
            start = region;
            return;
        }
        Current = display;
        Region = null;
        isDrawing = true;
    }

    public void Drag(PointD point)
    {
        if (isDrawing) Region = RegionMath.Draw(anchor, point, Size);
        else if (handle != RegionHandle.None) Region = RegionMath.Drag(start, handle, point.X - anchor.X, point.Y - anchor.Y, Size);
    }

    /// <summary>The button goes up. A click, or a region too small to record, leaves the one there was.</summary>
    public void Release()
    {
        if (isDrawing && !(Region is { } region && RegionMath.IsValid(region))) (Current, Region) = before;
        isDrawing = false;
        handle = RegionHandle.None;
    }

    /// <summary>The system took the pointer away.</summary>
    public void Abandon()
    {
        if (IsDragging) (Current, Region) = before;
        isDrawing = false;
        handle = RegionHandle.None;
    }

    /// <summary>What a key does to the region. True when something changed.</summary>
    public bool Apply(RegionCommand command, bool isBig)
    {
        if (IsDragging) return false;
        double step = isBig ? BigStep : 1;
        var old = (Current, Region);
        switch (command)
        {
            case RegionCommand.WholeDisplay:
                Region = Display.Frame.Points;
                break;
            case RegionCommand.NextDisplay or RegionCommand.PreviousDisplay:
                Current = (Current + (command == RegionCommand.NextDisplay ? 1 : Displays.Count - 1)) % Displays.Count;
                if (Region is { } moved) Region = RegionMath.Fitted(moved, Size);
                break;
            case RegionCommand.None or RegionCommand.Confirm or RegionCommand.Cancel:
                break;
            default:
                // Without a region, the first arrow puts one to move.
                if (Region is not { } region) Region = Default();
                else if (command != RegionCommand.Create) Region = Step(region, command, step);
                break;
        }
        return old != (Current, Region);
    }

    RectD Step(RectD region, RegionCommand command, double step) => command switch
    {
        RegionCommand.MoveLeft => RegionMath.Nudge(region, -step, 0, Size),
        RegionCommand.MoveRight => RegionMath.Nudge(region, step, 0, Size),
        RegionCommand.MoveUp => RegionMath.Nudge(region, 0, -step, Size),
        RegionCommand.MoveDown => RegionMath.Nudge(region, 0, step, Size),
        // Without sticking to the edges, or a side could not leave them a point at a time.
        RegionCommand.Narrower => RegionMath.Drag(region, RegionHandle.Right, -step, 0, Size, snap: 0),
        RegionCommand.Wider => RegionMath.Drag(region, RegionHandle.Right, step, 0, Size, snap: 0),
        RegionCommand.Shorter => RegionMath.Drag(region, RegionHandle.Bottom, 0, -step, Size, snap: 0),
        _ => RegionMath.Drag(region, RegionHandle.Bottom, 0, step, Size, snap: 0),
    };

    /// <summary>The factory region of a preset, or half of a small display, in the middle.</summary>
    RectD Default()
    {
        var region = new CaptureRegion().Rect;
        double width = region.Width <= Size.Width ? region.Width : Size.Width / 2;
        double height = region.Height <= Size.Height ? region.Height : Size.Height / 2;
        return new RectD(Math.Floor((Size.Width - width) / 2), Math.Floor((Size.Height - height) / 2), Math.Floor(width), Math.Floor(height));
    }

    /// <summary>What confirming saves; null with nothing that can be recorded.</summary>
    public RectD? Confirmed => Region is { } region ? RegionMath.Confirmed(region, Size) : null;

    /// <summary>«1920 × 1080 px · 1280 × 720 pt»: the pixels that are recorded, and the points the preset keeps.</summary>
    public string? Label
    {
        get
        {
            if (Region is not { } region) return null;
            // What would be saved, so the label never says a point less than the video.
            var whole = Confirmed ?? region;
            var pixels = Display.Frame.ToPixels(whole);
            return string.Create(CultureInfo.InvariantCulture, $"{(long)pixels.Width} × {(long)pixels.Height} px · {StalkerText.Region(whole)}");
        }
    }

    /// <summary>The preset with this region on its display, which stops being one of the extra ones.</summary>
    public RecordingPreset? Saved(RecordingPreset preset) => Confirmed is not { } region ? null : preset.WithRegion(region) with
    {
        DisplayId = Display.Id,
        AdditionalDisplayIds = preset.AdditionalDisplayIds.Where(id => id != Display.Id).ToArray(),
    };
}
