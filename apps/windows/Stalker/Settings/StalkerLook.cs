using Nu9ve.Theme;

namespace Stalker.Settings;

/// <summary>Stalker's identity (nu9ve-theme-v1 §7), as <c>StalkerTheme.swift</c>: its name and its four colors.</summary>
static class StalkerLook
{
    public const string Name = "Девять";
    public const string SpokenName = "Dévyat', nueve en ruso";

    /// <summary>The color, its name in the identity's script, and what the screen reader and the tooltip say.</summary>
    public static IReadOnlyList<(ThemePreset Preset, string Name, string Label)> Presets { get; } =
    [
        (new("krasny", "#C8102E"), "Красный", "Rojo constructivista"),
        (new("zona", "#5E7A4A"), "Зона", "Zona (verde)"),
        (new("sepia", "#A0784A"), "Сепия", "Sepia"),
        (new("beton", "#8C8C88"), "Бетон", "Hormigón (gris)"),
    ];

    /// <summary>What each skin is, in a line.</summary>
    public static string Summary(ThemeSkin skin) => skin switch
    {
        ThemeSkin.Glass => "Nativo y tranquilo. El de todos los días.",
        ThemeSkin.Terminal => "Fósforo sobre negro, letra monoespaciada y líneas de monitor.",
        ThemeSkin.ClassicMac => "Un bit, rayas en la barra y el anillo del botón por defecto.",
        ThemeSkin.Win9x => "Biseles, barra de título con degradado y Tahoma.",
        _ => "Negro profundo y carmesí, con marco doble.",
    };
}
