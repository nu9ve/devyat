using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Engine;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Stalker.Platform;
using Stalker.Settings.Parts;

namespace Stalker.Settings.Pages;

/// <summary>Grabación: the presets, what is recorded, what is on the screen meanwhile, the views, and a picture of all of it.</summary>
public sealed class RecordingPage : PageBase
{
    /// <summary>In the lists: the main display or no window, and a saved one that is not there now.</summary>
    const string Default = "", Saved = "__saved";
    /// <summary>After a change, before another picture is taken.</summary>
    static readonly TimeSpan PreviewPause = TimeSpan.FromMilliseconds(400);
    /// <summary>Between two pictures while nothing changes.</summary>
    static readonly TimeSpan PreviewPeriod = TimeSpan.FromSeconds(1);

    // Preset
    readonly ChoiceRow<string> presets;
    readonly FieldRow name;
    readonly NuButton remove;
    readonly Holder unreadable = new() { IsVisible = false };
    // Pantalla
    readonly SegmentsRow<CaptureMode> mode;
    readonly ChoiceRow<string> display;
    readonly ChoiceRow<string> window;
    readonly Holder region;
    readonly NumberField x, y, width, height;
    readonly Holder others = new();
    readonly SwitchRow cursor;
    readonly SwitchRow clicks;
    readonly ChoiceRow<int> countdown;
    readonly NuButton reload;
    readonly SectionCard screen;
    // Mientras grabas
    readonly ChoiceRow<string> sounds;
    readonly ChoiceRow<OverlayMode> overlay;
    readonly ChoiceRow<GuideCanvas> guideCanvas;
    readonly ChoiceRow<GuideLayout> guideLayout;
    readonly ChoiceRow<GuideCorner> guideCorner;
    readonly ChoiceRow<GuideAspect> guideAspect;
    readonly ChoiceRow<GuideSize> guideSize;
    readonly SegmentsRow<bool> guideSide;
    // Vistas
    readonly SectionCard views;
    readonly StackPanel viewRows = new() { Spacing = 14 };
    readonly NuButton addView;
    readonly NuEmptyState noViews = new() { Message = "Sin vistas.", Glyph = Glyphs.View, Compact = true };
    readonly List<ViewRow> shownViews = [];
    // Vista previa
    readonly FramedPicture picture = new("Vista previa de lo que se grabará");
    readonly TextBlock pictureText = Notes.Muted("Sin vista previa todavía.");
    readonly TextBlock summary = Notes.Muted("");
    readonly SectionCard preview;
    readonly DispatcherQueueTimer previewPause;
    readonly DispatcherQueueTimer previewAgain;
    string? previewed;
    int previewTurn;
    /// <summary>One picture at a time: another one asked for meanwhile is taken after it.</summary>
    bool isTakingPicture, isPictureStale;

    readonly Part[] editable;

