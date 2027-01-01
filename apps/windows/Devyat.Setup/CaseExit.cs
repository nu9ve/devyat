using System.Numerics;
using Microsoft.Graphics.Canvas;
using Microsoft.Graphics.Canvas.Brushes;
using Microsoft.Graphics.Canvas.Geometry;
using Nu9ve.Stage;
using Windows.Foundation;

namespace Devyat.Setup;

sealed partial class CaseScene
{
    static double Ease(double value)
    {
        var t = Math.Clamp(value, 0, 1);
        return t * t * (3 - 2 * t);
    }

    /// <summary>El reloj de open, igual que en la Mac. Dos broches a 0,52 y 0,66 s y el acorde a 0,84 s.</summary>
    public static void Depart(CanvasDrawingSession session, StageDeparture exit, bool poster)
    {
        var hit = Math.Min(0.84, exit.Duration * 0.4);
        var tail = Math.Clamp((exit.Seconds - hit) / Math.Max(0.001, exit.Duration - hit), 0, 1);
        if (tail >= 1) return;
        using var ink = new CanvasCommandList(session);
        using (var draw = ink.CreateDrawingSession())
        {
            if (tail == 0) session.DrawImage(exit.Window);
            else if (poster) Film(session, draw, exit, tail);
            else Iris(session, draw, exit, tail);
            var glow = Ease(exit.Seconds / 0.12) * (1 - Ease(tail / 0.10));
            if (glow > 0)
            {
                var color = Rgb(poster ? 0xA81C14u : 0xFF6049u, glow);
                for (var side = -1; side <= 1; side += 2)
                {
                    var snap = Ease((exit.Seconds - (side < 0 ? 0.52 : 0.66)) / 0.12);
                    var x = (float)(381 + side * (252 - 10 * Ease(exit.Seconds / 0.52) - 3 * snap));
                    var width = (float)(2 + 2 * snap);
                    for (var sign = -1; sign <= 1; sign += 2)
                    {
                        var y = (float)(508 + sign * (158 - 6 * snap));
                        draw.DrawLine(x, y, x, y - sign * 30, color, width);
                        draw.DrawLine(x, y, x - side * 36, y, color, width);
                    }
                }
            }
            if (exit.Seconds >= hit && tail < 0.095)
                draw.FillRectangle(exit.Place, Rgb(0xFFFFFF, (poster ? 0.09 : 0.22) * (1 - Ease(tail / 0.095))));
        }
        // Ni el destello ni las hojas rellenan los huecos del asa.
        session.DrawImage(ink, 0, 0, exit.Place, 1, CanvasImageInterpolation.Linear, CanvasComposite.SourceAtop);
    }

    static void Iris(CanvasDrawingSession session, CanvasDrawingSession ink, StageDeparture exit, double tail)
    {
        var radius = 580 * Math.Pow(tail, 1.24);
        var angle = -0.48 + 1.32 * (1 - Math.Pow(1 - tail, 2));
        Vector2 PointAt(int i, double r, double twist = 0)
        {
            var a = angle + i * Math.PI / 4 + twist;
            return new((float)(381 + r * Math.Cos(a)), (float)(506 + r * Math.Sin(a)));
        }
        if (radius < 0.1) { session.DrawImage(exit.Window); return; }
        using var full = CanvasGeometry.CreateRectangle(session, exit.Place);
        using var aperture = CanvasGeometry.CreatePolygon(session, Enumerable.Range(0, 8).Select(i => PointAt(i, radius)).ToArray());
        using var outside = full.CombineWith(aperture, Matrix3x2.Identity, CanvasGeometryCombine.Exclude);
        using (session.CreateLayer(1, outside)) session.DrawImage(exit.Window);
        var depth = 184 * Ease(tail / 0.14);
        using var steel = new CanvasLinearGradientBrush(ink, [
            new() { Position = 0, Color = Rgb(0x101217) }, new() { Position = 0.33f, Color = Rgb(0x51565E) },
            new() { Position = 0.67f, Color = Rgb(0x181A1D) }, new() { Position = 1, Color = Rgb(0, 0) }]);
        for (var i = 0; i < 8; i++)
        {
            var a = PointAt(i, radius);
            var b = PointAt(i + 1, radius);
            var d = PointAt(i, radius + depth, 0.42);
            using var blade = CanvasGeometry.CreatePolygon(ink, [a, b, PointAt(i + 1, radius + depth, 0.42), d]);
            steel.StartPoint = a;
            steel.EndPoint = d;
            ink.FillGeometry(blade, steel);
            var rim = Rgb(0xFFB45C, 1 - tail);
            ink.DrawLine(d, a, rim, 2);
            ink.DrawLine(a, b, rim, 2);
        }
    }

    static void Film(CanvasDrawingSession session, CanvasDrawingSession ink, StageDeparture exit, double tail)
    {
        var width = (float)exit.Place.Width / 5;
        var paper = Rgb(0xF0DFB8);
        for (var i = 0; i < 5; i++)
        {
            var x = i * width;
            var travel = Ease((tail - i * 0.085) / 0.66);
            var y = (float)(exit.Place.Height * (1 - travel));
            if (y <= 0) continue;
            var strip = new Rect(x, 0, width, y);
            session.DrawImage(exit.Window, strip, strip);
            var length = (float)(195 * Ease(travel * 4));
            if (length <= 0) continue;
            using var clip = ink.CreateLayer(1, strip);
            var top = y - length;
            var color = Rgb((i % 3) switch { 0 => 0xAF261Bu, 1 => 0x232019u, _ => 0x797B43u });
            ink.FillRectangle(x, top, width, length, color);
            for (var j = 0; j < 10; j++)
            {
                ink.FillRoundedRectangle(x + 7, top + 6 + 20 * j, 9, 12, 2, 2, paper);
                ink.FillRoundedRectangle(x + width - 16, top + 6 + 20 * j, 9, 12, 2, 2, paper);
            }
            ink.DrawRectangle(x + 23, top + 10, width - 46, 175, paper, 2);
            var center = new Vector2(x + width / 2, top + 97);
            for (var j = 0; j < 12; j++)
            {
                var a = j * Math.PI / 6 + travel * 1.5;
                var ray = new Vector2((float)Math.Sin(a), (float)Math.Cos(a));
                ink.DrawLine(center + 29 * ray, center + 44 * ray, paper, 3);
            }
            ink.FillCircle(center, 21, paper);
        }
    }
}
