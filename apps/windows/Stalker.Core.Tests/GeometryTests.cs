using Xunit;

namespace Stalker.Core.Tests;

public class RegionMathTests
{
    static readonly SizeD Display = new(1920, 1080);

    [Fact]
    public void DrawsInAnyDirectionInsideTheDisplay()
    {
        Assert.Equal(new RectD(100, 50, 200, 150), RegionMath.Draw(new(300, 200), new(100, 50), Display));
        Assert.Equal(new RectD(1800, 900, 120, 180), RegionMath.Draw(new(1800, 900), new(5000, 5000), Display));
        // Near an edge it takes the edge.
        Assert.Equal(new RectD(0, 0, 400, 300), RegionMath.Draw(new(5, 7), new(400, 300), Display));
    }

    [Fact]
    public void ConfirmsWholePointsFromSixteen()
    {
        Assert.Null(RegionMath.Confirmed(new(10, 10, 15.9, 100), Display));
        Assert.Equal(new RectD(10, 10, 16, 16), RegionMath.Confirmed(new(10, 10, 16, 16), Display));
        Assert.Equal(new RectD(10, 20, 101, 51), RegionMath.Confirmed(new(10.4, 20.6, 100.2, 50), Display));
        // A display with a fraction of a point does not let it out.
        Assert.Equal(1280.5, RegionMath.Confirmed(new(100, 100, 1180.5, 300), new(1280.5, 720))!.Value.Right);
    }

    [Fact]
    public void FindsTheHandleUnderThePointer()
    {
        var region = new RectD(100, 100, 200, 100);
        foreach (var (handle, center) in RegionMath.Handles(region)) Assert.Equal(handle, RegionMath.HitTest(region, center));
        Assert.Equal(RegionHandle.Move, RegionMath.HitTest(region, region.Center));
        Assert.Equal(RegionHandle.Top, RegionMath.HitTest(region, new(150, 104)));
        Assert.Equal(RegionHandle.None, RegionMath.HitTest(region, new(320, 150)));
        Assert.Equal(RegionHandle.None, RegionMath.HitTest(default, new(0, 0)));
    }

    [Fact]
    public void DragsASideWithoutPassingTheOther()
    {
        var region = new RectD(100, 100, 200, 100);
        Assert.Equal(new RectD(150, 120, 150, 80), RegionMath.Drag(region, RegionHandle.TopLeft, 50, 20, Display));
        Assert.Equal(new RectD(284, 100, 16, 100), RegionMath.Drag(region, RegionHandle.Left, 900, 0, Display));
        Assert.Equal(new RectD(100, 100, 16, 100), RegionMath.Drag(region, RegionHandle.Right, -900, 0, Display));
        Assert.Equal(new RectD(0, 100, 300, 100), RegionMath.Drag(region, RegionHandle.Left, -94, 0, Display));
        Assert.Equal(1080, RegionMath.Drag(region, RegionHandle.Bottom, 0, 5000, Display).Bottom);
    }

    [Fact]
    public void MovesWholeAndSticksToTheEdges()
    {
        var region = new RectD(100, 100, 200, 100);
        Assert.Equal(new RectD(130, 90, 200, 100), RegionMath.Drag(region, RegionHandle.Move, 30, -10, Display));
        Assert.Equal(new RectD(0, 0, 200, 100), RegionMath.Drag(region, RegionHandle.Move, -95, -400, Display));
        Assert.Equal(new RectD(1720, 100, 200, 100), RegionMath.Drag(region, RegionHandle.Move, 1615, 0, Display));
        Assert.Equal(new RectD(1, 100, 200, 100), RegionMath.Nudge(new(0, 100, 200, 100), 1, 0, Display));
    }

    [Fact]
    public void BringsAnOldRegionInside()
    {
        Assert.Equal(new RectD(0, 0, 1280, 720), RegionMath.Fitted(new(900, 500, 2560, 1440), new(1280, 720)));
        Assert.Equal(new RectD(880, 420, 400, 300), RegionMath.Fitted(new(1500, 900, 400, 300), new(1280, 720)));
    }

    [Fact]
    public void PutsTheLabelWhereItFits()
    {
        var label = new SizeD(90, 20);
        Assert.Equal(new PointD(100, 206), RegionMath.LabelOrigin(new(100, 100, 200, 100), label, Display));
        Assert.Equal(new PointD(100, 874), RegionMath.LabelOrigin(new(100, 900, 200, 175), label, Display));
        Assert.Equal(new PointD(0, 0), RegionMath.LabelOrigin(new(0, 0, 1920, 1080), label, Display));
    }

    [Fact]
    public void ConvertsBetweenPixelsAndPointsOfADisplay()
    {
        // At 150 %, on the left of the main one.
        var display = new DisplayFrame(new RectD(-2880, 0, 2880, 1800), 1.5);
        Assert.Equal(new RectD(0, 0, 1920, 1200), display.Points);
        Assert.Equal(new PointD(100, 200), display.ToPoints(new PointD(-2730, 300)));
        Assert.Equal(new RectD(-2730, 300, 450, 150), display.ToPixels(new RectD(100, 200, 300, 100)));
        // Rounded as the engine crops, and never out of the display.
        Assert.Equal(new RectD(-2879, 0, 24, 24), display.ToPixels(new RectD(0.5, 0, 16, 16)));
        Assert.Equal(0, display.ToPixels(new RectD(1900, 0, 40, 40)).Right);
    }
}

