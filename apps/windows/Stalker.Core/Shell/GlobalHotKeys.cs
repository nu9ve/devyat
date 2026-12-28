using System.Collections.Concurrent;
using System.Diagnostics;
using System.Runtime.InteropServices;
using Nu9ve.Commands;
using Nu9ve.Shell;

namespace Stalker.Core;

/// <summary>Where Windows sends the shortcuts: <see cref="HotKeyThread"/>, or <see cref="HotKeyWindow"/> with one of the app's.</summary>
public interface IHotKeyTarget
{
    /// <summary>A registered shortcut was pressed, with its id. Once per press: holding it does not repeat.</summary>
    event Action<int>? Pressed;
    /// <summary>0, or the Windows error that refused it.</summary>
    int Register(int id, uint modifiers, uint virtualKey);
    void Unregister(int id);
}

/// <summary>A shortcut Windows did not give.</summary>
/// <param name="IsTaken">Another app, or Windows, has it.</param>
/// <param name="Text">What to tell the person.</param>
public sealed record HotKeyProblem(StalkerShortcut Shortcut, KeyChord Chord, bool IsTaken, string Text);

/// <summary>
/// Stalker's global shortcuts, with <c>RegisterHotKey</c>: no permission and no keyboard hook. Whether the keys are still
/// down is asked to Windows only after a press, until they are let go. Its events come through <c>post</c>.
/// </summary>
public sealed class GlobalHotKeys : IDisposable
{
    const uint ModAlt = 1, ModControl = 2, ModShift = 4, ModNoRepeat = 0x4000;
    const int AlreadyRegistered = 1409;
    static readonly TimeSpan ReleasePoll = TimeSpan.FromMilliseconds(15);

    readonly IHotKeyTarget target;
    readonly Action<Action> post;
    readonly Func<int, bool> isDown;
    readonly bool ownsTarget;
    readonly Lock gate = new();
    /// <summary>What the person wants registered, also while suspended; the key is the id Windows knows.</summary>
    readonly Dictionary<int, (StalkerShortcut Shortcut, KeyChord Chord)> wanted = new();
    readonly HashSet<int> registered = [];
    readonly HashSet<int> held = [];
    int suspensions;
    bool isDisposed;

    /// <param name="post">Runs the events in the interface's thread.</param>
    /// <param name="target">Null: a thread of its own.</param>
    /// <param name="isDown">Whether a virtual key is down; null asks Windows.</param>
    public GlobalHotKeys(Action<Action> post, IHotKeyTarget? target = null, Func<int, bool>? isDown = null)
    {
        this.post = post;
        ownsTarget = target is null;
        this.target = target ?? new HotKeyThread();
        this.isDown = isDown ?? (key => HotKeyNative.GetAsyncKeyState(key) < 0);
        this.target.Pressed += OnPressed;
    }

    /// <summary>The action of a shortcut that was pressed, and when (<see cref="Now"/>).</summary>
    public event Action<string, TimeSpan>? Pressed;
    /// <summary>The same shortcut, when any of its keys is let go.</summary>
    public event Action<string, TimeSpan>? Released;

    /// <summary>The clock of the events.</summary>
    public static TimeSpan Now => Stopwatch.GetElapsedTime(0);

    /// <summary>The ones Windows gave, for <see cref="EngineClient.HotKeysSetAsync"/>.</summary>
    public IReadOnlyList<KeyChord> Active
    {
        get { lock (gate) return wanted.Where(entry => registered.Contains(entry.Key)).Select(entry => entry.Value.Chord).ToArray(); }
    }

    /// <summary>
    /// Registers the global ones of <see cref="StalkerShortcuts"/>, in place of those there were, and says which could not
    /// be. The good ones stay.
    /// </summary>
    /// <param name="chosen">The keys the person gave an action, or null for none; a missing one keeps the factory's.</param>
    public IReadOnlyList<HotKeyProblem> Apply(IReadOnlyDictionary<string, KeyChord?>? chosen = null)
    {
        lock (gate)
        {
            ObjectDisposedException.ThrowIf(isDisposed, this);
            UnregisterAll();
            wanted.Clear();
            for (var index = 0; index < StalkerShortcuts.All.Count; index++)
            {
                var shortcut = StalkerShortcuts.All[index];
                if (!shortcut.IsGlobal) continue;
                var chord = chosen is not null && chosen.TryGetValue(shortcut.Action, out var other) ? other : shortcut.Chord;
                if (chord is { } keys) wanted[index + 1] = (shortcut, keys);
            }
            return suspensions == 0 ? RegisterAll() : [];
        }
    }

