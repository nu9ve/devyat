using System.ComponentModel;
using System.Runtime.CompilerServices;
using Microsoft.UI.Dispatching;
using Nu9ve.Engine;
using Stalker.Core;

namespace Stalker.Settings;

/// <summary>
/// The selected preset while the person changes it. What they do shows at once and goes to the engine whole
/// (<c>preset_update</c>): now, or together a moment after the last step of a slider or the last letter. The engine's own
/// state does not replace it until it has what was sent, so nothing they are doing goes back.
/// One for the whole app, in the interface's thread.
/// </summary>
public sealed class PresetEditor
{
    /// <summary>After the last step of a slider or the last letter.</summary>
    static readonly TimeSpan Pause = TimeSpan.FromMilliseconds(300);
    /// <summary>How long the engine has to show what it accepted; then what it says is what there is.</summary>
    static readonly TimeSpan Patience = TimeSpan.FromSeconds(2);

    static readonly ConditionalWeakTable<AppServices, PresetEditor> editors = new();

    readonly AppServices services;
    readonly DispatcherQueueTimer pause;
    readonly DispatcherQueueTimer patience;
    /// <summary>What was changed and not sent yet, by preset.</summary>
    readonly Dictionary<string, RecordingPreset> pending = [];
    Task sending = Task.CompletedTask;
    /// <summary>What the engine accepted and has not shown yet.</summary>
    string? awaited;

    public static PresetEditor Of(AppServices services) => editors.GetValue(services, made => new PresetEditor(made));

    PresetEditor(AppServices services)
    {
        this.services = services;
        Preset = services.State.Preset;
        pause = services.Dispatcher.CreateTimer();
        pause.Interval = Pause;
        pause.IsRepeating = false;
        pause.Tick += (_, _) => _ = FlushAsync();
        patience = services.Dispatcher.CreateTimer();
        patience.Interval = Patience;
        patience.IsRepeating = false;
        patience.Tick += (_, _) => { awaited = null; Follow(); };
        services.State.PropertyChanged += OnState;
    }

    /// <summary>The preset as the person sees it.</summary>
    public RecordingPreset Preset { get; private set; }

    /// <summary>The engine takes changes: there is one, its presets can be read and nothing is being recorded.</summary>
    public bool CanEdit => services.State is { IsConnected: true, IsBusy: false, Library.Available: true };

    /// <summary>The preset or <see cref="CanEdit"/> changed, by the person or by the engine.</summary>
    public event Action? Changed;

    /// <param name="soon">For a slider or a text, which change many times: it waits for the last one.</param>
    public void Edit(Func<RecordingPreset, RecordingPreset> change, bool soon = false)
    {
        if (!CanEdit) { Changed?.Invoke(); return; }
        Preset = change(Preset);
        pending[Preset.Id] = Preset;
        patience.Stop();
        awaited = null;
        if (soon) { pause.Stop(); pause.Start(); }
        else _ = FlushAsync();
        Changed?.Invoke();
    }

    /// <summary>Sends what is waiting; before anything that uses the preset in the engine, and when the window closes.</summary>
    public Task FlushAsync()
    {
        pause.Stop();
        // What is already sending takes also what is waiting.
        if (sending.IsCompleted && pending.Count > 0) sending = SendAsync();
        return sending;
    }

    /// <summary>Sends what is waiting and then asks for something else, such as another preset.</summary>
    public void Then(Func<EngineClient, Task> action) => services.Run(async client =>
    {
        await FlushAsync();
        await action(client);
    });

    async Task SendAsync()
    {
        while (pending.Count > 0)
        {
            var next = pending.First().Value;
            pending.Remove(next.Id);
            try
            {
                await services.Client.PresetUpdateAsync(next);
                if (pending.Count > 0 || next.Id != Preset.Id) continue;
                awaited = Text(next);
                patience.Stop();
                patience.Start();
                Follow();
            }
            catch (OperationCanceledException) { GiveUp(); }
            catch (EngineException error)
            {
                GiveUp();
                services.State.ShowError(error);
            }
        }
    }

    /// <summary>The engine did not take it: what it has is what there is.</summary>
    void GiveUp()
    {
        pending.Clear();
        awaited = null;
        patience.Stop();
        Preset = services.State.Preset;
        Changed?.Invoke();
    }

    void OnState(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(StalkerState.Preset)) Follow();
        else if (e.PropertyName is nameof(StalkerState.IsBusy) or nameof(StalkerState.IsConnected) or nameof(StalkerState.Library)) Changed?.Invoke();
    }

    void Follow()
    {
        var engine = services.State.Preset;
        if (engine.Id == Preset.Id)
        {
            if (pending.Count > 0 || !sending.IsCompleted && awaited is null) return;
            if (awaited is { } text && Text(engine) != text) return;
        }
        // Another preset was chosen: what was changed in the one before goes on its way.
        else if (pending.Count > 0) _ = FlushAsync();
        awaited = null;
        patience.Stop();
        if (ReferenceEquals(engine, Preset)) return;
        Preset = engine;
        Changed?.Invoke();
    }

    static string Text(RecordingPreset preset) => Wire.Write(preset).ToJsonString();
}
