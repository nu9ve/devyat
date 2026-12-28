using System.ComponentModel;
using System.Runtime.CompilerServices;
using System.Text.Json.Nodes;
using Microsoft.UI.Dispatching;
using Nu9ve.Engine;
using Stalker.Core;

namespace Stalker.Settings;

/// <summary>
/// The settings that are not in a preset (<c>settings_set</c>) while the person changes them: what they do shows at once, and
/// the engine's own state does not replace it until its answer. These go on also while it records. One for the whole app,
/// in the interface's thread.
/// </summary>
public sealed class SettingsEditor
{
    /// <summary>How long the engine has to show what it accepted; then what it says is what there is.</summary>
    static readonly TimeSpan Patience = TimeSpan.FromSeconds(1);

    static readonly ConditionalWeakTable<AppServices, SettingsEditor> editors = new();

    readonly AppServices services;
    readonly DispatcherQueueTimer patience;
    int sending;

    public static SettingsEditor Of(AppServices services) => editors.GetValue(services, made => new SettingsEditor(made));

    SettingsEditor(AppServices services)
    {
        this.services = services;
        Settings = services.State.Settings;
        patience = services.Dispatcher.CreateTimer();
        patience.Interval = Patience;
        patience.IsRepeating = false;
        patience.Tick += (_, _) => Follow();
        services.State.PropertyChanged += OnState;
    }

    public EngineSettings Settings { get; private set; }

    public bool CanEdit => services.State.IsConnected;

    public event Action? Changed;

    /// <param name="key">One of <see cref="SettingKeys"/>.</param>
    /// <param name="change">The same change, to show it now.</param>
    public void Set(string key, JsonNode? value, Func<EngineSettings, EngineSettings> change) =>
        Send(change(Settings), client => client.SettingsSetAsync(key, value));

    /// <summary>The place of the camera; while it records, also a line of the session.</summary>
    public void SetGuide(Func<CameraGuide, CameraGuide> change)
    {
        var guide = change(Settings.CameraGuide);
        Send(Settings with { CameraGuide = guide }, client => client.CameraGuideSetAsync(guide));
    }

    async void Send(EngineSettings next, Func<EngineClient, Task> ask)
    {
        Settings = next;
        sending++;
        patience.Stop();
        Changed?.Invoke();
        var isAccepted = false;
        try
        {
            await ask(services.Client);
            isAccepted = true;
        }
        catch (OperationCanceledException) { }
        catch (EngineException error) { services.State.ShowError(error); }
        finally { sending--; }
        if (sending > 0) return;
        if (isAccepted) patience.Start();
        else Follow();
    }

    void OnState(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(StalkerState.Settings)) Follow();
        else if (e.PropertyName == nameof(StalkerState.IsConnected)) Changed?.Invoke();
    }

    void Follow()
    {
        if (sending > 0) return;
        patience.Stop();
        Settings = services.State.Settings;
        Changed?.Invoke();
    }
}
