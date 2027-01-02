using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;

namespace Devyat.Settings.Parts;

/// <summary>One of a list, in a drop-down. The list may change while it is in view.</summary>
public sealed class ChoiceRow<T> : SettingRow
{
    readonly ChoiceBox<T> choices;

    public ChoiceRow(string label, Action<T> changed, IEnumerable<(T Value, string Title)>? options = null, string? help = null, string? info = null)
        : this(label, new ComboBox { MinWidth = 180, MaxWidth = 300 }, changed, options, help, info) { }

    ChoiceRow(string label, ComboBox box, Action<T> changed, IEnumerable<(T, string)>? options, string? help, string? info)
        : base(label, box, help, info) => choices = new(box, changed, options);

    public void Set(T value) => choices.Set(value);

    /// <summary>Another list with what is chosen in it.</summary>
    public void Set(IReadOnlyList<(T Value, string Title)> list, T value) => choices.Set(list, value);
}

/// <summary>One of two to four, all in view. One tab stop; the arrows go between them.</summary>
public sealed class SegmentsRow<T> : SettingRow
{
    readonly StackPanel panel;
    readonly IReadOnlyList<T> values;

    public SegmentsRow(string label, Action<T> changed, IEnumerable<(T Value, string Title)> options, string? help = null, string? info = null)
        : this(label, new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 }, changed, options.ToArray(), help, info) { }

    SegmentsRow(string label, StackPanel panel, Action<T> changed, IReadOnlyList<(T Value, string Title)> options, string? help, string? info)
        : base(label, panel, help, info)
    {
        this.panel = panel;
        values = options.Select(option => option.Value).ToArray();
        panel.TabFocusNavigation = KeyboardNavigationMode.Once;
        panel.XYFocusKeyboardNavigation = XYFocusKeyboardNavigationMode.Enabled;
        for (var index = 0; index < options.Count; index++)
        {
            var (value, title) = options[index];
            NuToggle toggle = null!;
            toggle = UI.Toggle(title, false, () =>
            {
                // The one that is chosen stays chosen.
                var isNew = toggle.IsChecked == true;
                Set(value);
                if (isNew) changed(value);
            });
            AutomationProperties.SetName(toggle, $"{label}: {title}");
            AutomationProperties.SetPositionInSet(toggle, index + 1);
            AutomationProperties.SetSizeOfSet(toggle, options.Count);
            panel.Children.Add(toggle);
        }
    }

    public void Set(T value)
    {
        for (var index = 0; index < values.Count; index++)
            ((NuToggle)panel.Children[index]).IsChecked = EqualityComparer<T>.Default.Equals(values[index], value);
    }
}
