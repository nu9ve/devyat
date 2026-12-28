using Microsoft.Win32;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using static Stalker.Platform.GdiPlus;
using TrayIconState = Stalker.Core.TrayIcon;

namespace Stalker.Platform;

/// <summary>What the icon draws. Equal pictures are not drawn twice.</summary>
/// <param name="Countdown">The number, only in the countdown.</param>
/// <param name="Size">In pixels: the size of the taskbar's screen.</param>
readonly record struct TrayPicture(TrayIconState State, int Countdown, bool IsCameraOn, int Size, uint Ink, uint Red, uint Amber, uint Green);

/// <summary>
/// The icon of the notification area, drawn here from the mark (nu9ve-icon-v1): in one color, as the taskbar's own, with the
/// states of the Mac's. Only recording, a problem and a note have color, and each has another shape as well.
/// </summary>
static unsafe class TrayArt
{
    /// <summary>The side of the mark's drawing.</summary>
    const float Box = 1024;
    const float Middle = Box / 2;
    /// <summary>The template of the menu bar is the mark 1.2 times larger, about its middle.</summary>
    const float Grow = 1.2f;
    const float Stroke = 46;

    /// <summary>The picture for a state, with the colors that read on the taskbar as it is now.</summary>
    public static TrayPicture Of(TrayIconState state, int countdown, bool isCameraOn, int size)
    {
        var bar = IsTaskbarLight() ? ThemeColor.Hex("#EEEEEE") : ThemeColor.Hex("#1C1C1C");
        var roles = ThemeService.Current.Roles;
        uint Of(ThemeColor color)
        {
            var (red, green, blue) = color.Readable([bar], 3).Bytes;
            return 0xFF000000 | (uint)red << 16 | (uint)green << 8 | blue;
        }
        return new TrayPicture(state, state == TrayIconState.Countdown ? countdown : 0, isCameraOn, size,
            Of(bar.Luminance > 0.5 ? ThemeColor.Hex("#1A1A1A") : ThemeColor.White), Of(roles.Danger), Of(roles.Warning), Of(roles.Success));
    }

