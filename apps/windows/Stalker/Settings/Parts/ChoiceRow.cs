using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;

namespace Stalker.Settings.Parts;

/// <summary>One of a list, in a drop-down. The list may change while it is in view.</summary>
public sealed class ChoiceRow<T> : SettingRow
{
    readonly ComboBox box;
    IReadOnlyList<(T Value, string Title)> options = [];
    int selected = -1;
    bool isFilling;
    (IReadOnlyList<(T, string)> Options, T Value)? waiting;

    public ChoiceRow(string label, Action<T> changed, IEnumerable<(T Value, string Title)>? options = null, string? help = null, string? info = null)
        : this(label, new ComboBox { MinWidth = 180, MaxWidth = 300 }, changed, options, help, info) { }

    ChoiceRow(string label, ComboBox box, Action<T> changed, IEnumerable<(T, string)>? options, string? help, string? info)
        : base(label, box, help, info)
    {
        this.box = box;
        box.FontFamily = ThemeService.Current.UiFont;
        if (options is not null) Fill(options.ToArray());
        box.SelectionChanged += (_, _) =>
        {
            if (isFilling || box.SelectedIndex < 0 || box.SelectedIndex == selected) return;
            selected = box.SelectedIndex;
            changed(this.options[selected].Value);
        };
        // A list that changes under the pointer would choose another thing.
        box.DropDownClosed += (_, _) =>
        {
            if (waiting is not { } next) return;
            waiting = null;
            Set(next.Options, next.Value);
        };
    }

    public void Set(T value)
    {
        var index = IndexOf(value);
        selected = index;
        isFilling = true;
        box.SelectedIndex = index;
        isFilling = false;
    }

    /// <summary>Another list with what is chosen in it.</summary>
    public void Set(IReadOnlyList<(T Value, string Title)> list, T value)
    {
        waiting = null;
        if (!options.SequenceEqual(list))
        {
            if (box.IsDropDownOpen) { waiting = (list, value); return; }
            Fill(list);
        }
        Set(value);
    }

    int IndexOf(T value)
    {
        for (var index = 0; index < options.Count; index++)
            if (EqualityComparer<T>.Default.Equals(options[index].Value, value)) return index;
        return -1;
    }

    void Fill(IReadOnlyList<(T Value, string Title)> list)
    {
        options = list;
        isFilling = true;
        box.Items.Clear();
        foreach (var (_, title) in list)
        {
            var item = new ComboBoxItem { Content = title };
            // Long names of windows are cut; the whole one is in the tooltip.
            if (title.Length > 36) ToolTipService.SetToolTip(item, title);
            box.Items.Add(item);
        }
        isFilling = false;
    }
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
