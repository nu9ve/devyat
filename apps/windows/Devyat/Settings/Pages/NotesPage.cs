using System.Text.Json.Nodes;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Engine;
using Nu9ve.Theme;
using Nu9ve.WinUI.Controls;
using Devyat.Core;
using Devyat.IconPanel;
using Devyat.Platform;
using Devyat.Settings.Parts;
using Windows.ApplicationModel.DataTransfer;

namespace Devyat.Settings.Pages;

/// <summary>
/// Notas de voz: how one is taken and what is seen meanwhile, the ones there are, the words that classify them, and what the
/// assistants did with them.
/// </summary>
public sealed class NotesPage : PageBase
{
    /// <summary>How many are read at first, and how many more each time.</summary>
    const int FirstNotes = 20, MoreNotes = 40;
    /// <summary>How many changes of the assistants are in view until all are asked for.</summary>
    const int FirstChanges = 5;
    /// <summary>After the last word typed, before the list is saved.</summary>
    static readonly TimeSpan TypingPause = TimeSpan.FromMilliseconds(700);

    static readonly (string, string)[] Languages =
    [
        ("es", "Español"), ("en", "Inglés"), ("pt", "Portugués"), ("fr", "Francés"), ("de", "Alemán"), ("it", "Italiano"), ("auto", "El del sistema"),
    ];

    // Tomar una nota
    readonly SpeechPart speech;
    readonly Holder problem = new() { IsVisible = false };
    readonly ChoiceRow<string> language;
    readonly NuButton inherit;
    readonly StackPanel languageProblems = new() { Spacing = 6 };
    IReadOnlyList<string> shownProblems = [];
    readonly SwitchRow bubble;
    readonly SwitchRow blur;
    readonly SwitchRow live;
    readonly SwitchRow bubbleInVideo;
    readonly SwitchRow sweepInVideo;
    readonly SwitchRow trim;
    // Notas
    readonly SectionCard notesCard;
    readonly RowList<NoteItem> noteRows;
    readonly TextBlock status = Notes.Muted("");
    readonly NuButton more;
    // Clasificar
    readonly ValueRow suiteApps = new("Apps de la suite");
    readonly TextField topics;
    readonly Holder wrongTopics = new() { IsVisible = false };
    readonly NuButton classify;
    readonly TextBlock classified = Notes.Muted("");
    // Asistentes
    readonly SwitchRow agents;
    readonly ValueRow keys;
    readonly RowList<AgentChange> changeRows;
    readonly NuButton allChanges;
    readonly Part[] cards;

    readonly AudioPlayer player;
    readonly Refresher notesReader;
    readonly Refresher changesReader;
    readonly Refresher appsReader;
    readonly DispatcherQueueTimer typing;

    IReadOnlyList<VoiceNote> notes = [];
    IReadOnlyList<AgentChange> changes = [];
    int limit = FirstNotes;
    bool showsAllChanges, isClassifying;
    /// <summary>The words as they are typed, with the lines that cannot be saved; null while they are the engine's.</summary>
    string? draft;

    sealed record NoteItem(VoiceNote Note, bool IsPlaying);

