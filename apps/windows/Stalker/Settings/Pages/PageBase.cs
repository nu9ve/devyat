using System.ComponentModel;
using Microsoft.UI.Xaml;
using Nu9ve.Engine;
using Nu9ve.Theme;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Stalker.Settings.Parts;

namespace Stalker.Settings.Pages;

/// <summary>
/// A page over the preset and the engine's settings. It makes its controls once and <see cref="Refresh"/> puts in them what
/// there is: when it comes into view and each time something changes. Out of view it hears nothing. A page of something else
/// (the scene, the lights) says so with <see cref="IsOfPreset"/>.
/// </summary>
public abstract class PageBase : ISettingsPageView
{
    const string Recording = "Mientras se graba, el preset no cambia. Podrás ajustarlo cuando termine la grabación.";
    const string Disconnected = "El motor de grabación todavía no responde. Los ajustes vuelven en cuanto conecte.";
    const string Unreadable = "Los presets no se pudieron leer, así que por ahora no se guardan cambios. Restablécelos en Grabación.";

    readonly Holder note = new() { IsVisible = false };

    protected PageBase(AppServices services)
    {
        Services = services;
        Preset = PresetEditor.Of(services);
        Settings = SettingsEditor.Of(services);
        Sources = SourcesList.Of(services);
    }

    protected AppServices Services { get; }
    protected StalkerState State => Services.State;
    protected PresetEditor Preset { get; }
    protected SettingsEditor Settings { get; }
    protected SourcesList Sources { get; }
    protected bool IsShown { get; private set; }

    /// <summary>What the page shows; its constructor sets it, with <see cref="Under"/>.</summary>
    public FrameworkElement Root { get; protected set; } = null!;

    public virtual void Shown()
    {
        IsShown = true;
        Preset.Changed += Update;
        Settings.Changed += Update;
        Sources.Changed += Update;
        State.PropertyChanged += OnState;
        Update();
    }

    public virtual void Hidden()
    {
        IsShown = false;
        Preset.Changed -= Update;
        Settings.Changed -= Update;
        Sources.Changed -= Update;
        State.PropertyChanged -= OnState;
        _ = Preset.FlushAsync();
    }

    /// <summary>Puts in the controls what there is now.</summary>
    protected abstract void Refresh();

    /// <summary>Whether a change of <see cref="StalkerState"/> matters to the page besides the preset and the settings.</summary>
    protected virtual bool Follows(string? property) => false;

    /// <summary>False in a page that can be used while it records.</summary>
    protected virtual bool IsOfPreset => true;

    /// <summary>Asks the engine for something and says what went wrong. True when it was done and the page is still in view.</summary>
    protected async Task<bool> AskAsync(Func<EngineClient, Task> ask)
    {
        try
        {
            await ask(Services.Client);
            return IsShown;
        }
        catch (OperationCanceledException) { }
        catch (EngineException error) { State.ShowError(error); }
        return false;
    }

    /// <summary>
    /// The same from a control that already shows what it asked for: if it fails, the control goes back to what there is.
    /// </summary>
    protected async void Do(Func<EngineClient, Task> ask)
    {
        if (!await AskAsync(ask) && IsShown) Refresh();
    }

    /// <summary>The page with a line on top that says why it cannot change now.</summary>
    protected FrameworkElement Under(params Part[] parts)
    {
        var column = UI.Column(16, note.Root);
        foreach (var part in parts) column.Children.Add(part.Root);
        return column;
    }

    void OnState(object? sender, PropertyChangedEventArgs e)
    {
        if (Follows(e.PropertyName)) Update();
    }

    void Update()
    {
        if (!IsShown) return;
        var reason = !State.IsConnected ? Disconnected : Preset.CanEdit || !IsOfPreset ? null : State.IsBusy ? Recording : Unreadable;
        note.IsVisible = reason is not null;
        if (reason is not null && (note.Content as NuBanner)?.Message != reason)
            note.Content = Notes.Banner(State.IsBusy ? BannerRole.Info : BannerRole.Warning, reason);
        Refresh();
    }
}
