using Microsoft.Win32;
using Nu9ve.WinUI;
using Stalker.Core;
using System.Runtime.InteropServices;

namespace Stalker.Platform;

/// <summary>
/// <c>stalker://</c> for a Stalker without a package: the MSIX declares it, and without one nobody does. It goes in the
/// person's <c>HKCU\Software\Classes\stalker</c>, with no administrator. A key that opens another program stays; one that
/// opens another copy of Stalker.exe moves to this one, the last opened. QA never writes it.
/// </summary>
/// <remarks>origen: nüün native/windows/Nuun/Platform/ProtocolRegistration.cs.</remarks>
public static partial class ProtocolRegistration
{
    const string Key = @"Software\Classes\" + Links.Scheme;
    const string Executable = "Stalker.exe";
    const int NoPackage = 15700;

    [LibraryImport("kernel32.dll")]
    private static partial int GetCurrentPackageFullName(ref uint length, nint name);

    /// <summary>The process has a package identity.</summary>
    public static bool IsPackaged
    {
        get
        {
            uint length = 0;
            return GetCurrentPackageFullName(ref length, 0) != NoPackage;
        }
    }

    /// <summary>Whether a command of the registry opens a copy of Stalker, and not another program that mentions it.</summary>
    internal static bool OpensStalker(string command)
    {
        var rest = command.TrimStart();
        var path = rest.StartsWith('"') ? rest[1..].Split('"')[0] : rest.Split(' ')[0];
        return string.Equals(Path.GetFileName(path), Executable, StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>Never throws; a failure is kept for diagnosis.</summary>
    public static void EnsureForThisUser()
    {
        if (Storage.IsQa || IsPackaged || Environment.ProcessPath is not { Length: > 0 } executable) return;
        var command = $"\"{executable}\" \"%1\"";
        try
        {
            using (var existing = Registry.CurrentUser.OpenSubKey(Key + @"\shell\open\command"))
            {
                var current = existing?.GetValue("") as string;
                if (current == command || (current is { Length: > 0 } && !OpensStalker(current))) return;
            }
            using var key = Registry.CurrentUser.CreateSubKey(Key);
            key.SetValue("", "URL:Stalker");
            key.SetValue("URL Protocol", "");
            using (var icon = key.CreateSubKey("DefaultIcon")) icon.SetValue("", $"\"{executable}\",0");
            using var open = key.CreateSubKey(@"shell\open\command");
            open.SetValue("", command);
        }
        catch (Exception error) when (error is UnauthorizedAccessException or IOException or System.Security.SecurityException)
        {
            Storage.Write("last-protocol-error.txt", $"{DateTimeOffset.UtcNow:O}\n{error}\n");
        }
    }
}