    public NotesPage(AppServices services) : base(services)
    {
        notesReader = new(ReadNotesAsync);
        changesReader = new(ReadChangesAsync);
        appsReader = new(ReadAppsAsync);
        player = new(services.Dispatcher);
        player.Failed += State.ShowError;

        speech = new(model => Do(client => client.SpeechInstallAsync(model)), () => Do(client => client.SpeechInstallCancelAsync()));
        language = new("Idioma en que hablas", value => Do(client => client.NotesLanguageSetAsync(value)), Languages,
            info: "Es distinto del idioma de la interfaz. Se guarda en los ajustes de la suite (speech.language) y es el que se usa para pasar tus notas a texto.");
        inherit = UI.Button("Usar el heredado", () => Do(client => client.NotesLanguageSetAsync(null)));
        bubble = Switch("Burbuja en pantalla mientras hablas", SettingKeys.NotesBubble, (all, on) => all with { NotesBubble = on });
        blur = Switch("Desenfocar lo de atrás", SettingKeys.NotesBlur, (all, on) => all with { NotesBlur = on });
        live = Switch("Lo de atrás sigue en movimiento", SettingKeys.NotesLiveBackground, (all, on) => all with { NotesLiveBackground = on },
            "Encendido, la pantalla sigue viva bajo el desenfoque mientras hablas. Apagado, se queda quieta desde que empieza la nota: menos cosas que se mueven mientras piensas qué decir. Cómo se ve lo de atrás cambia con el tema de Apariencia.");
        bubbleInVideo = Switch("Grabar la burbuja en el video", SettingKeys.NotesBubbleInVideo, (all, on) => all with { NotesBubbleInVideo = on },
            "Al grabar la pantalla, la nota se ve igual que siempre en tu pantalla. Encendido, su burbuja también queda en screen.mp4. Apagado, queda sólo en tu pantalla.");
        sweepInVideo = Switch("Grabar la transición en el video", SettingKeys.NotesSweepInVideo, (all, on) => all with { NotesSweepInVideo = on },
            "Encendido, la ola de entrada y de salida y el desenfoque quedan en screen.mp4. Apagado, el video sigue nítido mientras tú los ves en tu pantalla. Va aparte de la burbuja. Con cualquiera de las dos en el video, lo de atrás se queda quieto mientras hablas.");
        trim = Switch("Quitar el silencio del principio y del final", SettingKeys.NotesTrim, (all, on) => all with { NotesTrim = on },
            "Al guardar, el audio empieza poco antes de la primera palabra y termina poco después de la última, con un margen de 0,2 s. Si el recorte falla, la nota se guarda entera.");
        keys = new ValueRow("Atajo");
        var take = new SectionCard("Tomar una nota",
            "Graba el micrófono del preset con su entrada, ganancia y limitador. Si devyat está grabando, la nota toma la voz de la sesión sin abrir otra captura y queda ligada a su instante; si la grabación termina antes, la nota sigue con su propio micrófono. Al empezar se revisa el micrófono: si no hay, si el del preset no está o si no llega señal, la burbuja lo dice y ofrece otra entrada. El texto se escribe al guardarla, con un modelo de esta computadora; si estás grabando, cuando termine la grabación. Una nota de menos de 0,7 s o sin señal no se guarda. Si devyat se cierra a mitad de una, se termina al volver a abrirlo. La burbuja aparece en la pantalla del mouse; un clic en ella o en el fondo termina la nota.")
            .Add(speech, problem,
                keys,
                new ValueRow("Controlador", "«Nota de voz» en Controles, en sus dos formas: alternar o mantener para hablar"),
                language).Add(inherit).Add(languageProblems).Add(bubble, blur, live, bubbleInVideo, sweepInVideo, trim);

        noteRows = new(item => item.Note.Id, NoteLine, "Todavía no hay notas.", Glyphs.Note);
        AutomationProperties.SetLiveSetting(status, AutomationLiveSetting.Polite);
        more = UI.Button("Ver más", () => { limit += MoreNotes; notesReader.Ask(); });
        notesCard = new SectionCard("Notas",
            "Cada nota es una carpeta en Notes, dentro de la biblioteca de sesiones, y un elemento que leen nüün y nove. Eliminar la quita de la lista en toda la suite y manda su carpeta a la Papelera de reciclaje; su texto se quita del registro de notas.",
            Notes.IconButton(Glyphs.Folder, "Abrir la carpeta de las notas", OpenFolder))
            .Add(status).Add(noteRows).Add(more);

        topics = new("Tus palabras, una por línea", _ => null, Typed, showsName: true, lines: 4);
        classify = UI.Button("Clasificar las notas que ya hay", Classify);
        AutomationProperties.SetLiveSetting(classified, AutomationLiveSetting.Polite);
        var example = UI.Text("orden y caos  ·  cliente = cliente, la marca  ·  app:kyu = cu, kiu", TextRole.Mono, 12);
        example.TextWrapping = TextWrapping.Wrap;
        var classifyCard = new SectionCard("Clasificar",
            "Sin modelo y sin salir de tu computadora: devyat compara la primera frase del texto de la nota, sin mayúsculas ni acentos, con las apps de la suite, los proyectos de nüün, los tipos («Tarea: …», «Idea…») y tus palabras. Una palabra sola da tema:<palabra>; con «etiqueta = palabras», esa etiqueta. Las etiquetas que devyat no puso se quedan.")
            .Add(Notes.Muted("Al terminar de transcribir, cada nota toma etiquetas por cómo empieza: «Tarea: …», «Hay que…» o «Idea…» dan tipo:tarea o tipo:idea; «En curado, …» o «Para devyat…», app:curado o app:devyat; «Claude, revisa…», para:claude; el nombre de un proyecto de nüün, proyecto:…"))
            .Add(suiteApps, topics).Add(example).Add(wrongTopics).Add(classify).Add(classified);

        agents = Switch("Los asistentes leen el texto de tus notas", SettingKeys.AgentsNotesText, (all, on) => all with { AgentsNotesText = on });
        changeRows = new(change => change.Id, ChangeLine, "Ningún asistente ha escrito notas.", Glyphs.Agent);
        allChanges = UI.Button("Ver todos", () => { showsAllChanges = !showsAllChanges; Refresh(); });
        var agentsCard = new SectionCard("Asistentes",
            "Con el agente nu9ve, un asistente como Claude Code lee tus notas y escribe notas nuevas de texto mientras devyat está abierta. Las notas son personales: sin este interruptor sólo ve su forma. Cada nota que escribe queda aquí y se deshace, lo que la borra. Nada de esto graba ni borra grabaciones.")
            .Add(agents, changeRows).Add(allChanges);

        cards = [take, notesCard, classifyCard, agentsCard];
        typing = services.Dispatcher.CreateTimer();
        typing.Interval = TypingPause;
        typing.IsRepeating = false;
        typing.Tick += (_, _) => SaveTopics();
        Root = Under(cards);
    }

