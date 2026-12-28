using Microsoft.UI.Dispatching;
using Nu9ve.Engine;
using Nu9ve.Format;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Stalker.Settings.Parts;

namespace Stalker.Settings.Pages;

/// <summary>
/// Cámara: the scene live as it comes out, which camera, and how its picture in picture looks. The picture keeps the camera
/// on, so it is asked for only while the page is in view. Nothing here records.
/// </summary>
public sealed class CameraPage : PageBase
{
    /// <summary>In the list: the camera of Windows.</summary>
    const string OfWindows = "";
    /// <summary>Between two changes of a slider that is dragged.</summary>
    static readonly TimeSpan EditPause = TimeSpan.FromMilliseconds(120);
    /// <summary>How long the engine has to show what it accepted; then what it says is what there is.</summary>
    static readonly TimeSpan Patience = TimeSpan.FromSeconds(1);
    /// <summary>The page of Windows with the brightness and the effects of each camera.</summary>
    static readonly Uri CamerasOfWindows = new("ms-settings:camera");

    readonly ScenePicture picture;
    readonly ChoiceRow<string> scene;
    readonly SceneProblems problems = new();
    readonly ChoiceRow<string> camera;
    readonly NuButton reload;
    readonly SwitchRow mirror;
    readonly SwitchRow shows;
    readonly SegmentsRow<SceneMask> shape;
    readonly SliderRow size;
    readonly SliderRow radius;
    readonly SliderRow feather;
    readonly SliderRow shadow;
    readonly SettingRow corner;
    readonly NuButton window;
    readonly Part[] ofLayer;
    readonly DispatcherQueueTimer pause;
    readonly DispatcherQueueTimer patience;

    /// <summary>Null until the engine says them.</summary>
    SceneCameras? cameras;
    bool isLooking;
    DeviceAccess? access;
    /// <summary>What waits to be sent, and what the controls show until the engine says it too.</summary>
    SceneLayerEdit? waiting, held;
    bool isSending;

    public CameraPage(AppServices services) : base(services)
    {
        picture = new(services);
        scene = new("Escena", id => Do(client => client.SceneSelectAsync(id)));
        var preview = new SectionCard("Así sale",
            "La escena en vivo, igual que en la ventana de escena: pantalla, cámara y recuadro con su forma. Sólo corre mientras ves esta página o la ventana; con la cámara encendida, el ícono de Stalker lo dice. El panel y Configuración no salen en la pantalla de la escena, y donde se ve la propia ventana de escena queda un hueco oscuro.")
            .Add(picture, problems, scene);

        camera = new("Cámara", ChooseCamera);
        reload = Notes.IconButton(Glyphs.Refresh, "Actualizar cámaras", LookForCameras);
        mirror = new("Espejo", on => Edit(new() { Mirror = on }));
        var cameraCard = new SectionCard("Cámara",
            "La que usan las escenas cuando scenes.json no fija una. Una cámara nueva aparece al actualizar. «Espejo» voltea la cámara de izquierda a derecha.",
            reload).Add(camera, mirror)
            .Add(UI.Button("Ajustes de la cámara en Windows…", () => _ = Windows.System.Launcher.LaunchUriAsync(CamerasOfWindows)));

        shows = new("Mostrar", _ => Do(client => client.ScenePipToggleAsync()));
        shape = new("Forma", mask => Edit(new() { Mask = mask }),
            [(SceneMask.Rectangle, "Rectángulo"), (SceneMask.Rounded, "Redondeado"), (SceneMask.Circle, "Círculo")]);
        size = new("Tamaño", SceneLayer.MinimumSize, SceneLayer.MaximumSize, 0.01, Percent, value => Edit(new() { Size = value }));
        radius = new("Esquinas", SceneLayer.MinimumRadius, SceneLayer.MaximumRadius, 0.01, Percent, value => Edit(new() { Radius = value }));
        feather = new("Borde suave", 0, SceneLayer.MaximumFeather, 0.01, Percent, value => Edit(new() { Feather = value }));
        shadow = new("Sombra", 0, SceneLayer.MaximumShadow, 0.05, Percent, value => Edit(new() { Shadow = value }));
        corner = new("Esquina", UI.Button("Siguiente", () => Do(client => client.ScenePipCornerNextAsync())), help: "", staysBeside: true);
        var pip = new SectionCard("Recuadro",
            "La cámara pequeña sobre la pantalla (PiP). Forma, tamaño, esquinas, borde suave y sombra se guardan en scenes.json; mostrarlo y la esquina también se asignan a un control en Controles.")
            .Add(shows, shape, size, radius, feather, shadow, corner);

        window = UI.Button("Abrir ventana de escena", () => Do(client => client.SceneWindowAsync(!State.Scene.WindowOpen)));
        var use = new SectionCard("Usarla",
            "Para una videollamada o un streaming, comparte la ventana de escena como ventana en Zoom, Meet, el navegador u OBS. Esas apps todavía no ven a Stalker como una cámara.")
            .Add(window);

        ofLayer = [shape, size, radius, feather, shadow];
        pause = Timer(EditPause, Send);
        patience = Timer(Patience, LetGo);
        Root = Under(new TwoColumns([preview], [cameraCard, pip, use], 340));
    }

    protected override bool IsOfPreset => false;

    DispatcherQueueTimer Timer(TimeSpan interval, Action run)
    {
        var timer = Services.Dispatcher.CreateTimer();
        timer.Interval = interval;
        timer.IsRepeating = false;
        timer.Tick += (_, _) => run();
        return timer;
    }

