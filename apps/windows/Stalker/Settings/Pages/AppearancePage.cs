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
using Nu9ve.WinUI.Controls;
using Nu9ve.WinUI.Sound;
using Stalker.Platform;
using Stalker.Settings.Parts;
using Path = System.IO.Path;

namespace Stalker.Settings.Pages;

/// <summary>
/// Apariencia: the mode, the color, the skin with its period, the sounds and the icon. Everything changes at once in all of
/// Stalker's windows. None of it is the engine's, so it works without one and while it records.
/// </summary>
public sealed class AppearancePage : ISettingsPageView
{
    readonly SegmentsRow<ThemeMode> mode;
    readonly List<(NuToggle Toggle, string Hex)> colors = [];
    readonly NuToggle other;
    readonly SliderRow hue;
    readonly SliderRow saturation;
    readonly SliderRow brightness;
    readonly Holder custom;
    readonly List<(NuToggle Toggle, ThemeSkin Skin)> skins = [];
    readonly SegmentsRow<ThemeEra> era;
    readonly SwitchRow sounds;
    readonly TextBlock silentWindows = Notes.Muted("Windows tiene el esquema de sonido «Sin sonidos» (Configuración › Sistema › Sonido › Más opciones), así que Stalker calla aunque estén encendidos aquí.");
    readonly SliderRow volume;
    readonly SliderRow interfaceLevel;
    readonly SliderRow alertsLevel;
    readonly ChoiceRow<bool> whilePlaying;
    readonly SegmentsRow<AppIconStyle> icon;
    readonly Image iconPicture = new() { Width = 56, Height = 56, HorizontalAlignment = HorizontalAlignment.Left };
    readonly NuButton restore;
    readonly TextBlock contrast = Notes.Muted("El contraste alto de Windows está activo: mandan los colores del sistema.");
    readonly Microsoft.UI.Dispatching.DispatcherQueueTimer pause;
    bool isCustomOpen;
    /// <summary>The color on the sliders, until it is applied.</summary>
    (double Hue, double Saturation, double Value)? drawn;
    SoundSettings? levels;

