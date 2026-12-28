using Microsoft.UI.Composition;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Hosting;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Stalker.Core;

namespace Stalker.Overlays;

/// <summary>The small drawings of the camera guide.</summary>
internal static class GuideDrawing
{
    static readonly ThemeColor Black = ThemeColor.Black, White = ThemeColor.White;

    /// <summary>A small picture of Clipper's render: the frame, the screen and the camera.</summary>
    /// <param name="room">The most it can take, in points.</param>
    /// <param name="isCompact">One of the grid's: without details.</param>
    public static FrameworkElement Picture(CameraGuide guide, SizeD video, SizeD room, bool isCompact = false)
    {
        var composition = guide.Composition(video);
        var size = GuideGrid.Fit(composition.Canvas, room);
        var scale = composition.Canvas.IsEmpty ? 1 : size.Width / composition.Canvas.Width;
        var radius = isCompact ? 1.5 : 3;
        var canvas = OverlayUi.Silent(new Canvas { Width = size.Width, Height = size.Height });
        canvas.Children.Add(Box(new RectD(0, 0, size.Width, size.Height), isCompact ? 3 : 6, ThemeService.NewBrush(Black, 0.55)));

        void Screen()
        {
            if (Placed(composition.Screen, scale) is not { } rect) return;
            canvas.Children.Add(Box(rect, radius, ThemeService.NewBrush(White, 0.55)));
            if (isCompact || rect.Width <= 60) return;
            // Two lines of «text», so it reads as the screen.
            for (var line = 0; line < 2; line++)
                canvas.Children.Add(Box(new RectD(rect.X + rect.Width * 0.08, rect.Y + rect.Height * (0.2 + 0.14 * line),
                    rect.Width * (line == 0 ? 0.5 : 0.32), Math.Max(2, rect.Height * 0.05)), 1, ThemeService.NewBrush(Black, 0.25)));
        }

        void Camera()
        {
            if (Placed(composition.Camera, scale) is not { } rect) return;
            var box = Box(rect, radius, OverlayUi.Tint(OverlayUi.Theme.Roles.Accent, 0.9, "accent"));
            box.Stroke = ThemeService.NewBrush(Black, 0.35);
            box.StrokeThickness = 0.5;
            canvas.Children.Add(box);
            var side = Math.Min(rect.Width, rect.Height) * (isCompact ? 0.5 : 0.36);
            if (side <= 6) return;
            var person = OverlayUi.Icon(OverlayUi.Person, side, "onAccent");
            person.HorizontalAlignment = HorizontalAlignment.Center;
            person.VerticalAlignment = VerticalAlignment.Center;
            var frame = new Grid { Width = rect.Width, Height = rect.Height, Children = { person } };
            Canvas.SetLeft(frame, rect.X);
            Canvas.SetTop(frame, rect.Y);
            canvas.Children.Add(frame);
        }

        if (composition.IsCameraOnTop) { Screen(); Camera(); }
        else { Camera(); Screen(); }
        return canvas;
    }

    /// <summary>The layout as a glyph for its button: the frame, and where the camera is.</summary>
    public static FrameworkElement Glyph(GuideLayout layout, bool isRight)
    {
        const double width = 20, height = 13;
        var ink = OverlayUi.Role("ink");
        var canvas = OverlayUi.Silent(new Canvas { Width = width, Height = height });
        var frame = new RectD(0.75, 0.75, width - 1.5, height - 1.5);
        RectD Inside(RectD part) => new(frame.X + part.X * frame.Width, frame.Y + part.Y * frame.Height, part.Width * frame.Width, part.Height * frame.Height);

        var border = Box(frame, 2, null);
        (border.Stroke, border.StrokeThickness) = (ink, 1.2);
        canvas.Children.Add(border);
        if (GuideGlyph.Camera(layout, isRight) is { } camera) canvas.Children.Add(Box(Inside(camera), 1.5, ink));
        else
        {
            var screen = Box(Inside(GuideGlyph.ScreenOnly), 0, null);
            (screen.Stroke, screen.StrokeThickness) = (ink, 1);
            canvas.Children.Add(screen);
        }
        return canvas;
    }

