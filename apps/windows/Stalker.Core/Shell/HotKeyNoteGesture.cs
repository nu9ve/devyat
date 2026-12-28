namespace Stalker.Core;

/// <summary>What a press or a release of the note's shortcut does.</summary>
public enum NoteStep { None, Start, Stop }

/// <summary>
/// One shortcut, two gestures, as the Mac: a tap starts a note and the next one ends it; held past
/// <see cref="HoldAfter"/>, letting go ends it. <c>isCapturing</c> is <see cref="StalkerState.IsCapturingNote"/>, or true
/// since the start was sent and until the engine answers it.
/// </summary>
public sealed class HotKeyNoteGesture
{
    public static readonly TimeSpan HoldAfter = TimeSpan.FromMilliseconds(450);

    bool isDown;
    /// <summary>When the press that started the note was; null when this press did not.</summary>
    TimeSpan? started;

    public NoteStep Press(bool isCapturing, TimeSpan now)
    {
        // Key repeat.
        if (isDown) return NoteStep.None;
        isDown = true;
        started = isCapturing ? null : now;
        return isCapturing ? NoteStep.Stop : NoteStep.Start;
    }

    public NoteStep Release(bool isCapturing, TimeSpan now)
    {
        var since = started;
        (isDown, started) = (false, null);
        return isCapturing && since is { } press && now - press >= HoldAfter ? NoteStep.Stop : NoteStep.None;
    }
}
