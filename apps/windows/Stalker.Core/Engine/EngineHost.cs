using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using Nu9ve.Engine;

namespace Stalker.Core;

public enum EngineHostPhase
{
    /// <summary>Not started, or closed by the app.</summary>
    Stopped,
    Starting,
    Running,
    /// <summary>It ended or did not start; another is started after <see cref="EngineHostStatus.RetryIn"/>.</summary>
    Waiting,
    /// <summary>There is no engine to run, and waiting does not fix it.</summary>
    Failed,
}

/// <param name="Problem">Why it does not run; <see cref="StalkerErrors.Text"/> says it to the person.</param>
public sealed record EngineHostStatus(EngineHostPhase Phase, EngineException? Problem = null, TimeSpan RetryIn = default);

/// <summary>The engine ended without being asked.</summary>
/// <param name="WasRecording">The recording was cut. What was written stays among the unfinished sessions.</param>
/// <param name="SessionPath">Its folder, when it had one.</param>
public sealed record EngineCrash(int? ExitCode, bool WasRecording, string? SessionPath);

/// <summary>How the engine is started and how long each thing waits.</summary>
public sealed record EngineHostOptions
{
    /// <summary>The app's version, for the engine to write in the sessions and in the suite's registry; null leaves its own.</summary>
    public string? AppVersion { get; init; }
    /// <summary>The app opened with no window, for something the controller's suite page asked: until
    /// <see cref="EngineClient.ControllerFocusAsync"/> it does not take the controller's page.</summary>
    public bool IsHidden { get; init; }
    public TimeSpan StartTimeout { get; init; } = TimeSpan.FromSeconds(20);
    /// <summary>The first wait before starting it again; each one doubles, up to <see cref="LastRetry"/>.</summary>
    public TimeSpan FirstRetry { get; init; } = TimeSpan.FromMilliseconds(500);
    public TimeSpan LastRetry { get; init; } = TimeSpan.FromSeconds(30);
    /// <summary>Running this long, the next failure is a new one and waits the least again.</summary>
    public TimeSpan Healthy { get; init; } = TimeSpan.FromMinutes(1);
}

/// <summary>
/// The app's engine process (docs/windows-engine-api.md §1): it starts <c>serve</c> as a child without a window, waits for
/// its pipe, watches it, starts it again when it dies and closes it with <c>quit</c>. The engine watches the app too, by
/// <c>--parent-pid</c>: if the app dies it saves and exits, so nothing here kills it while it may be saving. Its events
/// come on any thread.
/// </summary>
public sealed class EngineHost : IAsyncDisposable
{
    /// <summary>What the pipe is called before its unpredictable part.</summary>
    public const string PipeNamePrefix = "stalker-engine-";

    static readonly TimeSpan Poll = TimeSpan.FromMilliseconds(50);

    readonly StalkerPaths paths;
    readonly Func<string?> findEngine;
    readonly EngineHostOptions options;
    readonly SemaphoreSlim turn = new(1, 1);
    readonly SemaphoreSlim retry = new(0, 1);

    CancellationTokenSource? stopping;
    Task supervising = Task.CompletedTask;
    Engine? engine;
    /// <summary>The last state of an engine that already crashed.</summary>
    EngineUpdate? blamed;
    volatile EngineHostStatus status = new(EngineHostPhase.Stopped);

    /// <param name="findEngine"><see cref="StalkerPaths.FindEngine()"/> when null.</param>
    public EngineHost(StalkerPaths paths, Func<string?>? findEngine = null, EngineHostOptions? options = null)
    {
        this.paths = paths;
        this.findEngine = findEngine ?? StalkerPaths.FindEngine;
        this.options = options ?? new EngineHostOptions();
        Feed = new EngineFeed(Client);
    }

    /// <summary>The same through every restart of the engine.</summary>
    public EngineClient Client { get; } = new();
    /// <summary>The state, running while the host does.</summary>
    public EngineFeed Feed { get; }
    public EngineHostStatus Status => status;

    public event Action<EngineHostStatus>? StatusChanged;
    public event Action<EngineCrash>? Crashed;

    /// <summary>
    /// Starts the engine and keeps it running until <see cref="StopAsync"/>. It ends when the engine answers, and fails with
    /// why the first one did not; except for <c>engine_missing</c>, it keeps trying anyway.
    /// </summary>
    public async Task StartAsync(CancellationToken cancel = default)
    {
        var first = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        await turn.WaitAsync(cancel).ConfigureAwait(false);
        try
        {
            if (stopping is not null && !supervising.IsCompleted) return;
            stopping?.Dispose();
            stopping = new CancellationTokenSource();
            var token = stopping.Token;
            Feed.Start();
            supervising = Task.Run(() => SuperviseAsync(first, token), CancellationToken.None);
        }
        finally { turn.Release(); }
        await first.Task.WaitAsync(cancel).ConfigureAwait(false);
    }

    /// <summary>Does not wait any longer to start it again: the person asked.</summary>
    public void RetryNow()
    {
        if (status.Phase != EngineHostPhase.Waiting) return;
        try { retry.Release(); }
        catch (SemaphoreFullException) { }
    }

