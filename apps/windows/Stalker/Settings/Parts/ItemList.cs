using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;

namespace Stalker.Settings.Parts;

/// <summary>A row of a list: what it is, its words and, if any, a detail after them.</summary>
public sealed record ListItem(string Id, string Title, string? Detail = null);

/// <summary>
/// A list the person adds to and takes from: each row has its button to take it away, and <see cref="AddButton"/>, for the
/// header of its card, opens what can be added.
/// </summary>
public sealed class ItemList : Part
{
    readonly StackPanel rows = new() { Spacing = 2 };
    readonly NuEmptyState empty;
    readonly string removeName;
    readonly Action<string> removed;
    readonly MenuFlyout menu = new();
    IReadOnlyList<ListItem> items = [];
    IReadOnlyList<ListItem> choices = [];

    /// <param name="removeName">What the button of a row does, before the row's words: «Dejar de excluir».</param>
    public ItemList(string emptyText, string emptyGlyph, string addName, string removeName, Action<string> added, Action<string> removed, string noChoices)
    {
        this.removeName = removeName;
        this.removed = removed;
        empty = new NuEmptyState { Message = emptyText, Glyph = emptyGlyph, Compact = true };
        AddButton = Notes.IconButton(Glyphs.Add, addName, () => { });
        AddButton.Flyout = menu;
        menu.Opening += (_, _) =>
        {
            menu.Items.Clear();
            foreach (var choice in choices)
            {
                var item = new MenuFlyoutItem { Text = choice.Title };
                item.Click += (_, _) => added(choice.Id);
                menu.Items.Add(item);
            }
            if (menu.Items.Count == 0) menu.Items.Add(new MenuFlyoutItem { Text = noChoices, IsEnabled = false });
        };
        Body = UI.Column(0, empty, rows);
    }

    public NuButton AddButton { get; }

    /// <summary>What is in the list, and what can still be added.</summary>
    public void Set(IReadOnlyList<ListItem> list, IReadOnlyList<ListItem> toAdd)
    {
        choices = toAdd;
        empty.Visibility = list.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        if (items.SequenceEqual(list) && rows.Children.Count == list.Count) return;
        items = list;
        rows.Children.Clear();
        foreach (var item in list) rows.Children.Add(Row(item));
    }

    Grid Row(ListItem item)
    {
        var title = UI.Text(item.Title);
        title.TextWrapping = TextWrapping.NoWrap;
        title.TextTrimming = TextTrimming.CharacterEllipsis;
        title.VerticalAlignment = VerticalAlignment.Center;
        ToolTipService.SetToolTip(title, item.Id);
        var detail = Notes.Muted(item.Detail ?? "");
        detail.VerticalAlignment = VerticalAlignment.Center;
        var remove = Notes.IconButton(Glyphs.Remove, $"{removeName} {item.Title}", () =>
        {
            // The row goes away with the focus in it: it stays in the list.
            AddButton.Focus(FocusState.Programmatic);
            removed(item.Id);
        }, destructive: true);
        var row = UI.Columns((title, new GridLength(1, GridUnitType.Star)), (detail, GridLength.Auto), (remove, GridLength.Auto));
        row.MinHeight = 32;
        AutomationProperties.SetName(row, item.Title);
        return row;
    }
}

/// <summary>Several of a list, each with its check. Past some rows it scrolls.</summary>
public sealed class CheckList : Part
{
    readonly StackPanel rows = new() { Spacing = 0 };
    readonly Action<string, bool> changed;
    readonly TextBlock empty;
    IReadOnlyList<ListItem> items = [];

    public CheckList(string name, string emptyText, Action<string, bool> changed)
    {
        this.changed = changed;
        empty = Notes.Muted(emptyText);
        var scroller = new ScrollViewer { Content = rows, MaxHeight = 220, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled };
        AutomationProperties.SetName(scroller, name);
        Body = UI.Column(0, empty, scroller);
    }

    public void Set(IReadOnlyList<ListItem> list, IReadOnlyCollection<string> on)
    {
        empty.Visibility = list.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        if (!items.SequenceEqual(list) || rows.Children.Count != list.Count)
        {
            items = list;
            rows.Children.Clear();
            foreach (var item in list)
            {
                var box = new CheckBox { Content = item.Title, Tag = item.Id, MinHeight = 30, FontFamily = ThemeService.Current.UiFont };
                ToolTipService.SetToolTip(box, item.Id);
                // Click, not Checked: only what the person does.
                box.Click += (_, _) => changed(item.Id, box.IsChecked == true);
                rows.Children.Add(box);
            }
        }
        foreach (var box in rows.Children.OfType<CheckBox>()) box.IsChecked = on.Contains((string)box.Tag);
    }
}

/// <summary>One of a list, all in view. One tab stop; the arrows go between them.</summary>
public sealed class RadioList : Part
{
    readonly StackPanel rows = new() { Spacing = 0 };
    readonly string name, group = Guid.NewGuid().ToString("N");
    readonly Action<string> chosen;
    IReadOnlyList<ListItem> items = [];
    string? selected;
    bool isSetting;

    public RadioList(string name, Action<string> chosen)
    {
        this.name = name;
        this.chosen = chosen;
        rows.TabFocusNavigation = Microsoft.UI.Xaml.Input.KeyboardNavigationMode.Once;
        AutomationProperties.SetName(rows, name);
        Body = rows;
    }

    public void Set(IReadOnlyList<ListItem> list, string? selected)
    {
        if (!items.SequenceEqual(list) || rows.Children.Count != list.Count)
        {
            items = list;
            rows.Children.Clear();
            foreach (var item in list)
            {
                var button = new RadioButton { Content = Words(item), Tag = item.Id, GroupName = group, MinHeight = 32, FontFamily = ThemeService.Current.UiFont };
                AutomationProperties.SetName(button, string.IsNullOrEmpty(item.Detail) ? $"{name}: {item.Title}" : $"{name}: {item.Title}, {item.Detail}");
                // The arrows choose too, and they do not click.
                button.Checked += (_, _) =>
                {
                    if (isSetting || item.Id == this.selected) return;
                    this.selected = item.Id;
                    chosen(item.Id);
                };
                rows.Children.Add(button);
            }
        }
        this.selected = selected;
        isSetting = true;
        foreach (var button in rows.Children.OfType<RadioButton>()) button.IsChecked = (string)button.Tag == selected;
        isSetting = false;
    }

    /// <summary>The detail goes under the title.</summary>
    static object Words(ListItem item)
    {
        if (string.IsNullOrEmpty(item.Detail)) return item.Title;
        var detail = Notes.Muted(item.Detail);
        detail.TextWrapping = TextWrapping.Wrap;
        return UI.Column(0, UI.Text(item.Title), detail);
    }
}
