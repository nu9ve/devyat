using Stalker.Core;

namespace Stalker.IconPanel;

/// <summary>Where the panel goes, in pixels of the whole desktop. Only arithmetic.</summary>
static class PanelPlacement
{
    /// <param name="icon">The icon's place; null when Windows does not say it.</param>
    /// <param name="screen">The screen of the icon, whole.</param>
    /// <param name="work">What the taskbar leaves of it.</param>
    /// <param name="size">Of the panel; it is cut when the screen is smaller.</param>
    public static RectD Of(RectD? icon, RectD screen, RectD work, SizeD size, double gap)
    {
        var width = Math.Min(size.Width, work.Width - 2 * gap);
        var height = Math.Min(size.Height, work.Height - 2 * gap);
        double x, y;
        if (icon is not { } at)
        {
            // The corner where the notification area is, for each side the taskbar can be on.
            x = work.X > screen.X ? work.X + gap : work.Right - width - gap;
            y = work.Y > screen.Y ? work.Y + gap : work.Bottom - height - gap;
        }
        else if (at.MidY >= work.Bottom) (x, y) = (at.MidX - width / 2, work.Bottom - height - gap);
        else if (at.MidY <= work.Y) (x, y) = (at.MidX - width / 2, work.Y + gap);
        else if (at.MidX <= work.X) (x, y) = (work.X + gap, at.Bottom - height);
        else if (at.MidX >= work.Right) (x, y) = (work.Right - width - gap, at.Bottom - height);
        // Inside the work area: among the hidden icons, or on a taskbar that hides itself.
        else (x, y) = (at.MidX - width / 2, at.Y - gap - height >= work.Y + gap ? at.Y - gap - height : at.Bottom + gap);
        return new RectD(Within(x, work.X + gap, work.Right - gap - width), Within(y, work.Y + gap, work.Bottom - gap - height), width, height);
    }

    static double Within(double value, double low, double high) => Math.Max(low, Math.Min(value, high));
}
