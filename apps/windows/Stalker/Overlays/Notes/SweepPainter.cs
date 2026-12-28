using System.Numerics;
using System.Runtime.InteropServices;
using Microsoft.Graphics.Canvas;
using Microsoft.Graphics.Canvas.Brushes;
using Microsoft.Graphics.Canvas.Effects;
using Microsoft.Graphics.Canvas.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Stalker.Core;
using Windows.Foundation;
using Windows.Graphics.DirectX;
using Windows.UI;

namespace Stalker.Overlays;

/// <summary>
/// A display drawn over itself, with the wave crossing it. It paints with the refreshes of the screen while the wave runs,
/// and afterwards only when a new picture of the screen comes. Everything inside is in physical pixels.
/// </summary>
internal sealed class SweepPainter : IDisposable
{
    readonly CanvasDevice device;
    readonly SizeD size;
    readonly double scale;
    readonly CanvasSwapChain chain;
    /// <summary>The screen as it is, softened, half its size on the way, and the whole frame before it is handed over.</summary>
    readonly CanvasRenderTarget sharp, soft, half, frame;
    readonly CanvasRenderTarget? mosaic, pattern;
    readonly PixelShaderEffect? wave;
    readonly FramePace pace = new(60);
    (SweepRun Run, TimeSpan Start, Action Done)? running;
    bool isSoft, isDisposed;

    /// <param name="shader">Null draws without the wave: only the screen, sharp or softened.</param>
    public SweepPainter(CanvasDevice device, OverlayDisplay display, SweepStyle style, byte[]? shader)
    {
        (this.device, Style) = (device, style);
        (size, scale) = (display.Frame.Pixels.Size, display.Frame.Scale);
        CanvasRenderTarget Target(double width, double height) =>
            new(device, Math.Max(1, (float)Math.Round(width)), Math.Max(1, (float)Math.Round(height)), 96);
        // The chain counts in points, as its panel; at the display's scale, it has its pixels.
        chain = new CanvasSwapChain(device, (float)(size.Width / scale), (float)(size.Height / scale), (float)(96 * scale), DirectXPixelFormat.B8G8R8A8UIntNormalized, 2, CanvasAlphaMode.Ignore);
        (sharp, soft, half, frame) = (Target(size.Width, size.Height), Target(size.Width, size.Height),
            Target(size.Width / 2, size.Height / 2), Target(size.Width, size.Height));
        if (style.Pixelate > 0) mosaic = Target(size.Width / (style.Pixelate * scale), size.Height / (style.Pixelate * scale));
        pattern = Pattern();
        if (shader is not null) wave = Wave(shader);
        Panel = new CanvasSwapChainPanel { SwapChain = chain, IsHitTestVisible = false };
    }

    public CanvasSwapChainPanel Panel { get; }
    public SweepStyle Style { get; }
    public bool HasWave => wave is not null;
    /// <summary>The graphics device went away, as with an update of its driver: nothing more can be painted.</summary>
    public event Action? Lost;

    /// <summary>A new picture of the screen.</summary>
    public void Take(CanvasBitmap picture)
    {
        Guard(() =>
        {
            using (var session = sharp.CreateDrawingSession())
                session.DrawImage(picture, Whole(sharp), picture.Bounds, 1, CanvasImageInterpolation.Linear, CanvasComposite.Copy);
            Soften();
            if (running is null) PaintRest();
        });
    }

    /// <summary>What is seen with no wave: the screen softened, or as it is.</summary>
    public void Rest(bool softened)
    {
        isSoft = softened;
        Guard(PaintRest);
    }

    /// <summary>Runs the wave: it leaves the screen behind it softened, or sharp.</summary>
    public void Play(SweepRun run, Action done)
    {
        Stop();
        isSoft = run.Direction == SweepDirection.Reveal;
        if (wave is null || !OverlayAnimation.Moves)
        {
            Guard(PaintRest);
            done();
            return;
        }
        running = (run, GlobalHotKeys.Now, done);
        CompositionTarget.Rendering += OnRefresh;
    }

    void Stop()
    {
        if (running is null) return;
        running = null;
        CompositionTarget.Rendering -= OnRefresh;
    }

    void OnRefresh(object? sender, object args)
    {
        if (running is not { } now) return;
        var t = (GlobalHotKeys.Now - now.Start).TotalSeconds;
        if (t >= now.Run.Seconds)
        {
            Stop();
            Guard(PaintRest);
            now.Done();
        }
        else if (pace.Take(t)) Guard(() => PaintWave(now.Run, t));
    }

