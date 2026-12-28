using System.Text.Json.Serialization;

namespace Stalker.Core;

/// <summary>How Clipper puts screen and camera together.</summary>
[JsonConverter(typeof(WireEnumConverter<GuideLayout>))]
public enum GuideLayout
{
    [JsonStringEnumMemberName("pip")] Pip,
    [JsonStringEnumMemberName("pip_center")] PipCenter,
    [JsonStringEnumMemberName("split_focus")] SplitFocus,
    [JsonStringEnumMemberName("split_equal")] SplitEqual,
    [JsonStringEnumMemberName("cine_rail")] CineRail,
    [JsonStringEnumMemberName("diptych")] Diptych,
    [JsonStringEnumMemberName("doors")] Doors,
    /// <summary>Only the screen.</summary>
    [JsonStringEnumMemberName("screen")] Screen,
    /// <summary>Only the camera.</summary>
    [JsonStringEnumMemberName("camera")] Camera,
}

[JsonConverter(typeof(WireEnumConverter<GuideCorner>))]
public enum GuideCorner
{
    [JsonStringEnumMemberName("top_left")] TopLeft,
    [JsonStringEnumMemberName("top_right"), UnknownName] TopRight,
    [JsonStringEnumMemberName("bottom_left")] BottomLeft,
    [JsonStringEnumMemberName("bottom_right")] BottomRight,
}

[JsonConverter(typeof(WireEnumConverter<GuideAspect>))]
public enum GuideAspect
{
    [JsonStringEnumMemberName("3:4")] Portrait,
    [JsonStringEnumMemberName("1:1")] Square,
    [JsonStringEnumMemberName("4:3")] Classic,
    [JsonStringEnumMemberName("16:9")] Wide,
}

[JsonConverter(typeof(WireEnumConverter<GuideSize>))]
public enum GuideSize
{
    [JsonStringEnumMemberName("s")] S,
    [JsonStringEnumMemberName("m"), UnknownName] M,
    [JsonStringEnumMemberName("l")] L,
    [JsonStringEnumMemberName("xl")] Xl,
}

/// <summary>The edit's frame: the screen's own, or a preset.</summary>
[JsonConverter(typeof(WireEnumConverter<GuideCanvas>))]
public enum GuideCanvas
{
    [JsonStringEnumMemberName("source")] Source,
    [JsonStringEnumMemberName("hd_1080p")] Hd1080p,
    [JsonStringEnumMemberName("hd_4_3")] Hd43,
}

/// <summary>
/// Where Clipper will put the camera over the recording (<c>CameraGuide.swift</c>): <c>camera_guide_set</c> and
/// <c>settings.camera_guide</c>. What is missing or unknown is Clipper's default. Its geometry is in
/// <see cref="CameraGuideMath"/>.
/// </summary>
public sealed record CameraGuide
{
    public GuideLayout Layout { get; init; }
    public GuideCorner Corner { get; init; } = GuideCorner.TopRight;
    public GuideAspect Aspect { get; init; }
    public GuideSize Size { get; init; } = GuideSize.M;
    public GuideCanvas Canvas { get; init; }
    /// <summary>In pixels of a frame of 1080.</summary>
    public int Radius { get; init; } = 16;

    /// <summary>The camera's side, for the layouts that put it on the left or the right.</summary>
    [JsonIgnore] public bool IsCameraOnRight => !Corner.IsLeft();
}

/// <summary>The guide's options and their words.</summary>
public static class CameraGuideText
{
    public static bool IsTop(this GuideCorner corner) => corner is GuideCorner.TopLeft or GuideCorner.TopRight;
    public static bool IsLeft(this GuideCorner corner) => corner is GuideCorner.TopLeft or GuideCorner.BottomLeft;

    public static string Title(this GuideCorner corner) => corner switch
    {
        GuideCorner.TopLeft => "arriba a la izquierda",
        GuideCorner.TopRight => "arriba a la derecha",
        GuideCorner.BottomLeft => "abajo a la izquierda",
        _ => "abajo a la derecha",
    };

    public static string Title(this GuideCanvas canvas) => canvas switch
    {
        GuideCanvas.Source => "Como la pantalla",
        GuideCanvas.Hd1080p => "16:9 · 1920 × 1080",
        _ => "4:3 · 1440 × 1080",
    };

    public static string Title(this GuideLayout layout) => layout switch
    {
        GuideLayout.Pip => "Cámara en una esquina",
        GuideLayout.PipCenter => "Cámara al centro",
        GuideLayout.SplitFocus => "Cámara a un lado (un tercio)",
        GuideLayout.SplitEqual => "Mitad y mitad",
        GuideLayout.CineRail => "Riel de cine",
        GuideLayout.Diptych => "Díptico",
        GuideLayout.Doors => "Puertas",
        GuideLayout.Screen => "Sólo la pantalla",
        _ => "Sólo la cámara",
    };

    public static string ShortTitle(this GuideLayout layout) => layout switch
    {
        GuideLayout.Pip => "Esquina",
        GuideLayout.PipCenter => "Centro",
        GuideLayout.SplitFocus => "Un tercio",
        GuideLayout.SplitEqual => "Mitades",
        GuideLayout.CineRail => "Riel",
        GuideLayout.Diptych => "Díptico",
        GuideLayout.Doors => "Puertas",
        GuideLayout.Screen => "Pantalla",
        _ => "Cámara",
    };

    /// <summary>What the shape and the size are called on their buttons: Clipper's own names.</summary>
    public static string Title(this GuideAspect aspect) => WireNames<GuideAspect>.Name(aspect);
    public static string Title(this GuideSize size) => WireNames<GuideSize>.Name(size).ToUpperInvariant();

    /// <summary>The one after it, back to the first at the end: what a click on the button does.</summary>
    public static GuideAspect Next(this GuideAspect aspect) => (GuideAspect)(((int)aspect + 1) % WireNames<GuideAspect>.All.Count);
    public static GuideSize Next(this GuideSize size) => (GuideSize)(((int)size + 1) % WireNames<GuideSize>.All.Count);

    /// <summary>The camera goes on the side of the corner.</summary>
    public static bool HasSide(this GuideLayout layout) => layout is GuideLayout.SplitFocus or GuideLayout.SplitEqual
        or GuideLayout.CineRail or GuideLayout.Diptych or GuideLayout.Doors;

    /// <summary>Clipper only draws it on a landscape frame.</summary>
    public static bool IsLandscapeOnly(this GuideLayout layout) =>
        layout is not (GuideLayout.Pip or GuideLayout.Screen or GuideLayout.Camera);

    public static bool ShowsCamera(this GuideLayout layout) => layout != GuideLayout.Screen;
}