    public RecordingPage(AppServices services) : base(services)
    {
        presets = new("Preset", Choose);
        name = new("Nombre", CheckName, text => Preset.Edit(preset => preset with { Name = text.Trim() }, soon: true), maximumLength: 100);
        remove = Notes.IconButton(Glyphs.Delete, "Eliminar preset", Remove, destructive: true);
        var presetCard = new SectionCard("Preset",
            "Un preset guarda qué se graba y cómo: pantalla, audio, teclado y video. El menú del ícono y el controlador eligen entre ellos.",
            Notes.IconButton(Glyphs.Copy, "Duplicar preset", () => Preset.Then(client => client.PresetDuplicateAsync())), remove)
            .Add(presets, name);

        mode = new("Capturar", chosen =>
        {
            Preset.Edit(preset => preset with { CaptureMode = chosen });
            Sources.Refresh();
        }, [(CaptureMode.Display, "Pantalla"), (CaptureMode.Window, "Ventana"), (CaptureMode.Region, "Región")]);
        display = new("Pantalla", ChooseSource);
        window = new("Ventana", ChooseSource);
        x = new("X", 0, 100_000, value => EditRegion(area => area with { X = value }));
        y = new("Y", 0, 100_000, value => EditRegion(area => area with { Y = value }));
        width = new("Ancho", 16, 100_000, value => EditRegion(area => area with { Width = value }));
        height = new("Alto", 16, 100_000, value => EditRegion(area => area with { Height = value }));
        region = new(UI.Column(8, UI.Row(8, x.Root, y.Root, width.Root, height.Root),
            UI.Button("Seleccionar región en pantalla…", PickRegion, glyph: Glyphs.Region)));
        cursor = new("Mostrar cursor", on => Preset.Edit(preset => preset with { ShowsCursor = on }));
        clicks = new("Marcar clics dentro del video", on => Preset.Edit(preset => preset with { ShowsMouseClicks = on }));
        countdown = new("Cuenta regresiva", seconds => Preset.Edit(preset => preset with { CountdownSeconds = seconds }),
            RecordingPreset.CountdownChoices.Select(seconds => (seconds, seconds == 0 ? "Sin cuenta" : $"{seconds} s")));
        reload = Notes.IconButton(Glyphs.Refresh, "Actualizar pantallas, ventanas, apps y micrófonos", Sources.Refresh);
        screen = new SectionCard("Pantalla",
            "La región va en puntos desde la esquina superior izquierda de la pantalla elegida. Cada pantalla adicional es otro archivo (screen-2.mp4…) con el mismo reloj y cuesta otra codificación por hardware. Una ventana o pantalla nueva aparece al actualizar.",
            reload).Add(mode, display, window, region, others, cursor, clicks, countdown);

        sounds = new("Sonidos mientras se graba", policy => Settings.Set(SettingKeys.SoundsWhileRecording, policy, all => all with { SoundsWhileRecording = policy }),
            [(EngineSettings.KeepPlaying, "Seguir sonando"), (EngineSettings.QuietInterface, "Callar la interfaz"), (EngineSettings.QuietAll, "Callar todo")],
            info: "Vale cuando Stalker u otra app de la suite graba, desde la cuenta atrás. Por omisión siguen sonando: la burbuja de nota y los marcadores se oyen en el cuarto, pero nunca entran al audio de la computadora, porque Stalker no se graba a sí misma; el micrófono sí puede recogerlos si usas bocinas. Si grabas «todo menos una app», Stalker calla hasta terminar: Windows no deja excluir dos. «Callar la interfaz» deja sonar sólo los resultados; «Callar todo», nada. Grabar y la sesión guardada suenan antes y después de la grabación, nunca dentro. Los sonidos se encienden y ajustan en Apariencia.");
        overlay = new("En la pantalla que grabas", chosen => Settings.Set(SettingKeys.Overlay, WireNames<OverlayMode>.Name(chosen), all => all with { Overlay = chosen }),
            WireNames<OverlayMode>.All.Select(option => (option, StalkerText.Overlay(option))),
            info: "Nada de esto sale en el video: Windows deja fuera las ventanas de Stalker al grabar, y los clics sobre ellas no van a events.ndjson. El recuadro es donde Clipper pondrá la cámara en multicam, con sus mismas medidas: arrástralo o mándalo a una esquina con la cuadrícula, y elige su proporción y tamaño de un clic mientras grabas. Con otro layout (la cámara a un lado, al centro, sólo pantalla…) se ve una tarjeta con el dibujo de cómo quedará. Cada cambio, ya asentado, queda en scene.ndjson (pip_layout) para que Clipper empiece así, y la próxima grabación empieza igual. Con «Ventana» sólo se muestra el tiempo.");
        guideCanvas = new("Cuadro de la edición", chosen => Settings.SetGuide(guide => guide with { Canvas = chosen }), Named<GuideCanvas>(CameraGuideText.Title));
        guideLayout = new("Layout", chosen => Settings.SetGuide(guide => guide with { Layout = chosen }), Named<GuideLayout>(CameraGuideText.Title));
        guideCorner = new("Cámara", chosen => Settings.SetGuide(guide => guide with { Corner = chosen }), Named<GuideCorner>(corner => Capital(corner.Title())));
        guideAspect = new("Proporción", chosen => Settings.SetGuide(guide => guide with { Aspect = chosen }), Named<GuideAspect>(CameraGuideText.Title));
        guideSize = new("Tamaño", chosen => Settings.SetGuide(guide => guide with { Size = chosen }), Named<GuideSize>(CameraGuideText.Title));
        guideSide = new("Lado de la cámara", isLeft => Settings.SetGuide(guide => guide.Corner.IsLeft() == isLeft ? guide
            : guide with { Corner = isLeft ? GuideCorner.TopLeft : GuideCorner.TopRight }), [(true, "Izquierda"), (false, "Derecha")]);
        var meanwhile = new SectionCard("Mientras grabas", "Estos ajustes no son del preset: valen para todos y se pueden cambiar durante una grabación.")
            .Add(sounds, overlay, guideCanvas, guideLayout, guideCorner, guideAspect, guideSize, guideSide);

        addView = Notes.IconButton(Glyphs.Add, "Añadir vista", () => Preset.Edit(preset => preset.AddingCanvas()));
        views = new SectionCard("Vistas",
            "Recortes con nombre sobre la pantalla grabada: X, Y, ancho y alto en %. Se guardan con la sesión y Clipper los aplica; no cuestan nada al grabar. Si una vista se sale del cuadro, se ajusta sola.",
            addView).Add(noViews).Add(viewRows);

        preview = new SectionCard("Vista previa", "Lo que se va a grabar. Con marco continuo, la ventana o región elegida; con marco punteado y su nombre, las vistas.",
            Notes.IconButton(Glyphs.Refresh, "Actualizar vista previa", () => TakePicture(isAsked: true)))
            .Add(picture).Add(pictureText).Add(summary);
        previewPause = services.Dispatcher.CreateTimer();
        previewPause.Interval = PreviewPause;
        previewPause.IsRepeating = false;
        previewPause.Tick += (_, _) => TakePicture(isAsked: true);
        previewAgain = services.Dispatcher.CreateTimer();
        previewAgain.Interval = PreviewPeriod;
        previewAgain.IsRepeating = false;
        previewAgain.Tick += (_, _) => TakePicture(isAsked: false);

        editable = [presetCard, screen, views];
        Root = Under(unreadable, new TwoColumns([presetCard, screen, meanwhile, views], [preview], 320));
    }

