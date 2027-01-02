using System.Text.Json.Nodes;
using Nu9ve.Engine;
using Xunit;

namespace Devyat.Core.Tests;

public class OneShotEventTests
{
    static EngineEvent[] Events(params long[] seqs) => seqs.Select(seq => new EngineEvent { Seq = seq, Type = "sound" }).ToArray();

    [Fact]
    public void SkipsWhatHappenedBeforeAndRepeatsNothing()
    {
        var events = new OneShotEvents();
        Assert.Empty(events.Take(Events(5, 6, 7)));
        Assert.Empty(events.Take(Events(5, 6, 7)));
        Assert.Equal(new long[] { 8, 9 }, events.Take(Events(6, 9, 7, 8)).Select(one => one.Seq));
        // Another engine counts from the start.
        Assert.Empty(events.Take(Events(1, 2), isFirst: true));
        Assert.Equal(new long[] { 3 }, events.Take(Events(1, 2, 3)).Select(one => one.Seq));
    }

    [Fact]
    public void TheFirstEventOfAQuietEngineCounts()
    {
        var events = new OneShotEvents();
        Assert.Empty(events.Take([]));
        Assert.Single(events.Take(Events(1)));
    }
}

public class StateTests
{
    TimeSpan now;
    readonly DevyatState state;
    readonly List<string> changes = [];

    public StateTests()
    {
        state = new DevyatState(action => action(), () => now);
        state.PropertyChanged += (_, change) => changes.Add(change.PropertyName!);
    }

    static void Recording(JsonObject json, string phase, double elapsed = 0)
    {
        json["recording"]!["phase"] = phase;
        json["recording"]!["elapsed_s"] = elapsed;
    }

    [Fact]
    public void ChangesByDifferences()
    {
        Assert.False(state.IsConnected);
        Assert.Equal(PrimaryAction.None, state.Primary);
        state.Apply(Samples.Update(isFirst: true));
        Assert.True(state.CanRecord);
        var (library, preset) = (state.Library, state.Preset);

        changes.Clear();
        state.Apply(Samples.Update(json => json["revision"] = 42));
        Assert.Empty(changes);

        state.Apply(Samples.Update(json => json["message"]!["notice"] = "Listo"));
        Assert.Equal(new[] { "Message", "Engine", "NoticeText" }, changes);
        Assert.Same(library, state.Library);
        Assert.Same(preset, state.Preset);
    }

    [Fact]
    public void SaysWhatTheButtonDoes()
    {
        state.Apply(Samples.Update(isFirst: true));
        Assert.Equal("Grabar en 3 s", state.PrimaryText);
        state.Apply(Samples.Update(json =>
        {
            Recording(json, "countdown");
            json["recording"]!["countdown"] = 2;
        }));
        Assert.Equal(("Cancelar (2)", PrimaryAction.CancelCountdown, "2"), (state.PrimaryText, state.Primary, state.IconTitle));
        state.Apply(Samples.Update(json => Recording(json, "recording")));
        Assert.Equal(("Detener y guardar", PrimaryAction.Stop), (state.PrimaryText, state.Primary));
        state.Apply(Samples.Update(json => Recording(json, "stopping")));
        Assert.Equal(("Guardando…", PrimaryAction.None), (state.PrimaryText, state.Primary));
        state.Apply(Samples.Update(json => json["library"]!["available"] = false));
        Assert.Equal(PrimaryAction.None, state.Primary);
    }

    [Fact]
    public void TheClockGoesOnBetweenStates()
    {
        now = TimeSpan.FromSeconds(100);
        state.Apply(Samples.Update(json => Recording(json, "recording", 59.5), isFirst: true));
        Assert.Equal("00:00:59", state.Clock);
        now += TimeSpan.FromSeconds(1);
        changes.Clear();
        state.Tick();
        Assert.Equal("00:01:00", state.Clock);
        Assert.Equal("1:00", state.ShortClock);
        Assert.Contains("Clock", changes);
        Assert.DoesNotContain("PrimaryText", changes);
        // Another part of the state does not take it back.
        state.Apply(Samples.Update(json =>
        {
            Recording(json, "recording", 59.5);
            json["message"]!["notice"] = "x";
        }));
        Assert.Equal("00:01:00", state.Clock);
        Assert.Equal("1:01:01", DevyatText.ShortClock(3661));
    }