    void PaintRest() => Present(isSoft ? soft : sharp);

    void PaintWave(SweepRun run, double t)
    {
        var effect = wave!;
        var at = run.At(t);
        var isReveal = run.Direction == SweepDirection.Reveal;
        effect.Source1 = isReveal ? soft : sharp;
        effect.Source2 = isReveal ? sharp : soft;
        var origin = run.Origin;
        var leanRadius = Math.Min(size.Width, size.Height) * 0.7;
        // How far a pixel is read from: the lens at the crest, and the lean, whose most is at a third of its radius.
        var reach = Style.Bend * at.Width * at.Strength * (1 + Style.Prism) + at.Lean * leanRadius * 4 / 27;
        effect.MaxSamplerOffset = (int)Math.Ceiling(reach) + 2;
        var values = effect.Properties;
        values["origin"] = Vector(origin);
        // Before it leaves the point, it is as if far behind it.
        values["radius"] = (float)(at.HasCrest ? at.Radius : -100 * at.Width);
        values["width"] = (float)at.Width;
        values["strength"] = (float)at.Strength;
        values["wobble"] = (float)(at.HasCrest ? Style.Wobble : 0);
        values["time"] = (float)t;
        values["lean"] = (float)at.Lean;
        values["leanRadius"] = (float)leanRadius;
        using (var session = frame.CreateDrawingSession())
            session.DrawImage(effect, Whole(frame), Whole(frame), 1, CanvasImageInterpolation.NearestNeighbor, CanvasComposite.Copy);
        Present(frame);
    }

    void Present(CanvasRenderTarget picture)
    {
        using (var session = chain.CreateDrawingSession(Color.FromArgb(255, 0, 0, 0)))
            session.DrawImage(picture, new Rect(0, 0, chain.Size.Width, chain.Size.Height), Whole(picture), 1, CanvasImageInterpolation.NearestNeighbor, CanvasComposite.Copy);
        chain.Present();
    }

    PixelShaderEffect Wave(byte[] shader)
    {
        var effect = new PixelShaderEffect(shader)
        {
            Source1Mapping = SamplerCoordinateMapping.Offset, Source2Mapping = SamplerCoordinateMapping.Offset,
            Source1BorderMode = EffectBorderMode.Hard, Source2BorderMode = EffectBorderMode.Hard,
        };
        var values = effect.Properties;
        values["extent"] = new Vector2((float)size.Width, (float)size.Height);
        values["dir"] = Style.Band is { } way ? Vector(way) : Vector2.Zero;
        values["front"] = Vector(Style.Front);
        values["crest"] = Vector(Style.Core);
        values["wakeColor"] = Vector(Style.Wake);
        values["wakeAmount"] = (float)Style.WakeStrength;
        values["lineAmount"] = (float)Style.Line;
        values["bendAmount"] = (float)Style.Bend;
        values["hard"] = Style.Hard ? 1f : 0f;
        values["bloom"] = (float)Style.Bloom;
        values["prism"] = (float)Style.Prism;
        return effect;
    }

    static Vector2 Vector(PointD point) => new((float)point.X, (float)point.Y);
    static Vector3 Vector(ThemeColor color) => new((float)color.Red, (float)color.Green, (float)color.Blue);
    static Rect Whole(CanvasBitmap picture) => new(0, 0, picture.SizeInPixels.Width, picture.SizeInPixels.Height);

    // The screen behind a note: blurred and darkened, or tinted to phosphor with scanlines, or under the 50 % pattern of
    // the period dialogs.