    public AppearancePage(AppServices services)
    {
        pause = services.Dispatcher.CreateTimer();
        pause.Interval = TimeSpan.FromMilliseconds(300);
        pause.IsRepeating = false;
        pause.Tick += (_, _) => Apply();

        mode = new("Modo", chosen => Update(all => all with { Mode = chosen }),
            [(ThemeMode.System, "Sistema"), (ThemeMode.Light, "Claro"), (ThemeMode.Dark, "Oscuro")]);

        other = UI.Toggle("Otro color", false, () => { isCustomOpen = !isCustomOpen; Refresh(); });
        hue = new("Tono", 0, 360, 1, value => NumberText.Format(value, 0, "°"), value => Draw(now => now with { Hue = value / 360 }));
        saturation = new("Saturación", 0, 100, 1, Percent, value => Draw(now => now with { Saturation = value / 100 }));
        // Not down to black, which has no tone to work out the rest from.
        brightness = new("Brillo", 15, 100, 1, Percent, value => Draw(now => now with { Value = value / 100 }));
        custom = new(UI.Column(10, hue.Root, saturation.Root, brightness.Root));
        var color = new SectionCard("Color", "Coordina fondo, superficies, controles y barra de título. El ícono del área de notificación no cambia: rojo al grabar, naranja con problemas.")
            .Add(Colors()).Add(custom).Add(contrast);

        era = new("Época", chosen => Update(all => all with { Era = chosen }), [(ThemeEra.Original, "Original"), (ThemeEra.Tinted, "Con tu color")],
            "Original es la paleta de la época, siempre clara. Con tu color, el papel y la tinta salen del color de arriba.");
        var skin = new SectionCard("Skin", "Cristal es el de todos los días. Los demás cambian la ventana completa: barra, controles y letra de títulos. Terminal es el de estilo Matrix. En Windows la ventana y sus botones siguen siendo del sistema.")
            .Add(Skins()).Add(era);

        sounds = new("Sonidos de interfaz", on => SetSounds(all => all with { Enabled = on }));
        volume = new("Volumen general", 0, 100, 1, Percent, value => SetSoon(all => all with { Volume = value / 100 }));
        interfaceLevel = new("Interfaz", 0, 100, 1, Percent, value => SetSoon(all => all.WithMix(SoundCategory.Interface, value / 100)));
        alertsLevel = new("Resultados", 0, 100, 1, Percent, value => SetSoon(all => all.WithMix(SoundCategory.Alerts, value / 100)));
        whilePlaying = new("Al reproducir o grabar", quiet => SetSounds(all => all with { QuietWhilePlaying = quiet }), [(false, "Seguir sonando"), (true, "Callar")],
            info: "Vale mientras Stalker reproduce una nota o un sample, o prueba el micrófono.");
        var sound = new SectionCard("Sonidos",
            "Suenan con la voz del skin: la burbuja de nota al entrar y al reventar, Grabar antes de empezar y la sesión guardada después de terminar (nunca dentro del video), los marcadores, y las ventanas y páginas de Configuración. «Sonidos mientras se graba» está en Grabación.")
            .Add(sounds).Add(silentWindows).Add(volume, interfaceLevel, alertsLevel, whilePlaying);

        icon = new("Ícono de la app", chosen => Update(all => all with { Icon = chosen }),
            [(AppIconStyle.Bender, AppIconStyle.Bender.Title()), (AppIconStyle.Original, AppIconStyle.Original.Title())],
            "Bender es ScreenBender, el de la suite; Original es «devyat». Cambia el de las ventanas y el de la barra de tareas; el área de notificación sigue igual.");
        AutomationProperties.SetName(iconPicture, "Ícono elegido");
        var iconCard = new SectionCard("Ícono").Add(icon).Add(iconPicture);

        restore = UI.Button($"Restaurar «{StalkerLook.Name}»", () => ThemeService.Current.Reset());
        Root = UI.Column(16, Identity(), new SectionCard("Modo").Add(mode).Root, color.Root, skin.Root, sound.Root, iconCard.Root, restore);
    }

    static ThemePreferences Choice => ThemeService.Current.Preferences;

    public FrameworkElement Root { get; }

    public void Shown()
    {
        ThemeService.Current.Changed += OnTheme;
        Sounds.Changed += Refresh;
        silentWindows.Visibility = SoundSystem.SystemEffects() ? Visibility.Collapsed : Visibility.Visible;
        Refresh();
    }

    public void Hidden()
    {
        // What was left on a slider counts, and it is applied before the page stops listening: it may be about to go away.
        ThemeService.Current.Changed -= OnTheme;
        Sounds.Changed -= Refresh;
        Apply();
    }

    void OnTheme(bool skinChanged)
    {
        // With another skin the window makes the page again.
        if (!skinChanged) Refresh();
    }

    void Refresh()
    {
        var choice = Choice;
        var theme = ThemeService.Current;
        mode.Set(choice.Mode);
        var forced = choice.Skin.ForcedDark(choice.Era);
        mode.IsEnabled = forced is null;
        mode.Help = forced is not { } dark ? null : $"{choice.Skin.Name()} siempre es {(dark ? "oscuro" : "claro")}; tu modo vuelve al elegir otro skin.";

        var hex = choice.Seed.ToHex();
        foreach (var (toggle, value) in colors) toggle.IsChecked = value == hex;
        var isOther = colors.All(each => each.Hex != hex);
        other.IsChecked = isOther;
        custom.IsVisible = isCustomOpen || isOther;
        if (drawn is null)
        {
            var (h, s, v) = choice.Seed.Hsv;
            hue.Set(h * 360);
            saturation.Set(s * 100);
            brightness.Set(v * 100);
        }
        contrast.Visibility = theme.HighContrast ? Visibility.Visible : Visibility.Collapsed;

        foreach (var (toggle, skin) in skins)
        {
            toggle.IsChecked = choice.Skin == skin && choice.AppSkin is null;
            toggle.Content = Card(skin);
        }
        era.IsVisible = choice.Skin.HasEra();
        era.Set(choice.Era);

        var sound = levels ?? Sounds.Settings;
        sounds.Set(sound.Enabled);
        foreach (var part in (Part[])[volume, interfaceLevel, alertsLevel, whilePlaying]) part.IsEnabled = sound.Enabled;
        volume.Set(sound.Volume * 100);
        interfaceLevel.Set(sound.LevelOf(SoundCategory.Interface) * 100);
        alertsLevel.Set(sound.LevelOf(SoundCategory.Alerts) * 100);
        whilePlaying.Set(sound.QuietWhilePlaying);

        icon.Set(choice.Icon);
        var picture = Path.Combine(AppContext.BaseDirectory, "Assets", "icons", choice.Icon.Id(), "icon-1024.png");
        iconPicture.Source = File.Exists(picture) ? new BitmapImage(new Uri(picture)) { DecodePixelWidth = 112 } : null;
        iconPicture.Visibility = iconPicture.Source is null ? Visibility.Collapsed : Visibility.Visible;
        restore.IsEnabled = choice != theme.Defaults;
    }

