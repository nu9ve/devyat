using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Windows.UI.ViewManagement;

namespace Stalker.Overlays;

/// <summary>A grid that a screen reader finds, with its name: a plain one is only layout.</summary>
internal sealed partial class NamedGrid : Grid
{
    protected override AutomationPeer OnCreateAutomationPeer() => new FrameworkElementAutomationPeer(this);
}

/// <summary>
/// The pieces the overlays share. None has a tooltip nor a flyout: those are windows of their own, which would be seen in
/// the video; the help goes in the overlay itself and in what a screen reader reads.
/// </summary>
internal static class OverlayUi
{
    // Segoe Fluent Icons.
    public const string Record = "\uE7C8", Hourglass = "\uE823", Warning = "\uE7BA", Close = "\uE711", Person = "\uE77B",
        Microphone = "\uE720", MicrophoneOff = "\uF781", Check = "\uE73E", Minus = "\uE738";

    static readonly UISettings Settings = new();

    public static ThemeService Theme => ThemeService.Current;
    public static OverlayLook Look => new(Theme.Roles);
    /// <summary>The text size of Windows, 1 to 2.25: the windows with text grow with it.</summary>
    public static double TextScale => Settings.TextScaleFactor;

    /// <summary>A brush of a role, which follows the theme and the high contrast alive.</summary>
    public static Brush Role(string role) => Theme.Brush(role);

    /// <summary>A color of the skin that is no role; in high contrast, the role that takes its place.</summary>
    public static Brush Tint(ThemeColor color, double opacity = 1, string inHighContrast = "ink") =>
        Theme.HighContrast ? Theme.Brush(inHighContrast) : ThemeService.NewBrush(color, opacity);

    public static TextBlock Text(string text, double size, bool isStrong = false, string role = "ink")
    {
        var look = Look;
        var block = new TextBlock
        {
            Text = text, FontSize = look.BodySize(size), FontFamily = new(look.BodyFamily), Foreground = Role(role),
            FontWeight = isStrong ? FontWeights.SemiBold : FontWeights.Normal, TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center,
        };
        // A time does not dance as it counts.
        Typography.SetNumeralAlignment(block, FontNumeralAlignment.Tabular);
        return block;
    }

    public static FontIcon Icon(string glyph, double size, string role = "ink") => UI.Icon(glyph, size, role);

    public static NuSurface Surface(double radius, UIElement child, Thickness padding) =>
        new() { CustomSpec = Look.Surface(radius), Child = child, Padding = padding };

    /// <summary>A pill of an overlay: its text and its color are the skin's.</summary>
    public static NuSurface Capsule(UIElement child, Thickness padding) => Surface(Look.CapsuleRadius, child, padding);

    /// <summary>A small button that stays chosen.</summary>
    public static NuToggle Choice(object content, bool isChosen, string name, Action click)
    {
        var button = new NuToggle { Content = content, IsChecked = isChosen, Padding = new Thickness(8, 3, 8, 3), MinHeight = 24, MinWidth = 24 };
        Name(button, name);
        button.Click += (_, _) =>
        {
            // What is chosen is what the state says, not the click.
            button.IsChecked = isChosen;
            click();
        };
        return button;
    }

    /// <summary>A small button with text.</summary>
    public static NuButton Command(string text, Action click)
    {
        var button = new NuButton { Content = text, FontSize = Look.BodySize(12), Padding = new Thickness(10, 3, 10, 3), MinHeight = 26 };
        Name(button, text);
        button.Click += (_, _) => click();
        return button;
    }

    /// <summary>A button that is only its drawing.</summary>
    public static Button Bare(UIElement content, string name, Action click)
    {
        var button = new Button
        {
            Content = content, Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0),
            Padding = new Thickness(0), MinWidth = 0, MinHeight = 0,
        };
        Name(button, name);
        button.Click += (_, _) => click();
        return button;
    }

    /// <summary>The window never has the focus, so a click must not ask for it either.</summary>
    static void Name(ButtonBase button, string name)
    {
        button.AllowFocusOnInteraction = false;
        AutomationProperties.SetName(button, name);
    }

    /// <summary>A decoration: a screen reader skips it.</summary>
    public static T Silent<T>(T element) where T : UIElement
    {
        AutomationProperties.SetAccessibilityView(element, AccessibilityView.Raw);
        return element;
    }

    /// <summary>Whether a tap was on a button, which already did its part.</summary>
    public static bool IsInButton(object source, DependencyObject limit)
    {
        for (var element = source as DependencyObject; element is not null && element != limit; element = VisualTreeHelper.GetParent(element))
            if (element is ButtonBase) return true;
        return false;
    }

    /// <summary>Says something through the screen reader, without moving the focus.</summary>
    public static void Say(UIElement from, string text)
    {
        var peer = FrameworkElementAutomationPeer.FromElement(from) ?? FrameworkElementAutomationPeer.CreatePeerForElement(from);
        peer?.RaiseNotificationEvent(AutomationNotificationKind.Other, AutomationNotificationProcessing.MostRecent, text, "stalker.overlay");
    }

    public static void Place(FrameworkElement element, int row = 0, int column = 0)
    {
        Grid.SetRow(element, row);
        Grid.SetColumn(element, column);
    }
}
