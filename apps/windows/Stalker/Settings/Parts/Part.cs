using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;

namespace Stalker.Settings.Parts;

// The controls of Configuración, for every page:
//   SettingRow     label, ⓘ and any control on the right; under the label when it is narrow
//   SwitchRow      an on/off setting
//   ChoiceRow<T>   one of a list, in a drop-down
//   SegmentsRow<T> one of two to four, all in view
//   SliderRow      a number on a slider, with its value written
//   ValueRow       something that is only told
//   FieldRow       text with validation; TextField without its label, NumberField a number with its range
//   ItemList       a list the person adds to and takes from
//   CheckList      several of a list; RadioList, one of it, all in view
//   RowList<T>     a list of the engine with its own buttons in each row (ListRow), kept while it does not change
//   FramedPicture  a picture with frames over it
//   LevelMeter     a level in dBFS with its peak
//   SectionCard    a titled card that holds the rows; TwoColumns puts cards beside each other
//   InfoButton     the ⓘ; Notes, the texts under a control
// They show what they are told (`Set`) and say only what the person changed. A `Set` never raises a change.

/// <summary>Something a page shows. It is not a control: <see cref="Root"/> is, and turning it off reaches everything inside.</summary>
public abstract class Part
{
    readonly ContentControl root = new()
    {
        IsTabStop = false, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
        VerticalContentAlignment = VerticalAlignment.Stretch,
    };

    public FrameworkElement Root => root;

    protected UIElement? Body { get => root.Content as UIElement; set => root.Content = value; }

    public bool IsVisible
    {
        get => root.Visibility == Visibility.Visible;
        set => root.Visibility = value ? Visibility.Visible : Visibility.Collapsed;
    }

    public bool IsEnabled { get => root.IsEnabled; set => root.IsEnabled = value; }

    /// <summary>Runs with whether it can be used, now and each time it changes, also because of what holds it.</summary>
    protected void WhenEnabled(Action<bool> show)
    {
        root.IsEnabledChanged += (_, _) => show(root.IsEnabled);
        root.Loaded += (_, _) => show(root.IsEnabled);
    }
}

/// <summary>Any element as a part, to hide it or turn it off.</summary>
public sealed class Holder : Part
{
    public Holder(UIElement? content = null) => Body = content;
    public UIElement? Content { get => Body; set => Body = value; }
}

/// <summary>The texts under a control.</summary>
public static class Notes
{
    /// <summary>A small explanation.</summary>
    public static TextBlock Muted(string text) => UI.Text(text, TextRole.Muted, 12);

    /// <summary>A warning or an error in the page: its picture and its color say the same as its words.</summary>
    public static NuBanner Banner(BannerRole role, string message, string? action = null, Action? run = null)
    {
        var banner = new NuBanner { Role = role, Message = message, CanClose = false };
        if (action is not null)
        {
            banner.ActionTitle = action;
            banner.ActionInvoked += (_, _) => run?.Invoke();
        }
        return banner;
    }

    /// <summary>A button with only a picture: its name is in the tooltip and for the screen reader.</summary>
    public static NuButton IconButton(string glyph, string name, Action run, bool destructive = false)
    {
        var icon = UI.Icon(glyph, 14);
        icon.ClearValue(IconElement.ForegroundProperty);
        var button = new NuButton { Content = icon, Destructive = destructive, Padding = new Thickness(8, 4, 8, 4), MinWidth = 32, MinHeight = 28 };
        Name(button, name);
        button.Click += (_, _) => run();
        return button;
    }

    /// <summary>Changes the words of a <see cref="UI.Button"/>, also for the screen reader.</summary>
    /// <param name="name">For the screen reader, when the words need what they are of.</param>
    public static void Title(NuButton button, string text, string? name = null)
    {
        var words = button.Content as TextBlock ?? (button.Content as StackPanel)?.Children.OfType<TextBlock>().FirstOrDefault();
        if (words is not null && words.Text != text) words.Text = text;
        Name(button, name ?? text);
    }

    /// <summary>Names a control for the tooltip and the screen reader.</summary>
    public static void Name(FrameworkElement control, string name)
    {
        AutomationProperties.SetName(control, name);
        ToolTipService.SetToolTip(control, name);
    }

    /// <summary>Hides a decoration from the screen reader.</summary>
    public static T Silent<T>(T element) where T : UIElement
    {
        AutomationProperties.SetAccessibilityView(element, AccessibilityView.Raw);
        return element;
    }
}
