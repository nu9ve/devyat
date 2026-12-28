using Nu9ve.Commands;
using Nu9ve.Shell;
using Nu9ve.Sound;
using Xunit;

namespace Stalker.Core.Tests;

public class LinkTests
{
    [Fact]
    public void OpensAPageOfSettings()
    {
        Assert.Equal("Controles", Links.Page("stalker://controls")!.Title);
        // Windows adds the bar; scheme and host have no case.
        Assert.Equal("notes", Links.Page("STALKER://Notes/")!.Key);
        foreach (var page in SettingsPages.All) Assert.Same(page, Links.Page(Links.To(page)));
        Assert.Equal("audio", Links.FromArguments(["--qa", "stalker://nada", "stalker://audio"])!.Key);
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("stalker:controls")]
    [InlineData("stalker://")]
    [InlineData("https://controls")]
    [InlineData("stalker://nowhere")]
    [InlineData("stalker://record")]
    [InlineData("stalker://controls/start")]
    [InlineData("stalker://controls//")]
    [InlineData("stalker://controls?start=1")]
    [InlineData("stalker://controls#x")]
    [InlineData("stalker://user@controls")]
    [InlineData("stalker://controls:80")]
    [InlineData("stalker://%63ontrols")]
    [InlineData(" stalker://controls")]
    public void AnythingElseDoesNothing(string? link) => Assert.Null(Links.Page(link));

    [Fact]
    public void AnOldOrUnknownPageHasOneToGoTo()
    {
        Assert.Equal("storage", SettingsPages.Resolve("library").Key);
        Assert.Equal("storage", SettingsPages.Resolve("nuun").Key);
        Assert.Equal("recording", SettingsPages.Resolve("otra").Key);
        Assert.Equal("recording", SettingsPages.Resolve(null).Key);
    }
}

public class NoticeTests
{
    [Fact]
    public void NamesTheFolderAndNeverItsPath()
    {
        var notice = SessionNotices.Saved(@"C:\Users\ana\Videos\Stalker\26DIC24-1012[].stalker", true,
            "No se pudo mover C:\\Users\\ana\\Videos\\mic.wav\r\na\u202E \\\\nas\\audio\\ ni ~/x");
        Assert.Equal(@"session:C:\Users\ana\Videos\Stalker\26DIC24-1012[].stalker", notice.Id);
        Assert.Equal("Sesión guardada con problemas", notice.Title);
        Assert.Equal("26DIC24-1012[].stalker\nNo se pudo mover mic.wav a audio ni x", notice.Body);
        Assert.Equal("Grabación guardada", SessionNotices.Saved(@"C:\s", false, " ").Title);
        Assert.Equal("s", SessionNotices.Saved(@"C:\s", false, " ").Body);
    }

    [Fact]
    public void IsBounded()
    {
        var notice = SessionNotices.Saved(@"C:\" + new string('n', 100), false, new string('d', 400));
        var lines = notice.Body.Split('\n');
        Assert.Equal(new string('n', 79) + "…", lines[0]);
        Assert.Equal(240, notice.Body.Length);
        Assert.EndsWith("…", lines[1]);
    }

    [Fact]
    public void AClickOpensOnlyASessionThatExists()
    {
        var folder = Directory.CreateTempSubdirectory("stalker-notice-").FullName;
        try
        {
            Assert.Equal(folder, SessionNotices.Folder("session:" + folder));
            Assert.Null(SessionNotices.Folder(folder));
            Assert.Null(SessionNotices.Folder("session:relativa"));
        }
        finally { Directory.Delete(folder); }
        Assert.Null(SessionNotices.Folder("session:" + folder));
        Assert.Null(SessionNotices.Folder(null));
    }

    [Fact]
    public void ComesOnlyFromASavedSession()
    {
        Assert.NotNull(SessionNotices.From(new EngineEvent { Type = "saved", Path = @"C:\s" }));
        Assert.Null(SessionNotices.From(new EngineEvent { Type = "saved" }));
        Assert.Null(SessionNotices.From(new EngineEvent { Type = "open", Path = @"C:\s" }));
    }
}

public class SoundTests
{
    [Fact]
    public void EachMomentHasItsSignal()
    {
        Assert.Equal(SoundCueKind.ToggleOn, StalkerSounds.Cue("recording_starts")!.Value.Kind);
        Assert.Equal(SoundCueKind.JobFailed, StalkerSounds.Cue("recording_failed")!.Value.Kind);
        Assert.Null(StalkerSounds.Cue("otro"));
    }

    [Fact]
    public void EachPolicyQuietsTheInterface()
    {
        bool Plays(string policy, bool isRecording) => SoundDecision.Of(StalkerSounds.Page(0, 3),
            SoundSettings.Default with { WhileRecording = StalkerSounds.Policy(new EngineSettings { SoundsWhileRecording = policy }) },
            SoundContext.Calm with { Recording = isRecording }).Plays;
        Assert.False(Plays(EngineSettings.QuietInterface, isRecording: true));
        Assert.False(Plays(EngineSettings.QuietAll, isRecording: true));
        Assert.True(Plays(EngineSettings.QuietAll, isRecording: false));
        Assert.True(Plays(EngineSettings.KeepPlaying, isRecording: true));
    }

    [Fact]
    public void APageSoundsTowardsWhereItIs()
    {
        Assert.Equal(1, StalkerSounds.Page(0, 3).Direction);
        Assert.Equal(-1, StalkerSounds.Page(3, 0).Direction);
    }

