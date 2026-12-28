namespace Stalker.Platform;

/// <summary>
/// The end of the Windows session (apagar, reiniciar, cerrar sesión) while there is something to save: Windows waits, and
/// says why in its own screen, until it is saved or the person ends it anyway.
/// </summary>
sealed class SessionEnd
{
    /// <summary>What Windows leaves an app once it no longer waits.</summary>
    static readonly TimeSpan Last = TimeSpan.FromSeconds(4);

    readonly MessageWindow window;
    bool isBlocking;

    public SessionEnd(MessageWindow window)
    {
        this.window = window;
        window.Listen(Receive);
    }

    /// <summary>There is something that would be cut.</summary>
    public required Func<bool> IsWorking { get; init; }
    /// <summary>Stops, saves and closes Stalker. Asked for once.</summary>
    public required Action Save { get; init; }
    /// <summary>Tells the engine to save and leave, and waits up to a limit. In another thread.</summary>
    public required Func<TimeSpan, Task> Finish { get; init; }

    /// <summary>Windows is closing; false again if the person changes their mind.</summary>
    public bool IsEnding { get; private set; }

    /// <summary>It is saved: Windows can go on.</summary>
    public void Release()
    {
        if (!isBlocking) return;
        isBlocking = false;
        Win32.ShutdownBlockReasonDestroy(window.Handle);
    }

    nint? Receive(uint message, nint wParam, nint lParam)
    {
        switch (message)
        {
            case Win32.WM_QUERYENDSESSION:
                if (!IsWorking()) return 1;
                IsEnding = true;
                var mayWait = (lParam.ToInt64() & Win32.ENDSESSION_CRITICAL) == 0;
                if (mayWait && !isBlocking) isBlocking = Win32.ShutdownBlockReasonCreate(window.Handle, "Se está guardando la grabación.");
                Save();
                return mayWait ? 0 : 1;
            case Win32.WM_ENDSESSION:
                if (wParam == 0)
                {
                    IsEnding = false;
                    Release();
                    return 0;
                }
                IsEnding = true;
                // The process ends when this returns. An engine that has not finished goes on by itself while Windows lets it.
                Task.Run(() => Finish(Last)).Wait(Last + TimeSpan.FromSeconds(0.5));
                return 0;
            default:
                return null;
        }
    }
}