    /// <summary>
    /// Asks the engine to save and exit, and waits up to <paramref name="limit"/>. False when it is still saving: it is left
    /// to finish by itself, and the app can close. One that has nothing to save and does not exit is ended.
    /// </summary>
    public async Task<bool> StopAsync(TimeSpan limit)
    {
        await turn.WaitAsync().ConfigureAwait(false);
        try
        {
            if (stopping is null) return true;
            await stopping.CancelAsync().ConfigureAwait(false);
            await supervising.ConfigureAwait(false);
            stopping.Dispose();
            stopping = null;
            var hasEnded = true;
            if (engine is { } last)
            {
                // Asked before the feed stops: it is what says whether there was something to save.
                var maySave = IsWorking(Feed.Last);
                hasEnded = await CloseAsync(last, maySave, limit).ConfigureAwait(false);
                Forget(last);
            }
            await Feed.StopAsync().ConfigureAwait(false);
            Publish(new EngineHostStatus(EngineHostPhase.Stopped));
            return hasEnded;
        }
        finally { turn.Release(); }
    }

    /// <summary>With a limit for a long recording to be written.</summary>
    public async ValueTask DisposeAsync()
    {
        await StopAsync(TimeSpan.FromSeconds(30)).ConfigureAwait(false);
        await Feed.DisposeAsync().ConfigureAwait(false);
    }

    async Task SuperviseAsync(TaskCompletionSource first, CancellationToken stop)
    {
        var wait = options.FirstRetry;
        try
        {
            while (true)
            {
                Publish(new EngineHostStatus(EngineHostPhase.Starting));
                EngineException problem;
                try
                {
                    engine = Launch();
                    Client.Endpoint = await ConnectAsync(engine, stop).ConfigureAwait(false);
                    var since = Stopwatch.GetTimestamp();
                    Publish(new EngineHostStatus(EngineHostPhase.Running));
                    first.TrySetResult();
                    await engine.Process.WaitForExitAsync(stop).ConfigureAwait(false);
                    if (Stopwatch.GetElapsedTime(since) >= options.Healthy) wait = options.FirstRetry;
                    // A state from before another crash says nothing of this one.
                    var before = ReferenceEquals(Feed.Last, blamed) ? null : Feed.Last;
                    blamed = Feed.Last;
                    var crash = new EngineCrash(ExitCode(engine.Process), IsWorking(before), before?.State.Recording.SessionPath);
                    problem = EngineException.FromClient(EngineErrorCodes.ConnectionLost, $"The engine exited with {crash.ExitCode}.");
                    Forget(engine);
                    Crashed?.Invoke(crash);
                }
                catch (EngineException e)
                {
                    problem = e;
                    if (engine is { } failed)
                    {
                        // It never answered, so it never recorded.
                        failed.End();
                        Forget(failed);
                    }
                }
                if (problem.Code == EngineErrorCodes.EngineMissing)
                {
                    Publish(new EngineHostStatus(EngineHostPhase.Failed, problem));
                    Fail(first, problem);
                    return;
                }
                Publish(new EngineHostStatus(EngineHostPhase.Waiting, problem, wait));
                Fail(first, problem);
                await retry.WaitAsync(wait, stop).ConfigureAwait(false);
                wait = wait * 2 > options.LastRetry ? options.LastRetry : wait * 2;
            }
        }
        catch (OperationCanceledException) when (stop.IsCancellationRequested)
        {
            // StopAsync closes the engine there is.
            first.TrySetCanceled(CancellationToken.None);
        }
    }

    /// <summary>Tells who waits for the start, without an unobserved exception when nobody does.</summary>
    static void Fail(TaskCompletionSource first, EngineException problem)
    {
        if (first.TrySetException(problem)) _ = first.Task.Exception;
    }

