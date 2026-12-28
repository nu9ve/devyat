using Stalker.Core;
using Stalker.Settings.Parts;

namespace Stalker.Settings.Pages;

/// <summary>Video: how the picture is written.</summary>
public sealed class VideoPage : PageBase
{
    /// <summary>What a hardware H.264 encoder reaches; past it the engine asks for HEVC.</summary>
    const int H264Maximum = 4096;
    static readonly int[] Dimensions = [1280, 1920, 2560, 3840, 5120, 7680];

    readonly ChoiceRow<VideoCodec> codec;
    readonly ChoiceRow<int> frames;
    readonly ChoiceRow<int> dimension;
    readonly SliderRow bitrate;
    readonly SectionCard card;

    public VideoPage(AppServices services) : base(services)
    {
        codec = new("Códec", chosen => Preset.Edit(preset => preset with
        {
            Codec = chosen,
            // The engine would refuse the preset whole.
            MaximumDimension = chosen == VideoCodec.H264 && preset.MaximumDimension > H264Maximum ? 3840 : preset.MaximumDimension,
        }), [(VideoCodec.H264, $"H.264 · compatible (hasta {H264Maximum} px)"), (VideoCodec.Hevc, "HEVC · compacto")]);
        frames = new("Cuadros por segundo (máximo)", chosen => Preset.Edit(preset => preset with { FramesPerSecond = chosen }));
        dimension = new("Dimensión máxima", chosen => Preset.Edit(preset => preset with { MaximumDimension = chosen }));
        bitrate = new("Bitrate objetivo", 2, 120, 1, value => $"{value:0} Mbps", value => Preset.Edit(preset => preset with { VideoBitrateMbps = (int)value }, soon: true));
        card = new SectionCard("Video", "SDR Rec.709 con codificador por hardware. Nunca se amplía la fuente. Las pantallas quietas no generan cuadros repetidos (VFR).")
            .Add(codec, frames, dimension, bitrate);
        Root = Under(card);
    }

    protected override void Refresh()
    {
        var preset = Preset.Preset;
        card.IsEnabled = Preset.CanEdit;
        codec.Set(preset.Codec);
        // A value from elsewhere that is not one of the usual ones also shows.
        frames.Set(With(RecordingPreset.FrameRates, preset.FramesPerSecond).Select(value => (value, $"{value}")).ToArray(), preset.FramesPerSecond);
        var isH264 = preset.Codec == VideoCodec.H264;
        dimension.Set(With(Dimensions.Where(value => !isH264 || value <= H264Maximum), preset.MaximumDimension)
            .Select(value => (value, $"{value} px")).ToArray(), preset.MaximumDimension);
        dimension.Help = isH264 ? "Para 5120 o 7680 px elige HEVC." : null;
        bitrate.Set(preset.VideoBitrateMbps);
    }

    static IEnumerable<int> With(IEnumerable<int> values, int chosen) => values.Append(chosen).Distinct().Order();
}