    SwitchRow Switch(string label, string key, Func<EngineSettings, bool, EngineSettings> change, string? info = null) =>
        new(label, on => Settings.Set(key, on, all => change(all, on)), info: info);

    protected override bool IsOfPreset => false;

    public override void Shown()
    {
        player.Changed += Refresh;
        Services.NotesChanged += notesReader.Ask;
        base.Shown();
        ReadAll();
        appsReader.Ask();
        if (State.IsConnected) Do(client => client.SpeechLookAsync());
    }

    public override void Hidden()
    {
        player.Changed -= Refresh;
        Services.NotesChanged -= notesReader.Ask;
        player.Stop();
        if (typing.IsRunning) SaveTopics();
        base.Hidden();
    }

    void ReadAll()
    {
        notesReader.Ask();
        changesReader.Ask();
    }

    /// <summary>A note that ends, or one an assistant writes, changes <c>notes</c>.</summary>
    protected override bool Follows(string? property)
    {
        if (property is not (nameof(DevyatState.Notes) or nameof(DevyatState.IsConnected))) return false;
        // The download of a model says how it goes several times per second.
        if (State.Notes is { Phase: NotePhase.Idle, Speech.State: not SpeechStates.Installing }) ReadAll();
        return true;
    }

    protected override void Refresh()
    {
        var settings = Settings.Settings;
        var now = State.Notes;
        foreach (var card in cards) card.IsEnabled = State.IsConnected;

        keys.Set(Services.NoteKeys is { } text ? $"{text}: un toque empieza y otro termina; mantenido, graba hasta soltar"
            : $"Otra app usa {DevyatShortcuts.Note.Text}; {DevyatShortcuts.Note.Without}");
        speech.IsVisible = State.IsConnected;
        speech.Show(now.Speech);
        problem.IsVisible = now.Problem is not null;
        if (now.Problem is null) problem.Content = null;
        else if ((problem.Content as NuBanner)?.Message != now.Problem)
            problem.Content = Notes.Banner(BannerRole.Warning, now.Problem, "Revisar en Audio", () => Services.Shell.OpenSettings("audio"));

        // A value written by hand or by another app stays in the list.
        language.Set(Languages.Any(each => each.Item1 == now.Language) ? Languages : [.. Languages, (now.Language, now.Language)], now.Language);
        language.Help = now.LanguageOrigin.Length > 0 ? $"Valor {now.LanguageOrigin} (speech.language)." : null;
        inherit.Visibility = Seen(now.LanguageIsOwn);
        if (!shownProblems.SequenceEqual(now.LanguageProblems))
        {
            shownProblems = now.LanguageProblems;
            languageProblems.Children.Clear();
            foreach (var one in shownProblems) languageProblems.Children.Add(Notes.Banner(BannerRole.Warning, one));
        }
        languageProblems.Visibility = Seen(shownProblems.Count > 0);
        bubble.Set(settings.NotesBubble);
        blur.Set(settings.NotesBlur);
        blur.IsEnabled = settings.NotesBubble;
        live.Set(settings.NotesLiveBackground);
        live.IsEnabled = settings is { NotesBubble: true, NotesBlur: true };
        bubbleInVideo.Set(settings.NotesBubbleInVideo);
        bubbleInVideo.IsEnabled = settings.NotesBubble;
        sweepInVideo.Set(settings.NotesSweepInVideo);
        sweepInVideo.IsEnabled = settings is { NotesBubble: true, NotesBlur: true };
        trim.Set(settings.NotesTrim);

        notesCard.Count = notes.Count;
        noteRows.Set(notes.Select(note => new NoteItem(note, player.Playing == note.Id)).ToArray());
        status.Text = now.Status ?? "";
        status.Visibility = Seen(status.Text.Length > 0);
        more.Visibility = Seen(notes.Count >= limit);

        if (draft is null) topics.Set(string.Join('\r', settings.NotesTopics));
        ShowWrongTopics();
        classify.IsEnabled = !isClassifying && notes.Count > 0;
        classified.Visibility = Seen(classified.Text.Length > 0);

        agents.Set(settings.AgentsNotesText);
        agents.Help = settings.AgentsNotesText
            ? "Un asistente conectado con nu9ve mcp ve lo que dijiste o escribiste en cada nota."
            : "Un asistente ve sólo cuántas notas hay y sus fechas; su texto, no.";
        changeRows.Set(showsAllChanges ? changes : changes.Take(FirstChanges).ToArray());
        allChanges.Visibility = Seen(changes.Count > FirstChanges);
        Notes.Title(allChanges, showsAllChanges ? "Ver menos" : $"Ver todos ({changes.Count})");
    }

