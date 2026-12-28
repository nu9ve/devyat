using Stalker.Core;

namespace Stalker.Overlays;

/// <summary>
/// Draws the region of the selected preset over the screens: a window on each display, dimmed but for the region. It
/// starts from the one the preset has. Everything can be done with the pointer or with the keyboard. Confirming saves the
/// region and its display in the preset.
/// </summary>
public static class RegionPicker
{
    static Session? open;

    /// <summary>
    /// Ends when the person confirms or cancels. One that was open is cancelled first. Throws an
    /// <see cref="EngineException"/> when the engine does not save it.
    /// </summary>
    public static async Task PickAsync(AppServices services)
    {
        open?.Cancel();
        // While it records the preset does not change, and the screen has to be seen.
        if (services.State.IsBusy || !services.State.IsConnected) return;
        // The id of the display is saved in the preset: it has to be the engine's.
        await EngineDisplays.LearnAsync(services.Client);
        if (services.State.IsBusy || !services.State.IsConnected) return;
        open?.Cancel();
        var preset = services.State.Preset;
        if (RegionSelection.From(preset, EngineDisplays.Now(), OverlayNative.Pointer) is not { } selection) return;
        var session = new Session(services, selection);
        open = session;
        try
        {
            if (!await session.Done) return;
        }
        finally
        {
            session.Close();
            if (open == session) open = null;
        }
        // The preset of now: the rest of it can have changed meanwhile, or be another one.
        var now = services.State.Library.Presets.FirstOrDefault(one => one.Id == preset.Id);
        if (now is not null && selection.Saved(now) is { } saved) await services.Client.PresetUpdateAsync(saved);
    }

    /// <summary>One choosing: its windows, and what they share.</summary>
    sealed class Session
    {
        readonly TaskCompletionSource<bool> done = new(TaskCreationOptions.RunContinuationsAsynchronously);
        readonly AppServices services;
        readonly RegionSelection selection;
        readonly List<(OverlayWindow Window, RegionSurface Surface)> screens = [];

        public Session(AppServices services, RegionSelection selection)
        {
            (this.services, this.selection) = (services, selection);
            for (var index = 0; index < selection.Displays.Count; index++)
            {
                var surface = new RegionSurface(selection, index);
                surface.Changed += Draw;
                surface.Asked += Answer;
                var window = new OverlayWindow("Elegir la región que se graba", takesFocus: true) { Content = surface };
                window.Place(selection.Displays[index].Frame.Pixels);
                window.DisplaysChanged += OnDisplays;
                // Closed by Windows, as with Alt+F4.
                window.Closed += (_, _) => Cancel();
                screens.Add((window, surface));
            }
            services.State.PropertyChanged += OnState;
            Draw();
            foreach (var (window, _) in screens) window.TryShow(isCapturing: false);
            Focus();
        }

        /// <summary>True with a region to save.</summary>
        public Task<bool> Done => done.Task;

        public void Cancel() => done.TrySetResult(false);

        /// <summary>A window says so too when it goes to a display with another scale: only a real change cancels.</summary>
        void OnDisplays()
        {
            if (!EngineDisplays.Now().SequenceEqual(selection.Displays)) Cancel();
        }

        void Answer(RegionCommand command)
        {
            if (command == RegionCommand.Cancel) Cancel();
            else if (command == RegionCommand.Confirm && selection.Confirmed is not null) done.TrySetResult(true);
        }

        /// <summary>Another way to record started (the shortcut, an assistant): the screen has to be seen.</summary>
        void OnState(object? sender, System.ComponentModel.PropertyChangedEventArgs args)
        {
            if (services.State.IsBusy || !services.State.IsConnected) Cancel();
        }

        int focused = -1;

        void Draw()
        {
            foreach (var (_, surface) in screens) surface.Draw();
            if (focused >= 0 && focused != selection.Current) Focus();
        }

        /// <summary>The keyboard goes to the display the region is on, which also has the buttons.</summary>
        void Focus()
        {
            focused = selection.Current;
            screens[focused].Window.TakeFocus();
            screens[focused].Surface.TakeFocus();
        }

        public void Close()
        {
            services.State.PropertyChanged -= OnState;
            Cancel();
            foreach (var (window, _) in screens)
            {
                window.HideNow();
                window.Close();
            }
        }
    }
}