    [Theory]
    [InlineData("keep_playing", EngineSettings.KeepPlaying)]
    [InlineData("quiet_interface", EngineSettings.QuietInterface)]
    [InlineData("quiet_all", EngineSettings.QuietAll)]
    [InlineData("quiet", EngineSettings.QuietAll)]
    [InlineData("otra", EngineSettings.KeepPlaying)]
    public void TheSettingReadsAlsoItsOldName(string kept, string policy) =>
        Assert.Equal(policy, new EngineSettings { SoundsWhileRecording = kept }.SoundPolicy);
}

public class NoteGestureTests
{
    static TimeSpan At(int milliseconds) => TimeSpan.FromMilliseconds(milliseconds);

    [Fact]
    public void ATapTogglesAndAHoldStopsOnRelease()
    {
        var gesture = new HotKeyNoteGesture();
        Assert.Equal(NoteStep.Start, gesture.Press(false, At(10_000)));
        Assert.Equal(NoteStep.None, gesture.Release(true, At(10_100)));
        Assert.Equal(NoteStep.Stop, gesture.Press(true, At(20_000)));
        Assert.Equal(NoteStep.None, gesture.Release(false, At(20_100)));
        Assert.Equal(NoteStep.Start, gesture.Press(false, At(30_000)));
        Assert.Equal(NoteStep.None, gesture.Press(true, At(30_300))); // Key repeat.
        Assert.Equal(NoteStep.Stop, gesture.Release(true, At(30_550)));
    }
}

public class HotKeyTests
{
    const int Taken = 1409;

    sealed class FakeTarget : IHotKeyTarget
    {
        public event Action<int>? Pressed;
        public Dictionary<int, (uint Modifiers, uint Key)> Registered { get; } = new();
        public uint? TakenKey { get; set; }

        public int Register(int id, uint modifiers, uint virtualKey)
        {
            if (virtualKey == TakenKey) return Taken;
            Registered[id] = (modifiers, virtualKey);
            return 0;
        }

        public void Unregister(int id) => Registered.Remove(id);
        public void Press(uint key) => Pressed?.Invoke(Registered.First(entry => entry.Value.Key == key).Key);
    }

    [Fact]
    public void RegistersTheGlobalOnesWithCtrlAndShift()
    {
        var target = new FakeTarget();
        using var keys = new GlobalHotKeys(action => action(), target, _ => false);
        Assert.Empty(keys.Apply());
        // MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT
        Assert.Equal(new[] { (0x4006u, (uint)'8'), (0x4006u, (uint)'9') }, target.Registered.Values.OrderBy(entry => entry.Key));
        Assert.Equal("Ctrl+Mayús+9", StalkerShortcuts.Record.Text);
        Assert.Equal(2, keys.Active.Count);
    }

    [Fact]
    public void SaysWhichOneAnotherAppHas()
    {
        var target = new FakeTarget { TakenKey = '9' };
        using var keys = new GlobalHotKeys(action => action(), target, _ => false);
        var problem = Assert.Single(keys.Apply());
        Assert.True(problem.IsTaken);
        Assert.Equal("No se pudo registrar Ctrl+Mayús+9; puedes grabar desde el ícono de Stalker. Lo usa otra app.", problem.Text);
        Assert.Single(target.Registered);
        // Another one the person chose, and none for the note.
        Assert.Empty(keys.Apply(new Dictionary<string, KeyChord?>
        {
            [StalkerActions.ToggleRecording] = new KeyChord(Modifiers.Alt, "F9"),
            [StalkerActions.CaptureNote] = null,
        }));
        Assert.Equal((0x4001u, 0x78u), Assert.Single(target.Registered).Value);
    }

    [Fact]
    public void GivesThemBackWhileOneIsTyped()
    {
        var target = new FakeTarget();
        using var keys = new GlobalHotKeys(action => action(), target, _ => false);
        keys.Apply();
        using (keys.Suspend())
        {
            using (keys.Suspend()) Assert.Empty(target.Registered);
            Assert.Empty(keys.Apply());
            Assert.Empty(target.Registered);
        }
        Assert.Equal(2, target.Registered.Count);
    }

    [Fact]
    public async Task SaysWhenTheKeysAreLetGo()
    {
        var target = new FakeTarget();
        var isDown = true;
        using var keys = new GlobalHotKeys(action => action(), target, _ => Volatile.Read(ref isDown));
        var pressed = 0;
        var released = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
        keys.Pressed += (_, _) => pressed++;
        keys.Released += (action, _) => released.TrySetResult(action);
        keys.Apply();
        target.Press('8');
        // Still down: the same press.
        target.Press('8');
        Assert.Equal(1, pressed);
        Assert.False(released.Task.IsCompleted);
        Volatile.Write(ref isDown, false);
        Assert.Equal(StalkerActions.CaptureNote, await released.Task.WaitAsync(TimeSpan.FromSeconds(10)));
    }

    [Fact]
    public void RefusesWhatCannotBeGlobal()
    {
        Assert.NotNull(GlobalHotKeys.Problem(new KeyChord(Modifiers.Shift, "A")));
        Assert.NotNull(GlobalHotKeys.Problem(new KeyChord(Modifiers.Alt, "F4")));
        Assert.NotNull(GlobalHotKeys.Problem(new KeyChord(Modifiers.Ctrl, "Ñ")));
        Assert.Null(GlobalHotKeys.Problem(StalkerShortcuts.Record.Chord));
        // What the shortcut's field reads is what is registered.
        Assert.Equal(StalkerShortcuts.Record.Chord, WindowsKeys.ParseChord("Ctrl+Shift+9"));
    }
}
