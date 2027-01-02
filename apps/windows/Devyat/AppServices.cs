using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Nu9ve.Engine;
using Devyat.Core;

namespace Devyat;

/// <summary>What every window needs. The app makes one at start; nothing here is static state of a window.</summary>
public sealed class AppServices
{
    public required DevyatPaths Paths { get; init; }
    public required EngineHost Host { get; init; }
    public required DevyatState State { get; init; }
    public required DispatcherQueue Dispatcher { get; init; }
    /// <summary>`levels`, asked for only while somebody is subscribed.</summary>
    public required LevelsFeed Levels { get; init; }
    public required GlobalHotKeys HotKeys { get; init; }
    public required IShell Shell { get; init; }

    public EngineClient Client => Host.Client;

    /// <summary>The keys of a voice note; null when Windows did not give them. QA registers none, and shows them.</summary>
    public string? NoteKeys => Paths.IsQa || HotKeys.Active.Contains(DevyatShortcuts.Note.Chord) ? DevyatShortcuts.Note.Text : null;

    /// <summary>Somebody deleted or changed the notes that are kept: every list of them reads them again.</summary>
    public event Action? NotesChanged;
    public void TellNotesChanged() => NotesChanged?.Invoke();

    /// <summary>A window of devyat came to the front: the page of the controller follows it.</summary>
    public async void TellInFront()
    {
        Platform.Updates.Look(State);
        try { await Client.ControllerFocusAsync(); }
        // Without an engine there is no controller either.
        catch (Exception error) when (error is EngineException or OperationCanceledException) { }
    }

    /// <summary>Takes away the error or the notice that is shown, whoever said it.</summary>
    public void DismissMessage(bool isError)
    {
        if (isError ? State.DismissError() : State.DismissNotice()) Run(client => client.MessageDismissAsync(isError));
    }

    /// <summary>Asks the engine for something from a click. A failure goes to <see cref="DevyatState.ShowError(EngineException)"/>.</summary>
    public async void Run(Func<EngineClient, Task> action)
    {
        try { await action(Client); }
        catch (OperationCanceledException) { }
        catch (EngineException error) { State.ShowError(error); }
    }
}

/// <summary>What the windows ask of the app around them. App implements it.</summary>
public interface IShell
{
    /// <summary>Opens Configuración, on a page of <see cref="SettingsPages"/> when it says one.</summary>
    void OpenSettings(string? page = null);
    /// <summary>The panel of the icon.</summary>
    void OpenPanel();
    /// <summary>Lets the person draw the region of the selected preset, and saves it.</summary>
    void PickRegion();
    /// <summary>Record, cancel the countdown or stop. It asks first when there is little space.</summary>
    void TogglePrimary(string source);
    /// <summary>Shows a session in Explorer.</summary>
    void Reveal(string path);
    /// <summary>Several, all selected; a window for each folder.</summary>
    void RevealAll(IReadOnlyList<string> paths);
    void ToggleSceneWindow();
    void Quit();
}

/// <summary>A page of Configuración. Each part of the app adds its own in its file; the window only lists them.</summary>
public interface ISettingsPageView
{
    FrameworkElement Root { get; }
    /// <summary>On screen. Meters, previews and lists that cost start here.</summary>
    void Shown();
    /// <summary>Behind another page, or the window closed. Nothing may keep running.</summary>
    void Hidden();
}
