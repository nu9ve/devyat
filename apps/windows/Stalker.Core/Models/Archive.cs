using System.Text.Json;
using System.Text.Json.Serialization;

namespace Stalker.Core;

// nüün and its archive (docs/windows-engine-api.md §5.8).

[JsonConverter(typeof(WireEnumConverter<NuunState>))]
public enum NuunState
{
    [JsonStringEnumMemberName("ready")] Ready,
    [JsonStringEnumMemberName("not_found")] NotFound,
    [JsonStringEnumMemberName("incompatible")] Incompatible,
    [JsonStringEnumMemberName("failed"), UnknownName] Failed,
}

public sealed record NuunStatus
{
    public NuunState State { get; init; } = NuunState.NotFound;
    /// <summary>The path of its engine; null when there is none.</summary>
    public string? Engine { get; init; }
    public JsonElement? Chosen { get; init; }
    public string? Version { get; init; }
    public string? Message { get; init; }
    public bool CanRetitle { get; init; }
    public string? ArchiveFolder { get; init; }

    /// <summary>The person chose that engine: a yes, or its path.</summary>
    [JsonIgnore] public bool IsChosen => Chosen is { ValueKind: JsonValueKind.True or JsonValueKind.String };
}

/// <summary>A session whose copy in the archive nüün has verified.</summary>
public sealed record ArchiveCandidate
{
    public string Path { get; init; } = "";
    public string Name { get; init; } = "";
    public string? SessionId { get; init; }
    public string? CreatedAt { get; init; }
    public double? Seconds { get; init; }
    public SessionProjectName? Project { get; init; }
    public long Bytes { get; init; }
}

public sealed record ArchiveReview
{
    public IReadOnlyList<ArchiveCandidate> Candidates { get; init; } = [];
    public long Bytes { get; init; }
}

/// <summary>The project of a session or a note, which comes as its name or as the project of the manifest.</summary>
[JsonConverter(typeof(SessionProjectNameConverter))]
public sealed record SessionProjectName(string Name);

sealed class SessionProjectNameConverter : JsonConverter<SessionProjectName>
{
    public override SessionProjectName? Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options)
    {
        using var document = JsonDocument.ParseValue(ref reader);
        var value = document.RootElement;
        if (value.ValueKind == JsonValueKind.Object) value = value.TryGetProperty("name", out var name) ? name : default;
        return value.ValueKind == JsonValueKind.String && value.GetString() is { Length: > 0 } text ? new(text) : null;
    }

    public override void Write(Utf8JsonWriter writer, SessionProjectName value, JsonSerializerOptions options) => writer.WriteStringValue(value.Name);
}
