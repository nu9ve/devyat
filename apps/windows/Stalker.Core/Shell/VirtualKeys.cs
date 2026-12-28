using System.Globalization;
using Nu9ve.Shell;

namespace Stalker.Core;

/// <summary>
/// The virtual key of each key name of <see cref="KeyChord"/>. Punctuation is where a US keyboard has it, which is what
/// Windows' OEM codes mean.
/// </summary>
static class VirtualKeys
{
    public const int Shift = 0x10, Control = 0x11, Alt = 0x12;

    static readonly Dictionary<string, int> Named = new()
    {
        ["Back"] = 0x08, ["Tab"] = 0x09, ["Enter"] = 0x0D, ["Escape"] = 0x1B, ["Space"] = 0x20,
        ["PageUp"] = 0x21, ["PageDown"] = 0x22, ["End"] = 0x23, ["Home"] = 0x24,
        ["Left"] = 0x25, ["Up"] = 0x26, ["Right"] = 0x27, ["Down"] = 0x28, ["Delete"] = 0x2E,
        ["Semicolon"] = 0xBA, ["Equal"] = 0xBB, ["Plus"] = 0xBB, ["Comma"] = 0xBC, ["Minus"] = 0xBD, ["Period"] = 0xBE,
        ["Slash"] = 0xBF, ["Backquote"] = 0xC0, ["BracketLeft"] = 0xDB, ["Backslash"] = 0xDC, ["BracketRight"] = 0xDD,
        ["Quote"] = 0xDE,
    };

    /// <summary>Null for a name Windows has no key for.</summary>
    public static int? Of(string key)
    {
        if (Named.TryGetValue(key, out var named)) return named;
        if (key.Length == 1 && key[0] is (>= 'A' and <= 'Z') or (>= '0' and <= '9')) return key[0];
        return key.Length is 2 or 3 && key[0] == 'F'
            && int.TryParse(key.AsSpan(1), NumberStyles.None, CultureInfo.InvariantCulture, out var number) && number is >= 1 and <= 24
            ? 0x70 + number - 1 : null;
    }

    /// <summary>Every key that has to be down to press the chord.</summary>
    public static int[] Of(KeyChord chord)
    {
        var keys = new List<int>(4);
        if (chord.Modifiers.HasFlag(Modifiers.Ctrl)) keys.Add(Control);
        if (chord.Modifiers.HasFlag(Modifiers.Shift)) keys.Add(Shift);
        if (chord.Modifiers.HasFlag(Modifiers.Alt)) keys.Add(Alt);
        if (Of(chord.Key) is { } key) keys.Add(key);
        return [.. keys];
    }
}
