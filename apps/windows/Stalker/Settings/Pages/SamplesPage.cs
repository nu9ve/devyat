using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Engine;
using Nu9ve.Format;
using Nu9ve.Theme;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Stalker.Platform;
using Stalker.Settings.Parts;
using Windows.ApplicationModel.DataTransfer;

namespace Stalker.Settings.Pages;

/// <summary>
/// Samples: the sounds Stalker keeps in its library. They come from files chosen or dropped here, one after another; a long
/// one asks for its cut. What plays them here is the interface, and it stops with the page.
/// </summary>
public sealed class SamplesPage : PageBase
{
    /// <summary>After the last change of a name or a gain, before it is saved.</summary>
    static readonly TimeSpan SavePause = TimeSpan.FromMilliseconds(500);

    readonly SectionCard card;
    readonly NuButton add;
    readonly NuButton open;
    readonly NuEmptyState none = new() { Message = "Todavía no hay samples. Arrastra aquí archivos WAV, M4A, AIFF o CAF.", Glyph = Glyphs.Sample, Compact = true };
    readonly StackPanel rows = new() { Spacing = 14 };
    readonly List<SampleRow> shown = [];
    /// <summary>What happened with the last one.</summary>
    readonly Holder told = new() { IsVisible = false };
    readonly AudioPlayer player;
    readonly Refresher refresher;
    readonly DispatcherQueueTimer pause;

    SampleLibrary library = new();
    /// <summary>What the person changed and is not saved yet, by its id.</summary>
    readonly Dictionary<string, Sample> pending = [];
    readonly Queue<string> toAdd = new();
    bool isAdding, isSaving;
    /// <summary>Until the first list, «there are none» is not known.</summary>
    bool isReading = true;

    public SamplesPage(AppServices services) : base(services)
    {
        refresher = new(ReadAsync);
        player = new(services.Dispatcher);
        player.Failed += State.ShowError;
        add = UI.Button("Añadir…", Choose, glyph: Glyphs.Add);
        open = Notes.IconButton(Glyphs.Folder, "Abrir la carpeta de los samples", () =>
        {
            if (library.Folder is null || !Explorer.OpenInside(State.Library.OutputDirectory, library.Folder)) State.ShowError("La carpeta de los samples no está: revisa que el disco de la biblioteca esté conectado.");
        });
        card = new SectionCard("Mis samples",
            "Stalker copia cada sample a la carpeta Samples de su biblioteca y nunca depende del original. Hasta 30 s se copia entero; de un archivo más largo eliges un corte. Aquí suenan como mucho a su volumen original: una ganancia positiva no se oye en esta prueba.",
            open, add).Add(told).Add(none).Add(rows);
        pause = services.Dispatcher.CreateTimer();
        pause.Interval = SavePause;
        pause.IsRepeating = false;
        pause.Tick += (_, _) => Save();
        Root = Under(card);
        AcceptFiles(Root);
    }

    protected override bool IsOfPreset => false;

    public override void Shown()
    {
        player.Changed += Refresh;
        base.Shown();
        refresher.Ask();
    }

    public override void Hidden()
    {
        player.Changed -= Refresh;
        player.Stop();
        Save();
        base.Hidden();
    }

    protected override bool Follows(string? property)
    {
        if (property == nameof(StalkerState.IsConnected)) refresher.Ask();
        return property == nameof(StalkerState.IsConnected);
    }

    protected override void Refresh()
    {
        var samples = library.Samples.Select(sample => pending.GetValueOrDefault(sample.Id) ?? sample).ToArray();
        card.Count = samples.Length;
        card.IsLoading = isAdding || isReading && State.IsConnected;
        card.IsEnabled = State.IsConnected;
        open.IsEnabled = library.Folder is not null;
        none.Visibility = samples.Length == 0 && !isReading ? Visibility.Visible : Visibility.Collapsed;
        if (!shown.Select(row => row.Id).SequenceEqual(samples.Select(sample => sample.Id)))
        {
            // A row that stays is the same one: a name may be half written in it.
            var before = shown.ToDictionary(row => row.Id);
            shown.Clear();
            shown.AddRange(samples.Select(sample => before.GetValueOrDefault(sample.Id) ?? new SampleRow(sample.Id, Edit, Toggle, Remove, Services.Shell.Reveal)));
            rows.Children.Clear();
            foreach (var row in shown) rows.Children.Add(row.Root);
        }
        for (var index = 0; index < shown.Count; index++) shown[index].Set(samples[index], player.Playing == samples[index].Id);
    }

