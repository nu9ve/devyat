using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Devyat.Core;

namespace Devyat.Overlays;

/// <summary>
/// Where the camera goes in Clipper: a dashed frame over its place, with the time and its controls; for a layout that is
/// not a camera in a corner, a card with a small picture of the render instead, since a frame over the screen would only
/// be in the way. It is dragged to any corner. Every change that settles goes to the engine, which keeps it and writes it
/// in the session.
/// </summary>
internal sealed class GuideOverlay : IDisposable
{
    /// <summary>With a finger there is no pointer over it: what shows on hover stays this long after a touch.</summary>
    static readonly TimeSpan TouchStay = TimeSpan.FromSeconds(3);
    /// <summary>With less height than this, in points, the frame does not hold the time and the choices at once.</summary>
    const double RoomForBoth = 150;

    readonly AppServices services;
    readonly OverlayWindow window = new("Recuadro de la cámara");
    /// <summary>It swells in the hand, comes in and goes; what is inside is drawn again with each change.</summary>
    readonly NamedGrid stage = new() { Margin = new Thickness(OverlayPlacement.GuideMargin) };
    readonly CameraGuideSettler settler = new();
    readonly OverlayDelay settle, goodbye, touch;
    readonly WindowLanding landing;
    CameraGuide guide = new();
    RecordedArea? area;
    RecordingStatus? status;
    StatusPill? pill;
    DashedOutline? outline;
    UIElement? hover;
    GuidePicker picker;
    bool isLeaving, isHovered, isDragging;
    (PointD Pointer, RectD Frame)? press;

    public GuideOverlay(AppServices services)
    {
        this.services = services;
        settle = new(services.Dispatcher);
        goodbye = new(services.Dispatcher);
        touch = new(services.Dispatcher);
        landing = new(Move, Shape);
        window.Content = new Grid { Children = { stage } };
        OverlayAnimation.ScaleFromCenter(stage);
        stage.PointerPressed += OnPressed;
        stage.PointerMoved += OnMoved;
        stage.PointerReleased += (_, args) => Drop(args.Pointer);
        stage.PointerCaptureLost += (_, args) => Drop(args.Pointer);
        stage.PointerEntered += (_, _) => SetHovered(true);
        stage.PointerExited += (_, _) => { if (!touch.IsWaiting) SetHovered(false); };
    }

    /// <summary>The person put it away until this recording ends.</summary>
    public event Action? Dismissed;

    public void Show(RecordedArea on, RecordingStatus now, bool isCapturing)
    {
        var isNew = !window.IsShown || isLeaving;
        // The one of the settings when it comes in; from there, what the person does here is the newest.
        if (isNew) guide = services.State.Settings.CameraGuide;
        var isMoved = area != on;
        (area, status) = (on, now);
        if (isNew || (isMoved && !isDragging))
        {
            landing.Stop();
            press = null;
            (isDragging, picker) = (false, GuidePicker.None);
            Move(Target());
            Shape();
            Build();
        }
        else pill?.Update(now);

        if (!window.TryShow(isCapturing))
        {
            Rest();
            return;
        }
        if (isNew)
        {
            isLeaving = false;
            goodbye.Stop();
            window.SetClickThrough(false);
            OverlayAnimation.SetScale(stage, new(0.92, 0.92));
            OverlayAnimation.SpringScale(stage, Stretch.None, 0.38, 0.6);
            OverlayAnimation.SetOpacity(stage, OverlayAnimation.Moves ? 0 : 1);
            OverlayAnimation.Fade(stage, 1, 0.2);
        }
        if (now.Phase == RecordingPhase.Recording && !settler.IsActive)
        {
            settler.Begin(guide, GlobalHotKeys.Now);
            WaitToSettle();
        }
    }

    /// <summary>The time went on: only the text changes.</summary>
    public void Update(RecordingStatus now)
    {
        if (!window.IsShown || isLeaving) return;
        status = now;
        pill?.Update(now);
    }

    /// <summary>The recording is over: what has not settled is not written.</summary>
    public void EndSession()
    {
        settler.End();
        settle.Stop();
    }

