using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Windows.System;

namespace Stalker.Overlays;

/// <summary>
/// One display of the region selector: dimmed but for the region, with its handles, its measure and, below, what to do.
/// It only draws and turns the pointer and the keys into what <see cref="RegionSelection"/> knows how to do.
/// </summary>
internal sealed partial class RegionSurface : UserControl
{
    const double HandleSide = 10;
    static readonly ThemeColor Black = ThemeColor.Black, White = ThemeColor.White;

    readonly RegionSelection selection;
    readonly int index;
    readonly Canvas canvas = new() { Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent) };
    /// <summary>What is dimmed: above, below, left and right of the region, or everything in the first one.</summary>
    readonly Rectangle[] shades = new Rectangle[4];
    readonly Rectangle border = new() { Stroke = ThemeService.NewBrush(White), StrokeThickness = 1 };
    readonly Rectangle halo = new() { Stroke = ThemeService.NewBrush(Black, 0.5), StrokeThickness = 1 };
    readonly Border[] handles = new Border[8];
    readonly Border label;
    readonly TextBlock measure = new() { Foreground = ThemeService.NewBrush(White), FontSize = 12 };
    readonly NuSurface bar;
    readonly NuButton use;

    public RegionSurface(RegionSelection selection, int index)
    {
        (this.selection, this.index) = (selection, index);
        IsTabStop = true;
        UseSystemFocusVisuals = false;
        RequestedTheme = OverlayUi.Theme.ElementTheme;
        for (var side = 0; side < shades.Length; side++) canvas.Children.Add(shades[side] = new Rectangle { Fill = ThemeService.NewBrush(Black, 0.35) });
        canvas.Children.Add(halo);
        canvas.Children.Add(border);
        for (var handle = 0; handle < handles.Length; handle++)
            canvas.Children.Add(handles[handle] = new Border
            {
                Width = HandleSide, Height = HandleSide, Background = ThemeService.NewBrush(White), BorderBrush = ThemeService.NewBrush(Black, 0.6),
                BorderThickness = new Thickness(1), CornerRadius = new CornerRadius(2),
            });
        label = new Border
        {
            Child = measure, Background = ThemeService.NewBrush(Black, 0.7), CornerRadius = new CornerRadius(5), Padding = new Thickness(8, 4, 8, 4),
        };
        canvas.Children.Add(label);
        foreach (var child in canvas.Children) child.IsHitTestVisible = false;

        (bar, use) = Bar();
        Content = new Grid { Children = { canvas, bar } };
        ProtectedCursor = InputSystemCursor.Create(InputSystemCursorShape.Cross);
        AutomationProperties.SetName(this, "Región que se graba");
        AutomationProperties.SetHelpText(this,
            "Las flechas la mueven, con Mayús de 10 en 10; con Ctrl cambian su tamaño. Espacio pone una en el centro, Ctrl+A toma toda la pantalla y RePág o AvPág cambian de pantalla. Intro la confirma y Esc cancela.");

        canvas.PointerPressed += OnPressed;
        canvas.PointerMoved += OnMoved;
        canvas.PointerReleased += (_, args) => OnReleased(args);
        canvas.PointerCaptureLost += (_, _) =>
        {
            // After a release there is nothing to undo.
            this.selection.Abandon();
            Changed?.Invoke();
        };
        canvas.DoubleTapped += (_, args) =>
        {
            var point = args.GetPosition(canvas);
            if (selection.Current == index && selection.Region?.Contains(new(point.X, point.Y)) == true) Asked?.Invoke(RegionCommand.Confirm);
        };
        // The buttons would take Enter and the arrows for themselves.
        AddHandler(PreviewKeyDownEvent, new KeyEventHandler(OnKey), handledEventsToo: true);
        SizeChanged += (_, _) => Draw();
        label.SizeChanged += (_, _) => Draw();
    }

    /// <summary>The region changed: every display draws it again.</summary>
    public event Action? Changed;
    /// <summary>To confirm or to cancel.</summary>
    public event Action<RegionCommand>? Asked;

    /// <summary>The keyboard is here.</summary>
    public void TakeFocus()
    {
        if (!Focus(FocusState.Programmatic)) Loaded += OnLoaded;

        void OnLoaded(object sender, RoutedEventArgs args)
        {
            Loaded -= OnLoaded;
            Focus(FocusState.Programmatic);
        }
    }

    (NuSurface Bar, NuButton Use) Bar()
    {
        var hint = OverlayUi.Text("Arrastra para elegir la región · ⏎ confirmar · Esc cancelar", 13);
        var cancel = new NuButton { Content = "Cancelar" };
        cancel.Click += (_, _) => Asked?.Invoke(RegionCommand.Cancel);
        var confirm = new NuButton { Content = "Usar región", Prominent = true };
        confirm.Click += (_, _) => Asked?.Invoke(RegionCommand.Confirm);
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10, Children = { hint, cancel, confirm } };
        var surface = OverlayUi.Surface(OverlayUi.Look.CardRadius, row, new Thickness(16, 10, 16, 10));
        (surface.HorizontalAlignment, surface.VerticalAlignment) = (HorizontalAlignment.Center, VerticalAlignment.Bottom);
        surface.Margin = new Thickness(0, 0, 0, 72);
        return (surface, confirm);
    }

    // What the person does

    PointD Point(PointerRoutedEventArgs args)
    {
        var point = args.GetCurrentPoint(canvas).Position;
        return new(point.X, point.Y);
    }

    void OnPressed(object sender, PointerRoutedEventArgs args)
    {
        var buttons = args.GetCurrentPoint(canvas).Properties;
        args.Handled = true;
        if (buttons.IsRightButtonPressed)
        {
            Asked?.Invoke(RegionCommand.Cancel);
            return;
        }
        if (!buttons.IsLeftButtonPressed || !canvas.CapturePointer(args.Pointer)) return;
        selection.Press(index, Point(args));
        Focus(FocusState.Pointer);
        Changed?.Invoke();
    }

    void OnMoved(object sender, PointerRoutedEventArgs args)
    {
        if (selection.IsDragging)
        {
            if (selection.Current != index) return;
            selection.Drag(Point(args));
            Changed?.Invoke();
        }
        else ProtectedCursor = InputSystemCursor.Create(Shape(selection.HitTest(index, Point(args))));
    }

    void OnReleased(PointerRoutedEventArgs args)
    {
        selection.Release();
        canvas.ReleasePointerCapture(args.Pointer);
        Changed?.Invoke();
        if (selection.Label is { } text) OverlayUi.Say(this, text);
    }

    static InputSystemCursorShape Shape(RegionHandle handle) => handle switch
    {
        RegionHandle.Move => InputSystemCursorShape.SizeAll,
        RegionHandle.TopLeft or RegionHandle.BottomRight => InputSystemCursorShape.SizeNorthwestSoutheast,
        RegionHandle.TopRight or RegionHandle.BottomLeft => InputSystemCursorShape.SizeNortheastSouthwest,
        RegionHandle.Top or RegionHandle.Bottom => InputSystemCursorShape.SizeNorthSouth,
        RegionHandle.Left or RegionHandle.Right => InputSystemCursorShape.SizeWestEast,
        _ => InputSystemCursorShape.Cross,
    };

    void OnKey(object sender, KeyRoutedEventArgs args)
    {
        var (isControl, isShift) = (IsDown(VirtualKey.Control), IsDown(VirtualKey.Shift));
        // On one of the buttons, Enter and the space bar are the button's.
        if (args.Key is VirtualKey.Enter or VirtualKey.Space && OverlayUi.IsInButton(args.OriginalSource, this)) return;
        var command = Command(args.Key, isControl);
        if (command == RegionCommand.None) return;
        args.Handled = true;
        if (command is RegionCommand.Confirm or RegionCommand.Cancel)
        {
            if (!args.KeyStatus.WasKeyDown) Asked?.Invoke(command);
            return;
        }
        if (!selection.Apply(command, isShift)) return;
        Changed?.Invoke();
        if (selection.Label is { } text) OverlayUi.Say(this, text);
    }

    static RegionCommand Command(VirtualKey key, bool isControl) => key switch
    {
        VirtualKey.Enter => RegionCommand.Confirm,
        VirtualKey.Escape => RegionCommand.Cancel,
        VirtualKey.Left => isControl ? RegionCommand.Narrower : RegionCommand.MoveLeft,
        VirtualKey.Right => isControl ? RegionCommand.Wider : RegionCommand.MoveRight,
        VirtualKey.Up => isControl ? RegionCommand.Shorter : RegionCommand.MoveUp,
        VirtualKey.Down => isControl ? RegionCommand.Taller : RegionCommand.MoveDown,
        VirtualKey.Space => RegionCommand.Create,
        VirtualKey.A when isControl => RegionCommand.WholeDisplay,
        VirtualKey.PageDown => RegionCommand.NextDisplay,
        VirtualKey.PageUp => RegionCommand.PreviousDisplay,
        _ => RegionCommand.None,
    };

    static bool IsDown(VirtualKey key) =>
        InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);

    // What it draws

    public void Draw()
    {
        double width = ActualWidth, height = ActualHeight;
        if (width <= 0 || height <= 0) return;
        var isHere = selection.Current == index;
        // While it is drawn, what goes below would be in the way.
        bar.Visibility = isHere && !selection.IsDragging ? Visibility.Visible : Visibility.Collapsed;
        use.IsEnabled = selection.Confirmed is not null;
        var region = isHere ? selection.Region : null;
        var isDrawn = region is { IsEmpty: false };
        foreach (UIElement piece in new UIElement[] { halo, border, label }) Show(piece, isDrawn);
        foreach (var handle in handles) Show(handle, isDrawn && !selection.IsDragging);
        if (region is not { IsEmpty: false } r)
        {
            Place(shades[0], new RectD(0, 0, width, height));
            for (var side = 1; side < shades.Length; side++) Place(shades[side], default);
            return;
        }
        Place(shades[0], RectD.FromEdges(0, 0, width, r.Y));
        Place(shades[1], RectD.FromEdges(0, r.Bottom, width, height));
        Place(shades[2], RectD.FromEdges(0, r.Y, r.X, r.Bottom));
        Place(shades[3], RectD.FromEdges(r.Right, r.Y, width, r.Bottom));
        // Outside of what is recorded.
        Place(border, r.Inset(-1));
        Place(halo, r.Inset(-2));
        var at = 0;
        foreach (var (_, center) in RegionMath.Handles(r))
        {
            Canvas.SetLeft(handles[at], center.X - HandleSide / 2);
            Canvas.SetTop(handles[at++], center.Y - HandleSide / 2);
        }
        measure.Text = selection.Label ?? "";
        AutomationProperties.SetItemStatus(this, measure.Text);
        var origin = RegionMath.LabelOrigin(r, new SizeD(label.ActualWidth, label.ActualHeight), new SizeD(width, height));
        Canvas.SetLeft(label, origin.X);
        Canvas.SetTop(label, origin.Y);
    }

    static void Show(UIElement element, bool on) => element.Visibility = on ? Visibility.Visible : Visibility.Collapsed;

    static void Place(Rectangle box, RectD rect)
    {
        (box.Width, box.Height) = (Math.Max(0, rect.Width), Math.Max(0, rect.Height));
        Canvas.SetLeft(box, rect.X);
        Canvas.SetTop(box, rect.Y);
    }
}
