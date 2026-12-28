using System.Diagnostics;
using System.Text.Json.Nodes;
using Nu9ve.Engine;

namespace Stalker.Core;

/// <summary>A state, with the JSON it came in, which says what changed since another one.</summary>
/// <param name="IsFirst">The first of an engine: what happened before belongs to nobody here.</param>
public sealed record EngineUpdate(EngineState State, JsonObject Raw, bool IsFirst = false);

/// <summary>
/// The engine's state, by long wait on its own connection: each change as it happens, and again from the start when the
/// connection or the engine come back. Its events come on any thread.
/// </summary>
public sealed class EngineFeed(EngineClient client) : IAsyncDisposable
{
    static readonly TimeSpan FirstRetry = TimeSpan.FromMilliseconds(250);
    static readonly TimeSpan LastRetry = TimeSpan.FromSeconds(5);

    readonly Lock gate = new();
    CancellationTokenSource? stop;
    Task running = Task.CompletedTask;
    volatile EngineUpdate? last;

    /// <summary>A new state, in order and one at a time.</summary>
    public event Action<EngineUpdate>? Updated;
    /// <summary>Why there is no state now; null when there is again.</summary>
    public event Action<EngineException?>? ProblemChanged;

    /// <summary>The last state that came, also after the engine is gone.</summary>
    public EngineUpdate? Last => last;

    public void Start()
    {
        lock (gate)
        {
            if (stop is not null) return;
            stop = new CancellationTokenSource();
            var cancel = stop.Token;
            running = Task.Run(() => RunAsync(cancel), CancellationToken.None);
        }
    }

    public async Task StopAsync()
    {
        CancellationTokenSource? ending;
        Task ended;
        lock (gate) (ending, ended, stop) = (stop, running, null);
        if (ending is null) return;
        await ending.CancelAsync().ConfigureAwait(false);
        await ended.ConfigureAwait(false);
        ending.Dispose();
    }

    public async ValueTask DisposeAsync() => await StopAsync().ConfigureAwait(false);

    async Task RunAsync(CancellationToken cancel)
    {
        EnginePipeEndpoint? engine = null;
        var since = 0L;
        var retry = FirstRetry;
        var hasProblem = false;
        while (!cancel.IsCancellationRequested)
        {
            try
            {
                var now = await client.WaitForEndpointAsync(cancel).ConfigureAwait(false);
                var isFirst = now != engine;
                // Another process counts its revisions from the start.
                if (isFirst) since = 0;
                var update = await client.StateAsync(since, isFirst || hasProblem ? TimeSpan.Zero : EngineClient.MaximumStateWait, cancel)
                    .ConfigureAwait(false);
                retry = FirstRetry;
                if (hasProblem)
                {
                    hasProblem = false;
                    ProblemChanged?.Invoke(null);
                }
                if (update is null)
                {
                    // Asked for it now, an engine always has one; without this, one that does not would be asked nonstop.
                    if (isFirst) await Task.Delay(FirstRetry, cancel).ConfigureAwait(false);
                    continue;
                }
                engine = now;
                since = update.State.Revision;
                last = update = update with { IsFirst = isFirst };
                Updated?.Invoke(update);
            }
            catch (OperationCanceledException) when (cancel.IsCancellationRequested)
            {
                return;
            }
            catch (EngineException e)
            {
                hasProblem = true;
                ProblemChanged?.Invoke(e);
                try { await Task.Delay(retry, cancel).ConfigureAwait(false); }
                catch (OperationCanceledException) { return; }
                retry = retry * 2 > LastRetry ? LastRetry : retry * 2;
            }
        }
    }
}

/// <summary>
/// The levels, at most 15 times a second and only while a meter is in view: each one asks with <see cref="Subscribe"/> and
/// disposes what it gets when it goes out of view.
/// </summary>
/// <param name="post">Runs what the meters do in the interface's thread; null, in any.</param>
public sealed class LevelsFeed(EngineClient client, Action<Action>? post = null)
{
    public static readonly TimeSpan Period = TimeSpan.FromSeconds(1.0 / 15);
    static readonly TimeSpan AfterProblem = TimeSpan.FromMilliseconds(500);

    readonly Lock gate = new();
    readonly List<Subscription> subscriptions = [];
    CancellationTokenSource? stop;

    /// <summary>How many meters are in view.</summary>
    public int Count { get { lock (gate) return subscriptions.Count; } }

    public IDisposable Subscribe(Action<EngineLevels> show)
    {
        var subscription = new Subscription(this, show);
        lock (gate)
        {
            subscriptions.Add(subscription);
            if (stop is null)
            {
                stop = new CancellationTokenSource();
                var cancel = stop.Token;
                _ = Task.Run(() => RunAsync(cancel), CancellationToken.None);
            }
        }
        return subscription;
    }

    void Remove(Subscription subscription)
    {
        CancellationTokenSource? ending = null;
        lock (gate)
        {
            if (!subscriptions.Remove(subscription)) return;
            if (subscriptions.Count == 0) (ending, stop) = (stop, null);
        }
        ending?.Cancel();
    }

    async Task RunAsync(CancellationToken cancel)
    {
        try
        {
            while (!cancel.IsCancellationRequested)
            {
                var asked = Stopwatch.GetTimestamp();
                var pause = Period;
                EngineLevels levels;
                try { levels = await client.LevelsAsync(cancel).ConfigureAwait(false); }
                catch (EngineException) { (levels, pause) = (new EngineLevels(), AfterProblem); }
                Show(levels, cancel);
                var rest = pause - Stopwatch.GetElapsedTime(asked);
                if (rest > TimeSpan.Zero) await Task.Delay(rest, cancel).ConfigureAwait(false);
            }
        }
        catch (OperationCanceledException) { }
    }

    void Show(EngineLevels levels, CancellationToken cancel)
    {
        Subscription[] now;
        lock (gate) now = [.. subscriptions];
        void Deliver()
        {
            if (cancel.IsCancellationRequested) return;
            foreach (var subscription in now) subscription.Show(levels);
        }
        if (post is null) Deliver();
        else post(Deliver);
    }

    sealed class Subscription(LevelsFeed feed, Action<EngineLevels> show) : IDisposable
    {
        volatile bool isDisposed;

        public void Show(EngineLevels levels)
        {
            if (!isDisposed) show(levels);
        }

        public void Dispose()
        {
            isDisposed = true;
            feed.Remove(this);
        }
    }
}