    /// <summary>The voice, beside the time.</summary>
    public void Hear(IReadOnlyList<double>? levels) => pill?.Hear(levels);

    /// <summary>Over the softened screen of a note.</summary>
    public void Raise() => window.Raise();

    public void Hide()
    {
        if (!window.IsShown || isLeaving) return;
        isLeaving = true;
        landing.Stop();
        press = null;
        window.SetClickThrough(true);
        if (!OverlayAnimation.Moves)
        {
            Rest();
            return;
        }
        OverlayAnimation.Fade(stage, 0, 0.15);
        OverlayAnimation.Scale(stage, new(0.97, 0.97), 0.15);
        goodbye.Start(TimeSpan.FromMilliseconds(200), Rest);
    }

    /// <summary>Another skin, or other colors.</summary>
    public void Restyle()
    {
        if (window.IsShown) Build();
    }

    public void Dispose()
    {
        landing.Stop();
        settle.Stop();
        goodbye.Stop();
        touch.Stop();
        window.Close();
    }

    void Rest()
    {
        isLeaving = false;
        landing.Stop();
        goodbye.Stop();
        touch.Stop();
        isHovered = false;
        pill?.Rest();
        outline?.Rest();
        window.HideNow();
        // Nothing of it moves while hidden; the next time it is drawn again.
        stage.Children.Clear();
        (pill, outline, hover) = (null, null, null);
        window.SetClickThrough(false);
    }

    // Its place

    GuidePlace Place => GuidePlace.Of(guide, area!);
    double Scale => area?.Display.Frame.Scale ?? 1;

    /// <summary>The window: the frame with some room around.</summary>
    RectD Target() => Place.Frame.Inset(-OverlayPlacement.GuideMargin * Scale);

    void Move(RectD to) => window.Place(to);

    /// <summary>At rest, only the frame takes the pointer: what is in the room around it goes to what is under.</summary>
    void Shape()
    {
        if (area is null || isDragging) return;
        var (place, scale) = (Place, Scale);
        // With what the spring goes past it.
        double slack = 3 * scale, margin = OverlayPlacement.GuideMargin * scale - slack;
        var radius = (place.IsCard ? OverlayUi.Look.CardRadius * scale : place.Radius) + slack;
        var bounds = window.Frame;
        window.SetShape((new RectD(margin, margin, bounds.Width - 2 * margin, bounds.Height - 2 * margin), radius));
    }

    /// <summary>A change of the person's: it is seen at once, goes to its place, and is saved once it holds still.</summary>
    void Edit(Func<CameraGuide, CameraGuide> change)
    {
        if (area is null || isLeaving) return;
        var next = change(guide);
        var isChanged = next != guide;
        guide = next;
        picker = GuidePicker.None;
        window.SetShape(null);
        Build();
        landing.Start(window.Frame, Target());
        if (!isChanged) return;
        if (settler.IsActive)
        {
            settler.Propose(guide, GlobalHotKeys.Now);
            WaitToSettle();
        }
        else
        {
            // Before it records there is no session to write in: only the setting.
            var saved = guide;
            settle.Start(CameraGuideSettler.Delay, () => services.Run(client => client.CameraGuideSetAsync(saved, 0)));
        }
        OverlayUi.Say(stage, GuideText.Name(guide));
    }

    void WaitToSettle()
    {
        if (settler.Due is not { } due) settle.Stop();
        else settle.Start(due - GlobalHotKeys.Now, Settle);
    }

    void Settle()
    {
        var now = GlobalHotKeys.Now;
        if (settler.Settle(now) is { } line) services.Run(client => client.CameraGuideSetAsync(line.Guide, line.SettledMsAgo(now)));
        else WaitToSettle();
    }

    // The drag. The window follows the pointer of the desktop: its own points move with it.

    void OnPressed(object sender, PointerRoutedEventArgs args)
    {
        if (isLeaving || area is null) return;
        if (args.Pointer.PointerDeviceType != PointerDeviceType.Mouse)
        {
            SetHovered(true);
            touch.Start(TouchStay, () => SetHovered(false));
        }
        if (!args.GetCurrentPoint(stage).Properties.IsLeftButtonPressed || !stage.CapturePointer(args.Pointer)) return;
        press = (OverlayNative.Pointer, window.Frame);
        args.Handled = true;
    }

