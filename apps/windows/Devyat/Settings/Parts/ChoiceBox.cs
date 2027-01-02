using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI;

namespace Devyat.Settings.Parts;

/// <summary>The drop-down of a <see cref="ChoiceRow{T}"/>, also by itself. The list may change while it is in view.</summary>
public sealed class ChoiceBox<T>
{
    IReadOnlyList<(T Value, string Title)> options = [];
    int selected = -1;
    bool isFilling;
    (IReadOnlyList<(T, string)> Options, T Value)? waiting;

    public ChoiceBox(ComboBox box, Action<T> changed, IEnumerable<(T Value, string Title)>? options = null)
    {
        Box = box;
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

    public ComboBox Box { get; }

    public void Set(T value)
    {
        var index = IndexOf(value);
        selected = index;
        isFilling = true;
        Box.SelectedIndex = index;
        isFilling = false;
    }

    /// <summary>Another list with what is chosen in it.</summary>
    public void Set(IReadOnlyList<(T Value, string Title)> list, T value)
    {
        waiting = null;
        if (!options.SequenceEqual(list))
        {
            if (Box.IsDropDownOpen) { waiting = (list, value); return; }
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
        Box.Items.Clear();
        foreach (var (_, title) in list)
        {
            var item = new ComboBoxItem { Content = title };
            // Long names of windows are cut; the whole one is in the tooltip.
            if (title.Length > 36) ToolTipService.SetToolTip(item, title);
            Box.Items.Add(item);
        }
        isFilling = false;
    }
}