    static void Update(Func<ThemePreferences, ThemePreferences> change) => ThemeService.Current.Update(change(Choice));

    static string Percent(double value) => NumberText.Format(value, 0, "%");

    // The identity

    /// <summary>The name in its script with the constructivist diagonal, the one ornament.</summary>
    static StackPanel Identity()
    {
        var theme = ThemeService.Current;
        var name = UI.Text(StalkerLook.Name, TextRole.Display, 30);
        name.Foreground = theme.Brush("accentText");
        AutomationProperties.SetName(name, StalkerLook.SpokenName);
        AutomationProperties.SetHeadingLevel(name, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        var words = UI.Text("«nueve» en ruso · la identidad de Stalker", TextRole.Muted);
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

    // The color

    Grid Colors()
    {
        // As many in a row as fit.
        var grid = new Grid();
        var wrap = new VariableSizedWrapGrid { Orientation = Orientation.Horizontal, ItemWidth = 118, ItemHeight = 40 };
        AutomationProperties.SetName(wrap, "Color");
        foreach (var (preset, name, label) in StalkerLook.Presets)
        {
            var swatch = new Border
            {
                Width = 16, Height = 16, CornerRadius = new CornerRadius(3), Background = ThemeService.NewBrush(preset.Color),
                BorderBrush = ThemeService.Current.Brush("line"), BorderThickness = new Thickness(1),
            };
            var toggle = UI.Toggle(label, false, () =>
            {
                Forget();
                isCustomOpen = false;
                Update(all => all with { Base = preset.Hex });
                // Pressed again, it stays chosen.
                Refresh();
            });
            toggle.Content = UI.Row(6, swatch, new TextBlock { Text = name });
            toggle.HorizontalAlignment = HorizontalAlignment.Left;
            ToolTipService.SetToolTip(toggle, $"{label} · {preset.Hex}");
            colors.Add((toggle, preset.Hex));
            wrap.Children.Add(toggle);
        }
        other.HorizontalAlignment = HorizontalAlignment.Left;
        wrap.Children.Add(other);
        grid.Children.Add(wrap);
        return grid;
    }

    /// <summary>A step of a slider of the color: the whole app takes it when the slider rests.</summary>
    void Draw(Func<(double Hue, double Saturation, double Value), (double Hue, double Saturation, double Value)> change)
    {
        drawn = change(drawn ?? Choice.Seed.Hsv);
        pause.Stop();
        pause.Start();
    }

    // The skins

    VariableSizedWrapGrid Skins()
    {
        var cards = new VariableSizedWrapGrid { Orientation = Orientation.Horizontal, ItemWidth = 176 };
        AutomationProperties.SetName(cards, "Skin");
        foreach (var skin in ThemeSkinInfo.All)
        {
            var toggle = new NuToggle
            {
                Card = true, Padding = new Thickness(4), Margin = new Thickness(0, 0, 10, 10), HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
            };
            AutomationProperties.SetName(toggle, $"{skin.Name()}. {StalkerLook.Summary(skin)}");
            toggle.Click += (_, _) =>
            {
                toggle.IsChecked = true;
                if (Choice.Skin != skin || Choice.AppSkin is not null) Update(all => all.WithSkin(skin));
            };
            skins.Add((toggle, skin));
            cards.Children.Add(toggle);
        }
        return cards;
    }

    /// <summary>The skin drawn with its own colors, for the color and the mode there are now.</summary>
    static Border Card(ThemeSkin skin)
    {
        var choice = Choice.WithSkin(skin);
        var roles = choice.Roles(ThemeService.Current.SystemDark);
        Brush strip = ThemeService.NewBrush(roles.Surface);
        if (skin == ThemeSkin.Win9x)
        {
            var (start, end) = roles.Win9xCaption();
            strip = new LinearGradientBrush
            {
                StartPoint = new(0, 0.5), EndPoint = new(1, 0.5),
                GradientStops = { new GradientStop { Color = ThemeService.Color(start) }, new GradientStop { Color = ThemeService.Color(end), Offset = 1 } },
            };
        }
        var line = ThemeService.NewBrush(roles.Line, roles.LineOpacity);
        var isChosen = Choice.Skin == skin && Choice.AppSkin is null;
        var title = new TextBlock { Text = skin.Name(), FontFamily = new FontFamily(skin.DisplayFamily()), FontSize = 15, Foreground = ThemeService.NewBrush(roles.Ink) };
        // Which one it is, also without the color of its frame.
        var check = new FontIcon
        {
            Glyph = Glyphs.Check, FontSize = 12, Foreground = ThemeService.NewBrush(roles.AccentText), FontFamily = new FontFamily("Segoe Fluent Icons, Segoe MDL2 Assets"),
            Visibility = isChosen ? Visibility.Visible : Visibility.Collapsed,
        };
        var body = UI.Column(4, UI.Columns((title, new GridLength(1, GridUnitType.Star)), (check, GridLength.Auto)),
            new TextBlock
            {
                Text = StalkerLook.Summary(skin), FontSize = 11, Height = 48, TextWrapping = TextWrapping.Wrap, Foreground = ThemeService.NewBrush(roles.Muted),
                FontFamily = new FontFamily(skin.UiFamily()),
            },
            new Border
            {
                Height = 14, Width = 60, HorizontalAlignment = HorizontalAlignment.Left, Background = ThemeService.NewBrush(roles.Accent),
                CornerRadius = new CornerRadius(Math.Min(7, skin.ControlRadius())),
            });
        body.Padding = new Thickness(10, 8, 10, 10);
        return Notes.Silent(new Border
        {
            Background = ThemeService.NewBrush(roles.Canvas), BorderBrush = line, BorderThickness = new Thickness(Math.Max(1, skin.LineWidth())),
            CornerRadius = new CornerRadius(skin.PanelRadius()),
            Child = UI.Column(0, new Border { Height = 16, Background = strip, BorderBrush = line, BorderThickness = new Thickness(0, 0, 0, 1) }, body),
        });
    }

    // The sounds

    void SetSounds(Func<SoundSettings, SoundSettings> change)
    {
        var next = change(levels ?? Sounds.Settings);
        levels = null;
        Sounds.Settings = next;
    }

    void SetSoon(Func<SoundSettings, SoundSettings> change)
    {
        levels = change(levels ?? Sounds.Settings);
        pause.Stop();
        pause.Start();
    }

    /// <summary>What is on the sliders.</summary>
    void Apply()
    {
        pause.Stop();
        if (levels is { } next)
        {
            levels = null;
            Sounds.Settings = next;
        }
        if (drawn is not { } color) return;
        drawn = null;
        var hex = ThemeColor.FromHsv(color.Hue % 1, color.Saturation, color.Value).ToHex();
        if (hex != Choice.Base) Update(all => all with { Base = hex });
    }

    void Forget()
    {
        drawn = null;
        if (levels is null) pause.Stop();
    }
}