    async Task ReadAsync()
    {
        if (!IsShown || !State.IsConnected) return;
        isReading = true;
        try { library = await Services.Client.SamplesListAsync(); }
        catch (OperationCanceledException) { }
        catch (EngineException error) { if (IsShown) State.ShowError(error); }
        isReading = false;
        if (IsShown) Refresh();
    }

    // Adding

    async void Choose() => Add(await Pickers.AudioAsync(add, "Añadir"));

    void AcceptFiles(FrameworkElement place)
    {
        // Between the cards too: without a color a panel does not see the mouse.
        if (place is Panel { Background: null } panel) panel.Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent);
        place.AllowDrop = true;
        place.DragOver += (_, e) =>
        {
            if (!State.IsConnected || !e.DataView.Contains(StandardDataFormats.StorageItems)) return;
            e.AcceptedOperation = DataPackageOperation.Copy;
            if (e.DragUIOverride is { } tip) tip.Caption = "Añadir a los samples";
            place.Opacity = 0.7;
        };
        place.DragLeave += (_, _) => place.Opacity = 1;
        place.Drop += async (_, e) =>
        {
            place.Opacity = 1;
            if (!e.DataView.Contains(StandardDataFormats.StorageItems)) return;
            var waiting = e.GetDeferral();
            try { Add((await e.DataView.GetStorageItemsAsync()).Select(item => item.Path).Where(path => path.Length > 0).ToArray()); }
            catch (System.Runtime.InteropServices.COMException) { State.ShowError("No se pudieron leer los archivos que soltaste."); }
            finally { waiting.Complete(); }
        };
    }

    /// <summary>One at a time: each may ask for its cut.</summary>
    async void Add(IReadOnlyList<string> paths)
    {
        foreach (var path in paths) toAdd.Enqueue(path);
        if (isAdding || toAdd.Count == 0) return;
        isAdding = true;
        if (IsShown) Refresh();
        try
        {
            while (toAdd.TryDequeue(out var path)) await AddAsync(path);
        }
        finally { isAdding = false; }
        if (IsShown) Refresh();
        refresher.Ask();
    }

    async Task AddAsync(string path)
    {
        try
        {
            try { Tell(await Services.Client.SampleAddAsync(path)); }
            catch (EngineException error) when (StalkerErrors.CutDuration(error) is { } seconds)
            {
                // Away from the page there is nobody to ask.
                if (!IsShown || Root.XamlRoot is not { } root) { toAdd.Clear(); return; }
                if (await AskCutAsync(root, Path.GetFileName(path), seconds) is not { } cut) return;
                Tell(await Services.Client.SampleAddAsync(path, cut.Start, cut.Duration));
            }
        }
        catch (OperationCanceledException) { return; }
        catch (EngineException error)
        {
            State.ShowError($"«{Path.GetFileName(path)}» no se añadió: {StalkerErrors.Text(error)}");
            return;
        }
        refresher.Ask();
    }

    void Tell((Sample Sample, bool IsDuplicate) added) => Tell(added.IsDuplicate
        ? $"Ese audio ya está como «{added.Sample.Name}»: no se copió otra vez." : $"«{added.Sample.Name}» está en tus samples.");

    void Tell(string text)
    {
        var banner = Notes.Banner(BannerRole.Info, text);
        banner.CanClose = true;
        banner.Closed += (_, _) => told.IsVisible = false;
        told.Content = banner;
        told.IsVisible = true;
    }

    /// <summary>Which part of a long file is kept; null when the person leaves it.</summary>
    static async Task<(double Start, double Duration)?> AskCutAsync(XamlRoot root, string name, double total)
    {
        double start = 0, duration = Math.Min(Sample.MaximumSeconds, total);
        var summary = Notes.Muted("");
        AutomationProperties.SetLiveSetting(summary, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        void Tell() => summary.Text = $"De {Time(start)} a {Time(Math.Min(start + duration, total))}. Si el corte pasa del final, termina en el final.";
        var from = new SliderRow("Desde", 0, Math.Max(0.1, total - Sample.MinimumSeconds), 0.1, Time, value => { start = value; Tell(); });
        var length = new SliderRow("Duración", Sample.MinimumSeconds, Math.Min(Sample.MaximumSeconds, total), 0.1, Time, value => { duration = value; Tell(); });
        length.Set(duration);
        Tell();
        var words = UI.Text($"«{name}» dura {Time(total)}. Stalker guarda sólo un corte de hasta {Sample.MaximumSeconds:0} s.");
        var content = UI.Column(12, words, from.Root, length.Root, summary);
        content.Width = 440;
        var dialog = new NuDialog(root) { Title = "Elegir un corte", Content = content, PrimaryButtonText = "Añadir" };
        return await dialog.ShowSafelyAsync() == ContentDialogResult.Primary ? (start, Math.Min(duration, total - start)) : null;
    }

    /// <summary>«1:05,3».</summary>
    static string Time(double seconds)
    {
        var tenths = (long)Math.Round(Math.Max(0, seconds) * 10);
        return $"{tenths / 600}:{tenths / 10 % 60:00},{tenths % 10}";
    }

    // Changing

    void Edit(string id, Func<Sample, Sample> change, bool soon)
    {
        if ((pending.GetValueOrDefault(id) ?? library.Samples.FirstOrDefault(sample => sample.Id == id)) is not { } now) return;
        pending[id] = change(now);
        pause.Stop();
        if (soon) pause.Start();
        else Save();
        Refresh();
    }

    async void Save()
    {
        pause.Stop();
        if (isSaving) return;
        isSaving = true;
        var hasFailed = false;
        while (pending.Count > 0)
        {
            var (id, sample) = pending.First();
            try
            {
                await Services.Client.SampleUpdateAsync(id, sample.Name, sample.Mode, sample.GainDb, sample.Color);
                library = library with { Samples = library.Samples.Select(each => each.Id == id ? sample : each).ToArray() };
            }
            catch (OperationCanceledException) { hasFailed = true; }
            catch (EngineException error)
            {
                hasFailed = true;
                State.ShowError(error);
            }
            // One changed again meanwhile goes in the next turn.
            if (pending.TryGetValue(id, out var last) && (hasFailed || ReferenceEquals(last, sample))) pending.Remove(id);
        }
        isSaving = false;
        if (!IsShown) return;
        if (hasFailed) refresher.Ask();
        Refresh();
    }

    void Toggle(Sample sample)
    {
        var path = sample.Path.Length > 0 ? sample.Path : Path.Combine(library.Folder ?? "", sample.File);
        player.Toggle(sample.Id, path, sample.GainDb, loops: sample.Mode == SampleMode.Loop);
    }

    async void Remove(Sample sample)
    {
        if (Root.XamlRoot is not { } root) return;
        if (!await NuDialog.ConfirmAsync(root, "¿Quitar el sample?", $"«{sample.Name}» sale de la lista y su archivo va a la Papelera de reciclaje. El original no cambia.",
            "Quitar", destructive: true)) return;
        // Windows does not move a file that is playing.
        if (player.Playing == sample.Id) player.Stop();
        pending.Remove(sample.Id);
        add.Focus(FocusState.Programmatic);
        await AskAsync(async client =>
        {
            await client.SampleRemoveAsync(sample.Id);
            Tell($"«{sample.Name}» se quitó; el archivo está en la Papelera de reciclaje.");
        });
        refresher.Ask();
    }

    /// <summary>One sample: its name and what plays it; «Ajustar» opens the rest.</summary>
    sealed class SampleRow : Part
    {
        const string NoColor = "";

        readonly Action<Sample> toggle;
        readonly Grid lead = new() { Width = 14 };
        readonly TextField name;
        readonly TextBlock detail = Notes.Muted("");
        readonly TextBlock missing = UI.Colored("No se encuentra su archivo: lo movieron o lo borraron fuera de Stalker.", "danger", 12);
        readonly NuButton play;
        readonly NuButton reveal;
        readonly NuButton remove;
        readonly NuToggle adjust;
        readonly Holder settings;
        readonly SegmentsRow<SampleMode> mode;
        readonly SliderRow gain;
        readonly ChoiceRow<string> color;
        Sample sample = new();

        public SampleRow(string id, Action<string, Func<Sample, Sample>, bool> edit, Action<Sample> toggle, Action<Sample> remove, Action<string> reveal)
        {
            Id = id;
            this.toggle = toggle;
            name = new("Nombre del sample", text => string.IsNullOrWhiteSpace(text) ? "El sample necesita un nombre." : null,
                text => edit(id, all => all with { Name = text.Trim() }, true), width: 220, maximumLength: 100);
            play = Notes.IconButton(Glyphs.Play, "Oír", () => this.toggle(sample));
            this.reveal = Notes.IconButton(Glyphs.Folder, "Mostrar en el Explorador", () => reveal(sample.Path));
            this.remove = Notes.IconButton(Glyphs.Delete, "Quitar", () => remove(sample), destructive: true);
            adjust = UI.Toggle("Ajustar", false, () => settings!.IsVisible = adjust!.IsChecked == true);

            mode = new("Modo", chosen => edit(id, all => all with { Mode = chosen }, false),
                [(SampleMode.OneShot, "Una vez"), (SampleMode.Loop, "En bucle"), (SampleMode.Hold, "Mientras se mantiene")]);
            gain = new("Ganancia", Sample.MinimumGainDb, Sample.MaximumGainDb, 1, Decibels, value => edit(id, all => all with { GainDb = value }, true));
            color = new("Color del pad", chosen => edit(id, all => all with { Color = chosen.Length == 0 ? null : chosen }, false),
                [(NoColor, "Sin color"), .. LedColors.All.Select(each => (each.Name, each.Title))]);
            settings = new(UI.Column(8, mode.Root, gain.Root, color.Root)) { IsVisible = false };
            settings.Root.Margin = new Thickness(26, 0, 0, 0);

            Body = UI.Column(8, ListRow.Create(lead, UI.Column(2, name.Root, detail, missing), "Sample", play, adjust, this.reveal, this.remove), settings.Root);
        }

        public string Id { get; }

        /// <summary>«estéreo · 48 kHz».</summary>
        static string? Shape(Sample now) => now.Channels == 0 ? null
            : $"{(now.Channels switch { 1 => "mono", 2 => "estéreo", _ => $"{now.Channels} canales" })} · {(now.SampleRate / 1000).ToString("0.###", System.Globalization.CultureInfo.CurrentCulture)} kHz";

        static string Decibels(double value) => (value > 0 ? "+" : "") + NumberText.Format(value, 0, "dB");

        public void Set(Sample now, bool isPlaying)
        {
            sample = now;
            name.Set(now.Name);
            mode.Set(now.Mode);
            gain.Set(now.GainDb);
            var known = LedColors.Find(now.Color);
            color.Set(known?.Name ?? NoColor);
            lead.Children.Clear();
            lead.Children.Add(Swatch.Create(ControllerMap.Color(now.Color)));
            detail.Text = string.Join(" · ", new[]
            {
                Time(now.Seconds), Shape(now),
                now.Mode switch { SampleMode.Loop => "en bucle", SampleMode.Hold => "mientras se mantiene", _ => "una vez" },
                now.GainDb == 0 ? null : Decibels(now.GainDb), known?.Title.ToLowerInvariant(),
                now.Cut is { } cut ? $"corte de {cut.File}, de {Time(cut.StartS)} a {Time(cut.StartS + cut.DurationS)}" : null,
            }.OfType<string>());
            missing.Visibility = now.Missing ? Visibility.Visible : Visibility.Collapsed;
            reveal.IsEnabled = !now.Missing;
            play.IsEnabled = !now.Missing;
            ((FontIcon)play.Content).Glyph = isPlaying ? Glyphs.Stop : Glyphs.Play;
            Notes.Name(play, isPlaying ? $"Parar «{now.Name}»" : $"Oír «{now.Name}»");
            Notes.Name(reveal, $"Mostrar «{now.Name}» en el Explorador");
            Notes.Name(remove, $"Quitar «{now.Name}»");
            Notes.Name(adjust, $"Ajustar «{now.Name}»: modo, ganancia y color");
        }
    }
}