    public override void Shown()
    {
        previewed = null;
        base.Shown();
        ThemeService.Current.Changed += OnTheme;
        Sources.Refresh();
    }

    public override void Hidden()
    {
        previewPause.Stop();
        previewAgain.Stop();
        // An answer on its way is for nobody.
        previewTurn++;
        ThemeService.Current.Changed -= OnTheme;
        base.Hidden();
    }

    void OnTheme(bool _) => picture.Draw();

    protected override void Refresh()
    {
        var preset = Preset.Preset;
        foreach (var part in editable) part.IsEnabled = Preset.CanEdit;
        ShowUnreadable();

        presets.Set(State.Library.Presets.Select(each => (each.Id, each.Id == preset.Id ? preset.Name : each.Name)).ToArray(), preset.Id);
        name.Set(preset.Name);
        remove.IsEnabled = State.Library.Presets.Count > 1;

        mode.Set(preset.CaptureMode);
        ShowSources(preset);
        region.IsVisible = preset.CaptureMode == CaptureMode.Region;
        x.Set(preset.Region.X);
        y.Set(preset.Region.Y);
        width.Set(preset.Region.Width);
        height.Set(preset.Region.Height);
        cursor.Set(preset.ShowsCursor);
        clicks.Set(preset.ShowsMouseClicks);
        clicks.Help = preset.ShowsMouseClicks
            ? "Atención: cuesta más y deja de ser un original limpio. Mejor registra los clics en Teclado y mouse y anímalos en Clipper."
            : null;
        countdown.Set(preset.CountdownSeconds);

        ShowMeanwhile();
        ShowViews(preset);

        summary.Text = Summary(preset);
        picture.Frames(preset.Canvases.Select(view => (view.Name, new RectD(view.X, view.Y, view.Width, view.Height))).ToArray());
        PictureSoon(preset);
    }

    // The presets

    static string? CheckName(string text) => string.IsNullOrWhiteSpace(text) ? "El preset necesita un nombre." : null;

    void Choose(string id) => Preset.Then(client => client.PresetSelectAsync(id));

