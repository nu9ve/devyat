using Microsoft.UI.Xaml;
using Windows.Storage.Pickers;
using WinRT.Interop;

namespace Stalker.Settings;

/// <summary>The system's own windows to choose a folder, a program or files of audio, over the window of the page that asks.</summary>
static class Pickers
{
    /// <summary>Null when the person cancels.</summary>
    public static async Task<string?> FolderAsync(FrameworkElement from, string button)
    {
        if (Owner(from) is not { } owner) return null;
        var picker = new FolderPicker { SuggestedStartLocation = PickerLocationId.VideosLibrary, CommitButtonText = button };
        picker.FileTypeFilter.Add("*");
        InitializeWithWindow.Initialize(picker, owner);
        return await picker.PickSingleFolderAsync() is { Path: { Length: > 0 } path } ? path : null;
    }

    /// <summary>Null when the person cancels.</summary>
    public static async Task<string?> ProgramAsync(FrameworkElement from, string button)
    {
        if (Owner(from) is not { } owner) return null;
        var picker = new FileOpenPicker { SuggestedStartLocation = PickerLocationId.ComputerFolder, CommitButtonText = button };
        picker.FileTypeFilter.Add(".exe");
        InitializeWithWindow.Initialize(picker, owner);
        return await picker.PickSingleFileAsync() is { Path: { Length: > 0 } path } ? path : null;
    }

    /// <summary>The files the engine takes as samples.</summary>
    public static readonly IReadOnlyList<string> AudioTypes = [".wav", ".wave", ".m4a", ".aif", ".aiff", ".aifc", ".caf"];

    /// <summary>Empty when the person cancels.</summary>
    public static async Task<IReadOnlyList<string>> AudioAsync(FrameworkElement from, string button)
    {
        if (Owner(from) is not { } owner) return [];
        var picker = new FileOpenPicker { SuggestedStartLocation = PickerLocationId.MusicLibrary, CommitButtonText = button };
        foreach (var type in AudioTypes) picker.FileTypeFilter.Add(type);
        InitializeWithWindow.Initialize(picker, owner);
        return (await picker.PickMultipleFilesAsync()).Select(file => file.Path).Where(path => path.Length > 0).ToArray();
    }

    static nint? Owner(FrameworkElement element) => element.XamlRoot?.ContentIslandEnvironment is { } place
        ? Microsoft.UI.Win32Interop.GetWindowFromWindowId(place.AppWindowId) : null;
}