    Engine Launch()
    {
        var binary = findEngine() ?? throw EngineException.FromClient(EngineErrorCodes.EngineMissing, $"{StalkerPaths.EngineFileName} was not found.");
        var file = Path.Combine(paths.EngineFolder, $"endpoint-{Environment.ProcessId.ToString(CultureInfo.InvariantCulture)}.json");
        try
        {
            Directory.CreateDirectory(paths.EngineFolder);
            File.Delete(file);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            throw EngineException.FromClient(EngineErrorCodes.StartupFailed, $"The endpoint's folder cannot be written: {e.Message}");
        }
        // Nothing is redirected: with the app gone, a pipe nobody reads would break the engine while it saves.
        var start = new ProcessStartInfo(binary)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            WorkingDirectory = Path.GetDirectoryName(binary) ?? "",
        };
        foreach (var argument in new[]
                 {
                     "serve", "--parent-pid", Environment.ProcessId.ToString(CultureInfo.InvariantCulture), "--endpoint", file,
                 })
            start.ArgumentList.Add(argument);
        if (options.AppVersion is { } version)
        {
            start.ArgumentList.Add("--app-version");
            start.ArgumentList.Add(version);
        }
        if (options.IsHidden)
        {
            start.ArgumentList.Add("--hidden");
            start.ArgumentList.Add("true");
        }
        try
        {
            var process = Process.Start(start) ?? throw new InvalidOperationException("no process");
            return new Engine(process, file);
        }
        catch (Exception e) when (e is Win32Exception or InvalidOperationException)
        {
            throw EngineException.FromClient(EngineErrorCodes.StartupFailed, $"The engine did not start: {e.Message}");
        }
    }

    /// <summary>Waits for the engine to say where its pipe is and to answer there.</summary>
    async Task<EnginePipeEndpoint> ConnectAsync(Engine started, CancellationToken stop)
    {
        var since = Stopwatch.GetTimestamp();
        while (Stopwatch.GetElapsedTime(since) < options.StartTimeout)
        {
            if (started.Process.HasExited)
                throw EngineException.FromClient(EngineErrorCodes.StartupFailed, $"The engine exited with {ExitCode(started.Process)}.");
            if (ReadEndpoint(started) is { } endpoint)
            {
                try
                {
                    await new EngineClient(endpoint).EngineInfoAsync(stop).ConfigureAwait(false);
                    return endpoint;
                }
                // It writes the file before it accepts connections.
                catch (EngineException e) when (StalkerErrors.IsDisconnection(e)) { }
            }
            await Task.Delay(Poll, stop).ConfigureAwait(false);
        }
        throw EngineException.FromClient(EngineErrorCodes.StartupTimeout, "The engine did not publish its pipe in time.");
    }

    /// <summary>The endpoint, when it is of this process and not of one that had the file before.</summary>
    static EnginePipeEndpoint? ReadEndpoint(Engine started)
    {
        try
        {
            if (!File.Exists(started.EndpointFile)) return null;
            return EnginePipeEndpoint.ReadEndpointFile(started.EndpointFile, PipeNamePrefix) is { } endpoint
                && endpoint.Pid == (uint)started.Process.Id
                ? endpoint with { ProcessStartUs = EngineRegistryRecord.FileTimeToUnixMicroseconds(started.Process.StartTime.ToFileTimeUtc()) }
                : null;
        }
        // Being written.
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or InvalidOperationException or Win32Exception) { return null; }
    }

    async Task<bool> CloseAsync(Engine last, bool maySave, TimeSpan limit)
    {
        var since = Stopwatch.GetTimestamp();
        var wasAsked = false;
        if (Client.Endpoint is not null && !last.Process.HasExited)
        {
            try
            {
                await Client.QuitAsync(limit).ConfigureAwait(false);
                wasAsked = true;
            }
            // It may exit before it answers, or take the whole limit to save.
            catch (EngineException e) { wasAsked = e.Dispatched; }
        }
        var rest = limit - Stopwatch.GetElapsedTime(since);
        // Even with the limit spent, a moment for an engine that has just finished.
        if (rest < TimeSpan.FromSeconds(1)) rest = TimeSpan.FromSeconds(1);
        // Without an endpoint nobody told it: it never recorded.
        if (Client.Endpoint is not null && await HasExitedAsync(last.Process, rest).ConfigureAwait(false)) return true;
        if (last.Process.HasExited) return true;
        if (maySave && (wasAsked || Client.Endpoint is not null)) return false;
        last.End();
        return await HasExitedAsync(last.Process, TimeSpan.FromSeconds(5)).ConfigureAwait(false);
    }

    static async Task<bool> HasExitedAsync(Process process, TimeSpan limit)
    {
        using var deadline = new CancellationTokenSource(limit);
        try
        {
            await process.WaitForExitAsync(deadline.Token).ConfigureAwait(false);
            return true;
        }
        catch (OperationCanceledException) { return false; }
    }

    /// <summary>Records or is about to write a session.</summary>
    static bool IsWorking(EngineUpdate? update) =>
        update?.State.Recording.Phase is RecordingPhase.Preparing or RecordingPhase.Recording or RecordingPhase.Stopping
        || update?.State.Notes.Phase is NotePhase.Capturing or NotePhase.Saving;

    void Forget(Engine ended)
    {
        Client.Endpoint = null;
        engine = null;
        ended.Dispose();
    }

    static int? ExitCode(Process process)
    {
        try { return process.HasExited ? process.ExitCode : null; }
        catch (InvalidOperationException) { return null; }
    }

    void Publish(EngineHostStatus next)
    {
        status = next;
        StatusChanged?.Invoke(next);
    }

    sealed class Engine : IDisposable
    {
        readonly EngineJob job = new();

        public Engine(Process process, string endpointFile)
        {
            Process = process;
            EndpointFile = endpointFile;
            job.Add(process);
        }

        public Process Process { get; }
        public string EndpointFile { get; }

        /// <summary>Ends it now, with whatever it started.</summary>
        public void End()
        {
            try
            {
                if (!Process.HasExited && !job.Terminate()) Process.Kill(entireProcessTree: true);
            }
            catch (Exception e) when (e is InvalidOperationException or Win32Exception or AggregateException) { }
        }

        public void Dispose()
        {
            job.Dispose();
            Process.Dispose();
            try { File.Delete(EndpointFile); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        }
    }
}
