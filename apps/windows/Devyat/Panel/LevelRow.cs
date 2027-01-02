using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI.Controls;

namespace Devyat.IconPanel;

/// <summary>One level while it records: its name, and the meter of the suite once something arrives.</summary>
sealed class LevelRow
{
    readonly NuLevelMeter meter;
    readonly TextBlock waiting = PanelUI.Line(TextRole.Muted, 12);

    public LevelRow(string title)
    {
        meter = new NuLevelMeter(title) { HoldsPeak = true };
        Root = UI.Column(6, UI.Columns((UI.Text(title), new GridLength(1, GridUnitType.Star)), (waiting, GridLength.Auto)), meter);
    }

    public FrameworkElement Root { get; }
    /// <summary>What to say until it is heard; null from then on.</summary>
    public string? Waiting { set => PanelUI.Write(waiting, value); }

    /// <summary>In dBFS; null while there is none.</summary>
    public void Push(double? db) => meter.Level = waiting.Text.Length > 0 ? null : db;
}
