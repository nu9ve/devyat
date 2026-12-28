using Nu9ve.WinUI;
using System.Runtime.InteropServices;

namespace Stalker.Platform;

/// <summary>
/// A hidden window of Win32, for what Windows says to a window and Stalker has none open: the icon's clicks, Explorer that
/// starts again, a change of theme or scale, and the end of the session. It is top-level and never shown; a message-only
/// window would receive no broadcast.
/// </summary>
sealed unsafe class MessageWindow : IDisposable
{
    const string ClassName = "stalker.messages";
    static readonly Dictionary<nint, MessageWindow> windows = [];
    static bool isRegistered;

    /// <summary>Answers a message, or null to leave it to the next one. In the interface's thread.</summary>
    public delegate nint? Handler(uint message, nint wParam, nint lParam);

    readonly List<Handler> handlers = [];

    public MessageWindow()
    {
        var instance = Win32.GetModuleHandleW(null);
        if (!isRegistered)
        {
            var windowClass = new Win32.WNDCLASSEXW
            {
                cbSize = (uint)sizeof(Win32.WNDCLASSEXW),
                lpfnWndProc = (nint)(delegate* unmanaged<nint, uint, nint, nint, nint>)&Procedure,
                hInstance = instance,
                // Kept for the life of the process, as the class.
                lpszClassName = Marshal.StringToHGlobalUni(ClassName),
            };
            isRegistered = Win32.RegisterClassExW(windowClass) != 0;
        }
        Handle = Win32.CreateWindowExW(0, ClassName, "Stalker", 0, 0, 0, 0, 0, 0, 0, instance, 0);
        if (Handle != 0) windows[Handle] = this;
    }

    /// <summary>0 when Windows did not give one; then there is no icon, and the app opens its windows instead.</summary>
    public nint Handle { get; private set; }

    public void Listen(Handler handler) => handlers.Add(handler);

    [UnmanagedCallersOnly]
    static nint Procedure(nint window, uint message, nint wParam, nint lParam)
    {
        try
        {
            if (windows.TryGetValue(window, out var self))
                foreach (var handler in self.handlers)
                    if (handler(message, wParam, lParam) is { } answer) return answer;
        }
        catch (Exception error)
        {
            // Nothing may cross back into Win32.
            Storage.Write("last-tray-error.txt", $"{DateTimeOffset.UtcNow:O}\n{error}\n");
        }
        return Win32.DefWindowProcW(window, message, wParam, lParam);
    }

    public void Dispose()
    {
        if (Handle == 0) return;
        windows.Remove(Handle);
        Win32.DestroyWindow(Handle);
        Handle = 0;
    }
}
