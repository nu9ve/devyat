using Nu9ve.Engine;
using Stalker.Core;

namespace Stalker.Overlays;

/// <summary>
/// The displays as every overlay sees them: where they are now, as Windows says, with the ids the engine gives them. On the
/// interface's thread.
/// </summary>
internal static class EngineDisplays
{
    /// <summary>The engine answers in a moment; after this the ids are worked out here.</summary>
    static readonly TimeSpan Patience = TimeSpan.FromSeconds(1);

    static readonly DisplayNames names = new();
    /// <summary>Tells when the displays change, which a window has to do. Never shown: a hidden one is told too.</summary>
    static OverlayWindow? watcher;
    static Task? learning;

    /// <summary>The displays, their scale or the taskbar changed.</summary>
    public static event Action? Changed;

    public static IReadOnlyList<OverlayDisplay> Now()
    {
        Watch();
        return OverlayNative.Displays(names);
    }

    /// <summary>Asks the engine for the ids, unless they are known. It never fails nor takes long.</summary>
    public static async Task LearnAsync(EngineClient client)
    {
        if (names.IsKnown) return;
        // Before asking, so no change is missed.
        Watch();
        if (learning is not { IsCompleted: false }) learning = AskAsync(client);
        await Task.WhenAny(learning, Task.Delay(Patience));
    }

    static async Task AskAsync(EngineClient client)
    {
        var version = names.Version;
        try { names.Learn((await client.SourcesAsync(CaptureMode.Display)).Displays, version); }
        catch (Exception error) when (error is EngineException or OperationCanceledException) { }
    }

    static void Watch()
    {
        if (watcher is not null) return;
        watcher = new OverlayWindow("Stalker");
        watcher.DisplaysChanged += () =>
        {
            names.Forget();
            Changed?.Invoke();
        };
    }

    public static void Close()
    {
        watcher?.Close();
        watcher = null;
        names.Forget();
    }
}
