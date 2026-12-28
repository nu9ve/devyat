using System.Text.Json;
using System.Text.Json.Nodes;
using Nu9ve.Engine;
using Nu9ve.Shell;

namespace Stalker.Core;

/// <summary>Who asked for something, as <c>scene.ndjson</c> writes it.</summary>
public static class ActionSources
{
    public const string Keyboard = "keyboard", Menu = "menu", Panel = "panel", Midi = "midi";
}

/// <summary>What started a voice note.</summary>
public static class NoteTriggers
{
    public const string HotKey = "hotkey", Menu = "menu", Midi = "midi";
}

/// <summary>
/// Stalker's engine (docs/windows-engine-api.md §5), a method each. Every call has its own connection, so the long wait of
/// <c>state</c> never holds the others. It has no engine until <see cref="Endpoint"/> is set (<see cref="EngineHost"/> does
/// it); meanwhile everything fails with <c>engine_unavailable</c>. An error is an <see cref="EngineException"/>, with its
/// <c>Code</c>; <see cref="StalkerErrors.Text"/> says it to the person. Any thread.
/// </summary>
public sealed class EngineClient
{
    /// <summary>The longest wait the engine admits in <c>state</c>.</summary>
    public static readonly TimeSpan MaximumStateWait = TimeSpan.FromSeconds(20);

    static readonly TimeSpan Usual = TimeSpan.FromSeconds(15);
    /// <summary>For what starts a device, reads a folder or asks another program.</summary>
    static readonly TimeSpan Long = TimeSpan.FromSeconds(60);
    /// <summary>What a reply may take over the wait the engine was asked for.</summary>
    static readonly TimeSpan Margin = TimeSpan.FromSeconds(10);

    readonly Lock gate = new();
    EnginePipeEndpoint? endpoint;
    TaskCompletionSource? waiter;

    public EngineClient(EnginePipeEndpoint? endpoint = null) => this.endpoint = endpoint;

    /// <summary>The engine that runs now; null when there is none.</summary>
    public EnginePipeEndpoint? Endpoint
    {
        get { lock (gate) return endpoint; }
        set
        {
            TaskCompletionSource? ready = null;
            lock (gate)
            {
                endpoint = value;
                if (value is not null) (ready, waiter) = (waiter, null);
            }
            ready?.TrySetResult();
        }
    }

    /// <summary>The engine, as soon as there is one.</summary>
    public async Task<EnginePipeEndpoint> WaitForEndpointAsync(CancellationToken cancel)
    {
        while (true)
        {
            Task ready;
            lock (gate)
            {
                if (endpoint is { } now) return now;
                waiter ??= new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
                ready = waiter.Task;
            }
            await ready.WaitAsync(cancel).ConfigureAwait(false);
        }
    }

    // §5.1 State

    /// <summary>The identity and version of <c>nu9ve-engine-v1</c>.</summary>
    public Task<JsonObject> EngineInfoAsync(CancellationToken cancel = default) => ObjectAsync("engine_info", cancel: cancel);

    /// <summary>
    /// The state as soon as its revision passes <paramref name="since"/> (0: now), or null when
    /// <paramref name="wait"/> ends first. <see cref="EngineFeed"/> calls it in a loop.
    /// </summary>
    public async Task<EngineUpdate?> StateAsync(long since = 0, TimeSpan wait = default, CancellationToken cancel = default)
    {
        wait = wait > MaximumStateWait ? MaximumStateWait : wait < TimeSpan.Zero ? TimeSpan.Zero : wait;
        var reply = await ObjectAsync("state", new() { ["since"] = since, ["wait_ms"] = (long)wait.TotalMilliseconds },
            wait + Margin, cancel).ConfigureAwait(false);
        if (reply["unchanged"] is JsonValue unchanged && unchanged.TryGetValue(out bool isSame) && isSame) return null;
        return new EngineUpdate(Parse(() => Wire.Read<EngineState>(reply)), reply);
    }