    [Fact]
    public void TheIconTellsEverything()
    {
        state.Apply(Samples.Update(isFirst: true));
        Assert.Equal((TrayIcon.Idle, "", "devyat · Ctrl+Mayús+9 para grabar"), (state.Icon, state.IconTitle, state.IconTooltip));
        state.Apply(Samples.Update(json => json["notes"]!["phase"] = "capturing"));
        Assert.Equal((TrayIcon.Note, "Nota"), (state.Icon, state.IconTitle));
        state.Apply(Samples.Update(json =>
        {
            Recording(json, "recording", 5);
            json["recording"]!["issues"] = new JsonArray("Se perdió el micrófono.", new string('x', 200));
            json["notes"]!["phase"] = "capturing";
            json["scene"]!["camera_on"] = true;
        }));
        Assert.Equal((TrayIcon.Warning, "00:00:05 · nota ●"), (state.Icon, state.IconTitle));
        Assert.StartsWith("Clic para detener y guardar (Ctrl+Mayús+9)\n⚠ xxx", state.IconTooltip);
        Assert.Equal(127, state.IconTooltip.Length);
    }

    [Fact]
    public void AnEventComesOnceAndAfterItsState()
    {
        var seen = new List<string>();
        state.Happened += one => seen.Add($"{one.Cue} {state.Phase}");
        state.Apply(Samples.Update(isFirst: true));
        EngineUpdate Next() => Samples.Update(json =>
        {
            Recording(json, "recording");
            json["events"]!.AsArray().Add(JsonNode.Parse("""{"seq": 8, "type": "sound", "cue": "recording_starts"}"""));
        });
        state.Apply(Next());
        state.Apply(Next());
        Assert.Equal(new[] { "recording_starts Recording" }, seen);
    }

    [Fact]
    public void ACutRecordingIsSaid()
    {
        state.Apply(Samples.Update(json => Recording(json, "recording", 10), isFirst: true));
        state.ApplyCrash(new EngineCrash(1, WasRecording: true, @"C:\s"));
        state.ApplyStatus(new EngineHostStatus(EngineHostPhase.Waiting, EngineException.FromClient("connection_lost", "gone")));
        Assert.False(state.IsConnected);
        Assert.Equal(RecordingPhase.Idle, state.Phase);
        Assert.Contains("la grabación se cortó", state.ErrorText);
        // The rest stays in view until the next engine answers, and the notice until the person closes it.
        Assert.Equal("Principal", state.Preset.Name);
        state.Apply(Samples.Update(isFirst: true));
        Assert.True(state.CanRecord);
        Assert.Contains("la grabación se cortó", state.ErrorText);
        Assert.False(state.DismissError());
        Assert.Null(state.ErrorText);
    }

    [Fact]
    public void AShortcutThatIsNotOursIsNotOffered()
    {
        state.Apply(Samples.Update(isFirst: true));
        state.ShowShortcuts([new HotKeyProblem(DevyatShortcuts.Record, DevyatShortcuts.Record.Chord, true, "No se pudo.")],
            DevyatShortcuts.Record.Text);
        Assert.Equal("devyat", state.IconTooltip);
        Assert.Equal("No se pudo.", state.NoticeText);
        Assert.False(state.DismissNotice());
        Assert.Null(state.NoticeText);
    }

    [Fact]
    public void SummarizesThePreset()
    {
        Assert.Equal("1280 × 720 pt", DevyatText.Region(new RecordingPreset().Region.Rect));

        var audio = new RecordingPreset { SystemAudioScope = SystemAudioScope.ExcludeApps };
        Assert.Null(DevyatText.SystemAudio(audio));
        Assert.Equal("Menos Chrome", DevyatText.SystemAudio(audio with { SystemAudioApps = ["chrome.exe"] }, _ => "Chrome"));
        Assert.Equal("Ninguna app elegida", DevyatText.SystemAudio(audio with { SystemAudioScope = SystemAudioScope.OnlyApps }));

        Assert.Null(DevyatText.Input(new InputCaptureSettings()));
        Assert.Equal("Clics", DevyatText.Input(new InputCaptureSettings { Clicks = true }));
        Assert.Equal("Atajos, clics, cursor y portapapeles", DevyatText.Input(new InputCaptureSettings
        {
            Keyboard = KeyboardCapture.Shortcuts, Clicks = true, Cursor = true, Clipboard = ClipboardCapture.Names,
        }));
    }