    void OnMoved(object sender, PointerRoutedEventArgs args)
    {
        if (press is not { } from || area is not { } on) return;
        var pointer = OverlayNative.Pointer;
        double dx = pointer.X - from.Pointer.X, dy = pointer.Y - from.Pointer.Y;
        if (!isDragging)
        {
            if (double.Hypot(dx, dy) < CameraGuideMath.MinimumDrag * Scale) return;
            isDragging = true;
            landing.Stop();
            press = from = (pointer, window.Frame);
            (dx, dy) = (0, 0);
            picker = GuidePicker.None;
            window.SetShape(null);
            Build();
            OverlayAnimation.SpringScale(stage, new(1.03, 1.03), 0.3, 0.6);
        }
        // It stays on its display: on another, with another scale, it would change size in the hand.
        Move(from.Frame.Offset(dx, dy).MovedInside(on.Display.Frame.Pixels));
    }

    void Drop(Pointer pointer)
    {
        if (press is null) return;
        press = null;
        stage.ReleasePointerCapture(pointer);
        if (!isDragging || area is not { } on) return;
        isDragging = false;
        OverlayAnimation.SpringScale(stage, Stretch.None, 0.3, 0.6);
        var panel = window.Frame;
        Edit(now => now.Dropped(panel, on.Pixels));
    }

    void SetHovered(bool next)
    {
        if (next == isHovered) return;
        isHovered = next;
        if (hover is null) return;
        hover.IsHitTestVisible = next;
        OverlayAnimation.Fade(hover, next ? 1 : 0, 0.15);
    }

    // What it draws

    void Build()
    {
        if (area is not { } on || status is not { } now) return;
        var look = OverlayUi.Look;
        var place = Place;
        var points = on.Display.Frame.ToPoints(place.Frame).Size;
        stage.RequestedTheme = OverlayUi.Theme.ElementTheme;
        AutomationProperties.SetName(stage, GuideText.Name(guide));
        AutomationProperties.SetHelpText(stage, GuideText.Help(guide));

        pill?.Rest();
        outline?.Rest();
        pill = new StatusPill(() => services.Run(client => client.RecordingCancelCountdownAsync()), points.Width - 20);
        pill.Update(now);
        outline = null;
        UIElement body = place.IsCard ? Card(look, on, points) : Frame(look, on, place.Radius / Scale, points);
        hover = Hover(points, place.IsCard);
        stage.Children.Clear();
        stage.Children.Add(body);
        stage.Children.Add(hover);
    }

    Grid Frame(OverlayLook look, RecordedArea on, double radius, SizeD points)
    {
        var corner = new CornerRadius(radius);
        var rows = Rows(pill!.Root, isDragging ? DropHint() : null, picker == GuidePicker.None ? null : Choices(on, points.Width - 20, points.Height - 20), Controls());
        rows.Margin = new Thickness(10);
        // The layouts need the room of the time in a small frame.
        if (picker == GuidePicker.Layout || (picker != GuidePicker.None && points.Height < RoomForBoth)) pill.Root.Visibility = Visibility.Collapsed;
        return new Grid
        {
            Children =
            {
                // A dark line under the dashes, so they are seen over anything.
                new Border { CornerRadius = corner, Background = ThemeService.NewBrush(ThemeColor.Black, isDragging ? 0.28 : 0.14) },
                new Border { CornerRadius = corner, BorderThickness = new Thickness(3), BorderBrush = ThemeService.NewBrush(ThemeColor.Black, 0.45) },
                (outline = new DashedOutline(look, radius)),
                rows,
            },
        };
    }