    /// <summary>The peaks of what sounds. <see cref="LevelsFeed"/> asks for it, and only while a meter is in view.</summary>
    public Task<EngineLevels> LevelsAsync(CancellationToken cancel = default) => ReadAsync<EngineLevels>("levels", cancel: cancel);

    /// <summary>Stops and saves whatever is being recorded, and exits.</summary>
    public Task QuitAsync(TimeSpan? timeout = null, CancellationToken cancel = default) => CallAsync("quit", timeout: timeout, cancel: cancel);

    // §5.2 Recording

    /// <summary>
    /// Records with the selected preset, after its countdown. With little space it fails with
    /// <see cref="StalkerErrorCodes.LowSpace"/> until <paramref name="lowSpaceConfirmed"/>.
    /// </summary>
    public Task RecordingStartAsync(bool lowSpaceConfirmed = false, CancellationToken cancel = default) =>
        CallAsync("recording_start", new() { ["low_space_confirmed"] = lowSpaceConfirmed }, Long, cancel);

    public Task RecordingCancelCountdownAsync(CancellationToken cancel = default) =>
        CallAsync("recording_cancel_countdown", cancel: cancel);

    /// <param name="trim">The icon, in pixels of the desktop, so the click that stops is not logged.</param>
    public Task RecordingStopAsync(RectD? trim = null, CancellationToken cancel = default)
    {
        var parameters = new JsonObject();
        if (trim is { } icon)
            parameters["trim"] = new JsonObject { ["x"] = icon.X, ["y"] = icon.Y, ["width"] = icon.Width, ["height"] = icon.Height };
        return CallAsync("recording_stop", parameters, Long, cancel);
    }

    /// <summary>Starts, cancels the countdown or stops, whichever fits now.</summary>
    /// <param name="source">One of <see cref="ActionSources"/>.</param>
    public Task RecordingToggleAsync(string source, CancellationToken cancel = default) =>
        CallAsync("recording_toggle", new() { ["source"] = source }, Long, cancel);

    public Task MarkerAddAsync(string source, string? control = null, CancellationToken cancel = default) =>
        CallAsync("marker_add", new() { ["source"] = source, ["control"] = control }, cancel: cancel);

    /// <param name="settledMsAgo">How long ago it landed there (<see cref="CameraGuideSettler"/>).</param>
    public Task CameraGuideSetAsync(CameraGuide guide, double settledMsAgo = 0, CancellationToken cancel = default) =>
        CallAsync("camera_guide_set",
            new() { ["guide"] = Wire.Write(guide), ["settled_ms_ago"] = (long)Math.Round(Math.Max(0, settledMsAgo)) }, cancel: cancel);

    /// <summary>
    /// The app's own shortcuts (<see cref="GlobalHotKeys.Active"/>), which the engine leaves out of the recorded keys. After
    /// each change, and again with each new engine. The engine has it; §5 of the contract does not name it yet.
    /// </summary>
    public Task HotKeysSetAsync(IEnumerable<KeyChord> chords, CancellationToken cancel = default)
    {
        var keys = new JsonArray();
        foreach (var chord in chords)
        {
            if (VirtualKeys.Of(chord.Key) is not { } code) continue;
            var held = new JsonArray();
            if (chord.Modifiers.HasFlag(Modifiers.Ctrl)) held.Add("ctrl");
            if (chord.Modifiers.HasFlag(Modifiers.Shift)) held.Add("shift");
            // events.ndjson calls it as the Mac.
            if (chord.Modifiers.HasFlag(Modifiers.Alt)) held.Add("opt");
            keys.Add(new JsonObject { ["code"] = code, ["mods"] = held });
        }
        return CallAsync("hotkeys_set", new() { ["keys"] = keys }, cancel: cancel);
    }

