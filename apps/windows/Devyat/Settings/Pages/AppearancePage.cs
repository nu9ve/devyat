using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Shapes;
using Nu9ve.Format;
using Nu9ve.Sound;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Appearance;
using Nu9ve.WinUI.Controls;
using Nu9ve.WinUI.Sound;
using Devyat.Platform;
using Devyat.Settings.Parts;
using Path = System.IO.Path;

namespace Devyat.Settings.Pages;

/// <summary>
/// Apariencia: the suite's page (<see cref="NuAppearancePage"/>) with what devyat offers, and its sounds. Everything changes at
/// once in all of devyat's windows. None of it is the engine's, so it works without one and while it records.
/// </summary>
public sealed class AppearancePage : ISettingsPageView
{
    readonly Microsoft.UI.Dispatching.DispatcherQueueTimer pause;
    SoundRows? rows;
    /// <summary>What is on the sliders of the sound, until they rest.</summary>
    SoundSettings? levels;

    public AppearancePage(AppServices services)
    {
        pause = services.Dispatcher.CreateTimer();
        pause.Interval = TimeSpan.FromMilliseconds(300);
        pause.IsRepeating = false;
        pause.Tick += (_, _) => Apply();
        var page = new NuAppearancePage(DevyatLook.Options) { IconImage = Picture, SoundsSection = MakeSounds };
        Root = UI.Column(16, Identity(), page);
    }

    public FrameworkElement Root { get; }

    public void Shown()
    {
        Sounds.Changed += Refresh;
        Refresh();
    }

    public void Hidden()
    {
        Sounds.Changed -= Refresh;
        // What was left on a slider counts.
        Apply();
    }

    static BitmapImage? Picture(AppIconStyle style)
    {
        var picture = Path.Combine(AppContext.BaseDirectory, "Assets", "icons", style.Id(), "icon-1024.png");
        return File.Exists(picture) ? new BitmapImage(new Uri(picture)) { DecodePixelWidth = 112 } : null;
    }

    /// <summary>The name in its script with the constructivist diagonal, the one ornament.</summary>
    static StackPanel Identity()
    {
        var theme = ThemeService.Current;
        var name = UI.Text(DevyatLook.Name, TextRole.Display, 30);
        name.Foreground = theme.Brush("accentText");
        AutomationProperties.SetName(name, DevyatLook.SpokenName);
        AutomationProperties.SetHeadingLevel(name, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        var words = UI.Text("«nueve» en ruso · de ahí el nombre devyat", TextRole.Muted);
        words.VerticalAlignment = VerticalAlignment.Bottom;
        words.Margin = new Thickness(0, 0, 0, 5);
        var line = UI.Row(10, name);
        line.Children.Add(words);
        var diagonal = new Polygon
        {
            Fill = theme.Brush("accent"), HorizontalAlignment = HorizontalAlignment.Left,
            Points = new PointCollection { new(8, 0), new(120, 0), new(112, 4), new(0, 4) },
        };
        return UI.Column(2, line, Notes.Silent(diagonal));
    }

    // The sounds

    sealed record SoundRows(SwitchRow On, SliderRow Volume, SliderRow Interface, SliderRow Alerts, ChoiceRow<bool> WhilePlaying);

    /// <summary>The page asks for them again each time it is drawn.</summary>
    StackPanel MakeSounds()
    {
        static string Percent(double value) => NumberText.Format(value, 0, "%");
        rows = new(
            new("Sonidos de interfaz", on => Set(all => all with { Enabled = on })),
            new("Volumen general", 0, 100, 1, Percent, value => SetSoon(all => all with { Volume = value / 100 })),
            new("Interfaz", 0, 100, 1, Percent, value => SetSoon(all => all.WithMix(SoundCategory.Interface, value / 100))),
            new("Resultados", 0, 100, 1, Percent, value => SetSoon(all => all.WithMix(SoundCategory.Alerts, value / 100))),
            new("Al reproducir o grabar", quiet => Set(all => all with { QuietWhilePlaying = quiet }), [(false, "Seguir sonando"), (true, "Callar")],
                info: "Vale mientras devyat reproduce una nota o un sample, o prueba el micrófono."));
        Refresh();
        return UI.Column(10, rows.On.Root,
            SoundSystem.SystemEffects() ? null : Notes.Muted("Windows tiene el esquema de sonido «Sin sonidos» (Configuración › Sistema › Sonido › Más opciones), así que devyat calla aunque estén encendidos aquí."),
            rows.Volume.Root, rows.Interface.Root, rows.Alerts.Root, rows.WhilePlaying.Root);
    }

    void Refresh()
    {
        if (rows is not { } all) return;
        var now = levels ?? Sounds.Settings;
        all.On.Set(now.Enabled);
        foreach (var part in (Part[])[all.Volume, all.Interface, all.Alerts, all.WhilePlaying]) part.IsEnabled = now.Enabled;
        all.Volume.Set(now.Volume * 100);
        all.Interface.Set(now.LevelOf(SoundCategory.Interface) * 100);
        all.Alerts.Set(now.LevelOf(SoundCategory.Alerts) * 100);
        all.WhilePlaying.Set(now.QuietWhilePlaying);
    }

    void Set(Func<SoundSettings, SoundSettings> change)
    {
        var next = change(levels ?? Sounds.Settings);
        levels = null;
        Sounds.Change(_ => next);
    }

    void SetSoon(Func<SoundSettings, SoundSettings> change)
    {
        levels = change(levels ?? Sounds.Settings);
        pause.Stop();
        pause.Start();
    }

    void Apply()
    {
        pause.Stop();
        if (levels is null) return;
        Set(all => all);
    }
}
