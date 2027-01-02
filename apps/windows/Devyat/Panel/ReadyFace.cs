using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Devyat.Core;
using Devyat.Settings;
using Devyat.Settings.Parts;

namespace Devyat.IconPanel;

/// <summary>Choose what to record, and record.</summary>
sealed class ReadyFace
{
    static readonly (CaptureMode Mode, string Title)[] Modes = [(CaptureMode.Display, "Pantalla"), (CaptureMode.Window, "Ventana"), (CaptureMode.Region, "Región")];

    readonly AppServices services;
    readonly PresetEditor editor;
    readonly SourcesList sources;
    readonly DropDownButton presets = new()
    {
        HorizontalAlignment = HorizontalAlignment.Right, BorderThickness = new Thickness(0), FontSize = 13, Padding = new Thickness(8, 4, 8, 4), MinHeight = 0, MaxWidth = 210,
    };
    readonly TextBlock presetName = PanelUI.Line(TextRole.Muted, 13);
    readonly NuToggle[] modes;
    readonly ChoiceBox<string> source;
    readonly TextBlock others = UI.Text("", TextRole.Muted, 12);
    readonly TextBlock region = UI.Text("", TextRole.Muted, 13);
    readonly FrameworkElement regionRow;
    readonly ChoiceBox<string> microphones;
    readonly ToggleSwitch voice;
    readonly ToggleSwitch sound;
    readonly TextBlock apps = PanelUI.Line(TextRole.Muted, 12);
    readonly TextBlock input = PanelUI.Line(TextRole.Muted, 12);
    readonly StackPanel setup;
    readonly NuBanner notice = new() { Role = BannerRole.Info, CanClose = true };
    readonly PanelButton start;
    readonly NuButton reset;
    readonly HyperlinkButton unfinished;
    readonly HyperlinkButton last;
    readonly TextBlock low = UI.Colored("", "warning", 12);
    readonly TextBlock room = PanelUI.Line(TextRole.Muted, 12);
    readonly Border project = new(), note = new(), update = new() { Child = new UpdateNotice().Root };
    string shownPresets = "";
    bool isWriting;

    public ReadyFace(AppServices services, ProblemPart problem)
    {
        this.services = services;
        editor = PresetEditor.Of(services);
        sources = SourcesList.Of(services);
        var shell = services.Shell;

        presets.Content = presetName;
        ToolTipService.SetToolTip(presets, "Preset: lo que se graba y cómo");

        modes = [.. Modes.Select(each => Mode(each.Mode, each.Title))];
        var segments = UI.Columns([.. modes.Select(one => ((UIElement)one, new GridLength(1, GridUnitType.Star)))]);
        segments.ColumnSpacing = 4;
        segments.TabFocusNavigation = KeyboardNavigationMode.Once;
        segments.XYFocusKeyboardNavigation = XYFocusKeyboardNavigationMode.Enabled;
        AutomationProperties.SetName(segments, "Qué se graba");

        source = new(new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch }, sources.Choose);
        regionRow = UI.Columns((region, new GridLength(1, GridUnitType.Star)), (UI.Button("Dibujarla…", shell.PickRegion), GridLength.Auto));
        region.VerticalAlignment = VerticalAlignment.Center;

