using System.Text.Json;
using System.Text.Json.Nodes;

namespace Devyat.Core;

/// <summary>
/// What the app left when it was called Stalker, brought to its new name once, before anything reads it. Everything is
/// copied and the original stays; sessions and notes are read where they are.
/// </summary>
/// <remarks>As <c>FormerData.swift</c>. Here the preferences are files of the same folder (<c>Preferencias\</c>).</remarks>
public static class FormerData
{
    const string FormerApp = "stalker", App = "devyat";
    /// <summary>In the new folder, once everything is there. The installer may have made that folder before.</summary>
    const string Marker = ".former-adopted";
    /// <summary>Not settings: the pipe's name and locks.</summary>
    static readonly string[] skipped = ["engine", "app-backups"];

    /// <summary>Copies what is missing under the new name. Never throws: what failed is in the answer.</summary>
    public static IReadOnlyList<string> Adopt(DevyatPaths paths)
    {
        var problems = new List<string>();
        void Step(string name, Action body)
        {
            try { body(); }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException or InvalidOperationException)
            {
                problems.Add($"{name}: {error.Message}");
            }
        }
        var marker = Path.Combine(paths.Support, Marker);
        if (Directory.Exists(paths.FormerSupport) && !File.Exists(marker))
            Step("ajustes", () =>
            {
                foreach (var entry in new DirectoryInfo(paths.FormerSupport).EnumerateFileSystemInfos())
                    if (!skipped.Contains(entry.Name) && !entry.Name.EndsWith(".lock", StringComparison.Ordinal))
                        CopyMissing(entry.FullName, Path.Combine(paths.Support, entry.Name));
                Directory.CreateDirectory(paths.Support);
                File.WriteAllText(marker, "");
            });
        Step("samples", () =>
        {
            var samples = Path.Combine(paths.DefaultLibrary, "Samples");
            if (!Directory.Exists(samples)) CopyMissing(Path.Combine(paths.FormerLibrary, "Samples"), samples);
        });
        if (paths.Suite.Controllers is { } controllers)
            Step("controles", () => CopyMissing(Path.Combine(controllers, "_", FormerApp + ".json"), Path.Combine(controllers, "_", App + ".json")));
        if (paths.Suite.Settings is { } settings)
            Step("voz", () => CopyMissing(Path.Combine(settings, "apps", FormerApp + ".json"), Path.Combine(settings, "apps", App + ".json")));
        if (paths.Suite.Lights is { } lights)
            Step("luces", () => AdoptLooks(Path.Combine(lights, FormerApp + ".json"), Path.Combine(lights, App + ".json")));
        if (paths.Suite.Installed is { } installed)
            Step("registro", () => RetireRecord(Path.Combine(installed, FormerApp + ".json")));
        return problems;
    }

    /// <summary>A file, or a folder with all it has; what is there already stays as it is.</summary>
    static void CopyMissing(string from, string to)
    {
        if (Directory.Exists(from))
        {
            Directory.CreateDirectory(to);
            foreach (var entry in Directory.EnumerateFileSystemEntries(from)) CopyMissing(entry, Path.Combine(to, Path.GetFileName(entry)));
        }
        else if (File.Exists(from) && !File.Exists(to))
        {
            Directory.CreateDirectory(Path.GetDirectoryName(to)!);
            // Whole or not at all: one cut halfway would look like the person's.
            var copying = to + ".copying";
            File.Copy(from, copying, overwrite: true);
            File.Move(copying, to);
        }
    }

    /// <summary>The app's own looks (nu9ve-lights-v1 §5) say inside whose they are.</summary>
    static void AdoptLooks(string from, string to)
    {
        if (!File.Exists(from) || File.Exists(to)) return;
        if (JsonNode.Parse(File.ReadAllText(from)) is not JsonObject looks) return;
        looks["app"] = App;
        File.WriteAllText(to + ".copying", looks.ToJsonString());
        File.Move(to + ".copying", to);
    }

    /// <summary>The registry record of the former app, once its folder is gone: the suite would show two apps.</summary>
    static void RetireRecord(string record)
    {
        if (!File.Exists(record)) return;
        if (JsonNode.Parse(File.ReadAllText(record))?["bundle"]?.GetValue<string>() is { } bundle && !Directory.Exists(bundle)) File.Delete(record);
    }
}
