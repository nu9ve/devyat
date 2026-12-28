using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Nu9ve.Format;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Stalker.Core;

namespace Stalker.Settings.Parts;

/// <summary>
/// A level from −60 to 0 dBFS. The bar falls slowly, a mark holds the peak a second and a half, and the peak is written with
/// a word when it is high, so nothing is said only with a color.
/// </summary>
public sealed class LevelMeter : Part
{
    /// <summary>Of the bar, in each of the 15 levels a second.</summary>
    const double Fall = 0.03;
    static readonly TimeSpan Hold = TimeSpan.FromSeconds(1.5);

    readonly Grid track;
    readonly Border fill;
    readonly Border mark;
    readonly TextBlock written;
    readonly TextBlock detail;
    double shown;
    double? peakDb;
    DateTime peakAt;

    public LevelMeter(string title)
    {
        var theme = ThemeService.Current;
        var radius = Math.Min(4, theme.Roles.Skin.ControlRadius());
        fill = new Border { HorizontalAlignment = HorizontalAlignment.Left, Width = 0, CornerRadius = new CornerRadius(radius) };
        mark = new Border { HorizontalAlignment = HorizontalAlignment.Left, Width = 2, Background = theme.Brush("ink"), Visibility = Visibility.Collapsed };
        track = new Grid
        {
            Height = 10, Background = theme.Brush("raised"), BorderBrush = theme.Brush("line"), BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(radius), VerticalAlignment = VerticalAlignment.Center,
        };
        track.Children.Add(fill);
        track.Children.Add(mark);
        track.SizeChanged += (_, _) => Draw();
        var name = UI.Text(title, TextRole.Body, 13);
        detail = Notes.Muted("");
        written = UI.Text("—", TextRole.Mono, 12);
        written.IsTextSelectionEnabled = false;
        written.TextAlignment = TextAlignment.Right;
        written.HorizontalAlignment = HorizontalAlignment.Right;
        AutomationProperties.SetName(written, $"{title}: sin señal");
        Title = title;
        var head = UI.Columns((UI.Row(6, name, detail), new GridLength(1, GridUnitType.Star)), (written, GridLength.Auto));
        Body = UI.Column(4, head, track);
        Paint();
    }

    string Title { get; }

    /// <summary>Beside the name: «apagado», «como mic.wav».</summary>
    public string? Detail { set => detail.Text = value ?? ""; }

    /// <summary>The peak since the last one, in dBFS; null when it does not run.</summary>
    public void Push(double? db)
    {
        var now = DateTime.UtcNow;
        shown = db is null ? 0 : Math.Max(MeterMath.Fill(db), shown - Fall);
        if (db is null) peakDb = null;
        else if (peakDb is null || db >= peakDb || now - peakAt > Hold) { peakDb = db; peakAt = now; }
        Paint();
        Draw();
    }

    void Draw()
    {
        var width = Math.Max(0, track.ActualWidth - 2);
        fill.Width = width * shown;
        mark.Visibility = MeterMath.Fill(peakDb) > 0 ? Visibility.Visible : Visibility.Collapsed;
        mark.Margin = new Thickness(Math.Max(0, width * MeterMath.Fill(peakDb) - 2), 0, 0, 0);
    }

    void Paint()
    {
        var zone = peakDb is { } level ? MeterMath.Zone(level) : MeterZone.Good;
        fill.Background = ThemeService.Current.Brush(zone switch { MeterZone.Clipping => "danger", MeterZone.High => "warning", _ => "success" });
        var words = peakDb is not { } db ? "—"
            : MeterMath.Fill(db) <= 0 ? "silencio"
            : NumberText.Format(db, 0, "dB") + zone switch { MeterZone.Clipping => " · satura", MeterZone.High => " · alto", _ => "" };
        if (written.Text == words) return;
        written.Text = words;
        AutomationProperties.SetName(written, $"{Title}: {(words == "—" ? "sin señal" : words)}");
    }
}
