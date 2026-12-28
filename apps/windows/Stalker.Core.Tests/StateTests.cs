using System.Text.Json.Nodes;
using Nu9ve.Engine;
using Xunit;

namespace Stalker.Core.Tests;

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
    readonly StalkerState state;
    readonly List<string> changes = [];

    public StateTests()
    {
        state = new StalkerState(action => action(), () => now);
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
        Assert.Equal("1:01:01", StalkerText.ShortClock(3661));
    }

    [Fact]
    public void TheIconTellsEverything()
    {
        state.Apply(Samples.Update(isFirst: true));
        Assert.Equal((TrayIcon.Idle, "", "Stalker · Ctrl+Mayús+9 para grabar"), (state.Icon, state.IconTitle, state.IconTooltip));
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
        state.ShowShortcuts([new HotKeyProblem(StalkerShortcuts.Record, StalkerShortcuts.Record.Chord, true, "No se pudo.")],
            StalkerShortcuts.Record.Text);
        Assert.Equal("Stalker", state.IconTooltip);
        Assert.Equal("No se pudo.", state.NoticeText);
        Assert.False(state.DismissNotice());
        Assert.Null(state.NoticeText);
    }

    [Fact]
    public void SummarizesThePreset()
    {
        Assert.Equal("Pantalla principal", StalkerText.Source(new RecordingPreset()));
        Assert.Equal("Pantalla guardada + 1 pantalla(s)", StalkerText.Source(new RecordingPreset { DisplayId = "D", AdditionalDisplayIds = ["E"] }));
        Assert.Equal("Selecciona una ventana en Configuración", StalkerText.Source(new RecordingPreset { CaptureMode = CaptureMode.Window }));
        Assert.Equal("Región 1280 × 720 pt", StalkerText.Source(new RecordingPreset { CaptureMode = CaptureMode.Region }));

        var audio = new RecordingPreset { SystemAudioScope = SystemAudioScope.ExcludeApps };
        Assert.Equal("Todo lo que suena → screen.mp4", StalkerText.SystemAudio(audio));
        Assert.Equal("Todo excepto: Chrome", StalkerText.SystemAudio(audio with { SystemAudioApps = ["chrome.exe"] }, _ => "Chrome"));
        Assert.Equal("Sólo: elige apps en Configuración", StalkerText.SystemAudio(audio with { SystemAudioScope = SystemAudioScope.OnlyApps }));

        Assert.Equal("Todas las entradas · nivel original → mic.wav", StalkerText.Voice(new VoiceProcessing()));
        Assert.Equal("Entrada 2 mono · ganancia +6.5 dB · limitador → mic.wav",
            StalkerText.Voice(new VoiceProcessing { Channel = 1, Level = VoiceLevelMode.Manual, GainDb = 6.5 }));
        Assert.Equal("Todas las entradas · auto a -12 dB → mic.wav",
            StalkerText.Voice(new VoiceProcessing { Level = VoiceLevelMode.Auto, Limiter = false }));

        Assert.Equal("Teclado, mouse y portapapeles: no se registran", StalkerText.Input(new InputCaptureSettings()));
        Assert.Equal("atajos · clics/cursor · portapapeles → events.ndjson", StalkerText.Input(new InputCaptureSettings
        {
            Keyboard = KeyboardCapture.Shortcuts, Clicks = true, Cursor = true, Clipboard = ClipboardCapture.Names,
        }));
    }

    [Fact]
    public void SaysTheSpaceLeft()
    {
        state.Apply(Samples.Update(isFirst: true));
        // A no-break space between the number and its unit.
        Assert.Equal("~\\Videos\\Stalker · 120\u00A0GB libres · ≈ 340 min", state.SpaceText);
        Assert.False(state.IsSpaceLow);
        Assert.Contains("(≈ 6 min con este preset)", StalkerText.LowSpaceBody("D:\\", new LowSpace(1_200_000_000, 6.9)));
        Assert.Equal("Revisar 1 sesión incompleta…", state.UnfinishedText);
    }

    [Fact]
    public void MetersGoFromMinusSixty()
    {
        Assert.Equal(0, MeterMath.Fill(null));
        Assert.Equal(0.5, MeterMath.Fill(-30));
        Assert.Equal(1, MeterMath.Fill(6));
        Assert.Equal(0, MeterMath.Fill(double.NegativeInfinity));
        Assert.Equal((MeterZone.Clipping, MeterZone.High, MeterZone.Good), (MeterMath.Zone(-2), MeterMath.Zone(-3), MeterMath.Zone(-12)));
    }
}
