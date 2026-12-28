using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Stalker.Settings.Parts;

namespace Stalker.Settings;

/// <summary>
/// The controller's face, each control in its place with the light it shows now. What a control does and how it is lit are
/// also in words, under the map: of the one below the pointer or with the keyboard in it. One tab stop; the arrows go
/// between them.
/// </summary>
sealed class ControllerMap : Part
{
    const double Size = 22;
    const string Hint = "Pasa el puntero sobre un control, o llega a él con las flechas, para ver qué hace.";

    readonly Grid grid = new() { ColumnSpacing = 2, RowSpacing = 2, HorizontalAlignment = HorizontalAlignment.Center };
    readonly TextBlock words = Notes.Muted(Hint);
    readonly Dictionary<string, (ControllerControl Control, Button Button, Shape Shape)> cells = [];
    string? drawn;
    string? pointed;

    public ControllerMap()
    {
        grid.TabFocusNavigation = KeyboardNavigationMode.Once;
        grid.XYFocusKeyboardNavigation = XYFocusKeyboardNavigationMode.Enabled;
        // Two lines, so the page does not move with what is pointed at.
        words.MinHeight = 34;
        words.TextAlignment = TextAlignment.Center;
        AutomationProperties.SetAccessibilityView(words, AccessibilityView.Raw);
        Body = UI.Column(8, new ScrollViewer
        {
            Content = grid, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            HorizontalScrollMode = ScrollMode.Auto, VerticalScrollMode = ScrollMode.Disabled, IsTabStop = false,
        }, words);
    }

    /// <summary>Whether a profile says where its controls are.</summary>
    public static bool Has(ControllerProfile? profile) => profile is { Layout: [> 0, > 0] } && profile.Controls.Any(control => control.Place is not null);

    /// <param name="actions">What each control does, by its id.</param>
    public void Set(ControllerProfile profile, IReadOnlyDictionary<string, ControlLight> lights, IReadOnlyDictionary<string, string> actions)
    {
        var face = $"{profile.Id}|{string.Join('x', profile.Layout ?? [])}|{string.Join('|', profile.Controls.Select(control => $"{control.Id},{control.Label},{control.Kind},{control.Place}"))}";
        if (face != drawn)
        {
            drawn = face;
            Build(profile);
        }
        foreach (var (control, button, shape) in cells.Values)
        {
            lights.TryGetValue(control.Id, out var light);
            Paint(shape, light);
            Notes.Name(button, Say(control, light, actions.GetValueOrDefault(control.Id)));
        }
        Point(pointed);
    }

    void Build(ControllerProfile profile)
    {
        cells.Clear();
        grid.Children.Clear();
        grid.ColumnDefinitions.Clear();
        grid.RowDefinitions.Clear();
        AutomationProperties.SetName(grid, $"Mapa de {profile.Name}");
        if (profile.Layout is not [var columns, var rows]) return;
        for (var column = 0; column < columns; column++) grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        for (var row = 0; row < rows; row++) grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        foreach (var control in profile.Controls.OrderBy(control => control.Place?.Row).ThenBy(control => control.Place?.Column))
        {
            if (control.Place is not { } place || place.Column >= columns || place.Row >= rows) continue;
            // A knob is round.
            Shape shape = control.Kind == ControlKind.ControlChange ? new Ellipse() : new Rectangle { RadiusX = 4, RadiusY = 4 };
            (shape.Width, shape.Height, shape.StrokeThickness) = (Size, Size, 1);
            var theme = ThemeService.Current;
            var button = new Button
            {
                Content = shape, Padding = new Thickness(2), MinWidth = 0, MinHeight = 0, BorderThickness = new Thickness(0),
                Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
                FocusVisualPrimaryBrush = theme.Brush("ink"), FocusVisualSecondaryBrush = theme.Brush("canvas"),
            };
            var id = control.Id;
            button.PointerEntered += (_, _) => Point(id);
            button.PointerExited += (_, _) => { if (pointed == id) Point(null); };
            button.GotFocus += (_, _) => Point(id);
            button.LostFocus += (_, _) => { if (pointed == id) Point(null); };
            Grid.SetColumn(button, place.Column);
            Grid.SetRow(button, place.Row);
            grid.Children.Add(button);
            cells[id] = (control, button, shape);
        }
    }

    void Point(string? id)
    {
        pointed = id;
        words.Text = id is not null && cells.TryGetValue(id, out var cell) ? AutomationProperties.GetName(cell.Button) : Hint;
    }

    static void Paint(Shape shape, ControlLight? light)
    {
        var theme = ThemeService.Current;
        shape.Fill = Color(light?.Color) is { } color ? ThemeService.NewBrush(color, light!.Dim ? 0.45 : 1) : theme.Brush("surface");
        // One that moves has a dashed edge: nothing blinks here.
        var isStill = light is null || light.Motion == LedMotion.Solid;
        shape.Stroke = theme.Brush(isStill ? "line" : "ink");
        shape.StrokeDashArray = isStill ? null : new DoubleCollection { 2, 2 };
    }

    static string Say(ControllerControl control, ControlLight? light, string? action)
    {
        var parts = new List<string> { control.Label.Length > 0 ? control.Label : control.Id, action ?? "sin asignar" };
        if (LedColors.Find(light?.Color) is { } color)
        {
            var lit = color.Title.ToLowerInvariant();
            if (light!.Dim) lit += " tenue";
            lit += light.Motion switch { LedMotion.Blink => ", parpadea", LedMotion.Pulse => ", late", _ => "" };
            parts.Add(lit);
        }
        return string.Join(" · ", parts);
    }

    /// <summary>A color of a LED for <see cref="Swatch"/> and the map; null for none or one nobody knows.</summary>
    public static ThemeColor? Color(string? name) =>
        LedColors.Find(name) is { } color ? new ThemeColor(color.Red / 255.0, color.Green / 255.0, color.Blue / 255.0) : null;
}
