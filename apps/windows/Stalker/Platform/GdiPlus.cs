using System.Runtime.InteropServices;

namespace Stalker.Platform;

/// <summary>
/// The few calls of GDI+ that draw the icon: it is in every Windows, and needs no package. A failure draws nothing.
/// </summary>
static unsafe partial class GdiPlus
{
    public const int Argb32 = 0x0026200A;
    public const int AntiAlias = 4;
    public const int HalfPixel = 4;
    public const int RoundCap = 2;
    public const int RoundJoin = 2;
    public const int Bold = 1;

    [StructLayout(LayoutKind.Sequential)]
    public struct PointF(float x, float y)
    {
        public float X = x;
        public float Y = y;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct RectF
    {
        public float X;
        public float Y;
        public float Width;
        public float Height;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct StartupInput
    {
        public uint Version;
        public nint DebugCallback;
        public int SuppressBackgroundThread;
        public int SuppressExternalCodecs;
    }

    static readonly Lazy<bool> started = new(() => GdiplusStartup(out _, new StartupInput { Version = 1 }, 0) == 0);

    /// <summary>Starts it once for the process, which ends with it.</summary>
    public static bool IsReady => started.Value;

    [LibraryImport("gdiplus.dll")]
    private static partial int GdiplusStartup(out nuint token, in StartupInput input, nint output);

    [LibraryImport("gdiplus.dll")]
    public static partial int GdipCreateBitmapFromScan0(int width, int height, int stride, int format, nint scan, out nint bitmap);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipCreateHICONFromBitmap(nint bitmap, out nint icon);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipDisposeImage(nint image);

    [LibraryImport("gdiplus.dll")]
    public static partial int GdipGetImageGraphicsContext(nint image, out nint graphics);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipDeleteGraphics(nint graphics);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipSetSmoothingMode(nint graphics, int mode);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipSetPixelOffsetMode(nint graphics, int mode);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipScaleWorldTransform(nint graphics, float x, float y, int order);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipTranslateWorldTransform(nint graphics, float x, float y, int order);

    [LibraryImport("gdiplus.dll")]
    public static partial int GdipCreatePen1(uint color, float width, int unit, out nint pen);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipSetPenLineCap197819(nint pen, int start, int end, int dash);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipSetPenLineJoin(nint pen, int join);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipDeletePen(nint pen);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipCreateSolidFill(uint color, out nint brush);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipDeleteBrush(nint brush);

    [LibraryImport("gdiplus.dll")]
    public static partial int GdipDrawLines(nint graphics, nint pen, PointF* points, int count);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipDrawPolygon(nint graphics, nint pen, PointF* points, int count);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipFillPolygon(nint graphics, nint brush, PointF* points, int count, int mode);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipDrawEllipse(nint graphics, nint pen, float x, float y, float width, float height);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipFillEllipse(nint graphics, nint brush, float x, float y, float width, float height);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipDrawArc(nint graphics, nint pen, float x, float y, float width, float height, float start, float sweep);

    [LibraryImport("gdiplus.dll")]
    public static partial int GdipCreatePath(int mode, out nint path);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipDeletePath(nint path);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipFillPath(nint graphics, nint brush, nint path);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipGetPathWorldBounds(nint path, out RectF bounds, nint matrix, nint pen);
    [LibraryImport("gdiplus.dll", StringMarshalling = StringMarshalling.Utf16)]
    public static partial int GdipAddPathString(nint path, string text, int length, nint family, int style, float size, in RectF layout, nint format);
    [LibraryImport("gdiplus.dll", StringMarshalling = StringMarshalling.Utf16)]
    public static partial int GdipCreateFontFamilyFromName(string name, nint collection, out nint family);
    [LibraryImport("gdiplus.dll")]
    public static partial int GdipDeleteFontFamily(nint family);
}