    /// <summary>What the preset would record now.</summary>
    public Task<PreviewImage> PreviewAsync(CancellationToken cancel = default) => ReadAsync<PreviewImage>("preview", timeout: Long, cancel: cancel);

    // §5.3 Library, presets and sources

    /// <summary>Saves a preset whole, with whatever keys of it this version does not know.</summary>
    public Task PresetUpdateAsync(RecordingPreset preset, CancellationToken cancel = default) =>
        CallAsync("preset_update", new() { ["preset"] = Wire.Write(preset) }, cancel: cancel);

    public Task PresetSelectAsync(string id, CancellationToken cancel = default) => CallAsync("preset_select", Id(id), cancel: cancel);
    /// <summary>Copies the selected one and selects the copy.</summary>
    public Task PresetDuplicateAsync(CancellationToken cancel = default) => CallAsync("preset_duplicate", cancel: cancel);
    /// <summary>Removes the selected one.</summary>
    public Task PresetRemoveAsync(CancellationToken cancel = default) => CallAsync("preset_remove", cancel: cancel);

    public Task LibrarySetOutputAsync(string path, CancellationToken cancel = default) =>
        CallAsync("library_set_output", new() { ["path"] = path }, Long, cancel);

    /// <summary>Whether a saved session is shown in the Explorer. The engine has it; §5 does not name it yet.</summary>
    public Task LibrarySetRevealAsync(bool on, CancellationToken cancel = default) => CallAsync("library_set_reveal", On(on), cancel: cancel);

    /// <summary>Starts over with the factory presets, keeping a copy of the file that could not be read.</summary>
    public Task LibraryResetPresetsAsync(CancellationToken cancel = default) => CallAsync("library_reset_presets", cancel: cancel);

    public Task ProjectSetAsync(string name, string country, CancellationToken cancel = default) =>
        CallAsync("project_set", new() { ["name"] = name, ["country"] = country }, cancel: cancel);

    /// <param name="key">One of <see cref="SettingKeys"/>.</param>
    /// <param name="value">Null goes back to the default.</param>
    public Task SettingsSetAsync(string key, JsonNode? value, CancellationToken cancel = default) =>
        CallAsync("settings_set", new() { ["key"] = key, ["value"] = value?.DeepClone() }, cancel: cancel);

    public Task MessageDismissAsync(bool isError, CancellationToken cancel = default) =>
        CallAsync("message_dismiss", new() { ["which"] = isError ? "error" : "notice" }, cancel: cancel);

    /// <summary>Looks again for recordings that were cut.</summary>
    public Task RecoveryRefreshAsync(CancellationToken cancel = default) => CallAsync("recovery_refresh", timeout: Long, cancel: cancel);

    /// <summary>What can be recorded in this mode, with the displays, microphones and apps.</summary>
    public Task<CaptureSources> SourcesAsync(CaptureMode mode, CancellationToken cancel = default) =>
        ReadAsync<CaptureSources>("sources", new() { ["mode"] = WireNames<CaptureMode>.Name(mode) }, Long, cancel);

    public Task MonitorStartAsync(CancellationToken cancel = default) => CallAsync("monitor_start", timeout: Long, cancel: cancel);
    public Task MonitorStopAsync(CancellationToken cancel = default) => CallAsync("monitor_stop", cancel: cancel);
    /// <summary>The person hears their microphone, or stops hearing it.</summary>
    public Task MonitorListenAsync(bool on, CancellationToken cancel = default) => CallAsync("monitor_listen", On(on), cancel: cancel);
    /// <summary>Listens for three seconds; the result comes in <see cref="EngineState.Monitor"/>.</summary>
    public Task AudioTestAsync(CancellationToken cancel = default) => CallAsync("audio_test", cancel: cancel);

    // §5.4 Notes and samples

    /// <param name="trigger">One of <see cref="NoteTriggers"/>.</param>
    public Task NoteToggleAsync(string trigger, CancellationToken cancel = default) =>
        CallAsync("note_toggle", new() { ["trigger"] = trigger }, cancel: cancel);