    [Fact]
    public void SaysTheSpaceLeft()
    {
        state.Apply(Samples.Update(isFirst: true));
        // A no-break space between the number and its unit.
        Assert.Equal("~\\Videos\\devyat · 120\u00A0GB libres · ≈ 340 min", state.SpaceText);
        Assert.False(state.IsSpaceLow);
        Assert.Equal("Caben ≈ 5 h", state.RoomText);
        state.Apply(Samples.Update(json => json["library"]!["space"] = new JsonObject { ["available_bytes"] = 1_000_000_000, ["estimated_minutes"] = 40, ["is_low"] = true }));
        Assert.Equal("Queda poco: ≈ 40 min", state.RoomText);
        Assert.Null(DevyatText.Room(new SpaceState()));
        Assert.Contains("(≈ 6 min con este preset)", DevyatText.LowSpaceBody("D:\\", new LowSpace(1_200_000_000, 6.9)));
        Assert.Equal("Revisar 1 sesión incompleta…", state.UnfinishedText);
    }

    [Fact]
    public void AQuietVoiceShowsInTheSmallBars()
    {
        Assert.Equal((0, 0, 1), (VoiceBars.Fill(null), VoiceBars.Fill(double.NegativeInfinity), VoiceBars.Fill(0)));
        Assert.InRange(VoiceBars.Fill(-38, VoiceBars.RecordingTop), 0.5, 0.7);
        Assert.True(VoiceBars.Fill(-38) < 0.5);
    }

    static void Saved(JsonObject json)
    {
        json["last_session"]!["summary"] = new JsonObject
        {
            ["seconds"] = 252, ["files"] = new JsonArray(new JsonObject { ["kind"] = "screen", ["title"] = "Pantalla", ["name"] = "screen.mp4" }),
            ["warnings"] = new JsonArray(), ["failure"] = null,
        };
        json["events"] = new JsonArray(new JsonObject { ["seq"] = 8, ["type"] = "saved", ["path"] = "C:\\s", ["detail"] = "4:12 · Pantalla" });
    }

    [Fact]
    public void ThePanelShowsOneThingAtATime()
    {
        state.Apply(Samples.Update(isFirst: true));
        Assert.Equal(PanelFace.Ready, state.Face);
        Assert.False(state.TellLastSession());
        state.Apply(Samples.Update(json => Recording(json, "countdown")));
        Assert.Equal(PanelFace.Recording, state.Face);
        PanelFace? told = null;
        state.Happened += _ => told = state.Face;
        state.Apply(Samples.Update(Saved));
        // Whoever hears that it was saved already finds it here.
        Assert.Equal((PanelFace.Saved, PanelFace.Saved), (told, state.Face));
        Assert.Equal("4:12", state.LastSession!.Summary!.Clock);
        state.SeeSession();
        Assert.Equal(PanelFace.Ready, state.Face);
        Assert.True(state.TellLastSession());
        Assert.Equal(PanelFace.Saved, state.Face);
        // The next one is another thing.
        state.Apply(Samples.Update(json => { Saved(json); Recording(json, "preparing"); }));
        Assert.Equal(PanelFace.Recording, state.Face);
        state.Apply(Samples.Update(Saved));
        Assert.Equal(PanelFace.Ready, state.Face);
    }

    [Fact]
    public void WhatStopsARecordingGoesWithItsFix()
    {
        state.Apply(Samples.Update(isFirst: true));
        state.Apply(Samples.Update(json => { json["message"]!["error"] = "Falta."; json["message"]!["obstacle"] = RecordingObstacles.NoMicrophone; }));
        Assert.Equal(RecordingObstacles.NoMicrophone, state.Obstacle);
        // What the app asked for and did not get goes over it.
        state.ShowError("Otra cosa.", "busy");
        Assert.Equal(("Otra cosa.", (string?)null), (state.ErrorText, state.Obstacle));
        state.ShowError("Elige qué ventana grabar.", RecordingObstacles.SourceMissing);
        Assert.Equal(RecordingObstacles.SourceMissing, state.Obstacle);
        state.Apply(Samples.Update());
        Assert.NotNull(state.Obstacle);
        // The change that may be the fix takes it away.
        state.Apply(Samples.Update(json => json["library"]!["presets"]![0]!["windowTitle"] = "Editor"));
        Assert.Equal((null, null), (state.ErrorText, state.Obstacle));
    }
}