    UIElement Card(OverlayLook look, RecordedArea on, SizeD points)
    {
        double width = points.Width - 24, height = points.Height - 108;
        UIElement middle = isDragging ? DropHint()
            : picker == GuidePicker.Layout ? Choices(on, width, height + 8)
            : GuideDrawing.Picture(guide, on.Video, new SizeD(width, height));
        var rows = new Grid { RowSpacing = 8 };
        rows.RowDefinitions.Add(new() { Height = GridLength.Auto });
        rows.RowDefinitions.Add(new());
        rows.RowDefinitions.Add(new() { Height = GridLength.Auto });
        UIElement[] pieces = [pill!.Root, middle, Controls()];
        for (var row = 0; row < pieces.Length; row++)
        {
            Grid.SetRow((FrameworkElement)pieces[row], row);
            rows.Children.Add(pieces[row]);
        }
        return OverlayUi.Surface(look.CardRadius, rows, new Thickness(10));
    }

    /// <summary>The time above, the controls below, and between them the room that is left.</summary>
    static Grid Rows(FrameworkElement above, FrameworkElement? middle, FrameworkElement? choices, FrameworkElement below)
    {
        var rows = new Grid();
        rows.RowDefinitions.Add(new() { Height = GridLength.Auto });
        rows.RowDefinitions.Add(new());
        rows.RowDefinitions.Add(new() { Height = GridLength.Auto });
        rows.RowDefinitions.Add(new() { Height = GridLength.Auto });
        void Add(FrameworkElement? piece, int row)
        {
            if (piece is null) return;
            Grid.SetRow(piece, row);
            rows.Children.Add(piece);
        }
        Add(above, 0);
        Add(middle, 1);
        if (choices is not null) choices.Margin = new Thickness(0, 0, 0, 6);
        Add(choices, 2);
        Add(below, 3);
        return rows;
    }

    static FrameworkElement DropHint()
    {
        var hint = OverlayUi.Capsule(OverlayUi.Text(GuideText.DropHint, 12, isStrong: true), new Thickness(10, 5, 10, 5));
        (hint.HorizontalAlignment, hint.VerticalAlignment) = (HorizontalAlignment.Center, VerticalAlignment.Center);
        return hint;
    }

    /// <summary>With the pointer over it: a × that puts it away, and what it is for.</summary>
    Grid Hover(SizeD points, bool isCard)
    {
        var close = OverlayUi.Command("", () =>
        {
            Hide();
            Dismissed?.Invoke();
        });
        close.Content = OverlayUi.Icon(OverlayUi.Close, 10);
        close.Padding = new Thickness(7, 4, 7, 4);
        close.Margin = new Thickness(10);
        (close.HorizontalAlignment, close.VerticalAlignment) = (HorizontalAlignment.Right, VerticalAlignment.Top);
        AutomationProperties.SetName(close, "Ocultar hasta que termine la grabación");
        var layer = new Grid { IsHitTestVisible = isHovered, Children = { close } };
        // In the grid of a small frame there is no room for words.
        if (picker == GuidePicker.None && !isDragging && points.Height >= RoomForBoth && points.Width >= 280)
        {
            var hint = OverlayUi.Silent(OverlayUi.Capsule(OverlayUi.Text(GuideText.HoverHint, 11), new Thickness(10, 4, 10, 4)));
            (hint.HorizontalAlignment, hint.VerticalAlignment, hint.IsHitTestVisible) = (HorizontalAlignment.Center, VerticalAlignment.Bottom, false);
            hint.Margin = new Thickness(10, 0, 10, isCard ? 54 : 50);
            layer.Children.Add(hint);
        }
        OverlayAnimation.SetOpacity(layer, isHovered ? 1 : 0);
        return layer;
    }