/// <summary>The cases of <c>CameraGuideTests.swift</c>.</summary>
public class CameraGuideMathTests
{
    static readonly SizeD Hd = new(1920, 1080);
    static readonly SizeD Laptop = new(2880, 1800);

    static void Near(double expected, double actual, double tolerance = 0.0001) => Assert.InRange(actual, expected - tolerance, expected + tolerance);

    [Fact]
    public void MatchesClippersLegacyPip()
    {
        var guide = new CameraGuide { Canvas = GuideCanvas.Hd1080p };
        Assert.Equal(new RectD(1499, 101, 344, 460), guide.PipRect(Hd));
        Assert.Equal(new RectD(1499, 519, 344, 460), (guide with { Corner = GuideCorner.BottomRight }).PipRect(Hd));
        Assert.Equal(77, (guide with { Corner = GuideCorner.TopLeft }).PipRect(Hd).X);
    }

    [Fact]
    public void SizesFollowClippersTable()
    {
        var wide = new CameraGuide { Aspect = GuideAspect.Wide, Size = GuideSize.Xl, Canvas = GuideCanvas.Hd43 };
        Assert.Equal(new SizeD(674, 380), wide.PipRect(new(1440, 1080)).Size);
        var square = new CameraGuide { Aspect = GuideAspect.Square, Size = GuideSize.S };
        Assert.Equal(new SizeD(500, 500), square.PipRect(Laptop).Size);
    }

    [Fact]
    public void SitsOverTheRecordedScreen()
    {
        var own = new CameraGuide().Frame(Hd);
        Near(1499.0 / 1920, own.X);
        Near(89.0 / 1080, own.Y);
        // A 16:10 screen in a 16:9 edit: the right corner passes the screen's edge.
        var guide = new CameraGuide { Canvas = GuideCanvas.Hd1080p };
        var laptop = guide.Frame(Laptop);
        Assert.True(laptop.Right > 1);
        Near(101.0 / 1080, laptop.Y);
        Near(16.0 / 1080, guide.RadiusFraction(Hd));
        Assert.Equal(0, guide.RadiusFraction(default));
    }

    [Fact]
    public void ADraggedGuideLandsOnTheNearestCorner()
    {
        Assert.Equal(GuideCorner.TopLeft, CameraGuideMath.NearestCorner(new(0.2, 0.1)));
        Assert.Equal(GuideCorner.TopRight, CameraGuideMath.NearestCorner(new(0.9, 0.2)));
        Assert.Equal(GuideCorner.BottomLeft, CameraGuideMath.NearestCorner(new(0.1, 0.8)));
        Assert.Equal(GuideCorner.BottomRight, CameraGuideMath.NearestCorner(new(0.7, 0.9)));
        // On a display that does not start at 0,0.
        var area = new RectD(-1920, 0, 1920, 1080);
        Assert.Equal(GuideCorner.BottomLeft, new CameraGuide().Dropped(new RectD(-1800, 700, 300, 300), area).Corner);
    }

    [Fact]
    public void SplitFollowsClippersPose()
    {
        var guide = new CameraGuide { Layout = GuideLayout.SplitFocus, Corner = GuideCorner.TopLeft, Canvas = GuideCanvas.Hd1080p };
        var left = guide.Composition(Hd);
        Assert.Equal(new RectD(0, 0, 640, 1080), left.Camera);
        Near(672, left.Screen!.Value.X, 0.5);
        Near(1216, left.Screen.Value.Width, 0.5);
        guide = guide with { Corner = GuideCorner.BottomRight };
        Assert.Equal(new RectD(1280, 0, 640, 1080), guide.Composition(Hd).Camera);
        Assert.Equal(960, (guide with { Layout = GuideLayout.SplitEqual }).Composition(Hd).Camera!.Value.Width);
    }

    [Fact]
    public void SideLayoutsMirrorWithTheCorner()
    {
        var rail = new CameraGuide { Layout = GuideLayout.CineRail, Corner = GuideCorner.TopLeft, Canvas = GuideCanvas.Hd1080p };
        var left = rail.Composition(Hd).Camera!.Value;
        Near(67.2, left.X, 0.01);
        Near(403.2, left.Width, 0.01);
        Near(1920 - 67.2, (rail with { Corner = GuideCorner.TopRight }).Composition(Hd).Camera!.Value.Right, 0.01);
        var diptych = new CameraGuide { Layout = GuideLayout.Diptych, Corner = GuideCorner.BottomLeft, Canvas = GuideCanvas.Hd1080p }.Composition(Hd);
        Assert.True(diptych.Screen!.Value.X > diptych.Camera!.Value.Right);
        // The doors: the one on the right is in front.
        Assert.False(new CameraGuide { Layout = GuideLayout.Doors, Corner = GuideCorner.TopLeft }.Composition(Hd).IsCameraOnTop);
        Assert.True(new CameraGuide { Layout = GuideLayout.Doors }.Composition(Hd).IsCameraOnTop);
    }

