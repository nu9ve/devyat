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
public static class Program
{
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
        return AppEntry.Run("devyat-main", () => new App(), () =>
        {
            RequestedSkin = Storage.IsQa ? Activation.Value(args, "--skin") : null;
            ProtocolRegistration.EnsureForThisUser();
            Arrival = Activation.Read(AppInstance.GetCurrent().GetActivatedEventArgs(), args);
        }, Tell);
    }

    /// <summary>An error after <see cref="AppEntry"/> gave the app its thread: kept and said too.</summary>
    internal static void Failed(Exception error)
    {
        AppEntry.Keep(error);
        Tell(error);
    }

    /// <summary>Without a window nor an icon nobody would know that it did not open. Not in QA, where nobody would close it.</summary>
    static void Tell(Exception error)
    {
        Environment.ExitCode = 1;
        if (!Storage.IsQa)
            Win32.ShowError(error is DevyatPathsException known ? known.Message : "devyat no pudo abrir. El detalle quedó en " + Path.Combine(Storage.Root, AppEntry.ErrorFile));
    }
}