    static Visibility Seen(bool isSeen) => isSeen ? Visibility.Visible : Visibility.Collapsed;

    // The notes

    async Task ReadNotesAsync()
    {
        if (!IsShown || !State.IsConnected) return;
        try { notes = Known(await Services.Client.NotesRecentAsync(limit)); }
        catch (OperationCanceledException) { return; }
        catch (EngineException error) { Say(error); return; }
        if (player.Playing is { } playing && notes.All(note => note.Id != playing)) player.Stop();
        if (IsShown) Refresh();
    }

    /// <summary>With the same list of tags where they are the same: a note that did not change is equal, and its row stays.</summary>
    VoiceNote[] Known(IReadOnlyList<VoiceNote> read) => read.Select(note =>
        notes.FirstOrDefault(known => known.Id == note.Id) is { } known && known.Tags.SequenceEqual(note.Tags) ? note with { Tags = known.Tags } : note).ToArray();

    /// <summary>An engine that left says it already.</summary>
    void Say(EngineException error)
    {
        if (IsShown && !DevyatErrors.IsDisconnection(error)) State.ShowError(error);
    }

    FrameworkElement NoteLine(NoteItem item)
    {
        var note = item.Note;
        var name = RecentNotes.Title(note);
        var text = UI.Text(RecentNotes.Text(note), note.Text is { Length: > 0 } ? TextRole.Body : TextRole.Muted, 14);
        text.MaxLines = 3;
        text.TextTrimming = TextTrimming.CharacterEllipsis;
        var play = Notes.IconButton(item.IsPlaying ? Glyphs.Stop : Glyphs.Play, $"{(item.IsPlaying ? "Parar" : "Oír")}: {name}",
            () => { if (note.Audio is { } audio) player.Toggle(note.Id, audio); });
        play.IsEnabled = note.Audio is not null;
        var reveal = Notes.IconButton(Glyphs.Folder, $"Mostrar en el Explorador: {name}", () => Services.Shell.Reveal(RecentNotes.Place(note)));
        reveal.IsEnabled = RecentNotes.Place(note).Length > 0;
        var copy = Notes.IconButton(Glyphs.Copy, $"Copiar el texto: {name}", () => Copy(note.Text ?? ""));
        copy.IsEnabled = note.Text is { Length: > 0 };
        var delete = Notes.IconButton(Glyphs.Delete, $"Eliminar: {name}", () => Delete(note), destructive: true);
        delete.IsEnabled = note.CanDelete;
        return ListRow.Create(null, UI.Column(1, text, Notes.Muted(RecentNotes.Detail(note))), name, play, copy, reveal, delete);
    }

    void OpenFolder()
    {
        if (!Explorer.OpenInside(State.Library.OutputDirectory, RecentNotes.FolderOf(notes, State))) State.ShowError("La carpeta de las notas no está: revisa que el disco de la biblioteca esté conectado.");
    }

