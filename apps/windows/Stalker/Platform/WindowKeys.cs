using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Stalker.Core;
using Windows.System;

namespace Stalker.Platform;

/// <summary>The keys that work with a window of Stalker in front, with Ctrl.</summary>
static class WindowKeys
{
    /// <param name="keys">The virtual key of each, and what it does.</param>
    public static void Add(UIElement root, params (int Key, Action Run)[] keys)
    {
        foreach (var (key, run) in keys) Add(root, (VirtualKey)key, VirtualKeyModifiers.Control, run);
    }

    /// <summary>The one of <see cref="StalkerShortcuts.Scene"/>, which is not global. Windows keeps it when it changes the language of the keyboard.</summary>
    public static void AddScene(UIElement root, IShell shell) =>
        Add(root, VirtualKey.Number0, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, shell.ToggleSceneWindow);

    public static void Add(UIElement root, VirtualKey key, VirtualKeyModifiers modifiers, Action run)
    {
        root.KeyboardAcceleratorPlacementMode = KeyboardAcceleratorPlacementMode.Hidden;
        var accelerator = new KeyboardAccelerator { Key = key, Modifiers = modifiers };
        accelerator.Invoked += (_, e) => { e.Handled = true; run(); };
        root.KeyboardAccelerators.Add(accelerator);
    }
}
