using Nu9ve.Agent;
using Nu9ve.Engine;

namespace Devyat.Core;

/// <summary>
/// The suite's folders devyat uses. Null: the contract gives no folder here, for example with an override that is not
/// absolute, and nothing is read nor written.
/// </summary>
public sealed record SuitePaths(string? Engines, string? Installed, string? Recording, string? Items, string? Settings,
    string? Controllers, string? Lights);

/// <summary>
/// Where devyat and the suite keep their files (docs/windows-engine-api.md §2): the only source of these paths in C#,
/// with the same rules as <c>devyat_suite::paths</c>. <c>DEVYAT_QA_ROOT</c>, an absolute folder, stands in for the
/// person's home; each contract's own <c>NU9VE_*_DIR</c> still wins over it.
/// </summary>
public sealed class DevyatPaths
{
    public const string QaVariable = "DEVYAT_QA_ROOT";
    /// <summary>Another engine to run, for development and QA.</summary>
    public const string EngineVariable = "DEVYAT_ENGINE";
    public const string EngineFileName = "devyat-engine.exe";

    const string AgentVariable = "NU9VE_AGENT_DIR";

    /// <summary>Set only in QA.</summary>
    public string? QaRoot { get; }
    /// <summary><c>%LOCALAPPDATA%\Devyat</c>: everything devyat writes that is not a session.</summary>
    public string Support { get; }
    /// <summary>Where new sessions go until the person chooses another folder.</summary>
    public string DefaultLibrary { get; }
    /// <summary>What the app wrote when it was called Stalker (<see cref="FormerData"/> brings it over).</summary>
    public string FormerSupport { get; }
    /// <summary>The default library of then. Its sessions and notes stay there.</summary>
    public string FormerLibrary { get; }
    public SuitePaths Suite { get; }
    /// <summary>
    /// For the agent the app carries, on top of the app's own environment. Empty for the person's agent: naming even its
    /// usual folder tells it that this is a test, and then it neither updates nor starts with Windows. A QA run without
    /// one of its own gets one inside its root. Null: this run uses none.
    /// </summary>
    public IReadOnlyDictionary<string, string>? AgentEnvironment { get; }

    public bool IsQa => QaRoot is not null;
    public string Presets => Path.Combine(Support, "presets.json");
    /// <summary><c>library.json</c>, where other tools find the library.</summary>
    public string LibraryPointer => Path.Combine(Support, "library.json");
    public string Scenes => Path.Combine(Support, "scenes.json");
    public string Settings => Path.Combine(Support, "settings.json");
    public string AgentChanges => Path.Combine(Support, "agent-changes.ndjson");
    public string Retitle => Path.Combine(Support, "retitle");
    /// <summary>Where the running engine writes its pipe's name.</summary>
    public string EngineFolder => Path.Combine(Support, "engine");

    /// <param name="environment">The value of a variable, or null when it is not set.</param>
    /// <param name="videos">The person's Videos folder; without it, <c>Videos</c> in their profile.</param>
    /// <exception cref="DevyatPathsException">
    /// The QA root is not absolute (a mistake there must not reach the person's own files), or Windows does not say where
    /// the person's folders are.
    /// </exception>
    public DevyatPaths(Func<string, string?> environment, string? videos)
    {
        if (environment(QaVariable)?.Trim() is { Length: > 0 } root)
            QaRoot = Absolute(root) ?? throw new DevyatPathsException(DevyatPathsException.BadQaRoot,
                $"{QaVariable} debe ser una ruta absoluta.");
        var local = QaRoot is not null
            ? Path.Combine(QaRoot, "AppData", "Local")
            : Absolute(environment("LOCALAPPDATA")) ?? throw new DevyatPathsException(DevyatPathsException.NoLocalFolder,
                "Windows no dice dónde guardar los datos de devyat (falta LOCALAPPDATA).");
        if (QaRoot is not null) videos = Path.Combine(QaRoot, "Videos");
        else if (string.IsNullOrEmpty(videos) && Absolute(environment("USERPROFILE")) is { } profile) videos = Path.Combine(profile, "Videos");
        if (string.IsNullOrEmpty(videos))
            throw new DevyatPathsException(DevyatPathsException.NoVideosFolder,
                "No se encontró la carpeta Videos para guardar las sesiones.");
        Support = Path.Combine(local, "devyat");
        DefaultLibrary = Path.Combine(videos, "devyat");
        FormerSupport = Path.Combine(local, "Stalker");
        FormerLibrary = Path.Combine(videos, "Stalker");
        Suite = SuiteFolders(environment, IsQa, Path.Combine(local, "nu9ve"));
        AgentEnvironment = AgentFolders.Environment(
            name => environment(name) ?? (IsQa && name == AgentVariable ? Path.Combine(local, "nu9ve", "agent") : null), IsQa);
    }