    public Task NoteHoldBeginAsync(string trigger, CancellationToken cancel = default) =>
        CallAsync("note_hold_begin", new() { ["trigger"] = trigger }, cancel: cancel);

    public Task NoteHoldEndAsync(CancellationToken cancel = default) => CallAsync("note_hold_end", cancel: cancel);
    public Task NoteStopAsync(CancellationToken cancel = default) => CallAsync("note_stop", cancel: cancel);
    public Task NoteDismissProblemAsync(CancellationToken cancel = default) => CallAsync("note_dismiss_problem", cancel: cancel);
    /// <summary>The microphone of the notes; null is the system's.</summary>
    public Task NoteUseInputAsync(string? id, CancellationToken cancel = default) => CallAsync("note_use_input", Id(id), cancel: cancel);

    public Task<IReadOnlyList<VoiceNote>> NotesRecentAsync(int limit, CancellationToken cancel = default) =>
        ListAsync<VoiceNote>("notes_recent", "notes", new() { ["limit"] = limit }, cancel);

    /// <summary>Looks again at what there is to turn the notes into text; it arrives in <see cref="NotesState.Speech"/>.</summary>
    public Task SpeechLookAsync(CancellationToken cancel = default) => CallAsync("speech_look", cancel: cancel);
    /// <summary>Downloads a model. Only for when the person asks, with its size in view.</summary>
    public Task SpeechInstallAsync(string model, CancellationToken cancel = default) =>
        CallAsync("speech_install", new() { ["model"] = model }, timeout: Long, cancel: cancel);
    public Task SpeechInstallCancelAsync(CancellationToken cancel = default) => CallAsync("speech_install_cancel", timeout: Long, cancel: cancel);

    /// <summary>To the Recycle Bin.</summary>
    public Task NoteDeleteAsync(string id, CancellationToken cancel = default) => CallAsync("note_delete", Id(id), cancel: cancel);
    /// <summary>Tags again the notes there are, with the words of <see cref="SettingKeys.NotesTopics"/>.</summary>
    public Task<NotesClassified> NotesClassifyAsync(CancellationToken cancel = default) =>
        ReadAsync<NotesClassified>("notes_classify", timeout: Long, cancel: cancel);
    /// <summary>The apps of the suite that a note can be for, by their names.</summary>
    public Task<IReadOnlyList<string>> NotesVocabularyAsync(CancellationToken cancel = default) => ListAsync<string>("notes_vocabulary", "apps", null, cancel);
    /// <param name="value">Null goes back to what Stalker inherits.</param>
    public Task NotesLanguageSetAsync(string? value, CancellationToken cancel = default) =>
        CallAsync("notes_language_set", new() { ["value"] = value }, cancel: cancel);

    public Task<IReadOnlyList<AgentChange>> AgentChangesRecentAsync(CancellationToken cancel = default) =>
        ListAsync<AgentChange>("agent_changes_recent", "changes", null, cancel);

    public Task AgentChangeUndoAsync(string id, CancellationToken cancel = default) => CallAsync("agent_change_undo", Id(id), cancel: cancel);

    public Task<SampleLibrary> SamplesListAsync(CancellationToken cancel = default) =>
        ReadAsync<SampleLibrary>("samples_list", timeout: Long, cancel: cancel);

    /// <summary>
    /// Adds a file, or a cut of it. Without a cut, one longer than <see cref="Sample.MaximumSeconds"/> fails with
    /// <see cref="StalkerErrorCodes.NeedsCut"/>. A duplicate is the one that was there: nothing was copied.
    /// </summary>
    public async Task<(Sample Sample, bool IsDuplicate)> SampleAddAsync(string path, double? cutStartS = null, double? cutDurationS = null, CancellationToken cancel = default)
    {
        var parameters = new JsonObject { ["path"] = path };
        if (cutStartS is { } start) parameters["cut_start_s"] = start;
        if (cutDurationS is { } duration) parameters["cut_duration_s"] = duration;
        var reply = await ObjectAsync("sample_add", parameters, Long, cancel).ConfigureAwait(false);
        return Parse(() => (Wire.Read<Sample>(reply["sample"]), (bool?)reply["duplicate"] == true));
    }

