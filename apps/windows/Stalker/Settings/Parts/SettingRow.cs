using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI.Controls;

namespace Stalker.Settings.Parts;

/// <summary>A label with its ⓘ, a control on the right and, if any, a line of help below. Narrow, the control goes under the label.</summary>
public class SettingRow : Part
{
    /// <summary>Under this width a control wider than a switch does not fit beside its label.</summary>
    const double Narrow = 360;

    readonly FrameworkElement control;
    readonly TextBlock help;
    readonly bool staysBeside;

    /// <param name="help">Always in view; the long explanation goes in <paramref name="info"/>, behind the ⓘ.</param>
    /// <param name="staysBeside">For a switch or a button: beside the label at any width.</param>
    public SettingRow(string label, FrameworkElement control, string? help = null, string? info = null, bool staysBeside = false)
    {
        Label = label;
        this.control = control;
        this.staysBeside = staysBeside;
        var title = UI.Text(label);
        // The control says it already.
        AutomationProperties.SetAccessibilityView(title, AccessibilityView.Raw);
        title.VerticalAlignment = VerticalAlignment.Center;
        var head = new Grid { ColumnSpacing = 4, VerticalAlignment = VerticalAlignment.Center };
        head.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        head.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        // The text takes what is left beside the ⓘ and wraps in it.
        var beside = info is null ? 0 : 32;
        head.SizeChanged += (_, e) => title.MaxWidth = Math.Max(60, e.NewSize.Width - beside);
        head.Children.Add(title);
        if (info is not null)
        {
            var button = InfoButton.Create(label, info);
            button.HorizontalAlignment = HorizontalAlignment.Left;
            Grid.SetColumn(button, 1);
            head.Children.Add(button);
        }
        this.help = Notes.Muted(help ?? "");
        this.help.Visibility = help is null ? Visibility.Collapsed : Visibility.Visible;
        if (AutomationProperties.GetName(control).Length == 0) AutomationProperties.SetName(control, label);
        if (help is not null) AutomationProperties.SetHelpText(control, help);

        var grid = new Grid { ColumnSpacing = 12, RowSpacing = 4, MinHeight = 32 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        for (var row = 0; row < 3; row++) grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.Children.Add(head);
        grid.Children.Add(control);
        Grid.SetRow(this.help, 2);
        Grid.SetColumnSpan(this.help, 2);
        grid.Children.Add(this.help);
        Arrange(false);
        grid.SizeChanged += (_, e) => Arrange(e.NewSize.Width < Narrow);
        Body = grid;
        WhenEnabled(isOn => head.Opacity = isOn ? 1 : 0.55);
    }

    public string Label { get; }

    /// <summary>The line below; null takes it away.</summary>
    public string? Help
    {
        get => help.Visibility == Visibility.Visible ? help.Text : null;
        set
        {
            help.Text = value ?? "";
            help.Visibility = value is null ? Visibility.Collapsed : Visibility.Visible;
            AutomationProperties.SetHelpText(control, value ?? "");
        }
    }

    void Arrange(bool narrow)
    {
        var below = narrow && !staysBeside;
        Grid.SetRow(control, below ? 1 : 0);
        Grid.SetColumn(control, below ? 0 : 1);
        Grid.SetColumnSpan(control, below ? 2 : 1);
        control.HorizontalAlignment = below ? HorizontalAlignment.Left : HorizontalAlignment.Right;
        control.VerticalAlignment = VerticalAlignment.Center;
    }
}
