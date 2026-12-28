using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Stalker.Platform;
using Stalker.Settings.Parts;

namespace Stalker.Settings.Pages;

/// <summary>Escena: the window that is shared, which scene is in it, and the file they are written in.</summary>
public sealed class ScenePage : PageBase
{
    readonly NuButton window;
    readonly StackPanel cameraOn;
    readonly SceneProblems problems = new();
    readonly SectionCard scenes;
    readonly RadioList list;
    readonly NuEmptyState none = new() { Message = "No hay escenas. Revisa scenes.json.", Glyph = "\uE8A9", Compact = true };
    readonly SwitchRow pip;
    readonly SettingRow corner;
    readonly SectionCard document;
    readonly TextBlock cameras = UI.Text("", TextRole.Mono, 12);
    DeviceAccess? access;

    public ScenePage(AppServices services) : base(services)
    {
        window = UI.Button("Abrir", () => Do(client => client.SceneWindowAsync(!State.Scene.WindowOpen)), prominent: true);
        cameraOn = UI.Row(6, UI.Icon(Glyphs.Camera, 14, "muted"), Notes.Muted("Cámara encendida"));
        var use = new SectionCard("Ventana de escena")
            .Add(new SettingRow("Ventana", window, help: "Compártela como ventana en Zoom, Meet u OBS. Con la ventana cerrada no corre nada.", staysBeside: true))
            .Add(cameraOn).Add(problems);

        list = new("Escena", id => Do(client => client.SceneSelectAsync(id)));
        pip = new("Mostrar el recuadro de la cámara", _ => Do(client => client.ScenePipToggleAsync()));
        corner = new("Esquina del recuadro", UI.Button("Siguiente", () => Do(client => client.ScenePipCornerNextAsync())), staysBeside: true);
        scenes = new SectionCard("Escenas", "La elegida es la que sale en la ventana. También se eligen en el menú del ícono y con un control. La forma del recuadro se ajusta en Cámara.")
            .Add(none).Add(list, pip, corner);

        cameras.TextWrapping = TextWrapping.Wrap;
        document = new SectionCard("Archivo",
            "Capas con fuente (pantalla, cámara por su id o fondo), rectángulo de 0 a 1, fit, role: pip, radio y espejo. Con lights: {look, transition}, la escena pone ese look de la suite al elegirla. Mientras grabas, cada cambio de escena y de luces va a scene.ndjson.")
            .Add(new SettingRow("scenes.json", UI.Row(6, UI.Button("Abrir", OpenFile), Notes.IconButton(Glyphs.Folder, "Mostrar scenes.json en el Explorador", ShowFile)),
                help: "Las escenas se escriben en este archivo.", staysBeside: true))
            .Add(new SettingRow("Después de editarlo", UI.Button("Volver a leer", () => Do(client => client.SceneReloadAsync()), glyph: Glyphs.Refresh), staysBeside: true))
            .Add(new SettingRow("Fondos", UI.Button("Abrir carpeta", OpenBackgrounds), help: "Las imágenes que una escena usa por su nombre.", staysBeside: true))
            .Add(cameras);
        Root = Under(use, scenes, document);
    }

    protected override bool IsOfPreset => false;

    public override void Shown()
    {
        access = new(DeviceAccess.Camera, Services.Dispatcher, () => { if (IsShown) Refresh(); });
        base.Shown();
        LookForCameras();
    }

    public override void Hidden()
    {
        access?.Dispose();
        access = null;
        base.Hidden();
    }

    protected override bool Follows(string? property) => property is nameof(StalkerState.Scene) or nameof(StalkerState.IsConnected);

    protected override void Refresh()
    {
        var now = State.Scene;
        var isConnected = State.IsConnected;
        Notes.Title(window, now.WindowOpen ? "Cerrar" : "Abrir", now.WindowOpen ? "Cerrar ventana de escena" : "Abrir ventana de escena");
        window.IsEnabled = isConnected;
        cameraOn.Visibility = now.CameraOn ? Visibility.Visible : Visibility.Collapsed;
        problems.Set(now.Problems, access?.IsBlocked == true);

        scenes.Count = now.Scenes.Count;
        none.Visibility = now.Scenes.Count == 0 && isConnected ? Visibility.Visible : Visibility.Collapsed;
        list.Set(now.Scenes.Select(each => new ListItem(each.Id, each.Name, each.Summary)).ToArray(), now.Id);
        list.IsEnabled = isConnected;
        pip.IsVisible = corner.IsVisible = now.Pip is not null;
        pip.IsEnabled = corner.IsEnabled = isConnected;
        pip.Set(now.Pip == true);
        document.IsEnabled = isConnected;
    }

    // The file

    /// <summary>With the program the person has for it; without one, in its folder.</summary>
    void OpenFile() => Do(async client =>
    {
        var path = (await client.SceneOpenFileAsync()).Path;
        if (!Explorer.Edit(path)) Services.Shell.Reveal(path);
    });

    void ShowFile() => Do(async client => Services.Shell.Reveal((await client.SceneOpenFileAsync()).Path));

    void OpenBackgrounds() => Do(async client =>
    {
        if (!Explorer.Open((await client.SceneOpenBackgroundsAsync()).Path)) State.ShowError("No se pudo abrir la carpeta de los fondos.");
    });

    /// <summary>The ids a scene can name, to copy them. Without them the page is the same, so it says nothing.</summary>
    async void LookForCameras()
    {
        cameras.Visibility = Visibility.Collapsed;
        if (!State.IsConnected) return;
        SceneCameras found;
        try { found = await Services.Client.SceneCamerasAsync(); }
        catch (Exception error) when (error is Nu9ve.Engine.EngineException or OperationCanceledException) { return; }
        cameras.Text = "Cámaras:\n" + string.Join('\n', found.Cameras.Select(each => $"{each.Name} · {each.Id}"));
        cameras.Visibility = found.Cameras.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
    }
}