    /// <summary>
    /// Why a chord cannot be a global shortcut, to say it while it is typed; null when it can be tried. Whether another app
    /// has it is only known by registering it.
    /// </summary>
    public static string? Problem(KeyChord chord)
    {
        if (VirtualKeys.Of(chord.Key) is null) return "Esa tecla no puede ser un atajo.";
        // A letter with only Shift would stop writing capitals everywhere.
        if (!chord.Modifiers.HasFlag(Modifiers.Ctrl) && !chord.Modifiers.HasFlag(Modifiers.Alt)) return "El atajo necesita Ctrl o Alt.";
        return CommandKeys.SystemOwned.Contains(chord) ? $"Windows usa {WindowsKeys.Text(chord)}." : null;
    }

    /// <summary>
    /// Gives the shortcuts back to Windows while the person types a new one, or it would never reach the field. They come
    /// back when every suspension is disposed.
    /// </summary>
    public IDisposable Suspend()
    {
        lock (gate)
            if (suspensions++ == 0) UnregisterAll();
        return new Suspension(this);
    }

    public void Dispose()
    {
        lock (gate)
        {
            if (isDisposed) return;
            isDisposed = true;
            UnregisterAll();
        }
        target.Pressed -= OnPressed;
        if (ownsTarget) (target as IDisposable)?.Dispose();
    }

    void Resume()
    {
        lock (gate)
            if (--suspensions == 0 && !isDisposed) RegisterAll();
    }

    List<HotKeyProblem> RegisterAll()
    {
        var problems = new List<HotKeyProblem>();
        foreach (var (id, (shortcut, chord)) in wanted)
        {
            var problem = Problem(chord);
            var error = 0;
            if (problem is null && VirtualKeys.Of(chord.Key) is { } key)
            {
                error = target.Register(id, Flags(chord.Modifiers), (uint)key);
                if (error == 0)
                {
                    registered.Add(id);
                    continue;
                }
                problem = error == AlreadyRegistered ? "Lo usa otra app." : $"Windows no lo permitió (error {error}).";
            }
            problems.Add(new HotKeyProblem(shortcut, chord, error == AlreadyRegistered,
                $"No se pudo registrar {WindowsKeys.Text(chord)}; {shortcut.Without}. {problem}"));
        }
        return problems;
    }

    void UnregisterAll()
    {
        foreach (var id in registered) target.Unregister(id);
        registered.Clear();
    }

    static uint Flags(Modifiers modifiers) => ModNoRepeat
        | (modifiers.HasFlag(Modifiers.Alt) ? ModAlt : 0)
        | (modifiers.HasFlag(Modifiers.Ctrl) ? ModControl : 0)
        | (modifiers.HasFlag(Modifiers.Shift) ? ModShift : 0);

    void OnPressed(int id)
    {
        string action;
        int[] keys;
        lock (gate)
        {
            if (!registered.Contains(id) || !wanted.TryGetValue(id, out var entry) || !held.Add(id)) return;
            (action, keys) = (entry.Shortcut.Action, VirtualKeys.Of(entry.Chord));
        }
        var now = Now;
        post(() => Pressed?.Invoke(action, now));
        _ = WatchAsync(id, action, keys);
    }

    async Task WatchAsync(int id, string action, int[] keys)
    {
        while (keys.All(isDown)) await Task.Delay(ReleasePoll).ConfigureAwait(false);
        lock (gate) held.Remove(id);
        var now = Now;
        post(() => Released?.Invoke(action, now));
    }

    sealed class Suspension(GlobalHotKeys owner) : IDisposable
    {
        int isDone;

        public void Dispose()
        {
            if (Interlocked.Exchange(ref isDone, 1) == 0) owner.Resume();
        }
    }
}

/// <summary>
/// The shortcuts in a window of the app's. Everything here goes in the window's thread, and its procedure gives each message
/// to <see cref="Handle"/>.
/// </summary>
public sealed class HotKeyWindow(nint window) : IHotKeyTarget
{
    public event Action<int>? Pressed;

