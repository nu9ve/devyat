using System.Collections.Concurrent;
using System.Diagnostics;
using System.Text.Json.Nodes;
using Nu9ve.Engine;
using Xunit;

namespace Stalker.Core.Tests;

public class ClientTests
{
    static readonly TimeSpan Soon = TimeSpan.FromSeconds(10);

    [Fact]
    public async Task SendsWhatTheContractSays()
    {
        await using var engine = new FakeEngine((_, _) => null);
        var client = new EngineClient(engine.Endpoint);
        await client.RecordingStartAsync(lowSpaceConfirmed: true);
        await client.RecordingStopAsync(new RectD(1, 2, 3, 4));
        await client.RecordingStopAsync();
        await client.SettingsSetAsync(SettingKeys.OnAirLook, null);
        await client.CameraGuideSetAsync(new CameraGuide { Layout = GuideLayout.Doors }, 312.4);
        await client.PresetUpdateAsync(new RecordingPreset { Id = "A", CaptureMode = CaptureMode.Region });
        await client.SceneLayerEditAsync(new SceneLayerEdit { Mirror = true });
        await client.ActionRunAsync(StalkerActions.CaptureNote, "hold", ActionSources.Keyboard, value: 1);
        await client.HotKeysSetAsync([StalkerShortcuts.Record.Chord]);

        var asked = engine.Asked.ToArray();
        void Is(int index, string method, string parameters)
        {
            Assert.Equal(method, asked[index].Method);
            Assert.True(JsonNode.DeepEquals(JsonNode.Parse(parameters), asked[index].Parameters), asked[index].Parameters.ToJsonString());
        }
        Is(0, "recording_start", """{"low_space_confirmed": true}""");
        Is(1, "recording_stop", """{"trim": {"x": 1, "y": 2, "width": 3, "height": 4}}""");
        Is(2, "recording_stop", "{}");
        Is(3, "settings_set", """{"key": "on_air_look", "value": null}""");
        Is(4, "camera_guide_set", """
            {"guide": {"layout": "doors", "corner": "top_right", "aspect": "3:4", "size": "m", "canvas": "source", "radius": 16},
             "settled_ms_ago": 312}
            """);
        Assert.Equal("region", (string?)asked[5].Parameters["preset"]!["captureMode"]);
        Is(6, "scene_layer_edit", """{"mirror": true}""");
        Is(7, "action_run", """{"action": "notes.capture", "argument": "hold", "source": "keyboard", "value": 1}""");
        Is(8, "hotkeys_set", """{"keys": [{"code": 57, "mods": ["ctrl", "shift"]}]}""");
    }

    [Fact]
    public async Task ReadsTypedReplies()
    {
        await using var engine = new FakeEngine((method, _) => JsonNode.Parse(method switch
        {
            "sources" => """
                {"sources": [{"id": "1", "label": "Monitor", "display_id": "D1", "app_id": null, "window_title": null}],
                 "displays": [{"id": "1", "label": "Monitor", "display_id": "D1",
                               "screen": {"display_id": "D1", "x": -1920, "y": 0, "width": 1920, "height": 1080, "scale": 1.5}}],
                 "microphones": [{"id": "m", "name": "Micrófono", "input_channels": 2, "sample_rate": 48000}],
                 "apps": [{"id": "chrome.exe", "name": "Chrome"}]}
                """,
            "levels" => """{"microphone_db": -12.5, "system_db": null, "note_db": null, "monitor": null}""",
            "samples_list" => """
                {"samples": [{"id": "s", "name": "Bombo", "file": "s.wav", "path": "C:\\S\\s.wav", "seconds": 1.5, "mode": "loop", "gain_db": -3,
                              "color": null, "missing": null}], "folder": "C:\\S"}
                """,
            "sample_add" => """{"sample": {"id": "t", "name": "Caja", "mode": "one_shot"}}""",
            "notes_recent" => """
                {"notes": [{"id": "n", "created_at": "2026-12-24T10:00:00Z", "seconds": 1.5, "text": "Hola", "project": {"name": "Dron"},
                            "path": "C:\\N\\n\\audio.m4a", "bundle": "C:\\N\\n", "has_audio": true, "transcribing": false,
                            "language": "es", "typed": true, "by_assistant": true, "tags": ["tipo:idea"]}]}
                """,
            "notes_classify" => """{"classified": 3}""",
            "notes_vocabulary" => """{"apps": ["nüün"]}""",
            _ => "{}",
        }));
        var client = new EngineClient(engine.Endpoint);
        var sources = await client.SourcesAsync(CaptureMode.Display);
        Assert.True(sources.Sources[0].IsOf(new RecordingPreset { DisplayId = "D1" }));
        Assert.Equal(2, Assert.Single(sources.Microphones).InputChannels);
        Assert.Null(sources.Sources[0].Screen);
        Assert.Equal((new RectD(-1920, 0, 1920, 1080), 1.5), (sources.Displays[0].Screen!.Bounds, sources.Displays[0].Screen!.Scale));
        Assert.Equal(-12.5, (await client.LevelsAsync()).MicrophoneDb);
        var samples = await client.SamplesListAsync();
        Assert.Equal("C:\\S", samples.Folder);
        var sample = Assert.Single(samples.Samples);
        Assert.Equal((SampleMode.Loop, -3.0, 1.5, false), (sample.Mode, sample.GainDb, sample.Seconds, sample.Missing));
        Assert.Equal("Caja", (await client.SampleAddAsync("C:\\caja.wav")).Sample.Name);
        var note = Assert.Single(await client.NotesRecentAsync(8));
        Assert.Equal("Hola", note.Text);
        Assert.Equal("Dron", note.Project!.Name);
        Assert.Equal("C:\\N\\n", note.Folder);
        Assert.Equal("C:\\N\\n\\audio.m4a", note.Audio);
        Assert.Equal(("es", true, true, "tipo:idea"), (note.Language, note.Typed, note.ByAssistant, Assert.Single(note.Tags)));
        Assert.Equal(3, (await client.NotesClassifyAsync()).Classified);
        Assert.Equal("nüün", Assert.Single(await client.NotesVocabularyAsync()));
        Assert.Empty(await client.AgentChangesRecentAsync());
    }