    async void Remove()
    {
        if (Root.XamlRoot is not { } root) return;
        var asked = Preset.Preset;
        var question = $"Se quita «{asked.Name}». Las sesiones que grabaste con él no cambian.";
        if (await NuDialog.ConfirmAsync(root, "¿Eliminar el preset?", question, "Eliminar", destructive: true)
            // The engine removes the selected one, and the icon's menu may have chosen another meanwhile.
            && Preset.Preset.Id == asked.Id)
            Preset.Then(client => client.PresetRemoveAsync());
    }

    void ShowUnreadable()
    {
        var isUnreadable = State is { IsConnected: true, Library.Available: false };
        unreadable.IsVisible = isUnreadable;
        if (!isUnreadable) { unreadable.Content = null; return; }
        unreadable.Content ??= Notes.Banner(BannerRole.Danger,
            "El archivo de presets no se puede leer. Al restablecerlo empiezas con los de fábrica y el archivo anterior queda junto al nuevo, con otro nombre.",
            "Restablecer con respaldo", () => Services.Run(client => client.LibraryResetPresetsAsync()));
    }

    // What is recorded

    void ChooseSource(string id)
    {
        if (id == Saved) return;
        var source = Sources.Current.Sources.Concat(Sources.Current.Displays).FirstOrDefault(each => each.Id == id);
        Preset.Edit(preset => preset.WithSource(source));
    }

    void ShowSources(RecordingPreset preset)
    {
        var isWindow = preset.CaptureMode == CaptureMode.Window;
        display.IsVisible = !isWindow;
        window.IsVisible = isWindow;
        reload.IsEnabled = !Sources.IsLoading;
        screen.IsLoading = Sources.IsLoading;

        var isKnown = isWindow ? Sources.Mode == CaptureMode.Window : Sources.Mode is not null;
        IReadOnlyList<SourceChoice> list = !isKnown ? [] : isWindow ? Sources.Current.Sources : Sources.Current.Displays;
        var options = new List<(string, string)> { (Default, isWindow ? "Seleccionar ventana…" : "Pantalla principal") };
        var hasChoice = isWindow ? preset.WindowAppId is not null : preset.DisplayId is not null;
        var chosen = list.FirstOrDefault(source => source.IsOf(preset));
        if (hasChoice && chosen is null)
        {
            var saved = !isWindow ? "Pantalla guardada" : preset.WindowTitle is { Length: > 0 } title ? title : "Ventana guardada";
            options.Add((Saved, !isKnown ? saved : saved + (isWindow ? " · no está abierta" : " · no está conectada")));
        }
        options.AddRange(list.Select(source => (source.Id, source.Label)));
        (isWindow ? window : display).Set(options, chosen?.Id ?? (hasChoice ? Saved : Default));
        ShowOthers(preset);
    }

    /// <summary>The other displays that can be recorded with this one, each to its own file.</summary>
    void ShowOthers(RecordingPreset preset)
    {
        others.IsVisible = preset.CaptureMode == CaptureMode.Display;
        if (!others.IsVisible) return;
        var isFull = preset.AdditionalDisplayIds.Count >= RecordingPreset.MaximumAdditionalDisplays;
        var list = Sources.Current.Displays
            .Where(each => each.DisplayId is not null && each.DisplayId != preset.DisplayId
                && !(preset.DisplayId is null && each.Label.EndsWith("principal", StringComparison.Ordinal)))
            .Select(each => new ListItem(each.DisplayId!, $"Grabar también {each.Label}")).ToList();
        // One that is away can still be taken out.
        if (Sources.Mode is not null)
            list.AddRange(preset.AdditionalDisplayIds.Where(id => Sources.Current.Displays.All(each => each.DisplayId != id))
                .Select(id => new ListItem(id, "Grabar también una pantalla que no está conectada")));
        if (others.Content is null || !otherItems.SequenceEqual(list))
        {
            otherItems = list;
            otherRows = list.Select(item => new SwitchRow(item.Title, on => Preset.Edit(each => each.WithAdditionalDisplay(item.Id, on)))).ToArray();
            others.Content = UI.Column(10, otherRows.Select(row => row.Root).ToArray());
        }
        others.IsVisible = list.Count > 0;
        for (var index = 0; index < otherRows.Length; index++)
        {
            var isOn = preset.AdditionalDisplayIds.Contains(otherItems[index].Id);
            otherRows[index].Set(isOn);
            otherRows[index].IsEnabled = isOn || !isFull;
            otherRows[index].Help = !isOn && isFull ? $"Hasta {RecordingPreset.MaximumAdditionalDisplays} pantallas adicionales." : null;
        }
    }

