namespace Stalker.Core;

/// <summary>
/// The ids the engine gives to the displays (<c>sources</c>), found by where each one is. Which id a display has is the
/// engine's rule, and presets are saved with it. A change of the displays makes them forgotten.
/// </summary>
public sealed class DisplayNames
{
    IReadOnlyList<RecordedScreen> screens = [];

    public bool IsKnown => screens.Count > 0;
    /// <summary>Goes up when they are forgotten: an answer asked for before is of other displays.</summary>
    public int Version { get; private set; }

    /// <param name="version"><see cref="Version"/> as it was when they were asked for.</param>
    public void Learn(IEnumerable<SourceChoice> displays, int version)
    {
        if (version == Version) screens = displays.Select(display => display.Screen).OfType<RecordedScreen>().Where(screen => screen.DisplayId is not null).ToArray();
    }

    public void Forget()
    {
        screens = [];
        Version++;
    }

    /// <summary>The id of the display with exactly this place, in pixels of the desktop; null when the engine has not said it.</summary>
    public string? At(RectD bounds) => screens.FirstOrDefault(screen => screen.Bounds == bounds)?.DisplayId;
}
