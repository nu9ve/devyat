using Nu9ve.Sound;

namespace Stalker.Core;

/// <summary>
/// What each sound of the engine is in the suite's language (nu9ve-sound-v1 §2), as the Mac. The engine already looked at
/// what the person wants while somebody records: what it asks for, sounds.
/// </summary>
public static class StalkerSounds
{
    /// <summary>Null for a sound this version does not know.</summary>
    public static SoundCue? Cue(string? cue) => cue switch
    {
        "recording_starts" => new SoundCue(SoundCueKind.ToggleOn),
        "countdown_cancelled" => new SoundCue(SoundCueKind.ToggleOff),
        "recording_saved" => new SoundCue(SoundCueKind.JobSucceeded),
        "recording_failed" => new SoundCue(SoundCueKind.JobFailed),
        "marker" => new SoundCue(SoundCueKind.Select),
        _ => null,
    };

    /// <summary>Another page of Configuración: towards where it is in the sidebar.</summary>
    public static SoundCue Page(int from, int to) => new(SoundCueKind.Tab, to > from ? 1 : -1);

    /// <summary>What the person wants while somebody in the suite records: the engine keeps it, for all of its sounds.</summary>
    public static SoundRecordingPolicy Policy(EngineSettings settings) => settings.SoundPolicy switch
    {
        EngineSettings.QuietAll => SoundRecordingPolicy.QuietAll,
        EngineSettings.QuietInterface => SoundRecordingPolicy.QuietInterface,
        _ => SoundRecordingPolicy.KeepPlaying,
    };
}
