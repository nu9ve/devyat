using Devyat.Core;
using Devyat.IconPanel;

namespace Devyat.Platform;

/// <summary>What the menu asks of the app and <see cref="IShell"/> does not have.</summary>
interface ITrayActions
{
    void AddMarker();
    void ToggleNote();
    void ToggleSceneWindow();
    void DeleteNote(VoiceNote note);
    void ShowAbout();
}

/// <summary>
/// The menu of the right button, the Mac's in its order (<c>AppMenu.swift</c>), made again each time from the state. It adds
/// what Windows has no other place for: the panel while something records, when the click on the icon stops it, the region,
/// the folder of the recordings, and the switch of the sounds, one step away (nu9ve-sound-v1).
/// </summary>
static class TrayMenu
{
    public static void Show(AppServices services, RecentNotes notes, ITrayActions actions, nint window, int x, int y)
    {
        var state = services.State;
        var shell = services.Shell;
        var menu = new PopupMenu();
        menu.Add(state.ToggleMenuText, () => shell.TogglePrimary(ActionSources.Menu), state.Primary != PrimaryAction.None, keys: state.RecordKeys);
        if (state.IsRecording) menu.Add(state.MarkerMenuText, actions.AddMarker);
        menu.Add(state.IsBusy ? "Ver la grabación" : "Mostrar panel", shell.OpenPanel);
        menu.Add("Elegir región…", shell.PickRegion, state.IsConnected && !state.IsBusy && state.Library.Available);

        menu.Rule();
        menu.Add(state.NoteMenuText, actions.ToggleNote, state.CanToggleNote, keys: services.NoteKeys);
        if (notes.Items.Count > 0)
        {
            var list = menu.Submenu("Notas");
            foreach (var note in notes.Items)
            {
                var one = list.Submenu(RecentNotes.Title(note));
                // A menu of Windows has no tooltips: what its title cuts is here.
                foreach (var line in RecentNotes.Lines(note)) one.Add(line, () => { }, isEnabled: false);
                one.Add("Mostrar en el Explorador", () => shell.Reveal(RecentNotes.Place(note)), RecentNotes.Place(note).Length > 0);
                one.Add("Borrar…", () => actions.DeleteNote(note), note.CanDelete);
            }
            list.Rule();
            list.Add("Abrir carpeta de notas", () => { if (!Explorer.OpenInside(state.Library.OutputDirectory, notes.Folder)) TellNoFolder(state); });
        }

        menu.Rule();
        menu.Add(state.SceneMenuText, actions.ToggleSceneWindow, state.IsConnected, keys: DevyatShortcuts.Scene.Text);
        foreach (var scene in state.Scene.Scenes)
            menu.Add(scene.Name, () => services.Run(client => client.SceneSelectAsync(scene.Id)), isChecked: scene.Id == state.Scene.Id);
        // Null when the scene has none.
        if (state.Scene.Pip is { } pip)
            menu.Add("Mostrar PiP", () => services.Run(client => client.ScenePipToggleAsync()), isChecked: pip);

        menu.Rule();
        menu.Add("Configuración…", () => shell.OpenSettings());
        var last = state.LastSession;
        menu.Add("Ver la última grabación", () =>
        {
            if (state.TellLastSession()) shell.OpenPanel();
        }, last?.Summary is not null && !state.IsBusy);
        menu.Add("Mostrar última sesión", () => shell.Reveal(last?.Path ?? ""), last is not null);
        menu.Add("Abrir carpeta de grabaciones", () => OpenFolder(state, state.Library.OutputDirectory), state.Library.OutputDirectory.Length > 0);
        menu.Add("Sonidos", Sounds.ToggleMuted, isChecked: !Sounds.IsMuted);

        menu.Rule();
        menu.Add("Acerca de devyat", actions.ShowAbout);
        // The answer shows in Acerca de, whatever it is.
        menu.Add("Buscar actualizaciones…", () =>
        {
            actions.ShowAbout();
            _ = Updates.Checker.CheckAsync();
        }, !state.IsBusy);
        menu.Add("Salir de devyat", shell.Quit);
        menu.Show(window, x, y);
    }

    static void OpenFolder(DevyatState state, string folder)
    {
        // The first recording makes it.
        if (!Explorer.Open(folder)) TellNoFolder(state);
    }

    static void TellNoFolder(DevyatState state) => state.ShowError("Esa carpeta todavía no existe, o su disco no está conectado.");
}