    public Task SampleUpdateAsync(string id, string name, SampleMode mode, double gainDb, string? color, CancellationToken cancel = default) =>
        CallAsync("sample_update", new()
        {
            ["id"] = id, ["name"] = name, ["mode"] = WireNames<SampleMode>.Name(mode), ["gain_db"] = gainDb, ["color"] = color,
        }, cancel: cancel);

    public Task SampleRemoveAsync(string id, CancellationToken cancel = default) => CallAsync("sample_remove", Id(id), cancel: cancel);

    // §5.5 Scene, controller and lights

    public Task SceneSelectAsync(string id, CancellationToken cancel = default) => CallAsync("scene_select", Id(id), cancel: cancel);
    public Task ScenePipToggleAsync(CancellationToken cancel = default) => CallAsync("scene_pip_toggle", cancel: cancel);
    public Task ScenePipCornerNextAsync(CancellationToken cancel = default) => CallAsync("scene_pip_corner_next", cancel: cancel);
    public Task SceneWindowAsync(bool open, CancellationToken cancel = default) =>
        CallAsync("scene_window", new() { ["open"] = open }, Long, cancel);
    public Task<SceneCameras> SceneCamerasAsync(CancellationToken cancel = default) =>
        ReadAsync<SceneCameras>("scene_cameras", timeout: Long, cancel: cancel);
    /// <summary>The camera of the scene; null is the default one.</summary>
    public Task SceneCameraSetAsync(string? id, CancellationToken cancel = default) => CallAsync("scene_camera_set", Id(id), Long, cancel);
    public Task SceneLayerEditAsync(SceneLayerEdit edit, CancellationToken cancel = default) =>
        CallAsync("scene_layer_edit", Wire.Write(edit), cancel: cancel);
    /// <summary>
    /// A small picture of the scene. At most 15 a second, with its page in view: it turns the camera on while it is asked for.
    /// </summary>
    public Task<PreviewImage> ScenePreviewAsync(CancellationToken cancel = default) => ReadAsync<PreviewImage>("scene_preview", cancel: cancel);
    /// <summary>Reads <c>scenes.json</c> again.</summary>
    public Task SceneReloadAsync(CancellationToken cancel = default) => CallAsync("scene_reload", cancel: cancel);
    /// <summary>Where <c>scenes.json</c> is, made if it was not there. The interface opens it.</summary>
    public Task<OpenedPath> SceneOpenFileAsync(CancellationToken cancel = default) => ReadAsync<OpenedPath>("scene_open_file", cancel: cancel);
    /// <summary>The folder of the backgrounds, as <see cref="SceneOpenFileAsync"/>.</summary>
    public Task<OpenedPath> SceneOpenBackgroundsAsync(CancellationToken cancel = default) =>
        ReadAsync<OpenedPath>("scene_open_backgrounds", cancel: cancel);