    void Soften()
    {
        // Blurred at half size: the same look for a quarter of the work, which a live screen needs.
        using (var toned = Toned())
        using (var session = half.CreateDrawingSession())
            session.DrawImage((ICanvasImage?)toned ?? sharp, Whole(half), Whole(sharp), 1, CanvasImageInterpolation.Linear, CanvasComposite.Copy);
        using var blur = new GaussianBlurEffect
        {
            Source = half, BlurAmount = (float)(Style.Blur * scale / 2), BorderMode = EffectBorderMode.Hard, Optimization = EffectOptimization.Speed,
        };
        ICanvasImage image = blur;
        var (from, interpolation) = (Whole(half), CanvasImageInterpolation.Linear);
        if (mosaic is not null)
        {
            using (var session = mosaic.CreateDrawingSession())
                session.DrawImage(blur, Whole(mosaic), Whole(half), 1, CanvasImageInterpolation.Linear, CanvasComposite.Copy);
            (image, from, interpolation) = (mosaic, Whole(mosaic), CanvasImageInterpolation.NearestNeighbor);
        }
        // Toward the two tones of a 1-bit screen without losing a dark one to black: lifted, then hard.
        using var hard = Style.OneBit ? new ColorMatrixEffect { Source = image, ColorMatrix = Tones(1.3, 0.12), ClampOutput = true } : null;
        var all = Whole(soft);
        using (var session = soft.CreateDrawingSession())
        {
            session.DrawImage(hard ?? image, all, from, 1, interpolation, CanvasComposite.Copy);
            if (Style.Dim > 0) session.FillRectangle(all, Color.FromArgb((byte)Math.Round(Style.Dim * 255), 0, 0, 0));
            if (pattern is null) return;
            using var tiles = new CanvasImageBrush(device, pattern)
            {
                ExtendX = CanvasEdgeBehavior.Wrap, ExtendY = CanvasEdgeBehavior.Wrap, Interpolation = CanvasImageInterpolation.NearestNeighbor,
                SourceRectangle = pattern.Bounds,
            };
            session.FillRectangle(all, tiles);
        }
    }

    ColorMatrixEffect? Toned()
    {
        if (Style.Phosphor is { } phosphor)
            return new() { Source = sharp, ColorMatrix = Tones(1, 0, isGray: true, phosphor), ClampOutput = true };
        return Style.Gray || Style.OneBit
            ? new() { Source = sharp, ColorMatrix = Tones(Style.OneBit ? 1.6 : 0.85, 0, isGray: true), ClampOutput = true } : null;
    }

    /// <summary>Contrast around the middle gray, a lift, and the color taken away or changed for another.</summary>
    static Matrix5x4 Tones(double contrast, double lift, bool isGray = false, ThemeColor? tint = null)
    {
        var color = tint ?? ThemeColor.White;
        float red = (float)(contrast * color.Red), green = (float)(contrast * color.Green), blue = (float)(contrast * color.Blue);
        float offset = (float)((1 - contrast) / 2 + lift);
        const float r = 0.2126f, g = 0.7152f, b = 0.0722f;
        // Each row is a channel that goes in, each column one that comes out.
        return isGray
            ? new()
            {
                M11 = r * red, M12 = r * green, M13 = r * blue, M21 = g * red, M22 = g * green, M23 = g * blue,
                M31 = b * red, M32 = b * green, M33 = b * blue, M44 = 1, M51 = offset, M52 = offset, M53 = offset,
            }
            : new() { M11 = red, M22 = green, M33 = blue, M44 = 1, M51 = offset, M52 = offset, M53 = offset };
    }

    /// <summary>A tile of what goes over the softened screen: the scanlines, or one dot out of two.</summary>
    CanvasRenderTarget? Pattern()
    {
        if (Style.Phosphor is null && !Style.Dither) return null;
        var isLines = Style.Phosphor is not null;
        var step = (float)Math.Max(1, Math.Round(isLines ? 2 * scale : scale));
        var tile = new CanvasRenderTarget(device, 2 * step, 2 * step, 96);
        using var session = tile.CreateDrawingSession();
        session.Antialiasing = CanvasAntialiasing.Aliased;
        session.Clear(Color.FromArgb(0, 0, 0, 0));
        if (isLines) session.FillRectangle(0, 0, 2 * step, step, Color.FromArgb(140, 0, 0, 0));
        else
        {
            // White dots on 1 bit (the gray desktop of a Macintosh), black on 9x (the gray of shutting down).
            var dot = Style.OneBit ? Color.FromArgb(102, 255, 255, 255) : Color.FromArgb(255, 0, 0, 0);
            session.FillRectangle(0, 0, step, step, dot);
            session.FillRectangle(step, step, step, step, dot);
        }
        return tile;
    }

    void Guard(Action paint)
    {
        if (isDisposed) return;
        try { paint(); }
        // Whatever Direct2D refuses, the note goes on without its glass.
        catch (Exception error) when (error is COMException or ObjectDisposedException or ArgumentException)
        {
            Stop();
            if (device.IsDeviceLost(error.HResult)) device.RaiseDeviceLost();
            Lost?.Invoke();
        }
    }

    public void Dispose()
    {
        if (isDisposed) return;
        isDisposed = true;
        Stop();
        Panel.SwapChain = null;
        Panel.RemoveFromVisualTree();
        wave?.Dispose();
        foreach (var target in new[] { sharp, soft, half, frame, mosaic, pattern }) target?.Dispose();
        chain.Dispose();
    }
}
