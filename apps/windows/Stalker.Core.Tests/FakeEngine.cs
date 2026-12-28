using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.IO.Pipes;
using System.Text.Json;
using System.Text.Json.Nodes;
using Nu9ve.Engine;

namespace Stalker.Core.Tests;

/// <summary>What a method of the fake engine throws to answer an error.</summary>
sealed class FakeEngineError(string code, string message, JsonObject? extra = null) : Exception(message)
{
    public JsonObject Json()
    {
        var error = (JsonObject?)extra?.DeepClone() ?? new JsonObject();
        error["code"] = code;
        error["message"] = Message;
        return error;
    }
}

/// <summary>
/// An engine in this process: a real named pipe with the frames of nu9ve-engine-v1, one per connection. The client checks
/// that the pipe is served by the published pid, which is this one.
/// </summary>
sealed class FakeEngine : IAsyncDisposable
{
    const int Listeners = 4;

    readonly Func<string, JsonObject, CancellationToken, Task<JsonNode?>> answer;
    readonly CancellationTokenSource stop = new();
    readonly string name = EngineHost.PipeNamePrefix + Guid.NewGuid().ToString("N");
    readonly Task[] listening;

    public FakeEngine(Func<string, JsonObject, CancellationToken, Task<JsonNode?>> answer)
    {
        this.answer = answer;
        // Made here, so the pipe exists before anyone connects.
        listening = Enumerable.Range(0, Listeners).Select(_ => Pipe()).ToArray().Select(ListenAsync).ToArray();
    }

    public FakeEngine(Func<string, JsonObject, JsonNode?> answer)
        : this((method, parameters, _) => Task.FromResult(answer(method, parameters))) { }

    public EnginePipeEndpoint Endpoint => new(EnginePipeEndpoint.PipePrefix + name, (uint)Environment.ProcessId);
    /// <summary>What was asked, in order.</summary>
    public ConcurrentQueue<(string Method, JsonObject Parameters)> Asked { get; } = new();

    public async ValueTask DisposeAsync()
    {
        await stop.CancelAsync();
        await Task.WhenAll(listening);
        stop.Dispose();
    }

    NamedPipeServerStream Pipe() => new(name, PipeDirection.InOut, NamedPipeServerStream.MaxAllowedServerInstances,
        PipeTransmissionMode.Byte, PipeOptions.Asynchronous);

    async Task ListenAsync(NamedPipeServerStream pipe)
    {
        while (true)
        {
            try
            {
                await using (pipe)
                {
                    await pipe.WaitForConnectionAsync(stop.Token);
                    await ServeAsync(pipe);
                }
            }
            catch (OperationCanceledException) { return; }
            // The client left.
            catch (IOException) { }
            if (stop.IsCancellationRequested) return;
            pipe = Pipe();
        }
    }

    async Task ServeAsync(NamedPipeServerStream pipe)
    {
        var header = new byte[4];
        await pipe.ReadExactlyAsync(header, stop.Token);
        var body = new byte[BinaryPrimitives.ReadUInt32BigEndian(header)];
        await pipe.ReadExactlyAsync(body, stop.Token);
        var request = JsonNode.Parse(body)!.AsObject();
        var method = (string)request["method"]!;
        var parameters = request["params"] as JsonObject ?? new JsonObject();
        Asked.Enqueue((method, parameters));
        var reply = new JsonObject { ["id"] = request["id"]?.DeepClone() };
        try
        {
            var data = await answer(method, parameters, stop.Token);
            reply["ok"] = true;
            reply["data"] = data;
        }
        catch (FakeEngineError e)
        {
            reply["ok"] = false;
            reply["error"] = e.Json();
        }
        var bytes = JsonSerializer.SerializeToUtf8Bytes(reply);
        BinaryPrimitives.WriteUInt32BigEndian(header, (uint)bytes.Length);
        await pipe.WriteAsync(header, stop.Token);
        await pipe.WriteAsync(bytes, stop.Token);
        await pipe.FlushAsync(stop.Token);
        pipe.WaitForPipeDrain();
    }
}
