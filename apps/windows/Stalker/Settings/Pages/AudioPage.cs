using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Format;
using Nu9ve.Theme;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Stalker.Settings.Parts;

namespace Stalker.Settings.Pages;

/// <summary>Audio: what the computer plays, the microphone and its voice, and the meters that let the person try them.</summary>
public sealed class AudioPage : PageBase
{
    /// <summary>In the lists: every input as it comes, and the default device or no app.</summary>
    const int EveryInput = -1;
    const string None = "";

    // Audio de la computadora
    readonly SwitchRow computer;
    readonly ChoiceRow<SystemAudioScope> scope;
    readonly CheckList onlyApps;
    readonly ChoiceRow<string> exceptApp;
    readonly Holder several = new() { IsVisible = false };
    // Micrófono
    readonly SwitchRow microphone;
    readonly ChoiceRow<string> device;
    readonly ChoiceRow<int> input;
    readonly SwitchRow everyInput;
    readonly ChoiceRow<VoiceLevelMode> level;
    readonly SliderRow gain;
    readonly SliderRow target;
    readonly SwitchRow limiter;
    readonly ChoiceRow<MicrophonePurpose> purpose;
    readonly Part[] ofMicrophone;
    // Monitor
    readonly Holder blocked;
    readonly LevelMeter voice = new("Voz");
    readonly LevelMeter system = new("Computadora");
    readonly StackPanel notes = new() { Spacing = 6 };
    readonly NuButton test;
    readonly NuButton useGain;
    readonly TextBlock testResult = Notes.Muted("");
    readonly SwitchRow listen;

    readonly Part[] cards;
    IReadOnlyList<string> shownNotes = [];
    IDisposable? levels;
    DeviceAccess? access;