    public Task ControllerSetEnabledAsync(bool on, CancellationToken cancel = default) => CallAsync("controller_set_enabled", On(on), cancel: cancel);
    public Task<ControllerPorts> ControllerPortsAsync(CancellationToken cancel = default) =>
        ReadAsync<ControllerPorts>("controller_ports", cancel: cancel);
    public Task ControllerUseAsync(string port, CancellationToken cancel = default) =>
        CallAsync("controller_use", new() { ["port"] = port }, cancel: cancel);
    public Task<IReadOnlyList<ControllerMapping>> ControllerMappingsAsync(CancellationToken cancel = default) =>
        ListAsync<ControllerMapping>("controller_mappings", "mappings", null, cancel);
    public Task ControllerLearnAsync(string action, string? argument, CancellationToken cancel = default) =>
        CallAsync("controller_learn", Action(action, argument), cancel: cancel);
    public Task ControllerLearnConfirmAsync(CancellationToken cancel = default) => CallAsync("controller_learn_confirm", cancel: cancel);
    public Task ControllerLearnCancelAsync(CancellationToken cancel = default) => CallAsync("controller_learn_cancel", cancel: cancel);
    public Task ControllerRemoveAsync(string action, string? argument, CancellationToken cancel = default) =>
        CallAsync("controller_remove", Action(action, argument), cancel: cancel);
    public Task ControllerRestoreFactoryAsync(CancellationToken cancel = default) => CallAsync("controller_restore_factory", cancel: cancel);
    /// <summary>Stalker came to the front: the page of the controller follows it.</summary>
    public Task ControllerFocusAsync(CancellationToken cancel = default) => CallAsync("controller_focus", cancel: cancel);
    public Task ControllerTestLightsAsync(CancellationToken cancel = default) => CallAsync("controller_test_lights", cancel: cancel);

    /// <summary>Runs a command of the catalog (<see cref="StalkerActions"/>).</summary>
    /// <param name="value">For a momentary one, 1 when it is pressed and 0 when it is let go.</param>
    public Task<JsonNode?> ActionRunAsync(string action, string? argument, string source, string? control = null, double? value = null,
        CancellationToken cancel = default)
    {
        var parameters = Action(action, argument);
        parameters["source"] = source;
        if (control is not null) parameters["control"] = control;
        if (value is { } pressed) parameters["value"] = pressed;
        return CallAsync("action_run", parameters, Long, cancel);
    }

    /// <summary>What a control can do, with what each one is doing now.</summary>
    public Task<ActionsCatalog> ActionsCatalogAsync(CancellationToken cancel = default) =>
        ReadAsync<ActionsCatalog>("actions_catalog", cancel: cancel);

    public Task<LightsView> LightsViewAsync(CancellationToken cancel = default) => ReadAsync<LightsView>("lights_view", cancel: cancel);
    /// <param name="argument">See <see cref="LightsArguments"/>.</param>
    public Task LightsRunAsync(string action, string? argument, CancellationToken cancel = default) =>
        CallAsync("lights_run", Action(action, argument), cancel: cancel);
    /// <summary>Pairs a bridge: the person presses its button meanwhile.</summary>
    public Task LightsPairAsync(string bridge, CancellationToken cancel = default) =>
        CallAsync("lights_pair", new() { ["bridge"] = bridge }, Long, cancel);
    public Task LightsPairCancelAsync(CancellationToken cancel = default) => CallAsync("lights_pair_cancel", cancel: cancel);
    /// <summary>Keeps how the lights are now as a look.</summary>
    /// <param name="suite">For every app of the suite, and not only Stalker.</param>
    public Task LightsLookSaveAsync(string title, bool suite, CancellationToken cancel = default) =>
        CallAsync("lights_look_save", new() { ["title"] = title, ["suite"] = suite }, cancel: cancel);
    public Task LightsLookRemoveAsync(string id, CancellationToken cancel = default) => CallAsync("lights_look_remove", Id(id), cancel: cancel);
    /// <summary>A favorite, or not any more.</summary>
    public Task LightsLookFavoriteAsync(string id, CancellationToken cancel = default) => CallAsync("lights_look_favorite", Id(id), cancel: cancel);
    public Task<JsonObject> LightsLibraryReadAsync(string layer, CancellationToken cancel = default) =>
        ObjectAsync("lights_library_read", new() { ["layer"] = layer }, cancel: cancel);
    public Task LightsLibraryWriteAsync(string layer, JsonObject library, CancellationToken cancel = default) =>
        CallAsync("lights_library_write", new() { ["layer"] = layer, ["library"] = library.DeepClone() }, cancel: cancel);

