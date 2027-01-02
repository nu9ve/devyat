using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Devyat.Core;
using Devyat.Platform;
using Devyat.Settings;

namespace Devyat.IconPanel;

/// <summary>A button as wide as the panel, with its shortcut at the end.</summary>
sealed class PanelButton
{
    readonly TextBlock words = new() { HorizontalAlignment = HorizontalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
    readonly TextBlock keys = new() { HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center, FontSize = 12, Opacity = 0.75 };

    /// <summary>What the shortcut takes at the end.</summary>
    const double KeysRoom = 84;

    /// <param name="isMain">The one big button of a face.</param>
    public PanelButton(string title, Action run, bool isMain = false)
    {
        AutomationProperties.SetAccessibilityView(keys, AccessibilityView.Raw);
        if (isMain) words.FontSize = 16;
        var content = new Grid { Children = { words, keys } };
        content.SizeChanged += (_, e) => Fit(e.NewSize.Width);
        Root = new NuButton
        {
            Prominent = isMain, Content = content,
            HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };
        if (isMain) Root.MinHeight = 44;
        Root.Click += (_, _) => run();
        Title = title;
    }

    public NuButton Root { get; }

    public string Title
    {
        set
        {
            if (words.Text == value) return;
            words.Text = value;
            Fit(((Grid)Root.Content).ActualWidth);
            AutomationProperties.SetName(Root, value);
        }
    }

    /// <summary>Null, when Windows did not give the shortcut.</summary>
    public string? Keys
    {
        set
        {
            if (keys.Text == (value ?? "")) return;
            keys.Text = value ?? "";
            Fit(((Grid)Root.Content).ActualWidth);
            AutomationProperties.SetAcceleratorKey(Root, value ?? "");
        }
    }

    /// <summary>The title is centered in the button; a long one moves to the start before it is cut.</summary>
    void Fit(double width)
    {
        if (keys.Text.Length == 0) { words.Margin = default; return; }
        words.Margin = default;
        words.Measure(new Windows.Foundation.Size(double.PositiveInfinity, double.PositiveInfinity));
        words.Margin = new Thickness(width > 0 ? Math.Clamp(width - KeysRoom - Math.Ceiling(words.DesiredSize.Width), 0, KeysRoom) : KeysRoom, 0, KeysRoom, 0);
    }
}

/// <summary>What went wrong, with its way out.</summary>
sealed class ProblemPart
{
    readonly AppServices services;
    readonly NuBanner error = new() { Role = BannerRole.Danger, CanClose = true };
    readonly StackPanel remedies = UI.Row(8);
    string? shownObstacle;

    public ProblemPart(AppServices services)
    {
        this.services = services;
        error.Closed += (_, _) => services.DismissMessage(isError: true);
        error.ActionInvoked += (_, _) => services.Host.RetryNow();
        Root = UI.Column(8, error, remedies);
    }

    public StackPanel Root { get; }

    public void Update(bool isOpening)
    {
        var state = services.State;
        error.ActionTitle = !state.IsConnected && services.Host.Status.Phase == EngineHostPhase.Waiting ? "Reintentar" : null;
        if (shownObstacle != state.Obstacle)
        {
            shownObstacle = state.Obstacle;
            remedies.Children.Clear();
            foreach (var (title, run) in RecordingRemedies.Of(services)) remedies.Children.Add(UI.Button(title, run));
        }
        PanelUI.Show(remedies, remedies.Children.Count > 0);
        PanelUI.Show(Root, state.ErrorText is not null);
        PanelUI.Tell(error, state.ErrorText, isOpening);
    }
}

/// <summary>Small things of the panel.</summary>
static class PanelUI
{
    public static void Show(UIElement element, bool isShown) => element.Visibility = isShown ? Visibility.Visible : Visibility.Collapsed;

    /// <summary>The text of a line, which is not there without one.</summary>
    public static void Write(TextBlock line, string? text)
    {
        if (line.Text != (text ?? "")) line.Text = text ?? "";
        Show(line, !string.IsNullOrEmpty(text));
    }

    /// <summary>A message, said only when it is another one.</summary>
    public static void Tell(NuBanner banner, string? message, bool isOpening)
    {
        Show(banner, message is not null);
        if (message is null || banner.Message == message) return;
        banner.Message = message;
        if (!isOpening) banner.Announce();
    }

    /// <summary>One line, cut at its end.</summary>
    public static TextBlock Line(TextRole role, double size)
    {
        var line = UI.Text("", role, size);
        line.TextWrapping = TextWrapping.NoWrap;
        line.TextTrimming = TextTrimming.CharacterEllipsis;
        line.VerticalAlignment = VerticalAlignment.Center;
        return line;
    }

    /// <summary>A quiet button of the last line.</summary>
    public static HyperlinkButton Link(string title, Action run)
    {
        var link = new HyperlinkButton
        {
            Content = title, FontSize = 12, FontFamily = ThemeService.Current.UiFont, Foreground = ThemeService.Current.Brush("muted"),
            Padding = new Thickness(4, 3, 4, 3), MinHeight = 0, MinWidth = 0,
        };
        link.Click += (_, _) => run();
        return link;
    }

    public static void Announce(UIElement element) =>
        (FrameworkElementAutomationPeer.FromElement(element) ?? FrameworkElementAutomationPeer.CreatePeerForElement(element))?
            .RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
}
