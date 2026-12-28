using System.Globalization;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;

namespace Stalker.Settings.Parts;

/// <summary>
/// A text box that says what is wrong while it is typed. Only what is right is reported, and leaving it wrong brings back
/// the last right text. While the person is in it, nothing else changes what it shows.
/// </summary>
public class TextField : Part
{
    readonly TextBox box;
    readonly StackPanel problemLine;
    readonly TextBlock problemText;
    readonly Func<string, string?> check;
    readonly Action<string> changed;
    /// <summary>What was last shown or reported: anything else in the box was typed.</summary>
    string known = "";
    bool isEditing;

    /// <param name="name">For the screen reader, and over the box when <paramref name="showsName"/>.</param>
    /// <param name="check">What is wrong with a text, in words; null when it is right.</param>
    /// <param name="lines">More than one makes a box for a text of several lines, as tall as these; they end in <c>\r</c>.</param>
    public TextField(string name, Func<string, string?> check, Action<string> changed, bool showsName = false, double width = double.NaN, int maximumLength = 0,
        int lines = 1)
    {
        this.check = check;
        this.changed = changed;
        var theme = ThemeService.Current;
        box = new TextBox { Width = width, MaxLength = maximumLength, FontFamily = theme.UiFont, IsSpellCheckEnabled = false };
        if (lines > 1)
        {
            (box.AcceptsReturn, box.TextWrapping, box.MinHeight) = (true, TextWrapping.Wrap, 12 + lines * 20);
            ScrollViewer.SetVerticalScrollBarVisibility(box, ScrollBarVisibility.Auto);
            box.MaxHeight = box.MinHeight * 3;
        }
        AutomationProperties.SetName(box, name);
        problemText = UI.Colored("", "danger", 12);
        problemText.MaxWidth = 280;
        problemLine = UI.Row(4, UI.Icon(Glyphs.Error, 12, "danger"), problemText);
        problemLine.Visibility = Visibility.Collapsed;
        AutomationProperties.SetLiveSetting(problemText, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        TextBlock? title = null;
        if (showsName)
        {
            title = Notes.Silent(UI.Text(name, TextRole.Label));
        }
        Body = UI.Column(2, title, box, problemLine);
        box.GotFocus += (_, _) => isEditing = true;
        box.LostFocus += (_, _) => Leave();
        box.TextChanged += (_, _) => Read();
        box.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Enter && !box.AcceptsReturn) { e.Handled = true; Leave(); isEditing = true; }
        };
    }

    /// <summary>Shows a text, unless the person is writing in it.</summary>
    public void Set(string text)
    {
        if (isEditing && box.Text != known) return;
        if (isEditing && check(box.Text) is null && Same(box.Text, text)) return;
        known = text;
        if (box.Text != text) box.Text = text;
        Show(null);
    }

    /// <summary>Whether two texts mean the same value.</summary>
    protected virtual bool Same(string typed, string text) => typed.Trim() == text.Trim();

    void Read()
    {
        var text = box.Text;
        if (text == known) { if (check(text) is null) Show(null); return; }
        var problem = check(text);
        Show(problem);
        if (problem is not null) return;
        known = text;
        changed(text);
    }

    void Leave()
    {
        isEditing = false;
        if (check(box.Text) is null) return;
        box.Text = known;
        Show(null);
    }

    void Show(string? problem)
    {
        problemText.Text = problem ?? "";
        problemLine.Visibility = problem is null ? Visibility.Collapsed : Visibility.Visible;
        AutomationProperties.SetHelpText(box, problem ?? "");
    }
}

/// <summary>A number in a box, from a minimum to a maximum. It takes a comma or a point for its decimals.</summary>
public sealed class NumberField : TextField
{
    readonly int digits;

    public NumberField(string name, double minimum, double maximum, Action<double> changed, int digits = 0, double width = 84)
        : base(name, text => Check(text, minimum, maximum, digits), text => { if (Parse(text) is { } number) changed(number); }, showsName: true, width, 12) =>
        this.digits = digits;

    public void Set(double number) => Set(Text(number));

    protected override bool Same(string typed, string text) => Parse(typed) is { } number && Text(number) == text;

    string Text(double number) => Math.Round(number, digits, MidpointRounding.AwayFromZero).ToString(CultureInfo.InvariantCulture).Replace('.', ',');

    static double? Parse(string text) =>
        double.TryParse(text.Trim().Replace(',', '.'), NumberStyles.AllowLeadingSign | NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture, out var number)
            && double.IsFinite(number) ? number : null;

    static string? Check(string text, double minimum, double maximum, int digits)
    {
        if (Parse(text) is not { } number) return "Escribe un número.";
        if (number < minimum) return $"Mínimo {Shown(minimum, digits)}.";
        return number > maximum ? $"Máximo {Shown(maximum, digits)}." : null;
    }

    static string Shown(double number, int digits) => Math.Round(number, digits).ToString(CultureInfo.InvariantCulture).Replace('.', ',');
}

/// <summary>A label and its text box, with validation.</summary>
public sealed class FieldRow : SettingRow
{
    readonly TextField field;

    public FieldRow(string label, Func<string, string?> check, Action<string> changed, string? help = null, string? info = null, int maximumLength = 0)
        : this(label, new TextField(label, check, changed, width: 240, maximumLength: maximumLength), help, info) { }

    FieldRow(string label, TextField field, string? help, string? info) : base(label, field.Root, help, info) => this.field = field;

    public void Set(string text) => field.Set(text);
}
