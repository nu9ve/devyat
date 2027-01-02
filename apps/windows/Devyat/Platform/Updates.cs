using Nu9ve.Updates;
using Nu9ve.WinUI;
using Windows.ApplicationModel;
using Devyat.Core;

namespace Devyat.Platform;

/// <summary>
/// Finding out there is a newer devyat (nu9ve-updates-v1 §1.1), as <c>AppUpdates.swift</c>: once a day it reads the public
/// releases on GitHub, which is the same request for everyone, and says so in the panel. It downloads nothing: «Descargar…»
/// opens the page of the releases. Never while something is being recorded. In the interface's thread.
/// </summary>
static class Updates
{
    static readonly Uri Downloads = new("https://github.com/nu9ve/devyat/releases");

    /// <summary>With the four figures of the package, as the release is named; the project's three without one.</summary>
    public static string Version { get; } = Packaged() ?? App.Version;

    /// <summary>Only the installed app asks alone: not a build of the project nor a QA root.</summary>
    public static UpdateChecker Checker { get; } = new(Version, Path.Combine(Storage.Root, "updates.json"),
        new GitHubFeed("nu9ve", "devyat", "devyat", UpdateMachine.Current).FetchAsync, automatic: Packaged() is not null && !Storage.IsQa);

    public static string Title(AvailableRelease release) => $"devyat {release.Version} está lista.";

    /// <summary>What a check the person asked for said; null before one.</summary>
    public static string? Said => Checker.Phase switch
    {
        UpdatePhase.UpToDate => $"Tienes la última versión, la {Version}.",
        UpdatePhase.Failed => "No se pudo buscar una versión nueva. Revisa tu conexión e inténtalo otra vez.",
        _ => null,
    };

    /// <summary>At launch, on coming back and when the panel opens.</summary>
    public static void Look(DevyatState state)
    {
        if (!state.IsBusy && !state.IsCapturingNote) _ = Checker.CheckIfDueAsync();
    }

    public static void OpenDownloads() => _ = Windows.System.Launcher.LaunchUriAsync(Downloads);

    static string? Packaged()
    {
        try
        {
            var version = Package.Current.Id.Version;
            return $"{version.Major}.{version.Minor}.{version.Build}.{version.Revision}";
        }
        catch (InvalidOperationException) { return null; }
    }
}
