using System.Numerics;
using Microsoft.UI.Composition;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Hosting;
using Nu9ve.WinUI;
using Devyat.Core;
using Windows.UI;

namespace Devyat.Overlays;

/// <summary>A voice, as bars that Composition draws: a new level moves them without a layout.</summary>
internal sealed partial class Waveform : Grid
{
    const float Least = 3;
    readonly ShapeVisual visual;
    readonly CompositionRoundedRectangleGeometry[] bars;
    readonly CompositionColorBrush[] brushes;
    IReadOnlyList<double> values;

    public Waveform(int count = WaveBars.OfNote, double height = 44)
    {
        (bars, brushes, values) = (new CompositionRoundedRectangleGeometry[count], new CompositionColorBrush[count], new double[count]);
        Height = height;
        IsHitTestVisible = false;
        OverlayUi.Silent(this);
        var compositor = ElementCompositionPreview.GetElementVisual(this).Compositor;
        visual = compositor.CreateShapeVisual();
        for (var index = 0; index < bars.Length; index++)
        {
            bars[index] = compositor.CreateRoundedRectangleGeometry();
            brushes[index] = compositor.CreateColorBrush();
            var shape = compositor.CreateSpriteShape(bars[index]);
            shape.FillBrush = brushes[index];
            visual.Shapes.Add(shape);
        }
        ElementCompositionPreview.SetElementChildVisual(this, visual);
        SizeChanged += (_, _) => Fit();
    }

    /// <summary>The newest on the right, and brighter; at rest, all in the muted gray.</summary>
    public void Paint(bool isLive)
    {
        var signal = OverlayUi.Theme.HighContrast ? OverlayUi.Theme.Brush("accent").Color : ThemeService.Color(OverlayUi.Look.Signal);
        var rest = OverlayUi.Theme.Brush("muted").Color;
        for (var index = 0; index < brushes.Length; index++)
            brushes[index].Color = isLive ? Color.FromArgb((byte)(255 * (0.55 + 0.45 * index / brushes.Length)), signal.R, signal.G, signal.B) : rest;
    }

    /// <param name="next">At least as many as the bars: the newest are shown.</param>
    public void Show(IReadOnlyList<double> next)
    {
        values = next;
        Fit();
    }

    void Fit()
    {
        float width = (float)ActualWidth, height = (float)ActualHeight;
        if (width <= 0 || height <= 0) return;
        visual.Size = new(width, height);
        var step = width / bars.Length;
        var thick = Math.Max(2, step * 0.55f);
        for (var index = 0; index < bars.Length; index++)
        {
            var tall = Math.Max(Least, (float)values[values.Count - bars.Length + index] * height);
            bars[index].Size = new(thick, tall);
            bars[index].Offset = new(step * index + (step - thick) / 2, (height - tall) / 2);
            bars[index].CornerRadius = new(thick / 2, thick / 2);
        }
    }
}

/// <summary>What is drawn around the bubble as it comes and goes: the ring of the glass, or the zoom of Macintosh.</summary>
internal sealed partial class BubbleFlourish : Grid
{
    readonly Compositor compositor;
    readonly ShapeVisual visual;

    public BubbleFlourish()
    {
        IsHitTestVisible = false;
        OverlayUi.Silent(this);
        compositor = ElementCompositionPreview.GetElementVisual(this).Compositor;
        visual = compositor.CreateShapeVisual();
        ElementCompositionPreview.SetElementChildVisual(this, visual);
        OverlayAnimation.ScaleFromCenter(this);
    }

    /// <summary>The bubble's size.</summary>
    public void Fit(double width, double height)
    {
        (Width, Height) = (width, height);
        visual.Size = new((float)width, (float)height);
    }

    /// <summary>The pop of the glass: a thin ring that leaves the bubble as it bursts.</summary>
    public void Burst(double radius)
    {
        visual.Shapes.Clear();
        var ring = compositor.CreateRoundedRectangleGeometry();
        ring.Offset = new(1, 1);
        ring.Size = new((float)Width - 2, (float)Height - 2);
        ring.CornerRadius = new((float)radius, (float)radius);
        visual.Shapes.Add(Stroke(ring, 2, Color.FromArgb(217, 255, 255, 255)));
        OverlayAnimation.SetScale(this, Stretch.None);
        OverlayAnimation.SetOpacity(this, BubbleMotion.RingOpacity);
        OverlayAnimation.Scale(this, new(BubbleMotion.RingScale, BubbleMotion.RingScale), BubbleMotion.RingSeconds);
        OverlayAnimation.Fade(this, 0, BubbleMotion.RingSeconds);
    }

    /// <summary>Four outlines that grow one after the other out of the middle, or go back into it.</summary>
    public void Zoom(bool isOpening)
    {
        visual.Shapes.Clear();
        OverlayAnimation.SetScale(this, Stretch.None);
        OverlayAnimation.SetOpacity(this, 1);
        var ink = OverlayUi.Theme.Brush("ink").Color;
        Vector2 whole = new((float)Width - 1, (float)Height - 1), middle = new((float)Width / 2, (float)Height / 2), corner = new(0.5f, 0.5f);
        for (var step = 0; step < 4; step++)
        {
            var outline = compositor.CreateRectangleGeometry();
            // Closed until its turn: a rectangle of nothing is not seen.
            (outline.Size, outline.Offset) = isOpening ? (Vector2.Zero, middle) : (whole, corner);
            visual.Shapes.Add(Stroke(outline, 1, ink));
            // The way back is the same film from its end.
            var (delay, seconds) = BubbleMotion.Outline(step);
            if (!isOpening) delay = BubbleMotion.OutlineSeconds - delay - seconds;
            Move(outline, "Size", isOpening ? whole : Vector2.Zero, delay, seconds);
            Move(outline, "Offset", isOpening ? corner : middle, delay, seconds);
        }
    }

    public void Clear() => visual.Shapes.Clear();

    CompositionSpriteShape Stroke(CompositionGeometry geometry, float width, Color color)
    {
        var shape = compositor.CreateSpriteShape(geometry);
        (shape.StrokeBrush, shape.StrokeThickness) = (compositor.CreateColorBrush(color), width);
        return shape;
    }

    void Move(CompositionGeometry geometry, string what, Vector2 to, double delay, double seconds)
    {
        var move = compositor.CreateVector2KeyFrameAnimation();
        move.InsertKeyFrame(1, to, compositor.CreateLinearEasingFunction());
        move.Duration = OverlayAnimation.Time(seconds);
        move.DelayTime = TimeSpan.FromSeconds(Math.Max(0, delay));
        geometry.StartAnimation(what, move);
    }
}