    [Fact]
    public async Task ReadsTheDevicesOfTheContract()
    {
        await using var engine = new FakeEngine((method, _) => JsonNode.Parse(method switch
        {
            "scene_cameras" => """{"cameras": [{"id": "c", "name": "Webcam"}], "selected": null, "access": "denied"}""",
            "scene_open_file" => """{"path": "C:\\scenes.json"}""",
            "controller_ports" => """{"ports": ["nanoPAD2"], "current": "nanoPAD2"}""",
            "controller_mappings" => """{"mappings": [{"action": "marker.add", "argument": null, "label": "Pad 1", "control": "36"}]}""",
            "actions_catalog" => """
                {"groups": [{"title": "Grabar", "rows": [{"action": "marker.add", "argument": null, "title": "Marcador", "keys": null,
                                                          "state": "warning", "state_title": "Sin grabar", "mapping": null}]}]}
                """,
            "lights_view" => """
                {"bridges": [{"id": "b", "name": "Sala", "model": null, "state": "needs_pairing"}], "protocols": [{"name": "Hue", "error": null}],
                 "local_network_refused": false, "missing": ["Cine"],
                 "looks": [{"id": "l", "title": "Relax", "color": "#ffaa00", "origin": "suite", "layer": null, "favorite": true, "active": false}],
                 "targets": [{"id": "t", "name": "Mesa", "detail": null, "kind": "fixture", "on": true, "brightness": null, "color": null, "reachable": null}]}
                """,
            "nuun_status" => """
                {"state": "ready", "engine": "C:\\nuun-engine.exe", "chosen": true, "version": "1.2", "message": null, "can_retitle": true, "archive_folder": null}
                """,
            "archive_review" => """
                {"candidates": [{"path": "C:\\a.stalker", "name": "a", "session_id": "A", "created_at": null, "seconds": null, "project": "Dron", "bytes": 5000000000}],
                 "bytes": 5000000000}
                """,
            _ => "{}",
        }));
        var client = new EngineClient(engine.Endpoint);
        var cameras = await client.SceneCamerasAsync();
        Assert.Equal((CameraPermission.Denied, "Webcam"), (cameras.Access, Assert.Single(cameras.Cameras).Name));
        Assert.Equal("C:\\scenes.json", (await client.SceneOpenFileAsync()).Path);
        Assert.Equal("nanoPAD2", (await client.ControllerPortsAsync()).Current);
        Assert.Equal("36", Assert.Single(await client.ControllerMappingsAsync()).Control);
        Assert.Equal(ActionState.Warning, Assert.Single(Assert.Single((await client.ActionsCatalogAsync()).Groups).Rows).State);
        var lights = await client.LightsViewAsync();
        Assert.Equal(BridgeState.NeedsPairing, Assert.Single(lights.Bridges).State);
        Assert.Equal((LookOrigin.Suite, true), (Assert.Single(lights.Looks).Origin, lights.Looks[0].Favorite));
        // A null is the default of its field.
        Assert.Equal((LightTargetKind.Fixture, null, true), (Assert.Single(lights.Targets).Kind, lights.Targets[0].Brightness, lights.Targets[0].Reachable));
        var nuun = await client.NuunStatusAsync();
        Assert.True(nuun is { State: NuunState.Ready, IsChosen: true, CanRetitle: true });
        Assert.Equal((5_000_000_000, "Dron"), ((await client.ArchiveReviewAsync("C:\\")).Bytes, (await client.ArchiveReviewAsync("C:\\")).Candidates[0].Project!.Name));
    }

