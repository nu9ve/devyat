using System.Runtime.InteropServices;
using Microsoft.UI.Dispatching;
using Stalker.Platform;
using Windows.Media.Core;
using Windows.Media.Playback;
using Windows.Storage;

namespace Stalker.Settings;

/// <summary>
/// Plays one file at a time for a page: a note or a sample. The page stops it when it goes out of view. In the interface's
/// thread.
/// </summary>
sealed class AudioPlayer(DispatcherQueue dispatcher)
{
    MediaPlayer? player;
    /// <summary>Another one makes what was on its way be for nobody.</summary>
    int turn;

    /// <summary>The id of what sounds; null in silence.</summary>
    public string? Playing { get; private set; }

    /// <summary>Something started or ended.</summary>
    public event Action? Changed;
    /// <summary>What went wrong, in words.</summary>
    public event Action<string>? Failed;

    /// <summary>Plays it, or stops it when it is what sounds.</summary>
    /// <param name="gainDb">Only down: the system does not play over the original.</param>
    public async void Toggle(string id, string path, double gainDb = 0, bool loops = false)
    {
        var wasPlaying = Playing == id;
        Stop();
        if (wasPlaying) return;
        var mine = turn;
        Playing = id;
        Sounds.IsPlaying = true;
        Changed?.Invoke();
        try
        {
            var file = await StorageFile.GetFileFromPathAsync(path);
            if (mine != turn) return;
            var made = new MediaPlayer
            {
                Source = MediaSource.CreateFromStorageFile(file), IsLoopingEnabled = loops, Volume = Math.Pow(10, Math.Min(gainDb, 0) / 20),
                AudioCategory = MediaPlayerAudioCategory.Media,
            };
            // The keys of the keyboard and the card of Windows are for music, not for this.
            made.CommandManager.IsEnabled = false;
            made.MediaEnded += (_, _) => dispatcher.TryEnqueue(() => End(mine, null));
            made.MediaFailed += (_, _) => dispatcher.TryEnqueue(() => End(mine, "Windows no pudo reproducir este audio."));
            player = made;
            made.Play();
        }
        catch (Exception error) when (error is FileNotFoundException or DirectoryNotFoundException)
        {
            End(mine, "El archivo ya no está ahí.");
        }
        catch (Exception error) when (error is COMException or UnauthorizedAccessException or IOException or ArgumentException)
        {
            End(mine, "No se pudo abrir este audio.");
        }
    }

    public void Stop()
    {
        turn++;
        var last = player;
        player = null;
        if (last is not null)
        {
            last.Pause();
            (last.Source as IDisposable)?.Dispose();
            last.Dispose();
        }
        if (Playing is null) return;
        Playing = null;
        Sounds.IsPlaying = false;
        Changed?.Invoke();
    }

    void End(int which, string? problem)
    {
        if (which != turn) return;
        Stop();
        if (problem is not null) Failed?.Invoke(problem);
    }
}