    public int Register(int id, uint modifiers, uint virtualKey) => HotKeyNative.Register(window, id, modifiers, virtualKey);
    public void Unregister(int id) => HotKeyNative.UnregisterHotKey(window, id);

    /// <summary>True when the message was a shortcut.</summary>
    public bool Handle(uint message, nint wParam)
    {
        if (message != HotKeyNative.WmHotKey) return false;
        Pressed?.Invoke((int)wParam);
        return true;
    }
}

/// <summary>The shortcuts in a thread of their own, which only waits for them: no window, and none of the app's has to be open.</summary>
public sealed class HotKeyThread : IHotKeyTarget, IDisposable
{
    const uint WmQuit = 0x12, WmWork = 0x8000;

    readonly ConcurrentQueue<Action> work = new();
    readonly Thread thread;
    uint threadId;

    public HotKeyThread()
    {
        using var ready = new ManualResetEventSlim();
        thread = new Thread(() => Run(ready)) { IsBackground = true, Name = "Stalker: atajos" };
        thread.Start();
        ready.Wait();
    }

    public event Action<int>? Pressed;

    public int Register(int id, uint modifiers, uint virtualKey)
    {
        var error = 0;
        Invoke(() => error = HotKeyNative.Register(0, id, modifiers, virtualKey));
        return error;
    }

    public void Unregister(int id) => Invoke(() => HotKeyNative.UnregisterHotKey(0, id));

    public void Dispose()
    {
        HotKeyNative.PostThreadMessageW(threadId, WmQuit, 0, 0);
        if (Thread.CurrentThread != thread) thread.Join();
    }

    /// <summary>Windows ties each shortcut to the thread that registers it.</summary>
    void Invoke(Action action)
    {
        if (Thread.CurrentThread == thread)
        {
            action();
            return;
        }
        // Not disposed: past the limit, the thread may still set it.
        var done = new ManualResetEventSlim();
        work.Enqueue(() =>
        {
            action();
            done.Set();
        });
        if (HotKeyNative.PostThreadMessageW(threadId, WmWork, 0, 0)) done.Wait(TimeSpan.FromSeconds(5));
    }

    void Run(ManualResetEventSlim ready)
    {
        threadId = HotKeyNative.GetCurrentThreadId();
        // Asking for a message creates the thread's queue, before anyone posts to it.
        HotKeyNative.PeekMessageW(out _, 0, 0, 0, 0);
        ready.Set();
        while (HotKeyNative.GetMessageW(out var message, 0, 0, 0) > 0)
        {
            if (message.Id == HotKeyNative.WmHotKey)
            {
                // Not here: whoever listens may be waiting for this thread to register something.
                var id = (int)message.WParam;
                ThreadPool.QueueUserWorkItem(_ => Pressed?.Invoke(id));
            }
            else if (message.Id == WmWork)
                while (work.TryDequeue(out var action)) action();
        }
    }
}

static partial class HotKeyNative
{
    public const uint WmHotKey = 0x0312;

#pragma warning disable CS0649 // Windows fills it.
    [StructLayout(LayoutKind.Sequential)]
    public struct Message
    {
        public nint Window;
        public uint Id;
        public nint WParam;
        public nint LParam;
        public uint Time;
        public int X;
        public int Y;
        public uint Private;
    }
#pragma warning restore CS0649

    /// <summary>0, or why Windows refused it.</summary>
    public static int Register(nint window, int id, uint modifiers, uint virtualKey)
    {
        if (RegisterHotKey(window, id, modifiers, virtualKey)) return 0;
        var error = Marshal.GetLastPInvokeError();
        return error == 0 ? -1 : error;
    }

    [LibraryImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool RegisterHotKey(nint window, int id, uint modifiers, uint virtualKey);

    [LibraryImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static partial bool UnregisterHotKey(nint window, int id);

    [LibraryImport("user32.dll")]
    public static partial short GetAsyncKeyState(int virtualKey);

    [LibraryImport("user32.dll", SetLastError = true)]
    public static partial int GetMessageW(out Message message, nint window, uint first, uint last);

    [LibraryImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static partial bool PeekMessageW(out Message message, nint window, uint first, uint last, uint remove);

    [LibraryImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static partial bool PostThreadMessageW(uint thread, uint message, nint wParam, nint lParam);

    [LibraryImport("kernel32.dll")]
    public static partial uint GetCurrentThreadId();
}