        microphones = new(new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch, MinWidth = 0, FontSize = 13 },
            id => editor.Edit(preset => preset with { MicrophoneId = id.Length == 0 ? null : id }));
        AutomationProperties.SetName(microphones.Box, "Micrófono");
        voice = Switch("Tu voz", on => editor.Edit(preset => preset with { MicrophoneEnabled = on }));
        sound = Switch("Lo que suena", on => editor.Edit(preset => preset with { SystemAudioEnabled = on }));
        apps.HorizontalAlignment = HorizontalAlignment.Right;
        setup = UI.Column(16,
            UI.Column(10, segments, source.Box, others, regionRow),
            UI.Column(8, Row("Tu voz", microphones.Box, voice), Row("Lo que suena", apps, sound), input, project));

        notice.Closed += (_, _) => services.DismissMessage(isError: false);
        start = new("Grabar", () => shell.TogglePrimary(ActionSources.Panel), isMain: true);
        reset = UI.Button("Restablecer presets conservando copia", () => services.Run(client => client.LibraryResetPresetsAsync()));

        unfinished = PanelUI.Link("", () =>
        {
            if (services.State.Unfinished.Count > 0) shell.RevealAll(services.State.Unfinished);
        });
        last = PanelUI.Link("Última sesión", () =>
        {
            if (!services.State.TellLastSession()) shell.Reveal(services.State.LastSession?.Path ?? "");
        });
        var links = UI.Columns((last, GridLength.Auto), (room, new GridLength(1, GridUnitType.Star)),
            (PanelUI.Link("Configuración", () => shell.OpenSettings()), GridLength.Auto), (PanelUI.Link("Salir", shell.Quit), GridLength.Auto));
        links.ColumnSpacing = 6;
        // The letters of the links line up with the rest, not their edges.
        links.Margin = unfinished.Margin = new Thickness(-4, 0, -4, 0);

        Root = UI.Column(16,
            UI.Columns((UI.Text("devyat", TextRole.Display, 22), new GridLength(1, GridUnitType.Star)), (presets, GridLength.Auto)),
            setup, problem.Root, notice, start.Root, reset, note, update, UI.Column(6, unfinished, low, links));
    }

    public StackPanel Root { get; }
    /// <summary>Where the project and the notes go while this face shows.</summary>
    public (Border Project, Border Note) Places => (project, note);
    public Control Main => start.Root;

    public void Update(DevyatState state, bool isOpening)
    {
        isWriting = true;
        try
        {
            var preset = editor.Preset;
            UpdatePresets(state, preset);
            for (var index = 0; index < modes.Length; index++) modes[index].IsChecked = Modes[index].Mode == preset.CaptureMode;
            UpdateSource(preset);
            voice.IsOn = preset.MicrophoneEnabled;
            sound.IsOn = preset.SystemAudioEnabled;
            UpdateMicrophones(preset);
            PanelUI.Write(apps, preset.SystemAudioEnabled ? state.SystemAudioText : null);
            ToolTipService.SetToolTip(apps, apps.Text.Length > 0 ? apps.Text : null);
            PanelUI.Write(input, state.InputText);
            ToolTipService.SetToolTip(input, input.Text.Length > 0 ? input.Text : null);
            foreach (Control one in new Control[] { source.Box, microphones.Box, voice, sound }.Concat(modes)) one.IsEnabled = editor.CanEdit;
            UpdateRest(state, isOpening);
        }
        finally { isWriting = false; }
    }

    void UpdatePresets(DevyatState state, RecordingPreset chosen)
    {
        var library = state.Library;
        var names = chosen.Id + '\n' + string.Join('\n', library.Presets.Select(one => $"{one.Id}\t{one.Name}"));
        presets.IsEnabled = editor.CanEdit;
        if (names == shownPresets) return;
        shownPresets = names;
        presetName.Text = chosen.Name;
        AutomationProperties.SetName(presets, $"Preset: {chosen.Name}");
        var menu = new MenuFlyout { Placement = Microsoft.UI.Xaml.Controls.Primitives.FlyoutPlacementMode.BottomEdgeAlignedRight };
        foreach (var one in library.Presets)
        {
            var item = new RadioMenuFlyoutItem { Text = one.Name, GroupName = "presets", IsChecked = one.Id == chosen.Id };
            item.Click += (_, _) => { if (one.Id != services.State.Library.SelectedPresetId) editor.Then(client => client.PresetSelectAsync(one.Id)); };
            menu.Items.Add(item);
        }
        menu.Items.Add(new MenuFlyoutSeparator());
        var edit = new MenuFlyoutItem { Text = "Editar presets…" };
        edit.Click += (_, _) => services.Shell.OpenSettings("recording");
        menu.Items.Add(edit);
        presets.Flyout = menu;
    }

    void UpdateSource(RecordingPreset preset)
    {
        var isRegion = preset.CaptureMode == CaptureMode.Region;
        PanelUI.Show(source.Box, !isRegion);
        PanelUI.Show(regionRow, isRegion);
        if (isRegion) region.Text = DevyatText.Region(preset.Region.Rect);
        else
        {
            var (options, chosen) = sources.Choices(preset);
            source.Set(options, chosen);
            AutomationProperties.SetName(source.Box, preset.CaptureMode == CaptureMode.Window ? "Ventana" : "Pantalla");
        }
        PanelUI.Write(others, preset.ActiveAdditionalDisplays.Count switch { 0 => null, 1 => "Y otra pantalla.", var count => $"Y otras {count} pantallas." });
    }

    void UpdateMicrophones(RecordingPreset preset)
    {
        PanelUI.Show(microphones.Box, preset.MicrophoneEnabled);
        var known = sources.Current.Microphones;
        var choices = new List<(string, string)> { ("", "El del sistema") };
        if (preset.MicrophoneId is { Length: > 0 } saved && known.All(one => one.Id != saved))
            choices.Add((saved, sources.Mode is null ? "El elegido" : "No conectado"));
        choices.AddRange(known.Select(one => (one.Id, one.Name)));
        microphones.Set(choices, preset.MicrophoneId ?? "");
    }

    void UpdateRest(DevyatState state, bool isOpening)
    {
        PanelUI.Tell(notice, state.NoticeText, isOpening);
        PanelUI.Show(update, !state.IsCapturingNote);
        var isUnreadable = state is { IsConnected: true, Library.Available: false };
        PanelUI.Show(reset, isUnreadable);
        PanelUI.Show(start.Root, !isUnreadable);
        start.Title = state.IsConnected ? state.PrimaryText : state.PhaseText;
        start.Keys = state.RecordKeys;
        start.Root.IsEnabled = state.Primary != PrimaryAction.None;
        PanelUI.Show(unfinished, state.UnfinishedText is not null);
        if (state.UnfinishedText is { } cut) unfinished.Content = cut;
        PanelUI.Show(last, state.LastSession is not null);
        PanelUI.Write(low, state.IsSpaceLow ? state.RoomText : null);
        // Its place stays: it keeps the links apart.
        room.Text = state.IsSpaceLow ? "" : state.RoomText ?? "";
        foreach (var line in new[] { low, room }) ToolTipService.SetToolTip(line, state.SpaceText);
    }

    NuToggle Mode(CaptureMode mode, string title)
    {
        var toggle = UI.Toggle(title, false, () =>
        {
            editor.Edit(preset => preset with { CaptureMode = mode });
            sources.Refresh();
        });
        toggle.HorizontalAlignment = HorizontalAlignment.Stretch;
        toggle.HorizontalContentAlignment = HorizontalAlignment.Center;
        AutomationProperties.SetPositionInSet(toggle, Array.FindIndex(Modes, one => one.Mode == mode) + 1);
        AutomationProperties.SetSizeOfSet(toggle, Modes.Length);
        return toggle;
    }

    ToggleSwitch Switch(string name, Action<bool> changed)
    {
        var toggle = new ToggleSwitch { OnContent = "", OffContent = "", MinWidth = 0, Width = 44 };
        AutomationProperties.SetName(toggle, name);
        toggle.Toggled += (_, _) => { if (!isWriting) changed(toggle.IsOn); };
        return toggle;
    }

    static Grid Row(string title, FrameworkElement detail, ToggleSwitch toggle)
    {
        var name = UI.Text(title);
        name.VerticalAlignment = detail.VerticalAlignment = VerticalAlignment.Center;
        AutomationProperties.SetAccessibilityView(name, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        var row = UI.Columns((name, GridLength.Auto), (detail, new GridLength(1, GridUnitType.Star)), (toggle, GridLength.Auto));
        row.ColumnSpacing = 10;
        row.MinHeight = 32;
        return row;
    }
}
