using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Theme;
using Nu9ve.WinUI.Controls;

namespace Stalker.Settings.Parts;

/// <summary>A titled card that holds rows: the core's section header, with the ⓘ and its buttons, over a surface of the skin.</summary>
public sealed class SectionCard : Part
{
    readonly StackPanel rows = new() { Spacing = 10 };
    readonly NuSectionHeader header;

    public SectionCard(string title, string? info = null, params UIElement[] actions)
    {
        header = new NuSectionHeader { Title = title };
        var buttons = UI.Row(4, [info is null ? null : InfoButton.Create(title, info), .. actions]);
        if (buttons.Children.Count > 0) header.Actions = buttons;
        Body = UI.Column(6, header, UI.Surface(SurfaceKind.Card, rows, 14));
    }

    public string Title { get => header.Title; set => header.Title = value; }

    /// <summary>How many there are, after the title; null shows none.</summary>
    public int? Count { set => header.Count = value ?? -1; }

    /// <summary>A small ring beside the title.</summary>
    public bool IsLoading { set => header.IsLoading = value; }

    public SectionCard Add(params Part[] parts)
    {
        foreach (var part in parts) rows.Children.Add(part.Root);
        return this;
    }

    public SectionCard Add(UIElement element)
    {
        rows.Children.Add(element);
        return this;
    }
}

/// <summary>The cards of a page: the options, and beside them what they do. Narrow, one column, with the side at the end.</summary>
public sealed class TwoColumns : Part
{
    /// <summary>Under this width there is one column.</summary>
    const double Narrow = 720;

    readonly Grid grid = new() { ColumnSpacing = 20, RowSpacing = 16 };
    readonly StackPanel main = new() { Spacing = 16 };
    readonly StackPanel side = new() { Spacing = 16 };
    readonly double sideWidth;

    public TwoColumns(IEnumerable<Part> options, IEnumerable<Part> beside, double sideWidth = 300)
    {
        this.sideWidth = sideWidth;
        foreach (var part in options) main.Children.Add(part.Root);
        foreach (var part in beside) side.Children.Add(part.Root);
        grid.Children.Add(main);
        grid.Children.Add(side);
        Arrange(false);
        grid.SizeChanged += (_, e) => Arrange(e.NewSize.Width < Narrow);
        Body = grid;
    }

    bool? isNarrow;

    void Arrange(bool narrow)
    {
        if (isNarrow == narrow) return;
        isNarrow = narrow;
        grid.ColumnDefinitions.Clear();
        grid.RowDefinitions.Clear();
        if (narrow)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        }
        else
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(sideWidth) });
        }
        Grid.SetColumn(side, narrow ? 0 : 1);
        Grid.SetRow(side, narrow ? 1 : 0);
    }
}