    [Fact]
    public async Task AsksForTheDevicesAsTheContractSays()
    {
        await using var engine = new FakeEngine((_, _) => null);
        var client = new EngineClient(engine.Endpoint);
        await client.LightsLookSaveAsync("Noche", suite: true);
        await client.LightsLookRemoveAsync("a");
        await client.LightsLookFavoriteAsync("b");
        await client.LightsRunAsync(StalkerActions.SelectLook, LightsArguments.Look("a", LightsArguments.Slow));
        await client.LightsRunAsync(StalkerActions.LightsBrightness, LightsArguments.Step("hue:room:sala", up: true));
        await client.SceneOpenBackgroundsAsync();
        await client.SceneLayerEditAsync(new SceneLayerEdit { Mask = SceneMask.Rounded, Size = 0.2 }.With(new() { Radius = 0.1, Size = 0.3 }));
        string[] expected =
        [
            """lights_look_save {"title":"Noche","suite":true}""",
            """lights_look_remove {"id":"a"}""",
            """lights_look_favorite {"id":"b"}""",
            """lights_run {"action":"lights.look.select","argument":"a/slow"}""",
            """lights_run {"action":"lights.brightness","argument":"hue:room:sala@up"}""",
            "scene_open_backgrounds {}",
            """scene_layer_edit {"mask":"rounded","radius":0.1,"size":0.3}""",
        ];
        Assert.Equal(expected, engine.Asked.Select(asked => $"{asked.Method} {asked.Parameters.ToJsonString()}"));
    }

    [Fact]
    public async Task AnErrorKeepsItsCodeAndItsData()
    {
        await using var engine = new FakeEngine((_, _) => throw new FakeEngineError("low_space", "Queda poco espacio.",
            new JsonObject { ["available_bytes"] = 1_200_000_000L, ["estimated_minutes"] = 6 }));
        var error = await Assert.ThrowsAsync<EngineException>(() => new EngineClient(engine.Endpoint).RecordingStartAsync());
        Assert.Equal(StalkerErrorCodes.LowSpace, error.Code);
        Assert.Equal(new LowSpace(1_200_000_000, 6), LowSpace.From(error));
        Assert.Equal("Queda poco espacio.", StalkerErrors.Text(error));
        Assert.Null(StalkerErrors.CutDuration(error));
    }

    [Fact]
    public async Task WithoutAnEngineItSaysSo()
    {
        var error = await Assert.ThrowsAsync<EngineException>(() => new EngineClient().NoteStopAsync());
        Assert.Equal(EngineErrorCodes.EngineUnavailable, error.Code);
        Assert.True(StalkerErrors.IsDisconnection(error));
        Assert.Equal("Stalker perdió la conexión con su motor.", StalkerErrors.Text(error));
    }

    [Fact]
    public async Task AReplyThatIsNotTheContractsIsAnError()
    {
        await using var engine = new FakeEngine((_, _) => JsonNode.Parse("""{"revision": "mucha"}"""));
        var error = await Assert.ThrowsAsync<EngineException>(() => new EngineClient(engine.Endpoint).StateAsync());
        Assert.Equal(EngineErrorCodes.InvalidResponse, error.Code);
    }

    [Fact]
    public async Task ALongWaitCanBeCancelled()
    {
        await using var engine = new FakeEngine(async (_, _, stop) =>
        {
            await Task.Delay(Timeout.Infinite, stop);
            return null;
        });
        using var cancel = new CancellationTokenSource(TimeSpan.FromMilliseconds(100));
        await Assert.ThrowsAnyAsync<OperationCanceledException>(
            () => new EngineClient(engine.Endpoint).StateAsync(1, EngineClient.MaximumStateWait, cancel.Token));
    }

    /// <summary>An engine whose <c>state</c> waits for the next revision, as the real one.</summary>
    static FakeEngine Stateful(BlockingCollection<JsonObject> states, ConcurrentQueue<long> since) => new(async (_, parameters, stop) =>
    {
        since.Enqueue((long)parameters["since"]!);
        var wait = (long)parameters["wait_ms"]!;
        var asked = Stopwatch.GetTimestamp();
        while (true)
        {
            if (states.TryTake(out var next)) return next;
            if (Stopwatch.GetElapsedTime(asked).TotalMilliseconds >= wait) return new JsonObject { ["revision"] = 0, ["unchanged"] = true };
            await Task.Delay(5, stop);
        }
    });

    static JsonObject Revision(int revision)
    {
        var state = Samples.Json();
        state["revision"] = revision;
        return state;
    }