    static string Percent(double value) => NumberText.Format(value * 100, 0, "%");

    public override void Shown()
    {
        access = new(DeviceAccess.Camera, Services.Dispatcher, () =>
        {
            if (!IsShown) return;
            Refresh();
            LookForCameras();
        });
        base.Shown();
        picture.Start();
        LookForCameras();
    }

    public override void Hidden()
    {
        picture.Stop();
        // The last change of a slider is not lost.
        pause.Stop();
        Send();
        access?.Dispose();
        access = null;
        base.Hidden();
    }

    protected override bool Follows(string? property) => property is nameof(StalkerState.Scene) or nameof(StalkerState.IsConnected);

    protected override void Refresh()
    {
        var now = State.Scene;
        var isConnected = State.IsConnected;
        scene.Set(now.Scenes.Select(each => (each.Id, each.Name)).ToArray(), now.Id ?? "");
        scene.IsEnabled = isConnected;
        problems.Set(now.Problems, access?.IsBlocked == true || cameras?.Access == CameraPermission.Denied);
        ShowCameras(now);

        var layer = Held(now.Layer);
        var canEdit = isConnected && now.CanEdit;
        foreach (var part in ofLayer) part.IsEnabled = canEdit && layer is not null;
        // It is of the camera, with or without a picture in picture.
        mirror.IsEnabled = canEdit && now.Mirror is not null;
        layer ??= new() { Mirror = held?.Mirror ?? now.Mirror == true };
        mirror.Set(layer.Mirror);
        shape.Set(layer.Mask);
        size.Set(layer.Size);
        radius.IsVisible = layer.Mask == SceneMask.Rounded;
        if (radius.IsVisible) radius.Set(layer.Radius);
        feather.Set(layer.Feather);
        shadow.Set(layer.Shadow);
        shows.Set(now.Pip == true);
        shows.Help = now.Pip is null && isConnected ? "Esta escena no tiene recuadro. Elige otra, o añádeselo en scenes.json." : null;
        shows.IsEnabled = corner.IsEnabled = isConnected && now.Pip is not null;
        corner.Help = now.Pip is null ? null : now.Corner switch
        {
            SceneCorner.TopLeft => "Arriba a la izquierda",
            SceneCorner.TopRight => "Arriba a la derecha",
            SceneCorner.BottomLeft => "Abajo a la izquierda",
            _ => "Abajo a la derecha",
        };
        Notes.Title(window, now.WindowOpen ? "Cerrar ventana de escena" : "Abrir ventana de escena");
        window.IsEnabled = isConnected;
    }

    // The camera

    void ShowCameras(SceneState now)
    {
        var there = cameras?.Cameras ?? [];
        var chosen = (cameras is null ? now.Camera?.Id : cameras.Selected) ?? OfWindows;
        var options = new List<(string, string)> { (OfWindows, "La del sistema") };
        if (chosen != OfWindows && there.All(each => each.Id != chosen))
        {
            var name = now.Camera is { Name.Length: > 0 } known && known.Id == chosen ? known.Name : "Elegida";
            options.Add((chosen, cameras is null ? name : $"{name} · no conectada"));
        }
        options.AddRange(there.Select(each => (each.Id, each.Name)));
        camera.Set(options, chosen);
        camera.IsEnabled = State.IsConnected && !isLooking;
        camera.Help = !isLooking && cameras is { Access: not CameraPermission.Denied, Cameras.Count: 0 } ? "No hay ninguna cámara conectada." : null;
        reload.IsEnabled = State.IsConnected && !isLooking;
    }

    async void LookForCameras()
    {
        if (isLooking || !State.IsConnected) return;
        isLooking = true;
        Refresh();
        await AskAsync(async client => cameras = await client.SceneCamerasAsync());
        isLooking = false;
        if (IsShown) Refresh();
    }

    async void ChooseCamera(string id)
    {
        await AskAsync(async client =>
        {
            await client.SceneCameraSetAsync(id.Length == 0 ? null : id);
            if (cameras is { } known) cameras = known with { Selected = id.Length == 0 ? null : id };
        });
        if (IsShown) LookForCameras();
    }

    // The picture in picture. A slider says each step of its drag: they go together, one request at a time.

    SceneLayer? Held(SceneLayer? layer) => layer is null || held is null ? layer : layer with
    {
        Mask = held.Mask ?? layer.Mask, Radius = held.Radius ?? layer.Radius, Feather = held.Feather ?? layer.Feather, Shadow = held.Shadow ?? layer.Shadow,
        Size = held.Size ?? layer.Size, Mirror = held.Mirror ?? layer.Mirror,
    };

    void Edit(SceneLayerEdit change)
    {
        waiting = waiting?.With(change) ?? change;
        held = held?.With(change) ?? change;
        patience.Stop();
        if (!isSending && !pause.IsRunning) pause.Start();
    }

    async void Send()
    {
        if (isSending || waiting is not { } edit) return;
        waiting = null;
        isSending = true;
        var isDone = false;
        try
        {
            await Services.Client.SceneLayerEditAsync(edit);
            isDone = true;
        }
        catch (OperationCanceledException) { }
        catch (EngineException error) { State.ShowError(error); }
        isSending = false;
        if (waiting is not null) Send();
        else if (isDone) patience.Start();
        else LetGo();
    }

    void LetGo()
    {
        held = null;
        if (IsShown) Refresh();
    }
}
