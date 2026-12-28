using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.Windows.AppLifecycle;
using Nu9ve.WinUI;
using Devyat.Core;
using Devyat.Platform;

namespace Devyat;

/// <summary>
/// The start of devyat.exe: one instance for each person, which receives what a second launch, a <c>devyat://</c> link or
/// a notice brings, before any XAML. <c>--page</c> opens a page of Configuración, <c>--panel</c> the panel, and
/// <c>--background</c> only the icon.
/// </summary>
/// <remarks>origen: nüün native/windows/Nuun/Program.cs.</remarks>
public static class Program
{
    const string InstanceKey = "devyat-main";

    /// <summary>What opened this process.</summary>
    public static Arrival Arrival { get; private set; } = new Arrival.Plain();
    /// <summary><c>--skin win9x</c>, only in QA: captures of each skin without touching the person's preferences.</summary>
    public static string? RequestedSkin { get; private set; }

    [STAThread]
    static int Main(string[] args)
    {
        WinRT.ComWrappersSupport.InitializeComWrappers();
        // Before anything reads its settings: what the app left when it was called Stalker.
        IReadOnlyList<string> former = [];
        try { former = FormerData.Adopt(DevyatPaths.Current()); }
        catch (DevyatPathsException) { } // Said when the app opens.
#if DEVYAT_DEVELOPMENT
        Storage.Configure("devyat", DevyatPaths.QaVariable, developmentBuild: true);
#else
        Storage.Configure("devyat", DevyatPaths.QaVariable, developmentBuild: false);
#endif
        if (former.Count > 0) Storage.Write("former-data-error.txt", string.Join('\n', former));
        AppDomain.CurrentDomain.UnhandledException += (_, e) => Storage.Write("last-crash.txt", $"{DateTimeOffset.UtcNow:O}\n{e.ExceptionObject}\n");
        try
        {
            RequestedSkin = Storage.IsQa ? Activation.Value(args, "--skin") : null;
            // A QA run is its own instance, so that a capture never takes the person's.
            if (!Storage.IsQa && RedirectToExisting()) return 0;
            ProtocolRegistration.EnsureForThisUser();
            Arrival = Activation.Read(AppInstance.GetCurrent().GetActivatedEventArgs(), args);
        }
        catch (Exception error)
        {
            Failed(error);
            return 1;
        }
        Application.Start(callback =>
        {
            SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(DispatcherQueue.GetForCurrentThread()));
            try { _ = new App(); }
            catch (Exception error)
            {
                Failed(error);
                throw;
            }
        });
        return Environment.ExitCode;
    }

    /// <summary>
    /// An error before there is anything on screen: kept for diagnosis, and said, because without a window nor an icon
    /// nobody would know. Without saying it in QA, where nobody would close it.
    /// </summary>
    internal static void Failed(Exception error)
    {
        Storage.Write("last-start-error.txt", $"{DateTimeOffset.UtcNow:O}\n{error}\n");
        Environment.ExitCode = 1;
        if (!Storage.IsQa)
            Win32.ShowError(error is DevyatPathsException known ? known.Message : "devyat no pudo abrir. El detalle quedó en " + Path.Combine(Storage.Root, "last-start-error.txt"));
    }

    static bool RedirectToExisting()
    {
        var main = AppInstance.FindOrRegisterForKey(InstanceKey);
        if (main.IsCurrent) return false;
        var activation = AppInstance.GetCurrent().GetActivatedEventArgs();
        // The one that is open could not come to the front by itself: this process, which the person just opened, lets it.
        Win32.AllowSetForegroundWindow(main.ProcessId);
        // Without blocking an STA on it, and without waiting forever for one that hangs.
        Task.Run(async () => await main.RedirectActivationToAsync(activation)).Wait(TimeSpan.FromSeconds(10));
        return true;
    }
}
