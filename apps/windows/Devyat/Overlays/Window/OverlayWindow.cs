using Microsoft.UI.Dispatching;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Nu9ve.Stage;
using Nu9ve.WinUI.Setup;
using Devyat.Core;

namespace Devyat.Overlays;

/// <summary>
/// The base of every overlay: a window without frame nor shadow, transparent where its content does not paint, over the
/// rest, that never takes the focus (but the region selector's), out of Alt+Tab and out of the video. It is placed in
/// physical pixels of the desktop and stays there when the scale changes. One is made once and hidden, not closed.
/// </summary>
internal partial class OverlayWindow : Window, IOverlayMessages
{
    readonly nint hwnd;
    readonly bool takesFocus;
    readonly DispatcherQueue queue;
    /// <summary>Its procedure is called until the window is gone, and nothing else here holds it.</summary>
    readonly SystemBackdrop? clear;
    RectD bounds;
    (RectD Shape, double Radius)? shape;
    bool isDisplayChangeQueued;
    bool isClosed;

    public OverlayWindow(string title, bool takesFocus = false)
    {
        this.takesFocus = takesFocus;
        Title = title;
        queue = DispatcherQueue;
        hwnd = WinRT.Interop.WindowNative.GetWindowHandle(this);
        ShapedWindow.Borderless(this);
        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.IsAlwaysOnTop = true;
            presenter.IsMinimizable = false;
        }
        ClearBackdrop.Apply(this);
        clear = SystemBackdrop;
        OverlayNative.Dress(hwnd, takesFocus);
        OverlayNative.Listen(hwnd, this);
        Closed += (_, _) =>
        {
            isClosed = true;
            IsShown = false;
        };
    }

    /// <summary>
    /// The displays, their scale or the taskbar changed a moment ago; or this window went to a display with another scale.
    /// </summary>
    public event Action? DisplaysChanged;

    public bool IsShown { get; private set; }
    /// <summary>In physical pixels of the desktop.</summary>
    public RectD Frame => bounds;
    /// <summary>What Windows said the last time it was asked to leave it out of captures.</summary>
    public CaptureShield Shield { get; private set; }

    /// <summary>Moves it, in physical pixels of the desktop.</summary>
    public void Place(RectD to)
    {
        if (isClosed || to == bounds) return;
        bounds = to;
        OverlayNative.Place(hwnd, to);
    }

    /// <summary>
    /// The part of it that exists, in its own pixels: outside, the pointer goes to what is under. Null is all of it.
    /// </summary>
    public void SetShape((RectD Shape, double Radius)? next)
    {
        if (isClosed || next == shape) return;
        shape = next;
        OverlayNative.SetShape(hwnd, next?.Shape, next?.Radius ?? 0);
    }

    /// <summary>The whole window lets the pointer pass.</summary>
    public void SetClickThrough(bool on)
    {
        if (!isClosed) OverlayNative.SetClickThrough(hwnd, on);
    }

    /// <summary>
    /// On screen, over the rest. False, and hidden, when it would be seen in a video it does not belong in.
    /// </summary>
    /// <param name="belongsInVideo">The person wants it in the video.</param>
    public bool TryShow(bool isCapturing, bool belongsInVideo = false)
    {
        if (isClosed) return false;
        // Asked each time: a change of style or of driver can lose it.
        Shield = OverlayNative.Shield(hwnd, !belongsInVideo);
        if (!OverlayCapture.MayShow(Shield, belongsInVideo, isCapturing))
        {
            HideNow();
            return false;
        }
        if (IsShown) return true;
        IsShown = true;
        AppWindow.Show(takesFocus);
        // The first time it is shown it can take the size that Windows gives a new window.
        OverlayNative.Place(hwnd, bounds);
        if (takesFocus) OverlayNative.TakeFocus(hwnd);
        return true;
    }

    /// <summary>Over the ones that were shown after it.</summary>
    public void Raise()
    {
        if (!isClosed && IsShown) OverlayNative.Place(hwnd, bounds);
    }

    /// <summary>The keyboard, for the ones that ask for it.</summary>
    public void TakeFocus()
    {
        if (!isClosed && takesFocus) OverlayNative.TakeFocus(hwnd);
    }

    public void HideNow()
    {
        if (isClosed || !IsShown) return;
        IsShown = false;
        AppWindow.Hide();
    }

    nint? IOverlayMessages.Before(uint message, nint w) =>
        message == OverlayNative.MouseActivate && !takesFocus ? OverlayNative.DoNotActivate : null;

    void IOverlayMessages.After(uint message, nint w, nint l)
    {
        switch (message)
        {
            case OverlayNative.GetMinMaxInfo:
                OverlayNative.AllowAnySize(l);
                break;
            case OverlayNative.DpiChanged:
                // Windows proposes another size for the new scale; the place is already in pixels.
                if (!bounds.IsEmpty) OverlayNative.Place(hwnd, bounds);
                QueueDisplaysChanged();
                break;
            case OverlayNative.DisplayChange:
            case OverlayNative.SettingChange when w == OverlayNative.WorkAreaSetting:
                QueueDisplaysChanged();
                break;
        }
    }

    /// <summary>Once for the several messages of one change, and out of them.</summary>
    void QueueDisplaysChanged()
    {
        if (isDisplayChangeQueued) return;
        isDisplayChangeQueued = queue.TryEnqueue(DispatcherQueuePriority.Low, () =>
        {
            isDisplayChangeQueued = false;
            if (!isClosed) DisplaysChanged?.Invoke();
        });
    }
}
