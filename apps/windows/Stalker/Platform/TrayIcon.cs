using Nu9ve.WinUI;
using Stalker.Core;
using System.ComponentModel;

namespace Stalker.Platform;

/// <summary>
/// Stalker's icon in the notification area (windows-app-v1 §8, <c>Shell_NotifyIcon</c> v4): the picture and the words of
/// <see cref="StalkerState"/>. It decides nothing: a click and a request for the menu go to whoever made it.
/// </summary>
/// <remarks>
/// It is known by its window and a fixed number. A GUID would tie it to the path of the executable, and an unsigned app
/// that moves to another folder would lose its icon.
/// </remarks>
public sealed unsafe class TrayIcon : IDisposable
{
    const uint Callback = Win32.WM_APP + 1;
    const uint Id = 1;

    readonly MessageWindow window;
    readonly StalkerState state;
    readonly uint taskbarCreated = Win32.RegisterWindowMessageW("TaskbarCreated");
    TrayPicture drawn;
    nint icon;
    string tip = "";
    bool isDisposed;

    internal TrayIcon(MessageWindow window, StalkerState state)
    {
        this.window = window;
        this.state = state;
        window.Listen(Receive);
        state.PropertyChanged += OnState;
        ThemeService.Current.Changed += OnTheme;
        Update();
    }

    /// <summary>A click, or Enter with the icon selected.</summary>
    public event Action? Clicked;
    /// <summary>The right button or the menu key, with where the menu goes.</summary>
    public event Action<int, int>? MenuAsked;

    /// <summary>It is in the notification area. Without it, the app has to open its windows by itself.</summary>
    public bool IsShown { get; private set; }

    /// <summary>Where the icon is, in pixels; null while Windows hides it.</summary>
    public RectD? Bounds
    {
        get
        {
            var identifier = new Win32.NOTIFYICONIDENTIFIER { cbSize = (uint)sizeof(Win32.NOTIFYICONIDENTIFIER), hWnd = window.Handle, uID = Id };
            if (!IsShown || Win32.Shell_NotifyIconGetRect(identifier, out var at) != 0) return null;
            return at.Right > at.Left && at.Bottom > at.Top ? new RectD(at.Left, at.Top, at.Right - at.Left, at.Bottom - at.Top) : null;
        }
    }

    void OnState(object? sender, PropertyChangedEventArgs change)
    {
        if (change.PropertyName is nameof(StalkerState.Icon) or nameof(StalkerState.IconTitle) or nameof(StalkerState.IconTooltip)
            or nameof(StalkerState.Recording) or nameof(StalkerState.Scene))
            Update();
    }

    void OnTheme(bool _) => Update();

    void Update()
    {
        if (isDisposed || window.Handle == 0) return;
        var picture = TrayArt.Of(state.Icon, state.Recording.Countdown, state.Scene.CameraOn, Size());
        var words = Words(state.IconTitle, state.IconTooltip);
        var isRedrawn = icon == 0 || picture != drawn;
        if (IsShown && !isRedrawn && words == tip) return;
        nint old = 0;
        if (isRedrawn && TrayArt.Draw(picture) is not 0 and var made)
        {
            old = icon;
            icon = made;
            drawn = picture;
        }
        tip = words;
        Send();
        // After the icon stops using it.
        if (old != 0) Win32.DestroyIcon(old);
    }

    /// <summary>The Mac writes the time beside its icon; Windows has no room there, so it goes first in the tooltip.</summary>
    static string Words(string title, string tooltip)
    {
        var words = title.Length == 0 ? tooltip : $"Stalker · {title}\n{tooltip}";
        if (words.Length <= Win32.TipLimit) return words;
        var end = Win32.TipLimit - 1;
        return words[..(char.IsHighSurrogate(words[end - 1]) ? end - 1 : end)] + "…";
    }

    /// <summary>With the scale of the taskbar, which can be on a screen with another than the panel's.</summary>
    static int Size()
    {
        var bar = Win32.FindWindowW("Shell_TrayWnd", null);
        var dpi = bar == 0 ? 0 : Win32.GetDpiForWindow(bar);
        return Math.Clamp(Win32.GetSystemMetricsForDpi(Win32.SM_CXSMICON, dpi == 0 ? Win32.GetDpiForSystem() : dpi), 16, 128);
    }

    void Send()
    {
        var data = Data(Win32.NIF_ICON | Win32.NIF_TIP | Win32.NIF_SHOWTIP | Win32.NIF_MESSAGE);
        if (IsShown && Win32.Shell_NotifyIconW(Win32.NIM_MODIFY, ref data)) return;
        // At login Explorer may not be ready yet: `TaskbarCreated` brings it back.
        IsShown = Win32.Shell_NotifyIconW(Win32.NIM_ADD, ref data);
        if (!IsShown) return;
        data.uVersion = Win32.NOTIFYICON_VERSION_4;
        Win32.Shell_NotifyIconW(Win32.NIM_SETVERSION, ref data);
    }

    Win32.NOTIFYICONDATAW Data(uint flags)
    {
        var data = new Win32.NOTIFYICONDATAW
        {
            cbSize = (uint)sizeof(Win32.NOTIFYICONDATAW), hWnd = window.Handle, uID = Id, uFlags = flags, uCallbackMessage = Callback, hIcon = icon,
        };
        data.SetTip(tip);
        return data;
    }

    nint? Receive(uint message, nint wParam, nint lParam)
    {
        if (isDisposed) return null;
        if (message == taskbarCreated && taskbarCreated != 0)
        {
            IsShown = false;
            Update();
            return null;
        }
        switch (message)
        {
            // The taskbar's light or dark, the scale and the screens.
            case Win32.WM_SETTINGCHANGE or Win32.WM_DISPLAYCHANGE or Win32.WM_DPICHANGED or Win32.WM_THEMECHANGED:
                Update();
                return null;
            case Callback:
                switch ((uint)(lParam.ToInt64() & 0xFFFF))
                {
                    case Win32.NIN_SELECT or Win32.NIN_KEYSELECT:
                        Clicked?.Invoke();
                        break;
                    case Win32.WM_CONTEXTMENU:
                        // v4 brings the place in wParam, with a sign: there are screens to the left of the main one.
                        var at = wParam.ToInt64();
                        MenuAsked?.Invoke((short)(at & 0xFFFF), (short)(at >> 16 & 0xFFFF));
                        break;
                }
                return 0;
            default:
                return null;
        }
    }

    public void Dispose()
    {
        if (isDisposed) return;
        isDisposed = true;
        state.PropertyChanged -= OnState;
        ThemeService.Current.Changed -= OnTheme;
        if (IsShown)
        {
            var data = Data(0);
            Win32.Shell_NotifyIconW(Win32.NIM_DELETE, ref data);
            IsShown = false;
        }
        if (icon != 0) Win32.DestroyIcon(icon);
        icon = 0;
    }
}
