using Devyat.Core;
using Xunit;

namespace Devyat.Core.Tests;

public class FormerDataTests
{
    [Fact]
    public void WhatStalkerLeftComesAlongOnceAndStaysWhereItWas()
    {
        var root = Directory.CreateTempSubdirectory("devyat-former-").FullName;
        try
        {
            var paths = new DevyatPaths(name => name == DevyatPaths.QaVariable ? root : null, null);
            var suite = Path.Combine(root, "AppData", "Local", "nu9ve");
            void Write(string path, string text)
            {
                Directory.CreateDirectory(Path.GetDirectoryName(path)!);
                File.WriteAllText(path, text);
            }
            Write(Path.Combine(paths.FormerSupport, "presets.json"), "presets");
            Write(Path.Combine(paths.FormerSupport, "Preferencias", "theme.json"), "former");
            Write(Path.Combine(paths.FormerSupport, "Preferencias", "window.json"), "window");
            Write(Path.Combine(paths.FormerSupport, "engine", "pipe"), "pipe");
            Write(Path.Combine(paths.FormerSupport, "library.json.lock"), "");
            Write(Path.Combine(paths.FormerLibrary, "Samples", "samples.json"), "samples");
            Write(Path.Combine(suite, "controllers", "_", "stalker.json"), "map");
            Write(Path.Combine(suite, "settings", "apps", "stalker.json"), "voice");
            Write(Path.Combine(suite, "lights", "stalker.json"), """{"app":"stalker","looks":[]}""");
            Write(Path.Combine(suite, "installed", "stalker.json"), """{"bundle":"/no/such/folder"}""");
            // The installer keeps the icon the person chose before the app opens for the first time.
            Write(Path.Combine(paths.Support, "Preferencias", "theme.json"), "installer");

            Assert.Empty(FormerData.Adopt(paths));
            Assert.Equal("presets", File.ReadAllText(paths.Presets));
            Assert.Equal("installer", File.ReadAllText(Path.Combine(paths.Support, "Preferencias", "theme.json")));
            Assert.Equal("window", File.ReadAllText(Path.Combine(paths.Support, "Preferencias", "window.json")));
            Assert.False(Directory.Exists(paths.EngineFolder));
            Assert.False(File.Exists(paths.LibraryPointer + ".lock"));
            Assert.True(File.Exists(Path.Combine(paths.DefaultLibrary, "Samples", "samples.json")));
            Assert.Equal("map", File.ReadAllText(Path.Combine(suite, "controllers", "_", "devyat.json")));
            Assert.Equal("voice", File.ReadAllText(Path.Combine(suite, "settings", "apps", "devyat.json")));
            Assert.Equal("""{"app":"devyat","looks":[]}""", File.ReadAllText(Path.Combine(suite, "lights", "devyat.json")));
            Assert.False(File.Exists(Path.Combine(suite, "installed", "stalker.json")));
            Assert.True(File.Exists(Path.Combine(paths.FormerSupport, "presets.json")));

            // What the person removes later does not come back.
            File.Delete(paths.Presets);
            Assert.Empty(FormerData.Adopt(paths));
            Assert.False(File.Exists(paths.Presets));
        }
        finally { Directory.Delete(root, recursive: true); }
    }

    [Fact]
    public void ANewInstallGetsNothing()
    {
        var root = Directory.CreateTempSubdirectory("devyat-former-").FullName;
        try
        {
            Assert.Empty(FormerData.Adopt(new DevyatPaths(name => name == DevyatPaths.QaVariable ? root : null, null)));
            Assert.Empty(Directory.EnumerateFileSystemEntries(root));
        }
        finally { Directory.Delete(root, recursive: true); }
    }
}
