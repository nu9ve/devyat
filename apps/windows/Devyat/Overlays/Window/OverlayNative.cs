using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Devyat.Core;

namespace Devyat.Overlays;

/// <summary>What a window of the overlays does with the messages of Windows. Only P/Invoke or a post: it is called in the middle of others.</summary>
internal interface IOverlayMessages
{
    /// <summary>An answer in place of the window's own; null lets it answer.</summary>
    nint? Before(uint message, nint w);
    /// <summary>After the window answered.</summary>
    void After(uint message, nint w, nint l);
}

/// <summary>All the Win32 of the overlays.</summary>
internal static unsafe partial class OverlayNative
{
    public const uint GetMinMaxInfo = 0x0024, MouseActivate = 0x0021, DisplayChange = 0x007E, SettingChange = 0x001A,
        DpiChanged = 0x02E0, NcDestroy = 0x0082;
    public const nint DoNotActivate = 3; // MA_NOACTIVATE
    public const nint WorkAreaSetting = 0x002F; // SPI_SETWORKAREA

    const int ExtendedStyle = -20;
    const nint Layered = 0x00080000, Transparent = 0x20, ToolWindow = 0x80, NoActivate = 0x08000000, AppWindowStyle = 0x00040000;
    const uint LayeredAlpha = 2;
    const uint NoActivateOnMove = 0x10, NoOwnerOrder = 0x200;
    const nint TopMost = -1;
    const uint AffinityNone = 0, AffinityMonitor = 1, AffinityExclude = 0x11;
    const int DwmTransitionsOff = 3, DwmCorners = 33, DwmBorder = 34;
    const uint DwmNoColor = 0xFFFFFFFE, DwmSquare = 1;
    const nuint HookId = 0x5354;

    [StructLayout(LayoutKind.Sequential)] struct Point32 { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] struct Rect32 { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] struct MonitorInfo { public uint Size; public Rect32 Monitor, Work; public uint Flags; public fixed char Device[32]; }
    [StructLayout(LayoutKind.Sequential)] struct PowerStatus { public byte Line, Battery, Percent, Saver; public uint Left, Full; }

