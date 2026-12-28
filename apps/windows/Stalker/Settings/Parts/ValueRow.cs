using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI.Controls;

namespace Stalker.Settings.Parts;

/// <summary>Something that is only told: its label and, on the right, what it is now.</summary>
public sealed class ValueRow : SettingRow
{
    readonly TextBlock written;

    /// <param name="isExact">In the type of what is copied: a message, an id.</param>
    public ValueRow(string label, string value = "", bool isExact = false, string? info = null)
        : this(label, UI.Text("", isExact ? TextRole.Mono : TextRole.Body, isExact ? 12 : 13), value, info) { }

    ValueRow(string label, TextBlock written, string value, string? info) : base(label, written, info: info)
    {
        this.written = written;
        written.MaxWidth = 380;
        written.VerticalAlignment = VerticalAlignment.Center;
        Set(value);
    }

    public void Set(string value)
    {
        written.Text = value;
        AutomationProperties.SetName(written, $"{Label}: {value}");
    }
}
