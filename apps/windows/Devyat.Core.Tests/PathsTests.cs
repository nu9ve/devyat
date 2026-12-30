using Xunit;

namespace Devyat.Core.Tests;

/// <summary>The cases of <c>engine/devyat-suite/tests/paths.rs</c>.</summary>
public class PathsTests
{
    const string Local = @"C:\Users\ana\AppData\Local";

    static DevyatPaths Paths(params (string Name, string Value)[] variables)
    {
        var environment = variables.ToDictionary(entry => entry.Name, entry => entry.Value);
        environment.TryAdd("LOCALAPPDATA", Local);
        return new DevyatPaths(name => environment.GetValueOrDefault(name), @"E:\Videos");
    }

    [Fact]
    public void UsesThePersonsFolders()
    {
        var paths = Paths();
        Assert.False(paths.IsQa);
        Assert.Equal(@"C:\Users\ana\AppData\Local\devyat\presets.json", paths.Presets);
        Assert.Equal(@"E:\Videos\devyat", paths.DefaultLibrary);
        Assert.Equal(@"C:\Users\ana\AppData\Local\nu9ve\engines", paths.Suite.Engines);
        Assert.Equal(@"C:\Users\ana\AppData\Local\nu9ve\lights", paths.Suite.Lights);
    }

    [Fact]
    public void AQaRootTakesTheWholeHome()
    {
        var paths = Paths((DevyatPaths.QaVariable, @" D:\qa\ "));
        Assert.Equal(@"D:\qa\Videos\devyat", paths.DefaultLibrary);
        Assert.Equal(@"D:\qa\AppData\Local\devyat", paths.Support);
        Assert.Equal(@"D:\qa\AppData\Local\nu9ve\items", paths.Suite.Items);
    }

    [Fact]
    public void ARelativeQaRootIsAnErrorAndAnEmptyOneIsNone()
    {
        var error = Assert.Throws<DevyatPathsException>(() => Paths((DevyatPaths.QaVariable, @"qa\devyat")));
        Assert.Equal(DevyatPathsException.BadQaRoot, error.Code);
        Assert.False(Paths((DevyatPaths.QaVariable, "  ")).IsQa);
    }

    [Fact]
    public void EachContractsVariableWins()
    {
        var suite = Paths((DevyatPaths.QaVariable, @"D:\qa"), ("NU9VE_ITEMS_DIR", @"D:\x-items"),
            ("NU9VE_RECORDING_DIR", @"qa\recording"), ("NU9VE_ENGINES_DIR", "engines")).Suite;
        Assert.Equal(@"D:\x-items", suite.Items);
        Assert.Null(suite.Recording);
        Assert.Null(suite.Engines);
        Assert.Equal(@"D:\qa\AppData\Local\nu9ve\installed", suite.Installed);
    }

    [Fact]
    public void AQaAgentNeverSeesThePersonsEngines()
    {
        var suite = Paths(("NU9VE_AGENT_DIR", @"D:\suite\agent")).Suite;
        Assert.Null(suite.Engines);
        Assert.Null(suite.Installed);
        Assert.Equal(@"D:\suite\lights", suite.Lights);
        Assert.Equal(@"D:\suite\controllers", suite.Controllers);
    }

    [Fact]
    public void ThePersonsAgentIsNotToldThatItIsATest()
    {
        Assert.Empty(Paths().AgentEnvironment!);

        var qa = Paths((DevyatPaths.QaVariable, @"D:\qa")).AgentEnvironment!;
        Assert.Equal(@"D:\qa\AppData\Local\nu9ve\agent", qa["NU9VE_AGENT_DIR"]);
        Assert.Equal(@"D:\qa\AppData\Local\nu9ve\engines", qa["NU9VE_ENGINES_DIR"]);
        Assert.Equal(@"D:\suite\agent", Paths(("NU9VE_AGENT_DIR", @"D:\suite\agent")).AgentEnvironment!["NU9VE_AGENT_DIR"]);
        Assert.Null(Paths(("NU9VE_AGENT_DIR", "agent")).AgentEnvironment);
    }

    [Fact]
    public void WithoutAVideosFolderItIsTheProfiles()
    {
        var environment = new Dictionary<string, string> { ["LOCALAPPDATA"] = Local, ["USERPROFILE"] = @"C:\Users\ana" };
        Assert.Equal(@"C:\Users\ana\Videos\devyat", new DevyatPaths(name => environment.GetValueOrDefault(name), null).DefaultLibrary);
        environment.Remove("USERPROFILE");
        Assert.Equal(DevyatPathsException.NoVideosFolder,
            Assert.Throws<DevyatPathsException>(() => new DevyatPaths(name => environment.GetValueOrDefault(name), null)).Code);
        environment.Remove("LOCALAPPDATA");
        Assert.Equal(DevyatPathsException.NoLocalFolder,
            Assert.Throws<DevyatPathsException>(() => new DevyatPaths(name => environment.GetValueOrDefault(name), @"E:\Videos")).Code);
    }

    [Fact]
    public void FindsTheEngineBesideTheAppOrInTheRepository()
    {
        var root = Directory.CreateTempSubdirectory("devyat-paths-").FullName;
        try
        {
            var app = Directory.CreateDirectory(Path.Combine(root, "apps", "windows", "Devyat", "bin")).FullName;
            var other = Path.Combine(root, "otro.exe");
            File.WriteAllText(other, "");
            string? With(string value) => DevyatPaths.FindEngine(app, name => name == DevyatPaths.EngineVariable ? value : null);

            Assert.Equal(other, With(other));
            Assert.Null(With(Path.Combine(root, "no-está.exe")));

            var built = Path.Combine(Directory.CreateDirectory(Path.Combine(root, "engine", "target", "debug")).FullName, DevyatPaths.EngineFileName);
            File.WriteAllText(built, "");
            Assert.Equal(built, DevyatPaths.FindEngine(app));

            var beside = Path.Combine(app, DevyatPaths.EngineFileName);
            File.WriteAllText(beside, "");
            Assert.Equal(beside, DevyatPaths.FindEngine(app));
        }
        finally { Directory.Delete(root, recursive: true); }
    }
}
