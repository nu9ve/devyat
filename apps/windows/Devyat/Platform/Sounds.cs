using Nu9ve.Sound;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Sound;
using Devyat.Core;

namespace Devyat.Platform;

/// <summary>
/// The sounds of <see cref="DevyatSounds"/> with the suite's preferences (nu9ve-sound-v1): the core's <see cref="AppSounds"/>
/// with where devyat keeps its settings and what it knows of the moment. While the suite records, also with «Sonidos mientras
/// se graba» (§7), which the engine keeps. In the interface's thread. QA never sounds.
/// </summary>
public static class Sounds
{
    /// <summary>
    /// The <c>sound</c> object of the contract, apart from <c>theme.json</c>: <c>ThemePreferences</c> of the core writes that
    /// file without it.
    /// </summary>
    const string File = "sound.json", NoticeFile = "sound-notice.txt";

    static SoundSettings saved = SoundSettings.Default;
    static DevyatState? state;
    static AppSounds? app;
    static AppSoundsPlayer? player;

    /// <summary>The person changed something of the sounds, wherever it was, or the first one sounded.</summary>
    public static event Action? Changed;

    /// <summary>The line «Los sonidos de la interfaz están encendidos» (§7), from the first sound ever until it is closed.</summary>
    public static bool ShowsNotice => app?.ShowsNotice == true;

    /// <summary>A page plays a note or a sample.</summary>
    public static bool IsPlaying { get; set; }

    public static SoundSettings Settings => app?.Settings ?? saved;

    /// <summary>Stored at once.</summary>
    public static void Change(Func<SoundSettings, SoundSettings> edit) => app?.Change(edit);

    public static bool IsMuted => !Settings.Enabled;
    public static void ToggleMuted() => app?.ToggleMuted();
    public static void Mute() => app?.Mute();
    public static void CloseNotice() => app?.DismissNotice();

    /// <summary>After <see cref="ThemeService.Install"/>, once.</summary>
    /// <param name="now">What the engine says of who records.</param>
    public static void Install(DevyatState now)
    {
        if (app is not null) return;
        state = now;
        if (Storage.Read(File) is { } text) saved = SoundSettings.Read(text);
        app = new AppSounds(new SoundSource
        {
            Settings = () => saved with { WhileRecording = DevyatSounds.Policy(now.Settings) },
            Save = Save,
            Look = AppSoundsPlayer.Look,
            Moment = Moment,
            NoticeShown = () => Storage.Read(NoticeFile) is not null,
            KeepNoticeShown = () => Storage.Write(NoticeFile, "1"),
        });
        app.Changed += () => Changed?.Invoke();
        app.NoticeChanged += () => Changed?.Invoke();
        // Without the pack of files (build\sounds) there is nothing to play nor to tell.
        player = AppSoundsPlayer.Attach(app);
    }

    public static void Uninstall()
    {
        player?.Dispose();
        player = null;
    }

    /// <summary>
    /// One moment of the engine: its <c>cue</c>, as <see cref="DevyatSounds.Cue"/> knows it. It sounds as the end of a
    /// recording does, when somebody may still be recording: the engine already decided.
    /// </summary>
    public static void Play(string? cue)
    {
        if (DevyatSounds.Cue(cue) is { } signal) Play(signal, isRecording: false);
    }

    /// <summary>Something of the interface: a page, a window or the bubble of a note.</summary>
    public static void Play(SoundCue signal)
    {
        if (state is { Recording: { HearsDevyat: false } recording }) Play(signal, recording.WantsQuiet);
    }

    static void Play(SoundCue signal, bool isRecording)
    {
        if (app is null || state is null) return;
        // The engine keeps this one, and it may have changed since.
        if (app.Settings.WhileRecording != DevyatSounds.Policy(state.Settings)) app.Reread();
        app.Play(signal, adjusting: moment => moment with { Recording = isRecording });
    }

    static void Save(SoundSettings next)
    {
        saved = next;
        Storage.Write(File, next.ToCanonicalString());
    }

    /// <summary>
    /// devyat lives in the notification area: what it does sounds with another app in front, as in the Mac. Another skin says
    /// so in its own voice (§3), but not inside a video.
    /// </summary>
    static SoundContext Moment() => new(Active: true, SoundSystem.SystemEffects(),
        state is { Recording: { HearsDevyat: true } or { WantsQuiet: true } }, IsPlaying || state?.Monitor.Testing == true, SoundSystem.ScreenReader());
}
