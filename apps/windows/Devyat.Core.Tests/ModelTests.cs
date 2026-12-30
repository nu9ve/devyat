using System.Text.Json.Nodes;
using Xunit;

namespace Devyat.Core.Tests;

public class ModelTests
{
    [Fact]
    public void ReadsTheStateOfTheContract()
    {
        var state = Wire.Read<EngineState>(Samples.Json());
        Assert.Equal(41, state.Revision);
        Assert.Equal(RecordingPhase.Idle, state.Recording.Phase);
        Assert.Equal(new RectD(0, 0, 1920, 1080), state.Recording.Screen!.Bounds);
        Assert.Equal(1.5, state.Recording.Screen.Scale);
        // Swift writes the ids in upper case; either is the same preset.
        Assert.Equal("Principal", state.Library.SelectedPreset!.Name);
        Assert.Equal(340, state.Library.Space!.EstimatedMinutes);
        Assert.Equal(new[] { "C:\\cortada" }, state.Unfinished);
        Assert.Equal(SceneCorner.BottomRight, state.Scene.Corner);
        Assert.Null(state.Scene.Pip);
        Assert.Equal(SpeechStates.Missing, state.Notes.Speech.State);
        Assert.Equal("574 MB", DevyatText.Megabytes(Assert.Single(state.Notes.Speech.Models).DownloadBytes));
        Assert.Equal("marker", Assert.Single(state.Events).Cue);
    }

    [Fact]
    public void MissingNullAndUnknownKeysKeepTheDefaults()
    {
        var state = Wire.Read<EngineState>(JsonNode.Parse("""
            {"revision": 2, "new_part": {"a": 1}, "library": null, "notes": {"live_text": null, "phase": "dreaming"},
             "recording": {"phase": "recording", "issues": null}}
            """));
        Assert.True(state.Library.Available);
        Assert.Empty(state.Library.Presets);
        Assert.Equal("", state.Notes.LiveText);
        Assert.Equal(NotePhase.Idle, state.Notes.Phase);
        Assert.False(state.Notes.GetsText);
        Assert.Equal(SpeechStates.NoAgent, state.Notes.Speech.State);
        Assert.Equal(RecordingPhase.Recording, state.Recording.Phase);
        Assert.Empty(state.Recording.Issues);
        Assert.True(state.Extra!.ContainsKey("new_part"));
    }

    [Fact]
    public void ReadsTheDevicesOfTheState()
    {
        var state = Wire.Read<EngineState>(JsonNode.Parse("""
            {"revision": 3,
             "notes": {"trigger": "midi", "problem": "Sin señal", "problem_kind": "silent", "discarded": "too_short", "inputs": [{"id": "m", "name": "Mic"}]},
             "scene": {"id": "uno", "scenes": [{"id": "uno", "name": "Uno", "summary": "pantalla · fundido"}, {"id": "dos", "name": "Dos"}], "pip": false, "camera": {"id": "c", "name": "Webcam", "missing": true},
                       "layer": {"mask": "circle", "radius": 0.08, "feather": 0.1, "shadow": null, "size": null, "mirror": true}},
             "controller": {"enabled": true, "mode": "direct", "suite_linked": null, "can_learn": true, "sources": ["nanoPAD2"],
                            "profile": {"id": "p", "name": "nanoPAD2", "vendor": "KORG", "layout": [8, 2],
                                        "controls": [{"id": "36", "label": "Pad 1", "kind": "note", "grid": [0, 1]}, {"id": "cc1", "label": "X", "kind": "cc", "grid": null}]},
                            "lights": {"36": {"color": "red", "motion": "pulse", "dim": true}, "37": {"color": null, "motion": "solid", "dim": false}},
                            "learning": {"step": "found", "action": "marker.add", "argument": null, "title": "Marcador", "label": "Pad 1", "displaces": null, "expires_ms": 9000}},
             "lights": {"available": true, "pairing": {"bridge": "b", "message": null}, "revision": 5}}
            """));
        Assert.True(state.Notes is { Trigger: NoteTriggers.Midi, ProblemKind: NoteProblemKinds.Silent, Discarded: "too_short" });
        Assert.Equal("Mic", Assert.Single(state.Notes.Inputs).Name);
        Assert.Equal(["pantalla · fundido", ""], state.Scene.Scenes.Select(each => each.Summary));
        Assert.False(state.Scene.Pip);
        Assert.True(state.Scene.Camera!.Missing);
        Assert.Equal(new SceneLayer { Mask = SceneMask.Circle, Radius = 0.08, Feather = 0.1, Mirror = true }, state.Scene.Layer);
        Assert.Equal((0, 1), state.Controller.Profile!.Controls[0].Place!.Value);
        Assert.Null(state.Controller.Profile.Controls[1].Place);
        Assert.Equal(new ControlLight { Color = "red", Motion = LedMotion.Pulse, Dim = true }, state.Controller.Lights["36"]);
        Assert.Null(LedColors.Find(state.Controller.Lights["37"].Color));
        Assert.Equal((LearningStep.Found, "Pad 1"), (state.Controller.Learning!.Step, state.Controller.Learning.Label));
        Assert.Equal(("b", 5L), (state.Lights.Pairing!.Bridge, state.Lights.Revision));
    }