    /// <summary>From the process's environment and the known Videos folder, which may be on another drive.</summary>
    public static DevyatPaths Current() => new(Environment.GetEnvironmentVariable,
        Environment.GetFolderPath(Environment.SpecialFolder.MyVideos, Environment.SpecialFolderOption.DoNotVerify));

    static SuitePaths SuiteFolders(Func<string, string?> environment, bool isQa, string root)
    {
        string? Folder(string variable, Func<string?> usual) => environment(variable) is { } given ? Absolute(given) : usual();
        // Registry §1 and §10.1: a QA agent's environment never sees the person's folders.
        string? Registry(string variable, string name) =>
            Folder(variable, () => isQa || environment(AgentVariable) is null ? Path.Combine(root, name) : null);
        var agent = Folder(AgentVariable, () => Path.Combine(root, "agent"));
        // What the agent serves is beside its folder, so a QA agent brings its own.
        string? Beside(string variable, string name) =>
            Folder(variable, () => Path.GetDirectoryName(agent) is { } parent ? Path.Combine(parent, name) : null);
        return new SuitePaths(
            Engines: Registry(EngineRegistryRecord.EnvironmentVariable, "engines"),
            Installed: Registry("NU9VE_INSTALLED_DIR", "installed"),
            Recording: Folder("NU9VE_RECORDING_DIR", () => Path.Combine(root, "recording")),
            Items: Folder("NU9VE_ITEMS_DIR", () => Path.Combine(root, "items")),
            Settings: Folder("NU9VE_SETTINGS_DIR", () => Path.Combine(root, "settings")),
            Controllers: Beside("NU9VE_CONTROLLERS_DIR", "controllers"),
            Lights: Beside("NU9VE_LIGHTS_DIR", "lights"));
    }

    /// <summary>
    /// <c>devyat-engine.exe</c>: the one of <see cref="EngineVariable"/>, the one beside the app, or in development the
    /// newest of <c>engine\target\{release,debug}</c> going up from the app. Null when there is none.
    /// </summary>
    public static string? FindEngine(string appFolder, Func<string, string?>? environment = null)
    {
        // One given by hand and missing is an error to see, not a reason to run another.
        if (environment?.Invoke(EngineVariable)?.Trim() is { Length: > 0 } given)
            return Absolute(given) is { } chosen && File.Exists(chosen) ? chosen : null;
        var beside = Path.Combine(appFolder, EngineFileName);
        if (File.Exists(beside)) return beside;
        for (var folder = new DirectoryInfo(appFolder); folder is not null; folder = folder.Parent)
        {
            var target = Path.Combine(folder.FullName, "engine", "target");
            var built = new[] { "release", "debug" }
                .Select(profile => Path.Combine(target, profile, EngineFileName))
                .Where(File.Exists)
                .OrderByDescending(File.GetLastWriteTimeUtc)
                .FirstOrDefault();
            if (built is not null) return built;
        }
        return null;
    }

    /// <summary>The engine of this app.</summary>
    public static string? FindEngine() => FindEngine(AppContext.BaseDirectory, Environment.GetEnvironmentVariable);

    /// <summary>Without the separators at its end, which would show in every path made from it.</summary>
    static string? Absolute(string? value) =>
        !string.IsNullOrEmpty(value) && Path.IsPathFullyQualified(value)
            ? Path.TrimEndingDirectorySeparator(value.Replace('/', '\\'))
            : null;
}

/// <summary>Why there are no paths to work with; the message is for the person.</summary>
public sealed class DevyatPathsException(string code, string message) : Exception(message)
{
    public const string BadQaRoot = "bad_qa_root";
    public const string NoLocalFolder = "no_local_folder";
    public const string NoVideosFolder = "no_videos_folder";

    public string Code { get; } = code;
}
