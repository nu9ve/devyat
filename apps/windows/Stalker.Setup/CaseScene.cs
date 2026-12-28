using Microsoft.Graphics.Canvas;
using Microsoft.Graphics.Canvas.Brushes;
using Nu9ve.Stage;
using Windows.Foundation;
using Windows.UI;

namespace Stalker.Setup;

/// <summary>
/// La caja: el asa y el nombre arriba, los broches que tiemblan con el golpe y saltan al terminar, el piloto rojo y el
/// vúmetro, que mientras instala marca el avance. El arte está en Assets/&lt;estilo&gt;; aquí sólo se mueve.
/// </summary>
sealed class CaseScene(string style, bool printed) : StageScene
{
    StageLayer? box, handle, closed, open, name, shadow, lifted;
    CanvasRadialGradientBrush? lamp;
    CanvasLinearGradientBrush? glint;
    double spring, speed;

    public override async Task LoadAsync(CanvasDevice device, double scale)
    {
        Dispose();
        var folder = Path.Combine(AppContext.BaseDirectory, "Assets", style);
        Task<StageLayer> Layer(string file, double x, double y, double w, double h) => StageArt.LoadAsync(device, folder, file, new Rect(x, y, w, h), scale);
        box = await Layer("caja", 43, 217, 673, 503);
        handle = await Layer("asa", 220, 20, 319.5, 226);
        closed = await Layer("broches", 182, 259, 395, 81);
        open = await Layer("abiertos", 182, 236, 395, 104);
        name = printed ? await Layer("nombre", 152, 119, 457.5, 126.5) : await Layer("nombre", 124, 119, 516.5, 103.5);
        shadow = StageArt.Shadow(device, box, 9, 0, 7, printed ? 0.4 : 0.62, scale);
        lifted = StageArt.Shadow(device, name, 4, 2, 5, 0.55, scale);
        lamp = new(device, [new() { Position = 0, Color = Rgb(0xFFE9E0, 0.95) }, new() { Position = 0.24f, Color = Rgb(0xFF3A2A, 0.75) }, new() { Position = 1, Color = Rgb(0xFF1A10, 0) }]) { Center = new(680, 372), RadiusX = 42, RadiusY = 42 };
        glint = new(device, [new() { Position = 0, Color = Rgb(0xFFFFFF, 0) }, new() { Position = 0.5f, Color = Rgb(0xFFF6E0, 0.30) }, new() { Position = 1, Color = Rgb(0xFFFFFF, 0) }]);
    }

    public override void Draw(CanvasDrawingSession session, StageFrame frame)
    {
        if (box is null || handle is null || closed is null || open is null || name is null || shadow is null || lifted is null) return;
        // Un resorte: al terminar los broches se pasan y vuelven.
        var goal = frame.Step == StageStep.Done ? 1.0 : 0;
        if (frame.Delta <= 0) (spring, speed) = (goal, 0);
        for (var left = frame.Delta; left > 0; left -= 0.004)
        {
            var step = Math.Min(left, 0.004);
            speed += ((goal - spring) * 900 - speed * 26) * step;
            spring += speed * step;
        }
        Paint(session, handle);
        Paint(session, shadow);
        Paint(session, box);
        Paint(session, lifted);
        Paint(session, name);
        if (!printed) Glint(session, frame.Time);
        Latches(session, frame);
        Lamp(session, frame);
        Meter(session, frame);
    }

    /// <summary>Un reflejo que cruza el metal cada tanto, sólo sobre lo pintado.</summary>
    void Glint(CanvasDrawingSession session, double t)
    {
        var x = (float)(t * 120 % 2600) - 300;
        if (x > 800) return;
        glint!.StartPoint = new(x, 0);
        glint.EndPoint = new(x + 90, 40);
        using var light = new CanvasCommandList(session);
        using (var draw = light.CreateDrawingSession()) draw.FillRectangle(x - 20, 20, 160, 310, glint);
        session.DrawImage(light, 0, 0, new Rect(x - 20, 20, 160, 310), 1, CanvasImageInterpolation.Linear, CanvasComposite.SourceAtop);
    }

    void Latches(CanvasDrawingSession session, StageFrame frame)
    {
        var layer = spring > 0.5 ? open! : closed!;
        var half = layer.Place.Width / 2;
        for (var i = 0; i < 2; i++)
        {
            var shake = frame.Step == StageStep.Installing ? frame.Beat * 1.8 * (i == 0 ? 1 : -1) * (0.3 + frame.Progress) : 0;
            var jump = spring > 0.5 ? -9 * (spring - 1) : 0;
            var area = new Rect(layer.Place.X + i * half, layer.Place.Y, half, layer.Place.Height);
            session.DrawImage(layer.Image, new Rect(area.X, area.Y + shake + jump, area.Width, area.Height), layer.Source(area), 1, CanvasImageInterpolation.Linear);
        }
    }

    void Lamp(CanvasDrawingSession session, StageFrame frame)
    {
        // Reposo: respira despacio. Instalando: late con la música. Listo: encendido.
        var light = frame.Step switch
        {
            StageStep.Done => 0.95,
            StageStep.Installing => 0.3 + 0.65 * frame.Beat,
            _ => 0.28 + 0.22 * Math.Sin(frame.Time * 1.3) + 0.15 * frame.Beat,
        };
        lamp!.Opacity = (float)Math.Clamp(light, 0, 1);
        if (!printed) session.Blend = CanvasBlend.Add;
        session.FillCircle(680, 372, 42, lamp);
        session.Blend = CanvasBlend.SourceOver;
    }

    void Meter(CanvasDrawingSession session, StageFrame frame)
    {
        const int Count = 14;
        var level = frame.Step == StageStep.Welcome ? frame.Level * 13 : frame.Progress * Count;
        for (var i = 0; i < Count; i++)
        {
            var color = i > 11 ? Rgb(0xFF4A3A) : i > 8 ? Rgb(0xF0B43C) : Rgb(0x9ED05A);
            var on = i < level;
            float x = 672.5f, y = 617.5f - i * 9.3f;
            if (on && !printed) session.FillRoundedRectangle(x - 3, y - 3, 21, 12.5f, 4, 4, Color.FromArgb(46, color.R, color.G, color.B));
            session.FillRoundedRectangle(x, y, 15, 6.5f, 1, 1, Color.FromArgb((byte)(on ? 255 : 30), color.R, color.G, color.B));
        }
    }

    public override void Dispose()
    {
        foreach (var layer in new[] { box, handle, closed, open, name, shadow, lifted }) layer?.Dispose();
        lamp?.Dispose();
        glint?.Dispose();
        box = null;
    }
}