    [Fact]
    public void FullScreenLayoutsShowOneOfThem()
    {
        var screen = new CameraGuide { Layout = GuideLayout.Screen }.Composition(Laptop);
        Assert.Null(screen.Camera);
        Assert.NotNull(screen.Screen);
        var only = new CameraGuide { Layout = GuideLayout.Camera };
        Assert.Null(only.Composition(Laptop).Screen);
        Assert.Equal(new RectD(0, 0, 2880, 1800), only.Composition(Laptop).Camera);
        Assert.Null(only.CameraOverScreen(Laptop));
    }

    [Fact]
    public void PortraitFramesOfferOnlyWhatClipperDraws()
    {
        Assert.Equal(new[] { GuideLayout.Pip, GuideLayout.Screen, GuideLayout.Camera }, CameraGuideMath.Available(1080, 1920));
        Assert.Equal(9, CameraGuideMath.Available(1920, 1080).Count);
    }

    [Fact]
    public void TheOverlayIsCutToTheRecordedArea()
    {
        var area = new RectD(100, 50, 1920, 1080);
        var frame = new CameraGuide().OverlayFrame(area, Hd);
        Near(100 + 1499, frame.X, 1);
        Near(50 + 89, frame.Y, 1);
        var laptop = new RectD(0, 0, 1440, 900);
        Assert.Equal(1440, new CameraGuide { Canvas = GuideCanvas.Hd1080p }.OverlayFrame(laptop, Laptop).Right);
        Assert.Equal(new SizeD(1920, 1200), CameraGuideMath.VideoSize(Laptop, 1920));
        Assert.Equal(Laptop, CameraGuideMath.VideoSize(Laptop, 3840));
    }

    [Fact]
    public void TheCardSitsInItsCorner()
    {
        var (picture, card) = new CameraGuide { Layout = GuideLayout.Diptych }.CardFrame(new RectD(0, 0, 1920, 1040), Hd);
        Near(157.5, picture);
        Assert.Equal(new RectD(1604, 16, 300, 266), card);
    }

    static TimeSpan At(double seconds) => TimeSpan.FromMilliseconds(Math.Round(seconds * 1000));

    [Fact]
    public void WritesOneLinePerGesture()
    {
        var settler = new CameraGuideSettler();
        var topLeft = new CameraGuide { Corner = GuideCorner.TopLeft };
        var last = new CameraGuide { Corner = GuideCorner.BottomRight, Size = GuideSize.Xl };
        settler.Propose(topLeft, At(0));
        Assert.Null(settler.Pending); // Not recording: nothing.
        settler.Begin(new CameraGuide(), At(10));
        Assert.Null(settler.Settle(At(10.1)));
        // A change in the first moments replaces the first line and keeps its time.
        settler.Propose(topLeft, At(10.2));
        Assert.Null(settler.Settle(At(10.4)));
        Assert.Equal(new CameraGuideSettler.Line(topLeft, At(10), IsStart: true), settler.Settle(At(10.5)));
        // A burst is one line, the last state, at the time of the last.
        settler.Propose(new CameraGuide(), At(20));
        settler.Propose(last with { Size = GuideSize.M }, At(20.15));
        settler.Propose(last, At(20.25));
        Assert.Equal(At(20.55), settler.Due);
        Assert.Null(settler.Settle(At(20.5)));
        var burst = settler.Settle(At(20.55));
        Assert.Equal(new CameraGuideSettler.Line(last, At(20.25), IsStart: false), burst);
        Assert.Equal(300.0, burst!.SettledMsAgo(At(20.55)), 3);
        // There and back before it settles: nothing.
        settler.Propose(topLeft, At(30));
        settler.Propose(last, At(30.1));
        Assert.Null(settler.Pending);
        Assert.Null(settler.Settle(At(31)));
        // Stopping drops what has not settled.
        settler.Propose(new CameraGuide { Layout = GuideLayout.Screen }, At(40));
        settler.End();
        Assert.Null(settler.Settle(At(41)));
    }

    [Fact]
    public void ADisplayHasTheIdTheEngineGaveToItsPlace()
    {
        static SourceChoice Display(string id, double x) =>
            new() { DisplayId = id, Screen = new RecordedScreen { DisplayId = id, X = x, Width = 1920, Height = 1080 } };
        var left = new RectD(-1920, 0, 1920, 1080);
        var names = new DisplayNames();
        Assert.Null(names.At(left));
        names.Learn([Display("A", 0), Display("B", -1920), new SourceChoice { Label = "Una ventana" }], names.Version);
        Assert.Equal(("B", (string?)null), (names.At(left), names.At(new RectD(-1920, 0, 1920, 1200))));
        // The displays changed while the engine was answering: what it says is of the ones before.
        var asked = names.Version;
        names.Forget();
        names.Learn([Display("A", -1920)], asked);
        Assert.False(names.IsKnown);
        Assert.Null(names.At(left));
    }
}