    public AudioPage(AppServices services) : base(services)
    {
        computer = new("Grabar lo que suena en la computadora", on => Preset.Edit(preset => preset with { SystemAudioEnabled = on }));
        scope = new("Qué se graba", chosen => Preset.Edit(preset => preset with { SystemAudioScope = chosen }),
            [(SystemAudioScope.All, "Todo lo que suena"), (SystemAudioScope.OnlyApps, "Sólo estas apps"), (SystemAudioScope.ExcludeApps, "Todo excepto una app")]);
        onlyApps = new("Apps que se graban", "No hay apps abiertas.", (id, on) => Preset.Edit(preset => preset with
        {
            SystemAudioApps = on ? [.. Without(preset, id), id] : Without(preset, id),
        }));
        exceptApp = new("App que no se graba", id => Preset.Edit(preset => preset with { SystemAudioApps = id.Length == 0 ? [] : [id] }),
            help: "En Windows sólo se puede dejar fuera una app: el sistema no admite más por grabación. Al elegirla, los sonidos de Stalker sí entran.");
        var computerCard = new SectionCard("Audio de la computadora",
            "Va dentro de screen.mp4 y además en sources/system.wav. Nunca incluye el micrófono ni, salvo con «Todo excepto una app», los sonidos de Stalker. Una app tiene que estar abierta para elegirla aquí; si después se cierra y se abre mientras grabas, se suma sola.")
            .Add(computer, scope, onlyApps, several, exceptApp);

        microphone = new("Grabar micrófono", on => Preset.Edit(preset => preset with { MicrophoneEnabled = on }));
        device = new("Dispositivo", id => Preset.Edit(preset => preset with { MicrophoneId = id.Length == 0 ? null : id }));
        input = new("Entrada", chosen => EditVoice(all => all with { Channel = chosen == EveryInput ? null : chosen }));
        everyInput = new("Respaldar todas las entradas", on => Preset.Edit(preset => preset with { BackupAllInputs = on }),
            info: "Apagado, sources/mic.wav guarda sólo la entrada elegida. Encendido, guarda cada entrada de la interfaz, por si grabas algo más en las otras; ocupa más (unos 0,35 GB por hora y entrada).");
        level = new("Nivel de voz", chosen => EditVoice(all => all with { Level = chosen }),
            [(VoiceLevelMode.Off, "Original"), (VoiceLevelMode.Manual, "Ganancia fija"), (VoiceLevelMode.Auto, "Automático al detener")]);
        gain = new("Ganancia", VoiceProcessing.MinimumGainDb, VoiceProcessing.MaximumGainDb, 0.5,
            value => (value > 0 ? "+" : "") + NumberText.Format(value, 1, "dB"), value => EditVoice(all => all with { GainDb = value }, soon: true));
        target = new("Habla objetivo", VoiceProcessing.MinimumTargetDb, VoiceProcessing.MaximumTargetDb, 1,
            value => NumberText.Format(value, 0, "dBFS"), value => EditVoice(all => all with { TargetDb = value }, soon: true));
        limiter = new("Limitador (techo −1 dBFS)", on => EditVoice(all => all with { Limiter = on }));
        purpose = new("Uso", chosen => Preset.Edit(preset => preset with { MicrophonePurpose = chosen }),
            [(MicrophonePurpose.Voice, "Voz final"), (MicrophonePurpose.SyncReference, "Referencia para sincronizar con cámara")]);
        ofMicrophone = [device, input, everyInput, level, gain, target, purpose];
        blocked = new(Notes.Banner(BannerRole.Warning,
            "Windows no deja que Stalker use el micrófono. Actívalo en Privacidad y seguridad › Micrófono, también para las aplicaciones de escritorio.",
            "Abrir Configuración de Windows", () => _ = Windows.System.Launcher.LaunchUriAsync(DeviceAccess.MicrophoneSettings))) { IsVisible = false };
        var microphoneCard = new SectionCard("Micrófono",
            "Entrada, ganancia y limitador se aplican a mic.wav, a los medidores y a la prueba; sources/mic.wav conserva la entrada sin tocar. «Automático» mide toda la toma al detener y aplica una sola ganancia para que la voz quede en el objetivo (sin bombeo). Si cambias de dispositivo a mitad, continúa en otro segmento.",
            Notes.IconButton(Glyphs.Refresh, "Actualizar micrófonos y apps", Sources.Refresh))
            .Add(blocked, microphone, device, input, everyInput, level, gain, target, limiter, purpose);

        test = UI.Button("Probar 3 s y escuchar", Test, glyph: Glyphs.Play);
        useGain = UI.Button("Usar como ganancia fija", () =>
        {
            if (State.Monitor.SuggestedGainDb is { } suggested) Preset.Edit(preset => preset.WithSuggestedGain(suggested));
        });
        testResult.IsTextSelectionEnabled = true;
        AutomationProperties.SetLiveSetting(testResult, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        listen = new("Escuchar en vivo", on => Services.Run(async client =>
        {
            await Preset.FlushAsync();
            try { await client.MonitorListenAsync(on); }
            catch
            {
                // The switch goes back to what there is.
                Refresh();
                throw;
            }
        }), "La voz procesada, con audífonos.");
        var monitorCard = new SectionCard("Monitor",
            "Apunta a que tu voz normal ronde −12 dB: «alto» de vez en cuando, sin llegar a «satura». El medidor de voz ya incluye entrada, ganancia y limitador (en automático muestra la señal sin ganancia; la prueba sí la aplica). «Escuchar en vivo» sólo corre con esta página abierta y nunca durante una grabación; usa audífonos para evitar realimentación.")
            .Add(voice, system).Add(notes).Add(test).Add(useGain).Add(testResult).Add(listen);

        cards = [computerCard, microphoneCard, monitorCard];
        Root = Under(new TwoColumns([computerCard, microphoneCard], [monitorCard]));
    }

    public override void Shown()
    {
        access = new DeviceAccess(DeviceAccess.Microphone, Services.Dispatcher, () =>
        {
            Refresh();
            MonitorSwitch.Of(Services).Restart();
        });
        base.Shown();
        Sources.Refresh();
        MonitorSwitch.Of(Services).Set(true);
        levels = Services.Levels.Subscribe(now =>
        {
            if (Services.Dispatcher.HasThreadAccess) Show(now);
            else Services.Dispatcher.TryEnqueue(() => Show(now));
        });
    }

    public override void Hidden()
    {
        levels?.Dispose();
        levels = null;
        access?.Dispose();
        access = null;
        MonitorSwitch.Of(Services).Set(false);
        base.Hidden();
        voice.Push(null);
        system.Push(null);
    }

    void Show(EngineLevels now)
    {
        if (!IsShown) return;
        voice.Push(now.Monitor?.MicrophoneDb);
        system.Push(now.Monitor?.SystemDb);
    }

    protected override bool Follows(string? property) => property is nameof(StalkerState.Monitor);

    protected override void Refresh()
    {
        var preset = Preset.Preset;
        foreach (var card in cards) card.IsEnabled = Preset.CanEdit;
        ShowComputer(preset);
        ShowMicrophone(preset);
        ShowMonitor(preset);
    }

    void ShowComputer(RecordingPreset preset)
    {
        computer.Set(preset.SystemAudioEnabled);
        scope.Set(preset.SystemAudioScope);
        scope.IsEnabled = preset.SystemAudioEnabled;
        var isOnly = preset.SystemAudioEnabled && preset.SystemAudioScope == SystemAudioScope.OnlyApps;
        var isExcept = preset.SystemAudioEnabled && preset.SystemAudioScope == SystemAudioScope.ExcludeApps;
        onlyApps.IsVisible = isOnly;
        exceptApp.IsVisible = isExcept;
        var saved = preset.SystemAudioApps;
        var apps = Sources.Current.Apps.Select(app => new ListItem(app.Id, app.Name)).ToList();
        apps.AddRange(saved.Where(id => apps.All(app => app.Id != id)).Select(id => new ListItem(id, Sources.Mode is null ? id : $"{id} · no abierta")).ToArray());
        onlyApps.Set(apps, saved);
        // A preset of the Mac may leave out several: none is chosen until the person says which.
        var isSeveral = isExcept && saved.Count > 1;
        several.IsVisible = isSeveral;
        if (isSeveral)
        {
            var message = $"Este preset deja fuera {saved.Count} apps, y así no puede grabar en Windows. Elige cuál se queda fuera.";
            if ((several.Content as NuBanner)?.Message != message) several.Content = Notes.Banner(BannerRole.Warning, message);
        }
        exceptApp.Set([(None, "Elige una app…"), .. apps.Select(app => (app.Id, app.Title))], saved.Count == 1 ? saved[0] : None);
    }

    void ShowMicrophone(RecordingPreset preset)
    {
        var processing = preset.Voice;
        microphone.Set(preset.MicrophoneEnabled);
        foreach (var part in ofMicrophone) part.IsEnabled = preset.MicrophoneEnabled;
        limiter.IsEnabled = preset.MicrophoneEnabled && processing.IsActive;

        var devices = new List<(string, string)> { (None, "Predeterminado del sistema") };
        var isThere = Sources.Current.Microphones.Any(each => each.Id == preset.MicrophoneId);
        if (preset.MicrophoneId is { } chosen && !isThere) devices.Add((chosen, Sources.Mode is null ? "Entrada guardada" : "Entrada guardada · no está conectada"));
        devices.AddRange(Sources.Current.Microphones.Select(each => (each.Id, each.InputChannels > 1 ? $"{each.Name} · {each.InputChannels} entradas" : each.Name)));
        device.Set(devices, preset.MicrophoneId ?? None);

        var channels = Sources.Current.Microphones.FirstOrDefault(each => each.Id == preset.MicrophoneId)?.InputChannels ?? 0;
        var count = Math.Min(64, Math.Max(2, Math.Max(channels, (processing.Channel ?? 0) + 1)));
        input.Set([(EveryInput, "Todas, como llegan"), .. Enumerable.Range(0, count).Select(index => (index, $"Entrada {index + 1} · mono"))],
            processing.Channel ?? EveryInput);
        everyInput.IsVisible = processing.Channel is not null;
        everyInput.Set(preset.BackupAllInputs);
        level.Set(processing.Level);
        gain.IsVisible = processing.Level == VoiceLevelMode.Manual;
        gain.Set(processing.GainDb);
        target.IsVisible = processing.Level == VoiceLevelMode.Auto;
        target.Set(processing.TargetDb);
        limiter.Set(processing.Limiter);
        purpose.Set(preset.MicrophonePurpose);
    }

    void ShowMonitor(RecordingPreset preset)
    {
        var monitor = State.Monitor;
        voice.Detail = !preset.MicrophoneEnabled ? "apagado" : preset.Voice.Level == VoiceLevelMode.Auto ? "sin auto" : "como mic.wav";
        system.Detail = preset.SystemAudioEnabled ? null : "apagado";

        // The engine says it when it opens the microphone, also where Windows does not answer to the question.
        var saysBlocked = monitor.Notes.Any(IsAboutAccess);
        blocked.IsVisible = preset.MicrophoneEnabled && (saysBlocked || access?.IsBlocked == true);
        var shown = monitor.Notes.Where(note => !IsAboutAccess(note)).ToArray();
        if (!shownNotes.SequenceEqual(shown))
        {
            shownNotes = shown;
            notes.Children.Clear();
            foreach (var note in shown) notes.Children.Add(Notes.Banner(BannerRole.Warning, note));
        }
        notes.Visibility = shown.Length == 0 ? Visibility.Collapsed : Visibility.Visible;

        test.IsEnabled = monitor is { Running: true, Testing: false };
        if (test.Content is StackPanel inside && inside.Children.OfType<TextBlock>().FirstOrDefault() is { } words)
        {
            words.Text = monitor.Testing ? "Probando…" : "Probar 3 s y escuchar";
            AutomationProperties.SetName(test, words.Text);
        }
        useGain.Visibility = monitor is { SuggestedGainDb: not null, Testing: false } ? Visibility.Visible : Visibility.Collapsed;
        testResult.Text = monitor.TestResult ?? "";
        testResult.Visibility = monitor.TestResult is null ? Visibility.Collapsed : Visibility.Visible;
        listen.Set(monitor.Listening);
        listen.IsEnabled = preset.MicrophoneEnabled && monitor.Running;
    }

    static bool IsAboutAccess(string note) => note.Contains("Privacidad y seguridad", StringComparison.Ordinal);

    void Test() => Services.Run(async client =>
    {
        // With the gain that is on the slider.
        await Preset.FlushAsync();
        await client.AudioTestAsync();
    });

    void EditVoice(Func<VoiceProcessing, VoiceProcessing> change, bool soon = false) =>
        Preset.Edit(preset => preset with { Voice = change(preset.Voice) }, soon);

    static string[] Without(RecordingPreset preset, string id) => preset.SystemAudioApps.Where(other => other != id).ToArray();
}
