using System.Text.Json.Nodes;

namespace Stalker.Core.Tests;

/// <summary>JSON as the engine gives it (docs/windows-engine-api.md §5.1).</summary>
static class Samples
{
    public const string State = """
        {
          "revision": 41,
          "recording": {
            "phase": "idle", "countdown": 0, "elapsed_s": 0.0, "epoch_us": null,
            "session_id": null, "session_path": null, "markers": 0, "issues": [], "confirming_low_space": false,
            "screen": {"display_id": "D1", "x": 0, "y": 0, "width": 1920, "height": 1080, "scale": 1.5},
            "microphone_received": false, "system_audio_received": false
          },
          "library": {
            "presets": [{"id": "A", "name": "Principal", "countdownSeconds": 3}], "selected_preset_id": "a",
            "output_directory": "C:\\Users\\ana\\Videos\\Stalker", "output_display": "~\\Videos\\Stalker",
            "reveal_after_recording": false, "available": true, "problem": null,
            "space": {"available_bytes": 120000000000, "estimated_minutes": 340, "is_low": false}
          },
          "project": {"name": "", "country": "", "preview": null, "last": null, "suggestions": []},
          "last_session": {"path": "C:\\s", "completed": true, "project": null, "can_retitle": false},
          "unfinished": ["C:\\cortada"],
          "message": {"error": null, "notice": null},
          "monitor": {"running": false, "listening": false, "notes": [], "testing": false, "test_result": null, "suggested_gain_db": null},
          "notes": {
            "phase": "idle", "id": null, "mode": "toggle", "started_ms_ago": null, "live_text": "",
            "problem": null, "flash": null, "status": null, "input_name": null, "language": "es", "transcription": "unavailable",
            "speech": {"state": "missing", "model": null, "installing": null, "done": 0, "total": null, "problem": null,
              "models": [{"id": "turbo", "title": "Whisper", "download_bytes": 574041195, "default": true, "installed": false}]}
          },
          "scene": {"id": "uno", "scenes": [{"id": "uno", "name": "Uno"}], "window_open": false, "pip": null, "corner": "bottomRight", "camera_on": false, "problems": []},
          "controller": {"enabled": false, "mode": "off", "port": null, "profile": null, "learning": null, "problem": null, "lights": {}},
          "lights": {"available": false, "on_air_look": null, "problem": null, "pairing": null},
          "settings": {},
          "events": [{"seq": 7, "type": "sound", "cue": "marker"}]
        }
        """;

    public static JsonObject Json() => JsonNode.Parse(State)!.AsObject();

    /// <summary>The example, changed.</summary>
    public static EngineUpdate Update(Action<JsonObject>? change = null, bool isFirst = false)
    {
        var json = Json();
        change?.Invoke(json);
        return new EngineUpdate(Wire.Read<EngineState>(json), json, isFirst);
    }
}