    /// <summary>Four corners in two rows: one click sends the camera there. With a side layout, the column is the side.</summary>
    public static FrameworkElement Corners(CameraGuide guide, Action<GuideCorner> pick)
    {
        var grid = new Grid { VerticalAlignment = VerticalAlignment.Center };
        for (var index = 0; index < 2; index++)
        {
            grid.RowDefinitions.Add(new() { Height = GridLength.Auto });
            grid.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        }
        foreach (var corner in WireNames<GuideCorner>.All)
        {
            var isOn = GuideText.IsOn(corner, guide);
            var cell = new Border
            {
                // The button is larger than its square: 9 × 7 is little to hit.
                Width = 9, Height = 7, Margin = new Thickness(2), CornerRadius = new CornerRadius(1.5),
                Background = OverlayUi.Role(isOn ? "accentText" : "muted"), Opacity = isOn ? 1 : 0.45,
            };
            var button = OverlayUi.Bare(cell, GuideText.Corner(corner, guide.Layout.HasSide()), () => pick(corner));
            AutomationProperties.SetItemStatus(button, isOn ? "Elegida" : "");
            OverlayUi.Place(button, corner.IsTop() ? 0 : 1, corner.IsLeft() ? 0 : 1);
            grid.Children.Add(button);
        }
        return grid;
    }

    static RectD? Placed(RectD? part, double scale) =>
        part is { } r ? new RectD(r.X * scale, r.Y * scale, r.Width * scale, r.Height * scale) : null;

    static Rectangle Box(RectD rect, double radius, Brush? fill)
    {
        var box = new Rectangle { Width = Math.Max(0, rect.Width), Height = Math.Max(0, rect.Height), RadiusX = radius, RadiusY = radius, Fill = fill };
        Canvas.SetLeft(box, rect.X);
        Canvas.SetTop(box, rect.Y);
        return box;
    }
}

/// <summary>The dashed line around the camera's place. In Macintosh the dashes march, as a selection's do, by Composition.</summary>
internal sealed partial class DashedOutline : Grid
{
    const float Line = 1.5f;
    readonly double radius;
    readonly CompositionRoundedRectangleGeometry geometry;
    readonly ShapeVisual visual;
    CompositionSpriteShape? marching;

    public DashedOutline(OverlayLook look, double radius)
    {
        this.radius = radius;
        IsHitTestVisible = false;
        var compositor = ElementCompositionPreview.GetElementVisual(this).Compositor;
        geometry = compositor.CreateRoundedRectangleGeometry();
        visual = compositor.CreateShapeVisual();
        if (look.IsMarching) visual.Shapes.Add(Stroke(compositor, OverlayUi.Role("surface")));
        var (color, opacity) = look.Outline;
        var dashes = Stroke(compositor, OverlayUi.Tint(color, opacity));
        // A dash counts in line widths.
        dashes.StrokeDashArray.Add((float)look.Dash.Dash / Line);
        dashes.StrokeDashArray.Add((float)look.Dash.Gap / Line);
        visual.Shapes.Add(dashes);
        if (look.IsMarching && OverlayAnimation.Moves)
        {
            March(compositor, dashes, (float)(look.Dash.Dash + look.Dash.Gap) / Line);
            marching = dashes;
        }
        ElementCompositionPreview.SetElementChildVisual(this, visual);
        SizeChanged += (_, args) => Fit((float)args.NewSize.Width, (float)args.NewSize.Height);
    }

    /// <summary>Before it is taken off: Composition would go on with it, unseen.</summary>
    public void Rest()
    {
        marching?.StopAnimation("StrokeDashOffset");
        marching = null;
    }

    CompositionSpriteShape Stroke(Compositor compositor, Brush brush)
    {
        var solid = (brush as SolidColorBrush)?.Color ?? Microsoft.UI.Colors.White;
        var shape = compositor.CreateSpriteShape(geometry);
        shape.StrokeBrush = compositor.CreateColorBrush(solid);
        shape.StrokeThickness = Line;
        return shape;
    }

    /// <summary>A point each 0.12 s, in jumps, as the Macintosh did.</summary>
    static void March(Compositor compositor, CompositionSpriteShape dashes, float cycle)
    {
        const int steps = 8;
        var march = compositor.CreateScalarKeyFrameAnimation();
        march.InsertKeyFrame(0, 0);
        march.InsertKeyFrame(1, -cycle, compositor.CreateStepEasingFunction(steps));
        march.Duration = TimeSpan.FromSeconds(0.12 * steps);
        march.IterationBehavior = AnimationIterationBehavior.Forever;
        dashes.StartAnimation("StrokeDashOffset", march);
    }

    void Fit(float width, float height)
    {
        visual.Size = new(width, height);
        geometry.Offset = new(Line / 2, Line / 2);
        geometry.Size = new(Math.Max(0, width - Line), Math.Max(0, height - Line));
        var corner = (float)Math.Max(0, radius - Line / 2);
        geometry.CornerRadius = new(corner, corner);
    }
}
