using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Stalker.Core;

namespace Stalker.IconPanel;

/// <summary>One level while it records: its name, the bar and the file it goes to.</summary>
sealed class LevelRow
{
    readonly ProgressBar bar;
    readonly TextBlock detail = UI.Text("", TextRole.Muted, 12);
    MeterZone zone;

    public LevelRow(string title)
    {
        bar = UI.Meter(0, $"Nivel: {title}", "success");
        bar.VerticalAlignment = VerticalAlignment.Center;
        detail.TextAlignment = TextAlignment.Right;
        detail.TextWrapping = TextWrapping.NoWrap;
        var name = UI.Text(title, TextRole.Body, 13);
        name.TextWrapping = TextWrapping.NoWrap;
        Root = UI.Columns((name, new GridLength(92)), (bar, new GridLength(1, GridUnitType.Star)), (detail, new GridLength(82)));
    }

    public FrameworkElement Root { get; }
    public string Detail { set { if (detail.Text != value) detail.Text = value; } }

    /// <summary>In dBFS; null while there is none.</summary>
    public void Push(double? db)
    {
        bar.Value = MeterMath.Fill(db);
        var next = db is { } level ? MeterMath.Zone(level) : MeterZone.Good;
        if (next == zone) return;
        zone = next;
        bar.Foreground = ThemeService.Current.Brush(zone switch { MeterZone.Clipping => "danger", MeterZone.High => "warning", _ => "success" });
    }
}
