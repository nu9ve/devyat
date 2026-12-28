using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Engine;
using Nu9ve.Format;
using Nu9ve.Theme;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Stalker.IconPanel;
using Stalker.Settings.Parts;
using Windows.System;

namespace Stalker.Settings.Pages;

/// <summary>Almacenamiento: where the sessions go, the space there and, with nüün, which ones have a copy in the archive.</summary>
public sealed class StoragePage : PageBase
{
    /// <summary>nüün's own link that only shows its window (nu9ve-mcp-v1 §2).</summary>
    static readonly Uri Nuun = new("nuun://show");

    readonly TextBlock folder = PathText();
    readonly NuButton change;
    readonly TextBlock space = Notes.Muted("");
    readonly FontIcon spaceIcon = UI.Icon(Glyphs.Disk, 14, "muted");
    readonly SwitchRow reveal;

    readonly SectionCard archive;
    readonly TextBlock reviewed = PathText();
    readonly NuButton review;
    readonly Holder answer = new() { IsVisible = false };
    readonly NuButton openNuun;
    readonly ValueRow engineState = new("nüün");
    readonly TextBlock engineMessage = Notes.Muted("");
    readonly TextBlock engine = PathText();
    readonly NuButton ownEngine;
    string? reviewedFolder, libraryFolder;
    /// <summary>What the last review found.</summary>
    ArchiveReview? found;
    bool isReady, isReviewing;

    public StoragePage(AppServices services) : base(services)
    {
        change = UI.Button("Cambiar…", ChangeFolder);
        AutomationProperties.SetName(change, "Cambiar la carpeta de las sesiones");
        reveal = new("Mostrar en el Explorador al terminar", on => Services.Run(client => client.LibrarySetRevealAsync(on)));
        var library = new SectionCard("Biblioteca de sesiones",
            "Cada grabación crea una carpeta .stalker con screen.mp4, mic.wav, events.ndjson y highlights.json si aplica, manifest.json y sources/ con los originales. Sin proyecto se llama Stalker_fecha.stalker; con proyecto toma el nombre del archivo de media (26OCT24-195850_STALKER_03-48_MX-PROYECTO[].stalker). Cambiar la carpeta no mueve las sesiones existentes. La ruta se publica para nüün en library.json, en la carpeta de datos de Stalker.")
            .Add(new SettingRow("Carpeta", change, staysBeside: true)).Add(folder).Add(UI.Columns((spaceIcon, GridLength.Auto), (space, new GridLength(1, GridUnitType.Star)))).Add(reveal);

        review = UI.Button("Revisar", Review);
        var changeEngine = UI.Button("Cambiar…", ChooseEngine);
        AutomationProperties.SetName(changeEngine, "Cambiar el motor de nüün");
        ownEngine = UI.Button("Buscarlo solo", () => UseEngine(null));
        AutomationProperties.SetName(ownEngine, "Dejar que Stalker busque el motor de nüün");
        openNuun = UI.Button("Abrir nüün para archivar o liberar…", () => _ = Launcher.LaunchUriAsync(Nuun));
        openNuun.Visibility = Visibility.Collapsed;
        archive = new SectionCard("Archivo con nüün",
            "Opcional. Consulta qué sesiones tienen copia de archivo verificada. Para liberar espacio, nüün revisa las dependencias y el reenlace de Clipper antes de retirar los originales; Stalker nunca los borra.")
            .Add(new SettingRow("Revisar una carpeta", UI.Row(6, Notes.IconButton(Glyphs.Folder, "Otra carpeta", ChooseReviewed), review), staysBeside: true))
            .Add(reviewed).Add(answer).Add(UI.Row(8, openNuun))
            .Add(engineState).Add(engineMessage)
            .Add(new SettingRow("Motor de nüün", UI.Row(6, ownEngine, changeEngine), staysBeside: true)).Add(engine);
        // Until the engine says nüün is there.
        archive.IsVisible = false;
        Root = Under(library, archive);
    }

    public override void Shown()
    {
        base.Shown();
        LookForNuun();
    }

    protected override bool Follows(string? property)
    {
        if (property == nameof(StalkerState.IsConnected)) LookForNuun();
        return property is nameof(StalkerState.SpaceText) or nameof(StalkerState.IsSpaceLow) or nameof(StalkerState.IsConnected) or nameof(StalkerState.IsBusy);
    }

    protected override void Refresh()
    {
        var library = State.Library;
        // Typed whole, so that it can be copied; the short one is in the line of the space.
        folder.Text = library.OutputDirectory;
        change.IsEnabled = Preset.CanEdit;
        // Without an engine nothing is known of the disk.
        space.Visibility = spaceIcon.Visibility = State.IsConnected ? Visibility.Visible : Visibility.Collapsed;
        space.Text = State.SpaceText is { } text ? (State.IsSpaceLow ? $"Queda poco espacio: {text}" : text) : "El disco de esta carpeta no está conectado.";
        var isWrong = State.IsSpaceLow || State.SpaceText is null;
        spaceIcon.Glyph = isWrong ? Glyphs.Warning : Glyphs.Disk;
        spaceIcon.Foreground = Nu9ve.WinUI.ThemeService.Current.Brush(isWrong ? "warning" : "muted");
        reveal.Set(library.RevealAfterRecording);
        reveal.IsEnabled = Settings.CanEdit;
        // The review was of another library.
        if (libraryFolder is not null && libraryFolder != library.OutputDirectory)
        {
            reviewedFolder = null;
            Forget();
        }
        libraryFolder = library.OutputDirectory;
        reviewed.Text = reviewedFolder ?? library.OutputDirectory;
        ShowButtons();
    }