    [Fact]
    public async Task TheFeedFollowsTheStateAndStartsOverWithAnotherEngine()
    {
        using var states = new BlockingCollection<JsonObject> { Revision(41), Revision(42) };
        var since = new ConcurrentQueue<long>();
        var client = new EngineClient();
        await using var feed = new EngineFeed(client);
        var updates = new ConcurrentQueue<EngineUpdate>();
        using var arrived = new SemaphoreSlim(0);
        feed.Updated += update =>
        {
            updates.Enqueue(update);
            arrived.Release();
        };
        feed.Start();
        await using (var first = Stateful(states, since))
        {
            client.Endpoint = first.Endpoint;
            Assert.True(await arrived.WaitAsync(Soon));
            Assert.True(await arrived.WaitAsync(Soon));
            client.Endpoint = null;
        }
        using var others = new BlockingCollection<JsonObject> { Revision(3) };
        await using var second = Stateful(others, since);
        client.Endpoint = second.Endpoint;
        Assert.True(await arrived.WaitAsync(Soon));
        await feed.StopAsync();

        Assert.Equal(new long[] { 41, 42, 3 }, updates.Select(update => update.State.Revision));
        Assert.Equal(new[] { true, false, true }, updates.Select(update => update.IsFirst));
        Assert.Equal(new long[] { 0, 41 }, since.Take(2));
        Assert.Equal(3, feed.Last!.State.Revision);
    }

    [Fact]
    public async Task LevelsAreAskedOnlyWhileAMeterIsInView()
    {
        await using var engine = new FakeEngine((_, _) => JsonNode.Parse("""{"microphone_db": -20}"""));
        var levels = new LevelsFeed(new EngineClient(engine.Endpoint));
        Assert.Empty(engine.Asked);
        using var arrived = new SemaphoreSlim(0);
        var started = Stopwatch.GetTimestamp();
        var one = levels.Subscribe(_ => arrived.Release());
        var other = levels.Subscribe(_ => { });
        for (var count = 0; count < 4; count++) Assert.True(await arrived.WaitAsync(Soon));
        // The fourth comes after three whole periods; timers round, so with some slack.
        Assert.True(Stopwatch.GetElapsedTime(started) > LevelsFeed.Period * 2);
        one.Dispose();
        one.Dispose();
        Assert.Equal(1, levels.Count);
        other.Dispose();
        Assert.Equal(0, levels.Count);
        await Task.Delay(200);
        var asked = engine.Asked.Count;
        await Task.Delay(300);
        Assert.Equal(asked, engine.Asked.Count);
    }
}

public class EngineHostTests
{
    static StalkerPaths Paths(string root) => new(name => name == StalkerPaths.QaVariable ? root : null, null);

    [Fact]
    public async Task WithoutAnEngineItFailsAndDoesNotRetry()
    {
        var root = Directory.CreateTempSubdirectory("stalker-host-").FullName;
        try
        {
            await using var host = new EngineHost(Paths(root), () => null);
            var error = await Assert.ThrowsAsync<EngineException>(() => host.StartAsync());
            Assert.Equal(EngineErrorCodes.EngineMissing, error.Code);
            Assert.Equal(EngineHostPhase.Failed, host.Status.Phase);
            Assert.True(await host.StopAsync(TimeSpan.FromSeconds(1)));
            Assert.Equal(EngineHostPhase.Stopped, host.Status.Phase);
        }
        finally { Directory.Delete(root, recursive: true); }
    }

    [Fact]
    public async Task OneThatExitsIsStartedAgainWaitingMoreEachTime()
    {
        var root = Directory.CreateTempSubdirectory("stalker-host-").FullName;
        try
        {
            // A program of Windows that does not know `serve` and exits.
            var other = Path.Combine(Environment.SystemDirectory, "whoami.exe");
            await using var host = new EngineHost(Paths(root), () => other,
                new EngineHostOptions { FirstRetry = TimeSpan.FromMilliseconds(20) });
            var waits = new ConcurrentQueue<TimeSpan>();
            using var waited = new SemaphoreSlim(0);
            host.StatusChanged += status =>
            {
                if (status.Phase != EngineHostPhase.Waiting) return;
                waits.Enqueue(status.RetryIn);
                waited.Release();
            };
            var error = await Assert.ThrowsAsync<EngineException>(() => host.StartAsync());
            Assert.Equal(EngineErrorCodes.StartupFailed, error.Code);
            for (var count = 0; count < 3; count++) Assert.True(await waited.WaitAsync(TimeSpan.FromSeconds(20)));
            Assert.Equal(new[] { 20.0, 40.0, 80.0 }, waits.Take(3).Select(wait => wait.TotalMilliseconds));
            Assert.True(await host.StopAsync(TimeSpan.FromSeconds(5)));
        }
        finally { Directory.Delete(root, recursive: true); }
    }
}