    [Fact]
    public void ANoteIsFoundWithEitherOfItsPaths()
    {
        Assert.Null(new VoiceNote().Folder);
        Assert.Null(new VoiceNote { Bundle = @"C:\N\n" }.Audio);
        Assert.Equal(@"C:\N\n\audio.m4a", new VoiceNote { Path = @"C:\N\n", HasAudio = true }.Audio);
        Assert.Equal(@"C:\N\n", new VoiceNote { Path = @"C:\N\n\audio.m4a", HasAudio = true }.Folder);
    }

    [Fact]
    public void TheWordsOfTheNotesAreReadAsTheEngineDoes()
    {
        var (lines, wrong) = NoteTopics.Read("orden y caos\r\r  cliente = cliente, la marca \napp:kyu = cu, kiu\r# nada\r = nada\rtema = ,\r?");
        Assert.Equal(new[] { "orden y caos", "cliente = cliente, la marca", "app:kyu = cu, kiu", "# nada" }, lines);
        Assert.Equal(new[] { "= nada", "tema = ,", "?" }, wrong);
    }

    [Fact]
    public void ANullNumberOrSwitchIsItsDefault()
    {
        var state = Wire.Read<EngineState>(JsonNode.Parse("""
            {"revision": null, "library": {"available": null}, "recording": {"elapsed_s": null, "screen": {"scale": null}}, "settings": {"notes_bubble": null}}
            """));
        Assert.Equal(0, state.Revision);
        Assert.True(state.Library.Available);
        Assert.Equal(1, state.Recording.Screen!.Scale);
        Assert.True(state.Settings.NotesBubble);
    }

    [Fact]
    public void SettingsHaveTheContractsDefaults()
    {
        var settings = Wire.Read<EngineState>(Samples.Json()).Settings;
        Assert.Equal(OverlayMode.Camera, settings.Overlay);
        Assert.Equal(new CameraGuide(), settings.CameraGuide);
        Assert.True(settings is { NotesBubble: true, NotesBlur: true, NotesLiveBackground: true, NotesTrim: true });
        Assert.True(settings is { NotesBubbleInVideo: true, NotesSweepInVideo: true });
        Assert.False(settings.AgentsNotesText);
        Assert.Equal(EngineSettings.KeepPlaying, settings.SoundsWhileRecording);
        Assert.Null(settings.OnAirLook);
    }

