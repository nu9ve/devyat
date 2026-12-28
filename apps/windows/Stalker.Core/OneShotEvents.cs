namespace Stalker.Core;

/// <summary>
/// The one-shot events of the state (a sound, a saved session): each one once. The state always brings the last 32, so what
/// had happened before connecting to an engine is skipped, and what was missed while the connection was down is not.
/// </summary>
public sealed class OneShotEvents
{
    long? seen;

    /// <summary>The events nobody has done yet, in order.</summary>
    /// <param name="isFirst">The first state of an engine (<see cref="EngineUpdate.IsFirst"/>).</param>
    public IReadOnlyList<EngineEvent> Take(IReadOnlyList<EngineEvent> events, bool isFirst = false)
    {
        if (isFirst || seen is null)
        {
            seen = events.Count == 0 ? 0 : events.Max(one => one.Seq);
            return [];
        }
        var fresh = events.Where(one => one.Seq > seen).OrderBy(one => one.Seq).ToArray();
        if (fresh.Length > 0) seen = fresh[^1].Seq;
        return fresh;
    }
}