    void Copy(string text)
    {
        var package = new DataPackage();
        package.SetText(text);
        try
        {
            Clipboard.SetContent(package);
            // It stays when devyat closes.
            Clipboard.Flush();
        }
        // Another program has the clipboard.
        catch (System.Runtime.InteropServices.COMException) { State.ShowError("No se pudo copiar: otra app está usando el portapapeles. Vuelve a intentarlo."); }
    }

    async void Delete(VoiceNote note)
    {
        if (Root.XamlRoot is not { } root) return;
        if (!await NuDialog.ConfirmAsync(root, "¿Eliminar esta nota?",
            "Sale de la lista de devyat y de las demás apps de la suite. Su carpeta, con el audio, va a la Papelera de reciclaje, y su texto se quita del registro de notas.", "Eliminar", destructive: true)) return;
        // Windows does not move a file that is playing.
        if (player.Playing == note.Id) player.Stop();
        await AskAsync(client => client.NoteDeleteAsync(note.Id));
        // The panel and the menu of the icon have them too.
        Services.TellNotesChanged();
    }

    // The words that classify them

    async Task ReadAppsAsync()
    {
        if (!IsShown || !State.IsConnected) return;
        try
        {
            var apps = await Services.Client.NotesVocabularyAsync();
            suiteApps.Set(apps.Count == 0 ? "ninguna instalada" : string.Join(", ", apps));
        }
        catch (OperationCanceledException) { }
        catch (EngineException error) { Say(error); }
    }

    void Typed(string text)
    {
        draft = text;
        ShowWrongTopics();
        typing.Stop();
        typing.Start();
    }

    void ShowWrongTopics()
    {
        var wrong = draft is null ? [] : NoteTopics.Read(draft).Wrong;
        wrongTopics.IsVisible = wrong.Count > 0;
        if (wrong.Count == 0) { wrongTopics.Content = null; return; }
        var words = $"No se entiende «{string.Join("», «", wrong)}», y no se guarda: escribe una palabra, o etiqueta = palabras separadas por comas.";
        if ((wrongTopics.Content as NuBanner)?.Message != words) wrongTopics.Content = Notes.Banner(BannerRole.Warning, words);
    }

    /// <summary>The lines that are right; the others stay in the box.</summary>
    void SaveTopics()
    {
        typing.Stop();
        if (draft is null) return;
        var (lines, wrong) = NoteTopics.Read(draft);
        if (!lines.SequenceEqual(Settings.Settings.NotesTopics))
            Settings.Set(SettingKeys.NotesTopics, new JsonArray(lines.Select(line => (JsonNode?)line).ToArray()), all => all with { NotesTopics = lines });
        if (wrong.Count == 0) draft = null;
    }

    async void Classify()
    {
        SaveTopics();
        isClassifying = true;
        classified.Text = "Clasificando…";
        Refresh();
        var changed = -1;
        await AskAsync(async client => changed = (await client.NotesClassifyAsync()).Classified);
        isClassifying = false;
        classified.Text = changed switch
        {
            < 0 => "",
            0 => "Ninguna nota cambió de etiquetas.",
            1 => "1 nota cambió de etiquetas.",
            _ => $"{changed} notas cambiaron de etiquetas.",
        };
        if (changed > 0) Services.TellNotesChanged();
        if (IsShown) Refresh();
    }

    // The assistants

    async Task ReadChangesAsync()
    {
        if (!IsShown || !State.IsConnected) return;
        try { changes = await Services.Client.AgentChangesRecentAsync(); }
        catch (OperationCanceledException) { return; }
        catch (EngineException error) { Say(error); return; }
        if (IsShown) Refresh();
    }

    FrameworkElement ChangeLine(AgentChange change)
    {
        var detail = string.Join(" · ", new[] { RecentNotes.When(change.At), change.Client, change.Undone ? "deshecho" : null }.OfType<string>());
        if (!change.CanUndo || change.Undone) return ListRow.Create(null, change.Summary, detail);
        var undo = UI.Button("Deshacer", () => Undo(change), glyph: Glyphs.Undo);
        Notes.Name(undo, $"Deshacer: {change.Summary}");
        return ListRow.Create(null, change.Summary, detail, undo);
    }

    async void Undo(AgentChange change)
    {
        await AskAsync(client => client.AgentChangeUndoAsync(change.Id));
        changesReader.Ask();
        Services.TellNotesChanged();
    }
}