    [Fact]
    public void APresetGoesBackWithTheKeysNobodyKnows()
    {
        var json = JsonNode.Parse("""
            {"id": "A", "name": "Uno", "captureMode": "region", "future": {"x": [1, 2]},
             "region": {"x": 1, "y": 2, "width": 300, "height": 200, "unit": "pt"},
             "voice": {"level": "manual", "gainDB": 6.5, "eq": true},
             "input": {"keyboard": "shortcuts", "excludedBundleIDs": ["chrome.exe"], "pen": 1},
             "canvases": [{"id": "V", "name": "Vista", "x": 0, "y": 0, "width": 0.5, "height": 1, "color": "red"}]}
            """)!;
        var preset = Wire.Read<RecordingPreset>(json) with { Name = "Dos" };
        var back = Wire.Write(preset);
        Assert.Equal("Dos", (string?)back["name"]);
        Assert.True(JsonNode.DeepEquals(json["future"], back["future"]));
        Assert.Equal("pt", (string?)back["region"]!["unit"]);
        Assert.True((bool)back["voice"]!["eq"]!);
        Assert.Equal(6.5, (double)back["voice"]!["gainDB"]!);
        Assert.Equal(1, (int)back["input"]!["pen"]!);
        Assert.Equal("chrome.exe", (string?)back["input"]!["excludedBundleIDs"]![0]);
        Assert.Equal("red", (string?)back["canvases"]![0]!["color"]);
        // An option without a value is left out, as Swift does.
        Assert.False(back.ContainsKey("displayUUID"));
    }

    [Fact]
    public void ANewPresetHasTheMacsDefaultsAndKeys()
    {
        var json = Wire.Write(new RecordingPreset { Id = "A", Name = "Uno" });
        Assert.Equal("display", (string?)json["captureMode"]);
        Assert.Equal("h264", (string?)json["codec"]);
        Assert.Equal(30, (int)json["framesPerSecond"]!);
        Assert.Equal(3840, (int)json["maximumDimension"]!);
        Assert.Equal(24, (int)json["videoBitrateMbps"]!);
        Assert.Equal(-12, (double)json["voice"]!["targetDB"]!);
        Assert.Equal("all", (string?)json["systemAudioScope"]);
        Assert.True((bool)json["microphoneEnabled"]!);
        // What is worked out is not written.
        Assert.False(json.ContainsKey("activeAdditionalDisplays"));
        Assert.False(json["region"]!.AsObject().ContainsKey("rect"));
    }

    [Fact]
    public void EditingAPresetKeepsItConsistent()
    {
        var preset = new RecordingPreset { AdditionalDisplayIds = ["B", "C"] };
        var other = preset.WithSource(new SourceChoice { DisplayId = "B" });
        Assert.Equal("B", other.DisplayId);
        Assert.Equal(new[] { "C" }, other.AdditionalDisplayIds);
        var full = other.WithAdditionalDisplay("D", true).WithAdditionalDisplay("E", true).WithAdditionalDisplay("F", true);
        Assert.Equal(new[] { "C", "D", "E" }, full.AdditionalDisplayIds);
        Assert.Empty((full with { CaptureMode = CaptureMode.Region }).ActiveAdditionalDisplays);
        Assert.Equal(6.5, preset.WithSuggestedGain(6.4).Voice.GainDb);
    }

    [Fact]
    public void AGuideKeptBeforeLayoutsIsAPip()
    {
        var old = Wire.Read<CameraGuide>(JsonNode.Parse(
            """{"corner":"bottom_left","aspect":"16:9","size":"xl","canvas":"hd_1080p","radius":16}"""));
        Assert.Equal(new CameraGuide
        {
            Corner = GuideCorner.BottomLeft, Aspect = GuideAspect.Wide, Size = GuideSize.Xl, Canvas = GuideCanvas.Hd1080p,
        }, old);
        var unknown = Wire.Read<CameraGuide>(JsonNode.Parse("""{"layout":"grid","corner":"middle","size":"xxl"}"""));
        Assert.Equal(new CameraGuide(), unknown);
        var json = Wire.Write(new CameraGuide { Layout = GuideLayout.SplitFocus });
        Assert.Equal("split_focus", (string?)json["layout"]);
        Assert.Equal("top_right", (string?)json["corner"]);
        Assert.Equal(6, json.Count);
    }

    [Fact]
    public void ReadsThePictureAndItsHighlight()
    {
        var image = Wire.Read<PreviewImage>(JsonNode.Parse(
            """{"jpeg_base64": "/9j/", "width": 640, "height": 360, "highlight": [1, 2, 3, 4]}"""));
        Assert.Equal(new byte[] { 0xFF, 0xD8, 0xFF }, image.Jpeg);
        Assert.Equal(new RectD(1, 2, 3, 4), image.HighlightRect);
    }
}
