using System.Runtime.CompilerServices;
using Nu9ve.Engine;
using Stalker.Core;

namespace Stalker.Settings;

/// <summary>
/// Turns the engine's meters on while a page shows them. One request at a time and always the last one asked for, so a page
/// that comes and goes quickly never leaves the microphone open.
/// </summary>
sealed class MonitorSwitch
{
    static readonly ConditionalWeakTable<AppServices, MonitorSwitch> switches = new();

    readonly AppServices services;
    bool isWanted;
    /// <summary>What the engine was last told; null when it is not known, as after another engine started.</summary>
    bool? told = false;
    bool isTelling;

    public static MonitorSwitch Of(AppServices services) => switches.GetValue(services, made => new MonitorSwitch(made));

    MonitorSwitch(AppServices services)
    {
        this.services = services;
        services.State.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName != nameof(StalkerState.IsConnected)) return;
            told = null;
            if (services.State.IsConnected && isWanted) Tell();
        };
    }

    public void Set(bool on)
    {
        isWanted = on;
        Tell();
    }

    /// <summary>Closes and opens the devices, after the person let Stalker use the microphone.</summary>
    public async void Restart()
    {
        if (!isWanted) return;
        try { await services.Client.MonitorStopAsync(); }
        catch (Exception error) when (error is EngineException or OperationCanceledException) { return; }
        told = null;
        Tell();
    }

    async void Tell()
    {
        if (isTelling) return;
        isTelling = true;
        try
        {
            while (services.State.IsConnected && told != isWanted)
            {
                var next = isWanted;
                told = next;
                if (next) await services.Client.MonitorStartAsync();
                else await services.Client.MonitorStopAsync();
            }
        }
        catch (OperationCanceledException) { }
        catch (EngineException error)
        {
            if (isWanted && !StalkerErrors.IsDisconnection(error)) services.State.ShowError(error);
        }
        finally { isTelling = false; }
    }
}
