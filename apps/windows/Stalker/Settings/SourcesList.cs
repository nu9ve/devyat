using System.Runtime.CompilerServices;
using Nu9ve.Engine;
using Stalker.Core;

namespace Stalker.Settings;

/// <summary>
/// What there is to record (<c>sources</c>): displays or windows, microphones and open apps. The pages share it, and each
/// reads it again when it comes into view.
/// </summary>
public sealed class SourcesList
{
    static readonly ConditionalWeakTable<AppServices, SourcesList> lists = new();

    readonly AppServices services;
    CaptureMode? loading;
    bool isStale;

    public static SourcesList Of(AppServices services) => lists.GetValue(services, made => new SourcesList(made));

    SourcesList(AppServices services)
    {
        this.services = services;
        // Another preset may record something else.
        services.State.PropertyChanged += (_, change) =>
        {
            if (change.PropertyName == nameof(StalkerState.Library) && Mode is not null && (loading ?? Mode) != PresetEditor.Of(services).Preset.CaptureMode) Refresh();
        };
    }

    /// <summary>The last answer; empty until there is one.</summary>
    public CaptureSources Current { get; private set; } = new();
    /// <summary>What <see cref="CaptureSources.Sources"/> are of; null without an answer.</summary>
    public CaptureMode? Mode { get; private set; }
    public bool IsLoading => loading is not null;

    public event Action? Changed;

    /// <summary>Reads it again for what the preset records. Asked while it reads, it reads once more after.</summary>
    public async void Refresh()
    {
        if (IsLoading) { isStale = true; return; }
        do
        {
            isStale = false;
            var mode = PresetEditor.Of(services).Preset.CaptureMode;
            loading = mode;
            Changed?.Invoke();
            try
            {
                Current = await services.Client.SourcesAsync(mode);
                Mode = mode;
                services.State.UseAppNames(Current.Apps);
            }
            catch (OperationCanceledException) { }
            catch (EngineException error)
            {
                // Without an engine the window already says it.
                if (!StalkerErrors.IsDisconnection(error)) services.State.ShowError(error);
            }
            finally { loading = null; }
        }
        while (isStale);
        Changed?.Invoke();
    }

    /// <summary>The name of an app by its id, or the id when it is not open.</summary>
    public string AppName(string id) =>
        Current.Apps.FirstOrDefault(app => string.Equals(app.Id, id, StringComparison.OrdinalIgnoreCase))?.Name ?? id;
}
