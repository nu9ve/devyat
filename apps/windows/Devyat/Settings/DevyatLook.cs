using Nu9ve.Theme;

namespace Devyat.Settings;

/// <summary>devyat's identity (nu9ve-theme-v1 §7), as <c>DevyatTheme.swift</c>: its name, its four colors and what Apariencia offers.</summary>
static class DevyatLook
{
    public const string Name = "Девять";
    public const string SpokenName = "Dévyat', nueve en ruso";

    /// <summary>Each color with its name in the identity's script, and what the screen reader and the tooltip say.</summary>
    static readonly IReadOnlyList<AppearancePreset> presets =
    [
        new(new("krasny", "#C8102E"), "Красный", "Rojo constructivista"),
        new(new("zona", "#5E7A4A"), "Зона", "Zona (verde)"),
        new(new("sepia", "#A0784A"), "Сепия", "Sepia"),
        new(new("beton", "#8C8C88"), "Бетон", "Hormigón (gris)"),
    ];

    public static AppearanceOptions Options => new(Nu9ve.WinUI.ThemeService.Current.Defaults,
        [.. ThemeSkinInfo.All.Select(skin => AppearanceSkin.Catalog(skin, summary: skin == ThemeSkin.Gothic ? "Negro profundo y carmesí, con marco doble." : null))], presets)
    {
        Modes = [ThemeMode.System, ThemeMode.Light, ThemeMode.Dark],
        Icons = new Dictionary<AppIconStyle, string> { [AppIconStyle.Bender] = "ScreenBender", [AppIconStyle.Original] = "devyat" },
        Notes = new Dictionary<AppearanceSection, string>
        {
            [AppearanceSection.Color] = "El ícono del área de notificación no cambia: rojo al grabar, naranja con problemas.",
            [AppearanceSection.Sounds] = "Con la voz del skin. Los de una grabación suenan antes de empezar y después de terminar, nunca dentro del video. «Sonidos mientras se graba» está en Grabación.",
            [AppearanceSection.Icon] = "El de las ventanas y la barra de tareas; el área de notificación sigue igual.",
        },
    };
}