    FrameworkElement Controls()
    {
        var layout = OverlayUi.Choice(GuideDrawing.Glyph(guide.Layout, guide.IsCameraOnRight), picker == GuidePicker.Layout,
            $"Layout de Clipper: {guide.Layout.Title()}", () => Open(GuidePicker.Layout));
        var row = new Grid { ColumnSpacing = 6 };
        UIElement[] left = [layout, GuideDrawing.Corners(guide, corner => Edit(now => now with { Corner = corner }))];
        FrameworkElement[] right = [];
        if (guide.Layout == GuideLayout.Pip)
        {
            right =
            [
                OverlayUi.Choice(guide.Aspect.Title(), picker == GuidePicker.Aspect, $"Proporción de la cámara: {guide.Aspect.Title()}", () => Open(GuidePicker.Aspect)),
                OverlayUi.Choice(guide.Size.Title(), picker == GuidePicker.Size, $"Tamaño de la cámara: {guide.Size.Title()}", () => Open(GuidePicker.Size)),
            ];
        }
        else left = [.. left, OverlayUi.Text(guide.Layout.ShortTitle(), 12, isStrong: true)];
        foreach (var piece in left) Add(piece, GridLength.Auto);
        row.ColumnDefinitions.Add(new());
        foreach (var piece in right) Add(piece, GridLength.Auto);
        return OverlayUi.Capsule(row, new Thickness(4));

        void Add(UIElement piece, GridLength width)
        {
            Grid.SetColumn((FrameworkElement)piece, row.ColumnDefinitions.Count);
            row.ColumnDefinitions.Add(new() { Width = width });
            row.Children.Add(piece);
        }
    }

    void Open(GuidePicker next)
    {
        picker = picker == next ? GuidePicker.None : next;
        Build();
    }

    /// <summary>Every choice of one control at once: one click picks it and closes them.</summary>
    FrameworkElement Choices(RecordedArea on, double width, double height)
    {
        switch (picker)
        {
            case GuidePicker.Aspect:
                return Row(WireNames<GuideAspect>.All.Select(aspect => OverlayUi.Choice(aspect.Title(), aspect == guide.Aspect,
                    aspect.Title(), () => Edit(now => now with { Aspect = aspect }))));
            case GuidePicker.Size:
                return Row(WireNames<GuideSize>.All.Select(size => OverlayUi.Choice(size.Title(), size == guide.Size,
                    size.Title(), () => Edit(now => now with { Size = size }))));
        }
        var canvas = guide.CanvasSize(on.Video);
        var layouts = CameraGuideMath.Available(canvas.Width, canvas.Height);
        const double padding = 6, border = 2;
        var (columns, cell) = GuideGrid.For(width - 2 * padding - 4, layouts.Count);
        var grid = new Grid { ColumnSpacing = GuideGrid.Gap, RowSpacing = GuideGrid.Gap, HorizontalAlignment = HorizontalAlignment.Center };
        for (var column = 0; column < columns; column++) grid.ColumnDefinitions.Add(new() { Width = new GridLength(cell) });
        for (var index = 0; index < layouts.Count; index++)
        {
            var layout = layouts[index];
            if (index % columns == 0) grid.RowDefinitions.Add(new() { Height = GridLength.Auto });
            var isOn = layout == guide.Layout;
            var picture = GuideDrawing.Picture(guide with { Layout = layout }, on.Video, new SizeD(cell - 2 * (border + 2), cell), isCompact: true);
            var title = OverlayUi.Text(layout.ShortTitle(), 10, isStrong: true);
            title.HorizontalAlignment = HorizontalAlignment.Center;
            var choice = OverlayUi.Bare(new StackPanel
            {
                Spacing = 2,
                Children =
                {
                    new Border
                    {
                        Child = picture, Padding = new Thickness(2), CornerRadius = new CornerRadius(5), BorderThickness = new Thickness(border),
                        BorderBrush = isOn ? OverlayUi.Role("accentText") : null,
                    },
                    title,
                },
            }, layout.Title(), () => Edit(now => now with { Layout = layout }));
            AutomationProperties.SetItemStatus(choice, isOn ? "Elegido" : "");
            OverlayUi.Place(choice, index / columns, index % columns);
            grid.Children.Add(choice);
        }
        // In a small region they do not all fit.
        var scroll = new ScrollViewer { Content = grid, MaxHeight = Math.Max(40, height - 60), VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
        return OverlayUi.Surface(Math.Min(12, OverlayUi.Look.CardRadius), scroll, new Thickness(padding));
    }

    static FrameworkElement Row(IEnumerable<UIElement> choices)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, HorizontalAlignment = HorizontalAlignment.Center };
        foreach (var choice in choices) row.Children.Add(choice);
        return OverlayUi.Capsule(row, new Thickness(4));
    }
}