    [LibraryImport("user32.dll", EntryPoint = "GetWindowLongPtrW")] private static partial nint GetWindowLong(nint hwnd, int index);
    [LibraryImport("user32.dll", EntryPoint = "SetWindowLongPtrW")] private static partial nint SetWindowLong(nint hwnd, int index, nint value);
    [LibraryImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static partial bool SetLayeredWindowAttributes(nint hwnd, uint key, byte alpha, uint flags);
    [LibraryImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static partial bool SetWindowPos(nint hwnd, nint after, int x, int y, int width, int height, uint flags);
    [LibraryImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static partial bool SetWindowDisplayAffinity(nint hwnd, uint affinity);
    [LibraryImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static partial bool GetWindowDisplayAffinity(nint hwnd, out uint affinity);
    [LibraryImport("user32.dll")] private static partial int SetWindowRgn(nint hwnd, nint region, [MarshalAs(UnmanagedType.Bool)] bool redraw);
    [LibraryImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static partial bool GetCursorPos(out Point32 point);
    [LibraryImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static partial bool SetForegroundWindow(nint hwnd);
    [LibraryImport("user32.dll", EntryPoint = "FindWindowW", StringMarshalling = StringMarshalling.Utf16)] private static partial nint FindWindow(string? windowClass, string title);
    [LibraryImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static partial bool GetWindowRect(nint hwnd, out Rect32 rect);
    [LibraryImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static partial bool EnumDisplayMonitors(nint dc, nint clip, delegate* unmanaged[Stdcall]<nint, nint, nint, nint, int> found, nint data);
    [LibraryImport("user32.dll", EntryPoint = "GetMonitorInfoW")] private static partial int GetMonitorInfo(nint monitor, MonitorInfo* info);
    [LibraryImport("user32.dll")] private static partial int GetDisplayConfigBufferSizes(uint flags, out uint paths, out uint modes);
    [LibraryImport("user32.dll")] private static partial int QueryDisplayConfig(uint flags, ref uint pathCount, byte* paths, ref uint modeCount, byte* modes, nint topology);
    [LibraryImport("user32.dll")] private static partial int DisplayConfigGetDeviceInfo(byte* packet);
    [LibraryImport("shcore.dll")] private static partial int GetDpiForMonitor(nint monitor, int kind, out uint x, out uint y);
    [LibraryImport("gdi32.dll")] private static partial nint CreateRoundRectRgn(int left, int top, int right, int bottom, int width, int height);
    [LibraryImport("gdi32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static partial bool DeleteObject(nint handle);
    [LibraryImport("dwmapi.dll")] private static partial int DwmSetWindowAttribute(nint hwnd, int attribute, in uint value, int size);
    [LibraryImport("kernel32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static partial bool GetSystemPowerStatus(out PowerStatus status);
    [LibraryImport("comctl32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static partial bool SetWindowSubclass(nint hwnd, delegate* unmanaged[Stdcall]<nint, uint, nint, nint, nuint, nint, nint> procedure, nuint id, nint data);
    [LibraryImport("comctl32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static partial bool RemoveWindowSubclass(nint hwnd, delegate* unmanaged[Stdcall]<nint, uint, nint, nint, nuint, nint, nint> procedure, nuint id);
    [LibraryImport("comctl32.dll")] private static partial nint DefSubclassProc(nint hwnd, uint message, nint w, nint l);

    [LibraryImport("combase.dll", StringMarshalling = StringMarshalling.Utf16)] private static partial int WindowsCreateString(string text, int length, out nint handle);
    [LibraryImport("combase.dll")] private static partial int WindowsDeleteString(nint handle);
    [LibraryImport("combase.dll")] private static partial int RoGetActivationFactory(nint name, in Guid id, out nint factory);
    [LibraryImport("d3dcompiler_47.dll")] private static partial int D3DCompile(byte* source, nuint length, nint name, nint defines, nint include, byte* entry, byte* target, uint flags, uint effectFlags, out nint code, out nint errors);

    // The window

    /// <summary>
    /// Out of Alt+Tab and the taskbar, without the border, the round corners nor the opening animation of Windows 11, and,
    /// unless it takes the focus, never the active window.
    /// </summary>
    public static void Dress(nint hwnd, bool takesFocus)
    {
        var style = (GetWindowLong(hwnd, ExtendedStyle) & ~AppWindowStyle) | ToolWindow;
        _ = SetWindowLong(hwnd, ExtendedStyle, takesFocus ? style : style | NoActivate | Layered);
        // Layered from the start. A whole-screen one that is not, and is left out of the capture, takes with it the
        // window over it that is not left out: the bubble was missing from the video.
        if (!takesFocus) _ = SetLayeredWindowAttributes(hwnd, 0, 255, LayeredAlpha);
        uint off = 1, none = DwmNoColor, square = DwmSquare;
        _ = DwmSetWindowAttribute(hwnd, DwmTransitionsOff, in off, sizeof(uint));
        _ = DwmSetWindowAttribute(hwnd, DwmBorder, in none, sizeof(uint));
        _ = DwmSetWindowAttribute(hwnd, DwmCorners, in square, sizeof(uint));
    }

    /// <summary>Whether the pointer passes through the whole window to what is under it, also of another app.</summary>
    public static void SetClickThrough(nint hwnd, bool on)
    {
        var style = GetWindowLong(hwnd, ExtendedStyle);
        // Only a layered window lets it pass.
        var next = on ? style | Layered | Transparent : style & ~Transparent;
        if (next == style) return;
        _ = SetWindowLong(hwnd, ExtendedStyle, next);
        if (on) _ = SetLayeredWindowAttributes(hwnd, 0, 255, LayeredAlpha);
    }

    /// <summary>In physical pixels, over every other window and without activating it.</summary>
    public static void Place(nint hwnd, RectD bounds) =>
        _ = SetWindowPos(hwnd, TopMost, Whole(bounds.X), Whole(bounds.Y), Whole(bounds.Width), Whole(bounds.Height), NoActivateOnMove | NoOwnerOrder);

    public static void TakeFocus(nint hwnd) => _ = SetForegroundWindow(hwnd);

    /// <summary>
    /// The part of the window that exists, in its pixels: outside, it neither paints nor takes the pointer. Null is all of
    /// it.
    /// </summary>
    public static void SetShape(nint hwnd, RectD? shape, double radius)
    {
        nint region = 0;
        if (shape is { } r)
        {
            var corner = Whole(radius * 2);
            // GDI leaves the last row and column out.
            region = CreateRoundRectRgn(Whole(r.X), Whole(r.Y), Whole(r.Right) + 1, Whole(r.Bottom) + 1, corner, corner);
            if (region == 0) return;
        }
        // On success the window owns the region.
        if (SetWindowRgn(hwnd, region, true) == 0 && region != 0) _ = DeleteObject(region);
    }

    /// <summary>
    /// Leaves the window out of what captures the screen, or lets it in. Says what Windows answers it has, not what was
    /// asked.
    /// </summary>
    public static CaptureShield Shield(nint hwnd, bool on)
    {
        if (on && Platform.CaptureExclusion.IsOffForQa) return CaptureShield.Excluded;
        bool Is(uint affinity) => SetWindowDisplayAffinity(hwnd, affinity) && GetWindowDisplayAffinity(hwnd, out var now) && now == affinity;
        if (!on)
        {
            _ = Is(AffinityNone);
            return CaptureShield.None;
        }
        return Is(AffinityExclude) ? CaptureShield.Excluded : Is(AffinityMonitor) ? CaptureShield.Black : CaptureShield.None;
    }

    /// <summary>A window that is sized freely: Windows gives some a smallest size.</summary>
    public static void AllowAnySize(nint minMaxInfo)
    {
        // MINMAXINFO: five points, the fourth is the smallest size and the fifth the largest.
        var points = (Point32*)minMaxInfo;
        points[3] = new Point32 { X = 1, Y = 1 };
        points[4] = new Point32 { X = short.MaxValue, Y = short.MaxValue };
    }

    static int Whole(double value) => (int)Math.Round(value, MidpointRounding.AwayFromZero);

    // Its messages

    /// <summary>Gives <paramref name="window"/> the messages of its window, and keeps it alive until Windows destroys it.</summary>
    public static void Listen(nint hwnd, IOverlayMessages window)
    {
        var handle = GCHandle.Alloc(window);
        if (!SetWindowSubclass(hwnd, &OnMessage, HookId, GCHandle.ToIntPtr(handle))) handle.Free();
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    static nint OnMessage(nint hwnd, uint message, nint w, nint l, nuint id, nint data)
    {
        var handle = GCHandle.FromIntPtr(data);
        if (message == NcDestroy)
        {
            _ = RemoveWindowSubclass(hwnd, &OnMessage, id);
            var last = DefSubclassProc(hwnd, message, w, l);
            handle.Free();
            return last;
        }
        var window = (IOverlayMessages)handle.Target!;
        if (window.Before(message, w) is { } answer) return answer;
        var result = DefSubclassProc(hwnd, message, w, l);
        window.After(message, w, l);
        return result;
    }

    // The machine

    /// <summary>The pointer, in pixels of the desktop.</summary>
    public static PointD Pointer => GetCursorPos(out var point) ? new(point.X, point.Y) : default;

    public static bool IsSavingEnergy => GetSystemPowerStatus(out var status) && status.Saver == 1;

    /// <summary>The middle of the open window with this title; null without one.</summary>
    public static PointD? WindowCenter(string? title) =>
        !string.IsNullOrEmpty(title) && FindWindow(null, title) is var hwnd && hwnd != 0 && GetWindowRect(hwnd, out var rect)
            ? Rect(rect).Center : null;

    static RectD Rect(Rect32 rect) => RectD.FromEdges(rect.Left, rect.Top, rect.Right, rect.Bottom);

    // The displays. EngineDisplays is who the overlays ask.

    /// <summary>
    /// The connected displays, the main one first and the rest from left to right. Their ids are those the engine gave;
    /// one it has not named gets it here, with the engine's own rule (devyat_capture::displays).
    /// </summary>
    public static IReadOnlyList<OverlayDisplay> Displays(DisplayNames names)
    {
        var handles = new List<nint>();
        var data = GCHandle.Alloc(handles);
        try { _ = EnumDisplayMonitors(0, 0, &OnMonitor, GCHandle.ToIntPtr(data)); }
        finally { data.Free(); }
        Lazy<Dictionary<string, string>> paths = new(MonitorPaths);
        return handles.Select(handle => Describe(handle, names, paths)).OfType<OverlayDisplay>()
            .OrderBy(display => !display.IsPrimary).ThenBy(display => display.Frame.Pixels.X).ThenBy(display => display.Frame.Pixels.Y).ToArray();
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    static int OnMonitor(nint monitor, nint dc, nint bounds, nint data)
    {
        ((List<nint>)GCHandle.FromIntPtr(data).Target!).Add(monitor);
        return 1;
    }

    static OverlayDisplay? Describe(nint monitor, DisplayNames names, Lazy<Dictionary<string, string>> paths)
    {
        var info = new MonitorInfo { Size = (uint)sizeof(MonitorInfo) };
        if (GetMonitorInfo(monitor, &info) == 0) return null;
        var output = new string(info.Device);
        var scale = GetDpiForMonitor(monitor, 0, out var dpi, out _) == 0 && dpi > 0 ? dpi / 96.0 : 1;
        var bounds = Rect(info.Monitor);
        var id = names.At(bounds) ?? paths.Value.GetValueOrDefault(output, output);
        // MONITORINFOF_PRIMARY
        return new(monitor, id, new DisplayFrame(bounds, scale), Rect(info.Work), (info.Flags & 1) != 0);
    }

    const uint OnlyActivePaths = 2;
    const int PathSize = 72, ModeSize = 64, InsufficientBuffer = 122;

    /// <summary>The path of the monitor behind each output: the same across restarts, unlike <c>\\.\DISPLAY1</c>.</summary>
    static Dictionary<string, string> MonitorPaths()
    {
        var found = new Dictionary<string, string>();
        // The configuration can change between both calls; it settles within a few tries.
        for (var attempt = 0; attempt < 4; attempt++)
        {
            if (GetDisplayConfigBufferSizes(OnlyActivePaths, out var pathCount, out var modeCount) != 0 || pathCount == 0) break;
            byte[] paths = new byte[pathCount * PathSize], modes = new byte[Math.Max(1, modeCount) * ModeSize];
            int result;
            fixed (byte* path = paths, mode = modes) result = QueryDisplayConfig(OnlyActivePaths, ref pathCount, path, ref modeCount, mode, 0);
            if (result == InsufficientBuffer) continue;
            if (result != 0) break;
            for (var index = 0; index < pathCount; index++)
            {
                // DISPLAYCONFIG_PATH_INFO: the source's adapter and id, and at 20 the target's.
                var one = paths.AsSpan(index * PathSize, PathSize);
                var output = DeviceText(1, 84, 20, MemoryMarshal.Read<long>(one), MemoryMarshal.Read<uint>(one[8..]));
                var monitor = DeviceText(2, 420, 164, MemoryMarshal.Read<long>(one[20..]), MemoryMarshal.Read<uint>(one[28..]));
                if (output.Length > 0 && monitor.Length > 0) found.TryAdd(output, monitor);
            }
            break;
        }
        return found;
    }

    /// <summary>
    /// A text of <c>DisplayConfigGetDeviceInfo</c>: the name of an output (type 1) or the path of a monitor (type 2).
    /// </summary>
    static string DeviceText(uint type, int size, int textAt, long adapter, uint id)
    {
        var packet = stackalloc byte[420];
        new Span<byte>(packet, 420).Clear();
        var header = (uint*)packet;
        (header[0], header[1], header[4]) = (type, (uint)size, id);
        *(long*)(packet + 8) = adapter;
        return DisplayConfigGetDeviceInfo(packet) == 0 ? new string((char*)(packet + textAt)) : "";
    }

    // What the glass behind a note needs

    /// <summary>
    /// A display as something to capture: an <c>IGraphicsCaptureItem</c> the caller releases, or 0. Windows only gives it by
    /// COM, without asking the person, to an app of the desktop.
    /// </summary>
    public static nint CaptureItem(nint monitor)
    {
        const string name = "Windows.Graphics.Capture.GraphicsCaptureItem";
        // IGraphicsCaptureItemInterop and IGraphicsCaptureItem.
        Guid interop = new("3628E81B-3CAC-4C60-B7F4-23CE0E0C3356"), wanted = new("79C3F95B-31F7-4EC2-A464-632EF5D30760");
        if (WindowsCreateString(name, name.Length, out var text) < 0) return 0;
        try
        {
            if (RoGetActivationFactory(text, in interop, out var factory) < 0) return 0;
            nint item = 0;
            // CreateForMonitor comes after IUnknown and CreateForWindow.
            var result = ((delegate* unmanaged[Stdcall]<nint, nint, Guid*, nint*, int>)(*(nint**)factory)[4])(factory, monitor, &wanted, &item);
            _ = Marshal.Release(factory);
            return result < 0 ? 0 : item;
        }
        finally { _ = WindowsDeleteString(text); }
    }

    /// <summary>A pixel shader, by the compiler that comes with Windows; null when it does not compile.</summary>
    public static byte[]? CompilePixelShader(string source)
    {
        nint code = 0, errors = 0;
        var text = System.Text.Encoding.ASCII.GetBytes(source);
        try
        {
            int result;
            fixed (byte* first = text, entry = "main\0"u8, target = "ps_4_0\0"u8)
                result = D3DCompile(first, (nuint)text.Length, 0, 0, 0, entry, target, 0, 0, out code, out errors);
            return result < 0 || code == 0 ? null : Blob(code).ToArray();
        }
        catch (DllNotFoundException) { return null; }
        finally
        {
            if (code != 0) _ = Marshal.Release(code);
            if (errors != 0) _ = Marshal.Release(errors);
        }
    }

    /// <summary>What an <c>ID3DBlob</c> holds.</summary>
    static ReadOnlySpan<byte> Blob(nint blob)
    {
        var table = *(nint**)blob;
        var first = ((delegate* unmanaged[Stdcall]<nint, void*>)table[3])(blob);
        var length = ((delegate* unmanaged[Stdcall]<nint, nuint>)table[4])(blob);
        return new(first, (int)length);
    }
}
