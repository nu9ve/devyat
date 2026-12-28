using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;

namespace Stalker.Settings.Parts;

/// <summary>
/// The rows of a list the engine gives, each made from its item. One that is the same keeps its controls; one that is made
/// again keeps the keyboard where it was.
/// </summary>
public sealed class RowList<T> : Part where T : notnull
{
    readonly StackPanel rows = new() { Spacing = 6 };
    readonly Func<T, string> key;
    readonly Func<T, FrameworkElement> make;
    readonly NuEmptyState? empty;
    List<(string Key, T Item, FrameworkElement Element)> shown = [];

    /// <param name="key">What makes it the same row, though it says something else.</param>
    public RowList(Func<T, string> key, Func<T, FrameworkElement> make, string? emptyText = null, string? emptyGlyph = null)
    {
        this.key = key;
        this.make = make;
        if (emptyText is not null) empty = new NuEmptyState { Message = emptyText, Glyph = emptyGlyph ?? Glyphs.Info, Compact = true };
        Body = UI.Column(0, empty, rows);
    }

    public void Set(IReadOnlyList<T> items)
    {
        if (empty is not null) empty.Visibility = items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        var focused = rows.XamlRoot is { } root ? FocusManager.GetFocusedElement(root) as Control : null;
        var before = shown.DistinctBy(row => row.Key).ToDictionary(row => row.Key);
        var next = new List<(string Key, T Item, FrameworkElement Element)>(items.Count);
        foreach (var item in items)
        {
            var id = key(item);
            var isKnown = before.Remove(id, out var old);
            if (isKnown && EqualityComparer<T>.Default.Equals(old.Item, item)) { next.Add(old); continue; }
            var element = make(item);
            if (isKnown && focused is not null && Controls(old.Element).IndexOf(focused) is >= 0 and var place) Focus(element, place, focused.FocusState);
            next.Add((id, item, element));
        }
        shown = next;
        var kept = next.Select(row => (UIElement)row.Element).ToHashSet();
        foreach (var gone in rows.Children.Where(child => !kept.Contains(child)).ToArray()) rows.Children.Remove(gone);
        for (var index = 0; index < next.Count; index++)
        {
            var element = next[index].Element;
            if (index < rows.Children.Count && ReferenceEquals(rows.Children[index], element)) continue;
            // It was further down.
            rows.Children.Remove(element);
            rows.Children.Insert(index, element);
        }
    }

    static void Focus(FrameworkElement row, int place, FocusState state)
    {
        row.Loaded += Restore;
        void Restore(object sender, RoutedEventArgs e)
        {
            row.Loaded -= Restore;
            // Its buttons have what they are made of a moment after.
            row.DispatcherQueue.TryEnqueue(DispatcherQueuePriority.Low, () =>
            {
                var controls = Controls(row);
                if (controls.Count > 0) controls[Math.Min(place, controls.Count - 1)].Focus(state == FocusState.Unfocused ? FocusState.Programmatic : state);
            });
        }
    }

    static List<Control> Controls(DependencyObject parent)
    {
        var found = new List<Control>();
        for (var index = 0; index < VisualTreeHelper.GetChildrenCount(parent); index++)
        {
            var child = VisualTreeHelper.GetChild(parent, index);
            if (child is Control { IsTabStop: true, IsEnabled: true } control) found.Add(control);
            else found.AddRange(Controls(child));
        }
        return found;
    }
}

/// <summary>One row of a list: its words over a detail, something before them, and its buttons at the end.</summary>
public static class ListRow
{
    /// <param name="lead">A color or a picture that the detail also says in words.</param>
    public static Grid Create(UIElement? lead, string title, string? detail, params UIElement?[] actions) =>
        Create(lead, UI.Column(1, Title(title), string.IsNullOrEmpty(detail) ? null : Notes.Muted(detail)), title, actions);

    /// <param name="name">Of the row, for the screen reader.</param>
    public static Grid Create(UIElement? lead, FrameworkElement words, string name, params UIElement?[] actions)
    {
        words.VerticalAlignment = VerticalAlignment.Center;
        if (lead is FrameworkElement first) first.VerticalAlignment = VerticalAlignment.Center;
        var buttons = UI.Row(4, actions);
        buttons.VerticalAlignment = VerticalAlignment.Center;
        var row = lead is null
            ? UI.Columns((words, new GridLength(1, GridUnitType.Star)), (buttons, GridLength.Auto))
            : UI.Columns((lead, GridLength.Auto), (words, new GridLength(1, GridUnitType.Star)), (buttons, GridLength.Auto));
        row.MinHeight = 36;
        AutomationProperties.SetName(row, name);
        return row;
    }

    /// <summary>In one line; the whole of it is in the tooltip.</summary>
    public static TextBlock Title(string text)
    {
        var title = UI.Text(text);
        title.TextWrapping = TextWrapping.NoWrap;
        title.TextTrimming = TextTrimming.CharacterEllipsis;
        ToolTipService.SetToolTip(title, text);
        return title;
    }
}

/// <summary>A small circle with a color that is data: of a light, of a pad. Something beside it says the same in words.</summary>
public static class Swatch
{
    /// <param name="color">Null, none: it is left empty.</param>
    public static Ellipse Create(ThemeColor? color, double size = 12) => Notes.Silent(new Ellipse
    {
        Width = size, Height = size, Stroke = ThemeService.Current.Brush("line"), StrokeThickness = 1,
        Fill = color is { } known ? ThemeService.NewBrush(known) : null,
    });
}
