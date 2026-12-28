using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;

namespace Stalker.Settings.Parts;

/// <summary>The ⓘ beside a label: a click, Enter or Space opens its text, and the screen reader has it as help.</summary>
public static class InfoButton
{
    public static Button Create(string subject, string text)
    {
        var theme = ThemeService.Current;
        var button = new Button
        {
            Content = UI.Icon(Glyphs.Info, 14, "muted"), Padding = new Thickness(4), MinWidth = 24, MinHeight = 24, BorderThickness = new Thickness(0),
            Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent), VerticalAlignment = VerticalAlignment.Center,
            FocusVisualPrimaryBrush = theme.Brush("ink"), FocusVisualSecondaryBrush = theme.Brush("canvas"),
        };
        AutomationProperties.SetName(button, $"Información: {subject}");
        AutomationProperties.SetHelpText(button, text);
        ToolTipService.SetToolTip(button, "Información");
        button.Click += (_, _) => Open(button, text);
        return button;
    }

    static void Open(Button button, string text)
    {
        // Made each time: the skin may be another.
        var theme = ThemeService.Current;
        var body = UI.Text(text, TextRole.Body, 13);
        body.IsTextSelectionEnabled = true;
        var style = new Style(typeof(FlyoutPresenter));
        style.Setters.Add(new Setter(FrameworkElement.MaxWidthProperty, 380d));
        style.Setters.Add(new Setter(FrameworkElement.RequestedThemeProperty, theme.ElementTheme));
        style.Setters.Add(new Setter(Control.PaddingProperty, new Thickness(14, 10, 14, 12)));
        style.Setters.Add(new Setter(Control.BackgroundProperty, theme.Brush("surface")));
        style.Setters.Add(new Setter(Control.BorderBrushProperty, theme.Brush("line")));
        style.Setters.Add(new Setter(Control.CornerRadiusProperty, new CornerRadius(theme.Roles.Skin.PanelRadius())));
        var flyout = new Flyout { Content = body, FlyoutPresenterStyle = style };
        flyout.ShowAt(button, new FlyoutShowOptions { Placement = FlyoutPlacementMode.Bottom });
    }
}
