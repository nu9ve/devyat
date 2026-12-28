using Nu9ve.Sound;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Sound;
using Stalker.Core;

namespace Stalker.Platform;

/// <summary>
/// The sounds of <see cref="StalkerSounds"/> with the suite's preferences (nu9ve-sound-v1): on by default, one switch away
/// from quiet, and with the voice of the skin. While the suite records, also with «Sonidos mientras se graba» (§7).
/// In the interface's thread. QA never sounds.
/// </summary>
public static class Sounds
{
    /// <summary>
    /// The <c>sound</c> object of the contract, apart from <c>theme.json</c>: <c>ThemePreferences</c> of the core writes that
    /// file without it.
    /// </summary>
    const string File = "sound.json", NoticeFile = "sound-notice.txt";

    static NuSoundPlayer? player;
    static InterfaceSounds? sounds;
    static SoundSettings settings = SoundSettings.Default;
    static StalkerState? state;
    static ThemeSkin? skin;

    /// <summary>The person changed something of the sounds, wherever it was.</summary>
    public static event Action? Changed;

    /// <summary>The line «Los sonidos de la interfaz están encendidos» (§7), from the first sound ever until it is closed.</summary>
    public static bool ShowsNotice { get; private set; }

    /// <summary>A page plays a note or a sample.</summary>
    public static bool IsPlaying { get; set; }

    /// <summary>Stored at once. The page of Configuración writes it whole.</summary>
    public static SoundSettings Settings
    {
        get => settings;
        set
        {
            if (settings == value) return;
            settings = value;
            Storage.Write(File, value.ToCanonicalString());
            Changed?.Invoke();
        }
    }

    public static bool IsMuted
    {
        get => !settings.Enabled;
        set => Settings = settings with { Enabled = !value };
    }

    /// <summary>After <see cref="ThemeService.Install"/>, once.</summary>
    /// <param name="now">What the engine says of who records.</param>
    public static void Install(StalkerState now)
    {
        if (Storage.Read(File) is { } saved) settings = SoundSettings.Read(saved);
        if (Storage.IsQa || player is not null) return;
        // A build without the pack of files (build\sounds): there is nothing to play nor to tell.
        var pack = Path.Combine(AppContext.BaseDirectory, "Assets", "sounds");
        if (!Directory.Exists(pack)) return;
        state = now;
        skin = ThemeService.Current.Roles.Skin;
        player = new NuSoundPlayer(NuSoundPlayer.Folder(pack));
        sounds = new InterfaceSounds(player, Voice(), settings, SoundContext.Calm, noticeShown: Storage.Read(NoticeFile) is not null);
        sounds.FirstSound += (_, _) =>
        {
            Storage.Write(NoticeFile, "1");
            ShowsNotice = true;
            Changed?.Invoke();
        };
        ThemeService.Current.Changed += OnTheme;
    }

    public static void CloseNotice()
    {
        ShowsNotice = false;
        Changed?.Invoke();
    }

    /// <summary>
    /// One moment of the engine: its <c>cue</c>, as <see cref="StalkerSounds.Cue"/> knows it. It sounds as the end of a
    /// recording does, when somebody may still be recording: the engine already decided.
    /// </summary>
    public static void Play(string? cue)
    {
        if (StalkerSounds.Cue(cue) is { } signal) Play(signal, isRecording: false);
    }

    /// <summary>Something of the interface: a page, a window or the bubble of a note.</summary>
    public static void Play(SoundCue signal)
    {
        if (state is { Recording: { HearsStalker: false } recording }) Play(signal, recording.WantsQuiet);
    }

    static void Play(SoundCue signal, bool isRecording)
    {
        if (sounds is null || state is null) return;
        sounds.Settings = settings with { WhileRecording = StalkerSounds.Policy(state.Settings) };
        // Stalker lives in the notification area: what it does sounds with another app in front, as in the Mac.
        sounds.Context = new SoundContext(Active: true, SoundSystem.SystemEffects(), isRecording, IsPlaying || state.Monitor.Testing, SoundSystem.ScreenReader());
        sounds.Play(signal);
    }

    public static void Uninstall()
    {
        ThemeService.Current.Changed -= OnTheme;
        sounds = null;
        player?.Dispose();
        player = null;
    }

    static void OnTheme(bool _)
    {
        if (sounds is null) return;
        sounds.Theme = Voice();
        var now = ThemeService.Current.Roles.Skin;
        if (now == skin) return;
        // Another skin says so in its own voice (§3).
        skin = now;
        Play(new SoundCue(SoundCueKind.SpaceEntered));
    }

    static SoundTheme? Voice() => SoundVoices.ForSkin(ThemeService.Current.Roles.Skin, ThemeService.Current.Roles.Dark);
}
