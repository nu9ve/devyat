using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;

namespace Stalker.Platform;

/// <summary>What Stalker opens outside itself, always because of a click or of «Mostrar al terminar».</summary>
static partial class Explorer
{
    /// <summary>Shows them in their folders, selected: a window for each folder. False when none is there.</summary>
    public static bool Reveal(IEnumerable<string> paths)
    {
        var isShown = false;
        foreach (var beside in paths.Where(path => Path.IsPathFullyQualified(path) && Path.Exists(path)).Select(Path.TrimEndingDirectorySeparator)
            .GroupBy(path => Path.GetDirectoryName(path) ?? "", StringComparer.OrdinalIgnoreCase))
            isShown |= Select(beside.Key, beside.ToArray());
        return isShown;
    }

    static bool Select(string folder, string[] paths)
    {
        nint Id(string path) => SHParseDisplayName(path, 0, out var id, 0, out _) == 0 ? id : 0;
        var place = Id(folder);
        var items = paths.Select(Id).Where(id => id != 0).ToArray();
        try
        {
            return place != 0 && items.Length > 0
                && SHOpenFolderAndSelectItems(place, (uint)items.Length, items.Select(ILFindLastID).ToArray(), 0) >= 0;
        }
        finally
        {
            foreach (var id in items.Append(place)) ILFree(id);
        }
    }

    [LibraryImport("shell32.dll", StringMarshalling = StringMarshalling.Utf16)]
    private static partial int SHParseDisplayName(string name, nint context, out nint id, uint asked, out uint given);

    [LibraryImport("shell32.dll")]
    private static partial int SHOpenFolderAndSelectItems(nint folder, uint count, [In] nint[] items, uint flags);

    [LibraryImport("shell32.dll")]
    private static partial nint ILFindLastID(nint id);

    [LibraryImport("shell32.dll")]
    private static partial void ILFree(nint id);

    /// <summary>Opens a folder. False when it is not there.</summary>
    public static bool Open(string folder) =>
        Path.IsPathFullyQualified(folder) && Directory.Exists(folder) && Start(folder, "");

    /// <summary>
    /// Opens a folder inside the library, and makes it before when it is the first time. False when the library is not there:
    /// one of a disk that is not connected is not made again somewhere else.
    /// </summary>
    public static bool OpenInside(string library, string folder)
    {
        try
        {
            if (Directory.Exists(library)) Directory.CreateDirectory(folder);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException) { }
        return Open(folder);
    }

    /// <summary>Opens a file of text with the program the person has for it. False when it is not there.</summary>
    public static bool Edit(string file) =>
        Path.IsPathFullyQualified(file) && File.Exists(file) && Start(file, "");

    static bool Start(string file, string arguments)
    {
        try
        {
            using var started = Process.Start(new ProcessStartInfo(file, arguments) { UseShellExecute = true });
            return true;
        }
        catch (Exception error) when (error is Win32Exception or FileNotFoundException) { return false; }
    }
}
