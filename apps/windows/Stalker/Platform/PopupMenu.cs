namespace Stalker.Platform;

/// <summary>One menu of Win32, as the notification area expects it: it works with no window open and reads itself aloud.</summary>
sealed class PopupMenu
{
    readonly nint handle;
    readonly List<Action> actions;

    public PopupMenu() : this([]) { }

    PopupMenu(List<Action> actions)
    {
        this.actions = actions;
        handle = Win32.CreatePopupMenu();
    }

    /// <param name="keys">Written on the right, as a menu does.</param>
    public PopupMenu Add(string text, Action action, bool isEnabled = true, bool isChecked = false, string? keys = null)
    {
        actions.Add(action);
        // «&» marks the letter of a menu; in a name it is itself.
        var shown = text.Replace("&", "&&") + (keys is null ? "" : "\t" + keys);
        Win32.AppendMenuW(handle, Win32.MF_STRING | (isEnabled ? 0 : Win32.MF_GRAYED) | (isChecked ? Win32.MF_CHECKED : 0), (nuint)actions.Count, shown);
        return this;
    }

    public PopupMenu Rule()
    {
        Win32.AppendMenuW(handle, Win32.MF_SEPARATOR, 0, null);
        return this;
    }

    /// <summary>A menu inside this one; it shares its actions and goes away with it.</summary>
    public PopupMenu Submenu(string text, bool isEnabled = true)
    {
        var inside = new PopupMenu(actions);
        Win32.AppendMenuW(handle, Win32.MF_POPUP | (isEnabled ? 0 : Win32.MF_GRAYED), (nuint)inside.handle, text.Replace("&", "&&"));
        return inside;
    }

    /// <summary>Shows it, waits for the choice and does it. The menu is gone afterwards.</summary>
    public void Show(nint window, int x, int y)
    {
        // KB135788: it closes when the person goes elsewhere only if its owner is in front, and with a message after it.
        Win32.SetForegroundWindow(window);
        var chosen = Win32.TrackPopupMenuEx(handle, Win32.TPM_RIGHTBUTTON | Win32.TPM_RETURNCMD | Win32.TPM_NONOTIFY, x, y, window, 0);
        Win32.PostMessageW(window, Win32.WM_NULL, 0, 0);
        Win32.DestroyMenu(handle);
        if (chosen > 0 && chosen <= actions.Count) actions[chosen - 1]();
    }
}
