using Microsoft.Graphics.Canvas;
using Microsoft.Graphics.Canvas.Brushes;
using Nu9ve.Stage;
using Windows.Foundation;
using Windows.UI;

namespace Devyat.Setup;

/// <summary>
/// La caja: el asa y el nombre arriba, los broches que tiemblan con el golpe y saltan al terminar, el piloto rojo y el
/// vúmetro, que mientras instala marca el avance. El arte está en Assets/&lt;estilo&gt;; aquí sólo se mueve.
/// </summary>
sealed partial class CaseScene(string style, bool printed) : StageScene
{
    StageLayer? box, handle, closed, open, name, shadow, lifted;
    CanvasRadialGradientBrush? lamp;
    CanvasLinearGradientBrush? glint;
    const double Seam = 298;
    double spring, speed, lid, lidSpeed, doneTime, owed;
    readonly record struct Spark(double X, double Y, double Vx, double Vy, double Age, double Life, double Size);
    readonly List<Spark> sparks = new(120);

    public override async Task LoadAsync(CanvasDevice device, double scale)
    {
        Dispose();
        var folder = Path.Combine(AppContext.BaseDirectory, "Assets", style);
        Task<StageLayer> Layer(string file, double x, double y, double w, double h) => StageArt.LoadAsync(device, folder, file, new Rect(x, y, w, h), scale);
        box = await Layer("caja", 43, 217, 673, 503);
        handle = await Layer("asa", 220, 20, 319.5, 226);
        closed = await Layer("broches", 182, 259, 395, 81);
        open = await Layer("abiertos", 182, 236, 395, 104);
        name = await Layer("nombre", 152, 119, 457.5, 126.5);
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
        doneTime = goal == 1 ? doneTime + frame.Delta : 0;
        if (frame.Delta <= 0)
        {
            (spring, speed, lid, lidSpeed) = (goal, 0, goal, 0);
            sparks.Clear();
            owed = 0;
        }
        for (var left = frame.Delta; left > 0; left -= 0.004)
        {
            var step = Math.Min(left, 0.004);
            speed += ((goal - spring) * 900 - speed * 26) * step;
            spring += speed * step;
            // La tapa pesa más que los broches. Espera a que se suelten.
            lidSpeed += (((doneTime > 0.12 ? 1 : 0) - lid) * 120 - lidSpeed * 11) * step;
            lid += lidSpeed * step;
        }
        var up = Math.Max(0, lid) * (15 + (frame.Delta > 0 ? 2.5 * frame.Level : 0));
        var before = session.Transform;
        session.Transform = System.Numerics.Matrix3x2.CreateTranslation(0, (float)-up) * before;
        Paint(session, handle);
        var top = new Rect(box.Place.X, box.Place.Y, box.Place.Width, Seam - box.Place.Y);
        session.DrawImage(box.Image, top, box.Source(top));
        session.Transform = before;
        using (session.CreateLayer(1, new Rect(0, Seam, 760, 770 - Seam)))
        {
            Paint(session, shadow);
            Paint(session, box);
        }
        Light(session, frame, up);
        session.Transform = System.Numerics.Matrix3x2.CreateTranslation(0, (float)-up) * before;
        Paint(session, lifted);
        Paint(session, name);
        if (!printed) Glint(session, frame.Time);
        session.Transform = before;
        Latches(session, frame);
        Lamp(session, frame);
        Meter(session, frame);
        Sparks(session, frame);
    }

    // En acero se suma la luz. En papel se imprime otra tinta.
    void Light(CanvasDrawingSession session, StageFrame frame, double up)
    {
        var warm = printed ? 0xF4E3A8u : 0xFFB45Cu;
        var hot = printed ? 0xFFF8E0u : 0xFFF2D6u;
        var waking = frame.Step == StageStep.Installing ? 0.15 + 0.75 * frame.Progress * (0.6 + 0.4 * frame.Beat) : 0;
        var brightness = Math.Max(waking, Math.Clamp(lid, 0, 1) * (0.75 + 0.25 * frame.Beat));
        if (brightness < 0.01) return;
        var middle = (float)(Seam - up / 2);
        if (up > 0.3) session.FillRectangle(50, (float)(Seam - up - 1), 659, (float)up + 3, Rgb(warm));
        var prior = session.Blend;
        if (!printed) session.Blend = CanvasBlend.Add;
        for (var i = 8; i > 0; i--)
        {
            var radius = (float)(i * (1.3 + 3.2 * brightness));
            session.FillRectangle(50 + i, middle - radius, 659 - 2 * i, radius * 2, Rgb(warm, 0.08 * brightness));
        }
        session.FillRectangle(50, middle - 1, 659, (float)Math.Max(2, up * 0.4), Rgb(hot, brightness));
        if (up > 0.3)
        {
            using var clip = session.CreateLayer(1, new Rect(46, 217 - up, 667, 234 + up));
            for (var i = 0; i < 18; i++)
            {
                var q = (i + 0.5) / 18;
                var x = (float)(50 + 659 * q);
                var band = frame.Delta > 0 ? frame.Bands[(int)(Math.Abs(q * 2 - 1) * 12)] : 0.45;
                for (var j = 1; j <= 8; j++)
                {
                    var length = (float)((48 + 78 * band) * j / 8 * Math.Min(lid, 1));
                    var spread = (float)((q * 2 - 1) * length * 0.9);
                    var ink = Rgb(warm, (0.04 + 0.065 * band) * brightness);
                    session.DrawLine(x, middle, x + spread, middle - length, ink, 14 + j);
                    session.DrawLine(x, middle, x + spread, middle + length, ink, 14 + j);
                }
            }
        }
        session.Blend = prior;
    }

    void Sparks(CanvasDrawingSession session, StageFrame frame)
    {
        if (frame.Step != StageStep.Done || frame.Delta <= 0)
        {
            sparks.Clear();
            owed = 0;
            return;
        }
        var dt = frame.Delta;
        if (lid > 0.3) owed += dt * (doneTime < 0.7 ? 110 : 5 + 16 * frame.Beat);
        var random = Random.Shared;
        while (owed >= 1)
        {
            owed--;
            if (sparks.Count >= 120) continue;
            var x = 70 + 620 * random.NextDouble();
            sparks.Add(new(x, Seam - 6, (x - 380) * 0.16 + random.NextDouble() * 52 - 26,
                -120 + 90 * random.NextDouble(), 0, 0.8 + 1.4 * random.NextDouble(), 1.2 + 1.8 * random.NextDouble()));
        }
        for (var i = sparks.Count - 1; i >= 0; i--)
        {
            var p = sparks[i];
            if (p.Age + dt >= p.Life) { sparks.RemoveAt(i); continue; }
            var vx = p.Vx * Math.Exp(-dt * 0.9);
            var vy = p.Vy + 60 * dt;
            p = sparks[i] = p with { Age = p.Age + dt, X = p.X + vx * dt, Y = p.Y + vy * dt, Vx = vx, Vy = vy };
            session.FillCircle((float)p.X, (float)p.Y, (float)p.Size, Rgb(printed ? 0xFFF8E0u : 0xFFD78Cu, 1 - p.Age / p.Life));
        }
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