    // §5.6 nüün and the archive

    public Task<NuunStatus> NuunStatusAsync(CancellationToken cancel = default) => ReadAsync<NuunStatus>("nuun_status", timeout: Long, cancel: cancel);
    /// <summary>Another nüün engine; null goes back to the one that is found.</summary>
    public Task NuunChooseEngineAsync(string? path, CancellationToken cancel = default) =>
        CallAsync("nuun_choose_engine", new() { ["path"] = path }, Long, cancel);
    /// <summary>Asks nüün for the archive's projects, for the suggestions.</summary>
    public Task ProjectsRefreshAsync(CancellationToken cancel = default) => CallAsync("projects_refresh", timeout: Long, cancel: cancel);
    /// <summary>The sessions of a folder whose copy in the archive is verified.</summary>
    public Task<ArchiveReview> ArchiveReviewAsync(string folder, CancellationToken cancel = default) =>
        ReadAsync<ArchiveReview>("archive_review", new() { ["folder"] = folder }, Long, cancel);
    /// <summary>Gives the last session another project, and its folder the name that follows.</summary>
    public Task<OpenedPath> RetitleLastAsync(string name, string country, CancellationToken cancel = default) =>
        ReadAsync<OpenedPath>("retitle_last", new() { ["name"] = name, ["country"] = country }, Long, cancel);

    // The calls

    /// <summary>
    /// Any method, with its <c>data</c>. A busy engine did not take the request, so it is asked again up to three times; a
    /// call that timed out is not, because it may have been done.
    /// </summary>
    public async Task<JsonNode?> CallAsync(string method, JsonObject? parameters = null, TimeSpan? timeout = null,
        CancellationToken cancel = default)
    {
        cancel.ThrowIfCancellationRequested();
        var target = Endpoint ?? throw EngineException.FromClient(EngineErrorCodes.EngineUnavailable, "The engine is not running.");
        return await new EnginePipeClient(target) { Timeout = timeout ?? Usual }
            .CallRetryingBusyAsync(method, parameters, cancel: cancel).ConfigureAwait(false);
    }

    async Task<JsonObject> ObjectAsync(string method, JsonObject? parameters = null, TimeSpan? timeout = null, CancellationToken cancel = default) =>
        await CallAsync(method, parameters, timeout, cancel).ConfigureAwait(false) switch
        {
            JsonObject reply => reply,
            null => new JsonObject(),
            _ => throw Invalid(method),
        };

    async Task<T> ReadAsync<T>(string method, JsonObject? parameters = null, TimeSpan? timeout = null, CancellationToken cancel = default)
        where T : class, new()
    {
        var reply = await ObjectAsync(method, parameters, timeout, cancel).ConfigureAwait(false);
        return Parse(() => Wire.Read<T>(reply));
    }

    /// <summary>The list, bare or in <paramref name="key"/>.</summary>
    async Task<IReadOnlyList<T>> ListAsync<T>(string method, string key, JsonObject? parameters, CancellationToken cancel) where T : class
    {
        var reply = await CallAsync(method, parameters, Long, cancel).ConfigureAwait(false);
        return Parse(() => Wire.ReadList<T>(reply is JsonObject data ? data[key] : reply));
    }

    static T Parse<T>(Func<T> read)
    {
        try { return read(); }
        catch (Exception e) when (e is JsonException or FormatException or InvalidOperationException) { throw Invalid(e.Message); }
    }

    static EngineException Invalid(string detail) =>
        EngineException.FromClient(EngineErrorCodes.InvalidResponse, $"The reply is not the contract's: {detail}", dispatched: true);

    static JsonObject Id(string? id) => new() { ["id"] = id };
    static JsonObject On(bool on) => new() { ["on"] = on };
    static JsonObject Action(string action, string? argument) => new() { ["action"] = action, ["argument"] = argument };
}