    IReadOnlyList<ListItem> otherItems = [];
    SwitchRow[] otherRows = [];

    void EditRegion(Func<CaptureRegion, CaptureRegion> change) => Preset.Edit(preset => preset with { Region = change(preset.Region) }, soon: true);

    async void PickRegion()
    {
        await Preset.FlushAsync();
        Services.Shell.PickRegion();
    }

    // While it records

    static IEnumerable<(T, string)> Named<T>(Func<T, string> title) where T : struct, Enum => WireNames<T>.All.Select(value => (value, title(value)));

    static string Capital(string text) => char.ToUpperInvariant(text[0]) + text[1..];

    void ShowMeanwhile()
    {
        var settings = Settings.Settings;
        var guide = settings.CameraGuide;
        foreach (var part in (Part[])[sounds, overlay, guideCanvas, guideLayout, guideCorner, guideAspect, guideSize, guideSide]) part.IsEnabled = Settings.CanEdit;
        sounds.IsEnabled = Settings.CanEdit && !Sounds.IsMuted;
        sounds.Set(settings.SoundPolicy);
        overlay.Set(settings.Overlay);
        var isGuide = settings.Overlay == OverlayMode.Camera;
        var isCorner = guide.Layout == GuideLayout.Pip;
        guideCanvas.IsVisible = guideLayout.IsVisible = isGuide;
        guideCorner.IsVisible = guideAspect.IsVisible = guideSize.IsVisible = isGuide && isCorner;
        guideSide.IsVisible = isGuide && guide.Layout.HasSide();
        guideCanvas.Set(guide.Canvas);
        guideLayout.Set(guide.Layout);
        guideCorner.Set(guide.Corner);
        guideAspect.Set(guide.Aspect);
        guideSize.Set(guide.Size);
        guideSide.Set(guide.Corner.IsLeft());
    }

    // The views

    void ShowViews(RecordingPreset preset)
    {
        views.Count = preset.Canvases.Count;
        addView.IsEnabled = preset.Canvases.Count < PresetCanvas.Maximum;
        noViews.Visibility = preset.Canvases.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        if (!shownViews.Select(row => row.Id).SequenceEqual(preset.Canvases.Select(view => view.Id)))
        {
            shownViews.Clear();
            viewRows.Children.Clear();
            foreach (var view in preset.Canvases)
            {
                var row = new ViewRow(view.Id, EditView, RemoveView);
                shownViews.Add(row);
                viewRows.Children.Add(row.Root);
            }
        }
        for (var index = 0; index < shownViews.Count; index++) shownViews[index].Set(preset.Canvases[index]);
    }

    void EditView(string id, Func<PresetCanvas, PresetCanvas> change) => Preset.Edit(
        preset => preset with { Canvases = preset.Canvases.Select(view => view.Id == id ? change(view) : view).ToArray() }, soon: true);

    void RemoveView(string id)
    {
        addView.Focus(FocusState.Programmatic);
        Preset.Edit(preset => preset with { Canvases = preset.Canvases.Where(view => view.Id != id).ToArray() });
    }

    /// <summary>One view: its name, and its place in %. It never goes out of the frame: the other number gives way.</summary>
    sealed class ViewRow : Part
    {
        /// <summary>The engine takes nothing of 1 % or less.</summary>
        const double Smallest = 2;

        readonly TextField name;
        readonly NumberField x, y, width, height;

