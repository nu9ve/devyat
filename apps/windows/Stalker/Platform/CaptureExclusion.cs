using Microsoft.UI.Xaml;
using System.Runtime.InteropServices;
using WinRT.Interop;

namespace Stalker.Platform;

/// <summary>
/// Stalker's own windows stay out of what it records, and of any other capture: the panel, Configuración, the note, the
/// region picker. Windows leaves them on screen and gives the capture what is behind them. It is asked for once, right
/// after the window exists and before it is shown.
/// </summary>
public static partial class CaptureExclusion
{
    /// <summary>WDA_EXCLUDEFROMCAPTURE, Windows 10 2004 and later.</summary>
    const uint ExcludeFromCapture = 0x11;

    /// <summary>Only in QA, with STALKER_QA_CAPTURE: its windows can be pictured to look at them.</summary>
    public static bool IsOffForQa { get; } =
        Nu9ve.WinUI.Storage.IsQa && Environment.GetEnvironmentVariable("STALKER_QA_CAPTURE") is { Length: > 0 };

    public static void Apply(Window window) => Apply(WindowNative.GetWindowHandle(window));

    /// <summary>For a window that is not of XAML. False when Windows refuses: the window is still usable, only visible.</summary>
    public static bool Apply(nint window) => window != 0 && (IsOffForQa || SetWindowDisplayAffinity(window, ExcludeFromCapture));

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetWindowDisplayAffinity(nint window, uint affinity);
}
