using Nu9ve.Commands;
using Nu9ve.Shell;

namespace Stalker.Core;

/// <summary>
/// The ids of Stalker's commands (<c>stalker_suite::actions</c>). They never change: maps, scene events and flows name
/// them. Titles and groups come with <see cref="EngineClient.ActionsCatalogAsync"/>.
/// </summary>
public static class StalkerActions
{
    public const string ToggleRecording = "recording.toggle";
    public const string Marker = "recording.marker";
    public const string SelectPreset = "preset.select";
    public const string NextPreset = "preset.next";
    public const string PreviousPreset = "preset.previous";
    public const string SceneWindow = "scene.window.toggle";
    public const string SelectScene = "scene.select";
    public const string TogglePip = "scene.pip.toggle";
    public const string NextPipCorner = "scene.pip.corner.next";
    /// <summary>Its argument is the name of a <see cref="NoteMode"/>.</summary>
    public const string CaptureNote = "notes.capture";
    public const string SelectLook = "lights.look.select";
    public const string ToggleLights = "lights.toggle";
    public const string LightsBrightness = "lights.brightness";
}

/// <summary>A factory shortcut.</summary>
/// <param name="IsGlobal">
/// It works with any app in front. The rest only with Stalker's window in front, as on the Mac.
/// </param>
/// <param name="Without">How to do it without the shortcut, for when Windows does not give it.</param>
public sealed record StalkerShortcut(string Action, string Title, KeyChord Chord, bool IsGlobal, string Without)
{
    /// <summary>«Ctrl+Mayús+9».</summary>
    public string Text => WindowsKeys.Text(Chord);
}

/// <summary>Stalker's shortcuts on Windows: ⌘⇧9, ⌘⇧8 and ⌘⇧0 of the Mac, with Ctrl.</summary>
public static class StalkerShortcuts
{
    public static StalkerShortcut Record { get; } = new(StalkerActions.ToggleRecording, "Grabar o detener",
        new KeyChord(Modifiers.Ctrl | Modifiers.Shift, "9"), true, "puedes grabar desde el ícono de Stalker");
    public static StalkerShortcut Note { get; } = new(StalkerActions.CaptureNote, "Nota de voz",
        new KeyChord(Modifiers.Ctrl | Modifiers.Shift, "8"), true, "toma notas desde el ícono de Stalker");
    public static StalkerShortcut Scene { get; } = new(StalkerActions.SceneWindow, "Ventana de escena",
        new KeyChord(Modifiers.Ctrl | Modifiers.Shift, "0"), false, "ábrela desde el ícono de Stalker");

    public static IReadOnlyList<StalkerShortcut> All { get; } = [Record, Note, Scene];

    public static StalkerShortcut? Find(string action) => All.FirstOrDefault(shortcut => shortcut.Action == action);
}
