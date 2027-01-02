using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Format;
using Nu9ve.WinUI.Controls;

namespace Devyat.Settings.Parts;

/// <summary>The suite's meter with its peak written, and a word when it is high, so nothing is said only with a color.</summary>
public sealed class LevelMeter : Part
{
    static readonly TimeSpan Hold = TimeSpan.FromSeconds(1.5);

    readonly NuLevelMeter meter;
    readonly TextBlock written;
    readonly TextBlock detail;
    double? peakDb;
    DateTime peakAt;

    public LevelMeter(string title)
    {
        meter = new NuLevelMeter(title) { HoldsPeak = true, Thickness = 8 };
        var name = UI.Text(title, TextRole.Body, 13);
        detail = Notes.Muted("");
        written = UI.Text("—", TextRole.Mono, 12);
        written.IsTextSelectionEnabled = false;
        written.TextAlignment = TextAlignment.Right;
        written.HorizontalAlignment = HorizontalAlignment.Right;
        AutomationProperties.SetName(written, $"{title}: sin señal");
        Title = title;
        var head = UI.Columns((UI.Row(6, name, detail), new GridLength(1, GridUnitType.Star)), (written, GridLength.Auto));
        Body = UI.Column(4, head, meter);
    }

    string Title { get; }

    /// <summary>Beside the name: «apagado», «como mic.wav».</summary>
    public string? Detail { set => detail.Text = value ?? ""; }

    /// <summary>The peak since the last one, in dBFS; null when it does not run.</summary>
    public void Push(double? db)
    {
        meter.Level = db;
        var now = DateTime.UtcNow;
        if (db is null) peakDb = null;
        else if (peakDb is null || db >= peakDb || now - peakAt > Hold) (peakDb, peakAt) = (db, now);
        Write();
    }

    void Write()
    {
        var scale = meter.LevelScale;
        var words = peakDb is not { } db ? "—"
            : db <= scale.Floor ? "silencio"
            : NumberText.Format(db, 0, "dB") + scale.Zone(db) switch { LevelZone.Hot => " · satura", LevelZone.Warm => " · alto", _ => "" };
        if (written.Text == words) return;
        written.Text = words;
        AutomationProperties.SetName(written, $"{Title}: {(words == "—" ? "sin señal" : words)}");
    }
}