        public ViewRow(string id, Action<string, Func<PresetCanvas, PresetCanvas>> edit, Action<string> remove)
        {
            Id = id;
            name = new("Nombre de la vista", text => string.IsNullOrWhiteSpace(text) ? "La vista necesita un nombre." : null,
                text => edit(id, view => view with { Name = text.Trim() }), width: 200, maximumLength: 60);
            x = new("X %", 0, 100 - Smallest, value => edit(id, view => view with { X = value / 100, Width = Math.Min(view.Width, 1 - value / 100) }), 1, 72);
            y = new("Y %", 0, 100 - Smallest, value => edit(id, view => view with { Y = value / 100, Height = Math.Min(view.Height, 1 - value / 100) }), 1, 72);
            width = new("Ancho %", Smallest, 100, value => edit(id, view => view with { Width = value / 100, X = Math.Min(view.X, 1 - value / 100) }), 1, 72);
            height = new("Alto %", Smallest, 100, value => edit(id, view => view with { Height = value / 100, Y = Math.Min(view.Y, 1 - value / 100) }), 1, 72);
            Body = UI.Column(6,
                UI.Row(8, name.Root, Notes.IconButton(Glyphs.Remove, "Quitar vista", () => remove(id), destructive: true)),
                UI.Row(8, x.Root, y.Root, width.Root, height.Root));
        }

        public string Id { get; }

        public void Set(PresetCanvas view)
        {
            name.Set(view.Name);
            x.Set(view.X * 100);
            y.Set(view.Y * 100);
            width.Set(view.Width * 100);
            height.Set(view.Height * 100);
        }
    }

    // The picture

    static string Summary(RecordingPreset preset)
    {
        var parts = new List<string> { $"{(preset.Codec == VideoCodec.Hevc ? "HEVC" : "H.264")} · hasta {preset.FramesPerSecond} fps · {preset.MaximumDimension} px" };
        if (preset.ActiveAdditionalDisplays.Count is > 0 and var more) parts.Add(more == 1 ? "+ 1 pantalla" : $"+ {more} pantallas");
        if (preset.CountdownSeconds > 0) parts.Add($"cuenta de {preset.CountdownSeconds} s");
        return string.Join(" · ", parts);
    }

    /// <summary>Another picture when what it would show is another.</summary>
    void PictureSoon(RecordingPreset preset)
    {
        if (!Preset.CanEdit) { previewPause.Stop(); previewAgain.Stop(); previewed = null; return; }
        var what = $"{preset.Id}|{preset.CaptureMode}|{preset.DisplayId}|{preset.WindowAppId}|{preset.WindowTitle}|{preset.Region}|{preset.ShowsCursor}";
        if (what == previewed) return;
        previewed = what;
        previewPause.Stop();
        previewPause.Start();
    }

    /// <summary>
    /// The picture of now, and another one a second later: it goes on alone while the page is in view and nothing is recorded.
    /// </summary>
    /// <param name="isAsked">Because of a change or a click: the card shows that it is on its way.</param>
    async void TakePicture(bool isAsked)
    {
        previewPause.Stop();
        previewAgain.Stop();
        if (!IsShown || !Preset.CanEdit) return;
        if (isAsked) preview.IsLoading = true;
        if (isTakingPicture) { isPictureStale = true; return; }
        isTakingPicture = true;
        try
        {
            do
            {
                isPictureStale = false;
                await ShowPictureAsync(previewTurn);
            }
            while (isPictureStale && IsShown && Preset.CanEdit);
        }
        finally { isTakingPicture = false; }
        preview.IsLoading = false;
        if (IsShown && Preset.CanEdit) previewAgain.Start();
    }

    async Task ShowPictureAsync(int turn)
    {
        string? problem = null;
        PreviewImage? answer = null;
        try
        {
            // The engine takes it of the preset it has.
            await Preset.FlushAsync();
            answer = await Services.Client.PreviewAsync();
        }
        catch (OperationCanceledException) { }
        catch (EngineException error) { problem = StalkerErrors.Text(error); }
        // Out of view, or there is a newer one to take.
        if (turn != previewTurn || isPictureStale) return;
        if (answer is not null && !await picture.ShowAsync(answer.Jpeg, answer.Width, answer.Height, answer.HighlightRect))
            problem = "La vista previa no se pudo mostrar.";
        if (turn != previewTurn) return;
        picture.IsVisible = problem is null && picture.HasPicture;
        pictureText.Text = problem ?? "Sin vista previa todavía.";
        pictureText.Visibility = picture.IsVisible ? Visibility.Collapsed : Visibility.Visible;
    }
}