    async void ChangeFolder()
    {
        if (await Pickers.FolderAsync(change, "Guardar sesiones aquí") is { } path && path != State.Library.OutputDirectory)
            Services.Run(client => client.LibrarySetOutputAsync(path));
    }

    // nüün

    async void LookForNuun()
    {
        NuunStatus status;
        try { status = await Services.Client.NuunStatusAsync(); }
        // This engine does not talk with nüün, or there is no engine.
        catch (Exception error) when (error is EngineException or OperationCanceledException)
        {
            archive.IsVisible = false;
            return;
        }
        var state = status.State switch
        {
            NuunState.Ready => "Listo",
            NuunState.NotFound => "No se encontró",
            NuunState.Incompatible => "Esta versión no sirve con Stalker",
            _ => "No responde",
        };
        engineState.Set(status.Version is { Length: > 0 } version ? $"{state} · versión {version}" : state);
        engineMessage.Text = status.Message ?? "";
        engineMessage.Visibility = Seen(engineMessage.Text.Length > 0);
        engine.Text = status.Engine ?? "";
        engine.Visibility = Seen(engine.Text.Length > 0);
        ownEngine.Visibility = Seen(status.IsChosen);
        isReady = status.State == NuunState.Ready;
        archive.IsVisible = true;
        ShowButtons();
        var support = await Launcher.QueryUriSupportAsync(Nuun, LaunchQuerySupportType.Uri);
        openNuun.Visibility = Seen(support == LaunchQuerySupportStatus.Available);
    }

    static Visibility Seen(bool isSeen) => isSeen ? Visibility.Visible : Visibility.Collapsed;

    async void ChooseEngine()
    {
        if (await Pickers.ProgramAsync(engine, "Usar este motor") is { } path) UseEngine(path);
    }

    /// <param name="path">Null, the one Stalker finds by itself.</param>
    async void UseEngine(string? path)
    {
        await AskAsync(client => client.NuunChooseEngineAsync(path));
        LookForNuun();
    }

    void ShowButtons()
    {
        var isFree = isReady && !isReviewing && State.IsConnected;
        review.IsEnabled = isFree;
    }

    void Forget()
    {
        found = null;
        answer.IsVisible = false;
    }

    async void ChooseReviewed()
    {
        if (isReviewing || await Pickers.FolderAsync(reviewed, "Revisar esta carpeta") is not { } path) return;
        reviewedFolder = path;
        Forget();
        Refresh();
        Review();
    }

    async void Review()
    {
        if (isReviewing || !isReady) return;
        await ReviewAsync();
    }

    async Task ReviewAsync()
    {
        isReviewing = true;
        found = null;
        ShowButtons();
        answer.Content = Ring("Revisando");
        answer.IsVisible = true;
        try
        {
            found = await Services.Client.ArchiveReviewAsync(reviewedFolder ?? State.Library.OutputDirectory);
            answer.Content = Found(found);
        }
        catch (OperationCanceledException) { answer.IsVisible = false; }
        catch (EngineException error) { answer.Content = Notes.Banner(BannerRole.Warning, $"No se pudo consultar el archivo: {StalkerErrors.Text(error)}"); }
        finally
        {
            isReviewing = false;
            ShowButtons();
        }
    }

    static ProgressRing Ring(string name)
    {
        var ring = new ProgressRing { Width = 18, Height = 18, IsActive = true, HorizontalAlignment = HorizontalAlignment.Left };
        AutomationProperties.SetName(ring, name);
        return ring;
    }

    static UIElement Found(ArchiveReview review)
    {
        if (review.Candidates.Count == 0)
            return new NuEmptyState { Message = "Ninguna sesión de esta carpeta tiene copia de archivo verificada.", Glyph = Glyphs.Archive, Compact = true };
        var rows = UI.Column(6, review.Candidates.Select(Line).ToArray());
        return UI.Column(8, UI.Text($"{Sessions(review.Candidates.Count)} con copia verificada · {NumberText.Bytes(review.Bytes)}"),
            new ScrollViewer { Content = rows, MaxHeight = 220, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled });
    }

    static string Sessions(int count) => count == 1 ? "1 sesión" : $"{count} sesiones";

    static string NameOf(string path) => Path.GetFileName(Path.TrimEndingDirectorySeparator(path));

    static UIElement Line(ArchiveCandidate session)
    {
        var name = session.Name.Length > 0 ? session.Name : NameOf(session.Path);
        var detail = string.Join(" · ", new[]
        {
            RecentNotes.When(session.CreatedAt), session.Project?.Name,
            session.Seconds is { } seconds ? StalkerText.ShortClock(seconds) : null, NumberText.Bytes(session.Bytes),
        }.OfType<string>());
        return ListRow.Create(null, name, detail);
    }

    static TextBlock PathText()
    {
        var block = UI.Text("", TextRole.Mono, 12);
        block.TextWrapping = TextWrapping.Wrap;
        return block;
    }
}