    /// <summary>The taskbar has its own light or dark, apart from the apps'.</summary>
    static bool IsTaskbarLight()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
            return key?.GetValue("SystemUsesLightTheme") is int and not 0;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or System.Security.SecurityException) { return false; }
    }

    /// <summary>An icon the caller destroys, or 0.</summary>
    public static nint Draw(TrayPicture picture)
    {
        if (!IsReady || GdipCreateBitmapFromScan0(picture.Size, picture.Size, 0, Argb32, 0, out var bitmap) != 0) return 0;
        nint icon = 0;
        if (GdipGetImageGraphicsContext(bitmap, out var graphics) == 0)
        {
            _ = GdipSetSmoothingMode(graphics, AntiAlias);
            _ = GdipSetPixelOffsetMode(graphics, HalfPixel);
            _ = GdipScaleWorldTransform(graphics, picture.Size / Box, picture.Size / Box, 0);
            // Under this, a line of the mark disappears in a small icon.
            new Pencil(graphics, 1.15f * Box / picture.Size).Draw(picture);
            _ = GdipDeleteGraphics(graphics);
            _ = GdipCreateHICONFromBitmap(bitmap, out icon);
        }
        _ = GdipDisposeImage(bitmap);
        return icon;
    }

    static float Grown(float at) => Middle + (at - Middle) * Grow;

    /// <summary>Draws in the 1024 box.</summary>
    readonly struct Pencil(nint graphics, float thinnest)
    {
        public void Draw(TrayPicture picture)
        {
            switch (picture.State)
            {
                case TrayIconState.Note: Microphone(picture.Red); break;
                case TrayIconState.Countdown: Number(picture.Countdown, picture.Ink); break;
                case TrayIconState.Preparing: Mark(picture.Ink & 0x00FFFFFF | 0x80000000); break;
                case TrayIconState.Recording: Stop(picture.Red); break;
                case TrayIconState.Warning: Triangle(picture.Amber); break;
                case TrayIconState.Stopping: Hourglass(picture.Ink); break;
                default: Mark(picture.Ink); break;
            }
            // The Mac writes «●» beside its icon while a camera is on.
            if (picture.IsCameraOn) Disc(picture.Green, 850, 850, 160);
        }

        /// <summary>The viewfinder and its lens.</summary>
        void Mark(uint color)
        {
            Disc(color, Middle, Middle, 150 * Grow);
            Ring(color, 206 * Grow, Math.Max(0.6f * Stroke * Grow, thinnest * 0.8f));
            var width = Math.Max(Stroke * Grow, thinnest);
            const float arm = 92;
            foreach (var x in (ReadOnlySpan<float>)[236, 788])
                foreach (var y in (ReadOnlySpan<float>)[236, 788])
                {
                    var towardX = x < Middle ? arm : -arm;
                    var towardY = y < Middle ? arm : -arm;
                    Line(color, width, new(Grown(x + towardX), Grown(y)), new(Grown(x), Grown(y)), new(Grown(x), Grown(y + towardY)));
                }
        }

        void Microphone(uint color)
        {
            var width = Math.Max(76, thinnest);
            Line(color, 270, new(Middle, 240), new(Middle, 470));
            if (GdipCreatePen1(color, width, 0, out var pen) == 0)
            {
                _ = GdipSetPenLineCap197819(pen, RoundCap, RoundCap, 0);
                _ = GdipDrawArc(graphics, pen, Middle - 250, 230, 500, 500, 0, 180);
                _ = GdipDeletePen(pen);
            }
            Line(color, width, new(Middle, 740), new(Middle, 900));
            Line(color, width, new(Middle - 140, 910), new(Middle + 140, 910));
        }

        /// <summary>«Detener»: what the click does while it records.</summary>
        void Stop(uint color)
        {
            Disc(color, Middle, Middle, 470);
            Box4(Contrast(color), 350, 350, 674, 674);
        }

        void Triangle(uint color)
        {
            var corners = stackalloc PointF[] { new(Middle, 150), new(930, 860), new(94, 860) };
            if (GdipCreateSolidFill(color, out var brush) == 0)
            {
                _ = GdipFillPolygon(graphics, brush, corners, 3, 0);
                _ = GdipDeleteBrush(brush);
            }
            if (GdipCreatePen1(color, 110, 0, out var pen) == 0)
            {
                _ = GdipSetPenLineJoin(pen, RoundJoin);
                _ = GdipDrawPolygon(graphics, pen, corners, 3);
                _ = GdipDeletePen(pen);
            }
            var mark = Contrast(color);
            var width = Math.Max(96, thinnest);
            Line(mark, width, new(Middle, 400), new(Middle, 610));
            Disc(mark, Middle, 770, width * 0.58f);
        }

        void Hourglass(uint color)
        {
            var width = Math.Max(84, thinnest);
            Line(color, width, new(230, 110), new(794, 110));
            Line(color, width, new(230, 914), new(794, 914));
            Line(color, width, new(300, 110), new(300, 270), new(Middle, 512), new(724, 270), new(724, 110));
            Line(color, width, new(300, 914), new(300, 754), new(Middle, 512), new(724, 754), new(724, 914));
            Box4(color, 380, 780, 644, 900);
        }

        void Number(int number, uint color)
        {
            var text = Math.Clamp(number, 0, 99).ToString(System.Globalization.CultureInfo.InvariantCulture);
            if (GdipCreateFontFamilyFromName("Segoe UI", 0, out var family) != 0) { Mark(color); return; }
            if (GdipCreatePath(0, out var path) == 0)
            {
                if (GdipAddPathString(path, text, text.Length, family, Bold, Box, new RectF(), 0) == 0
                    && GdipGetPathWorldBounds(path, out var bounds, 0, 0) == 0 && bounds is { Width: > 0, Height: > 0 }
                    && GdipCreateSolidFill(color, out var brush) == 0)
                {
                    // As large as it fits, with the figures in the middle whatever the font leaves around them.
                    var scale = Math.Min(Box * 0.98f / bounds.Width, Box * 0.92f / bounds.Height);
                    _ = GdipTranslateWorldTransform(graphics, Middle, Middle, 0);
                    _ = GdipScaleWorldTransform(graphics, scale, scale, 0);
                    _ = GdipTranslateWorldTransform(graphics, -(bounds.X + bounds.Width / 2), -(bounds.Y + bounds.Height / 2), 0);
                    _ = GdipFillPath(graphics, brush, path);
                    _ = GdipTranslateWorldTransform(graphics, bounds.X + bounds.Width / 2, bounds.Y + bounds.Height / 2, 0);
                    _ = GdipScaleWorldTransform(graphics, 1 / scale, 1 / scale, 0);
                    _ = GdipTranslateWorldTransform(graphics, -Middle, -Middle, 0);
                    _ = GdipDeleteBrush(brush);
                }
                _ = GdipDeletePath(path);
            }
            _ = GdipDeleteFontFamily(family);
        }

        void Disc(uint color, float x, float y, float radius)
        {
            if (GdipCreateSolidFill(color, out var brush) != 0) return;
            _ = GdipFillEllipse(graphics, brush, x - radius, y - radius, radius * 2, radius * 2);
            _ = GdipDeleteBrush(brush);
        }

        void Ring(uint color, float radius, float width)
        {
            if (GdipCreatePen1(color, width, 0, out var pen) != 0) return;
            _ = GdipDrawEllipse(graphics, pen, Middle - radius, Middle - radius, radius * 2, radius * 2);
            _ = GdipDeletePen(pen);
        }

        void Box4(uint color, float left, float top, float right, float bottom)
        {
            if (GdipCreateSolidFill(color, out var brush) != 0) return;
            var corners = stackalloc PointF[] { new(left, top), new(right, top), new(right, bottom), new(left, bottom) };
            _ = GdipFillPolygon(graphics, brush, corners, 4, 0);
            _ = GdipDeleteBrush(brush);
        }

        void Line(uint color, float width, params ReadOnlySpan<PointF> points)
        {
            if (GdipCreatePen1(color, width, 0, out var pen) != 0) return;
            _ = GdipSetPenLineCap197819(pen, RoundCap, RoundCap, 0);
            _ = GdipSetPenLineJoin(pen, RoundJoin);
            fixed (PointF* first = points) _ = GdipDrawLines(graphics, pen, first, points.Length);
            _ = GdipDeletePen(pen);
        }

        /// <summary>White or black, whichever reads on the color.</summary>
        static uint Contrast(uint color)
        {
            var on = new ThemeColor((color >> 16 & 255) / 255.0, (color >> 8 & 255) / 255.0, (color & 255) / 255.0);
            return on.Contrast(ThemeColor.White) >= 3 ? 0xFFFFFFFF : 0xFF000000;
        }
    }
}
