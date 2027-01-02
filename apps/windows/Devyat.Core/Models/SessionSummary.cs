using System.Text.Json.Serialization;

namespace Devyat.Core;

/// <summary>A saved session as the panel tells it: how long it is and what each file holds.</summary>
public sealed record SessionSummary
{
    public double Seconds { get; init; }
    public IReadOnlyList<SessionFile> Files { get; init; } = [];
    public IReadOnlyList<string> Warnings { get; init; } = [];
    /// <summary>Why it was cut; null when it is whole.</summary>
    public string? Failure { get; init; }

    /// <summary>«4:12», or «1:02:05» from an hour on.</summary>
    [JsonIgnore] public string Clock => DevyatText.ShortClock(Seconds);
}

/// <param name="Kind"><c>screen</c>, <c>voice</c>, <c>input</c> or <c>scene</c>.</param>
/// <param name="Title">What it holds, in the person's words.</param>
/// <param name="Name">Its name in the folder.</param>
public sealed record SessionFile(string Kind, string Title, string Name);
