using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Nu9ve.Shell;
using Nu9ve.Sound;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Agent;
using Nu9ve.WinUI.Controls;
using Devyat.Core;
using Devyat.Platform;
using Devyat.Settings.Parts;
using Windows.System;
using Layout = Nu9ve.Shell.Layout;

namespace Devyat.Settings;

/// <summary>
/// Configuración: a sidebar with the groups of <see cref="SettingsPages"/> and the page beside it. There is one at a time; it
/// remembers its page and its place. Narrow, the sidebar keeps only the pictures.
/// </summary>
public sealed partial class SettingsWindow : Window
{
    const int FirstWidth = 1080, FirstHeight = 720, MinimumWidth = 560, MinimumHeight = 420;
    const double SidebarWidth = 196, RailWidth = 60;
    /// <summary>Under this width the sidebar keeps only its pictures.</summary>
    const double Narrow = 760;

    static SettingsWindow? current;

    readonly AppServices services;
    readonly SuiteServices suite;
    readonly PresetEditor editor;
    readonly Grid root = new();
    readonly PeriodWindowBar bar = new() { Title = "devyat" };
    readonly TextBlock clock = UI.Text("", TextRole.Muted, 12);
    readonly NuButton record = UI.Button("Grabar", prominent: true);
    readonly Border sidebarHost = new() { BorderThickness = new Thickness(0, 0, 1, 0) };
    readonly StackPanel sidebar = new() { Spacing = 2, Padding = new Thickness(10) };
    readonly StackPanel messages = new() { Spacing = 6 };
    /// <summary>The line of the first sound, over the page.</summary>
    readonly StackPanel soundLine = new();
    readonly ScrollViewer scroller = new()
    {
        HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, IsTabStop = false,
    };
    readonly Scanlines lines = new();
    readonly Border holder = new() { MaxWidth = 1000, HorizontalAlignment = HorizontalAlignment.Stretch };
    readonly Dictionary<string, ISettingsPageView> pages = [];
    readonly AgentOfferSheet? offerSheet;
    IReadOnlyList<SettingsPage> visible = [];
    SettingsMemory memory;
    string? page;
    /// <summary>The page between its <c>Shown</c> and its <c>Hidden</c>.</summary>
    ISettingsPageView? running;
    bool isInView = true;
    bool isClosed;
    bool isRail;

    /// <summary>Opens it or brings it to the front, on a page when one is asked for.</summary>
    public static void Show(AppServices services, string? page)
    {
        if (current is null)
        {
            current = new SettingsWindow(services, page);
            current.Activate();
            Sounds.Play(new SoundCue(SoundCueKind.WindowOpen));
            return;
        }
        if (current.AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized } presenter)
        {
            presenter.Restore();
            Sounds.Play(new SoundCue(SoundCueKind.WindowOpen));
        }
        if (page is not null) current.Choose(SettingsPages.Resolve(page).Key);
        current.Activate();
    }

    public static void CloseIfOpen() => current?.Close();

    SettingsWindow(AppServices services, string? asked)
    {
        this.services = services;
        suite = SuiteServices.Of(services);
        editor = PresetEditor.Of(services);
        memory = SettingsMemory.Load();
        Title = "Configuración · devyat";

        Build();
        Content = root;
        bar.Attach(this);
        CaptureExclusion.Apply(this);
        ApplyIcon();
        AddKeys();
        if (suite.Offer is { } offer) offerSheet = new AgentOfferSheet(offer, root, () => isInView && !isClosed && !services.State.IsBusy);

        ThemeService.Current.Changed += OnTheme;
        services.State.PropertyChanged += OnState;
        suite.Account.Changed += OnAccount;
        Sounds.Changed += ShowSoundLine;
        VisibilityChanged += (_, e) => ComeIntoView(e.Visible);
        Activated += (_, e) => { if (e.WindowActivationState != WindowActivationState.Deactivated) services.TellInFront(); };
        Closed += (_, _) => Leave();
        root.Loaded += (_, _) => { if (root.XamlRoot is { } xaml) xaml.Changed += (_, _) => UseScale(); };

        Place();
        AppWindow.Changed += (_, e) => { if (e.DidPositionChange || e.DidSizeChange || e.DidPresenterChange) RememberPlace(); };
        ApplyTheme();
        suite.Account.CheckAvailability();
        Choose(SettingsPages.Resolve(asked ?? memory.Page).Key);
        ShowRecording();
        ShowMessages();
        ShowSoundLine();
        IconPanel.PanelView.AskProjects(services);
    }

    // The window

    void Build()
    {
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        clock.TextWrapping = TextWrapping.NoWrap;
        record.Click += (_, _) =>
        {
            // What was just typed goes in the recording too.
            _ = RecordAsync();
            async Task RecordAsync()
            {
                await editor.FlushAsync();
                services.Shell.TogglePrimary(ActionSources.Panel);
            }
        };
        bar.Actions = UI.Row(8, clock, record);
        bar.Fitting += (_, width) =>
        {
            bar.ShowSubtitle = width >= 620;
            clock.Visibility = width >= 520 ? Visibility.Visible : Visibility.Collapsed;
        };
        root.Children.Add(bar);

        var body = new Grid();
        body.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        body.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        sidebar.TabFocusNavigation = KeyboardNavigationMode.Once;
        sidebar.XYFocusKeyboardNavigation = XYFocusKeyboardNavigationMode.Enabled;
        AutomationProperties.SetName(sidebar, "Páginas de Configuración");
        sidebarHost.Child = new ScrollViewer { Content = sidebar, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, IsTabStop = false };
        body.Children.Add(sidebarHost);

        var content = new Grid();
        content.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        content.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        content.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        content.Children.Add(soundLine);
        Grid.SetRow(scroller, 1);
        scroller.Content = holder;
        scroller.SizeChanged += (_, e) =>
        {
            var gutter = Layout.Gutter(e.NewSize.Width);
            holder.Padding = new Thickness(gutter, 16, gutter, 24);
        };
        content.Children.Add(scroller);
        Grid.SetRow(messages, 2);
        content.Children.Add(messages);
        Grid.SetColumn(content, 1);
        body.Children.Add(content);
        body.SizeChanged += (_, e) =>
        {
            var rail = e.NewSize.Width < Narrow;
            if (rail == isRail && sidebar.Children.Count > 0) return;
            isRail = rail;
            ShowSidebar();
        };
        Grid.SetRow(body, 1);
        root.Children.Add(body);

        Grid.SetRowSpan(lines, 2);
        root.Children.Add(lines);
    }

    void AddKeys()
    {
        WindowKeys.Add(root, VirtualKey.Escape, VirtualKeyModifiers.None, Close);
        // Ctrl+, with it already open: the same key as in the other windows does not sound like an error.
        WindowKeys.Add(root, ('W', Close), (0xBC, Activate), ('Q', services.Shell.Quit));
        WindowKeys.AddScene(root, services.Shell);
    }

    /// <summary>Where it was, inside a screen that is there now; the first time, near the center of the main one.</summary>
    void Place()
    {
        var hasPlace = memory is { Width: > 0, Height: > 0 };
        var area = hasPlace
            ? DisplayArea.GetFromRect(new(memory.X, memory.Y, memory.Width, memory.Height), DisplayAreaFallback.Nearest).WorkArea
            : DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Primary).WorkArea;
        var scale = Scale;
        var (width, height) = hasPlace ? (memory.Width, memory.Height) : ((int)(FirstWidth * scale), (int)(FirstHeight * scale));
        var (x, y) = hasPlace ? (memory.X, memory.Y) : (area.X + (area.Width - width) / 2, area.Y + (area.Height - height) / 3);
        var frame = Layout.Fit((x, y, width, height), (area.X, area.Y, area.Width, area.Height));
        AppWindow.MoveAndResize(new(frame.X, frame.Y, frame.Width, frame.Height));
        if (memory.IsMaximized && AppWindow.Presenter is OverlappedPresenter presenter) presenter.Maximize();
        UseScale();
    }

    /// <summary>Of the screen the window is in, also before it has content.</summary>
    double Scale => GetDpiForWindow(WindowChrome.Handle(this)) is > 0 and var dpi ? dpi / 96.0 : 1;

    [LibraryImport("user32.dll")]
    private static partial uint GetDpiForWindow(nint window);

    void UseScale()
    {
        if (isClosed) return;
        if (AppWindow.Presenter is not OverlappedPresenter presenter) return;
        presenter.PreferredMinimumWidth = (int)(MinimumWidth * Scale);
        presenter.PreferredMinimumHeight = (int)(MinimumHeight * Scale);
    }

    void RememberPlace()
    {
        if (isClosed || AppWindow.Presenter is not OverlappedPresenter presenter) return;
        if (presenter.State == OverlappedPresenterState.Restored)
        {
            var (position, size) = (AppWindow.Position, AppWindow.Size);
            memory = memory with { X = position.X, Y = position.Y, Width = size.Width, Height = size.Height, IsMaximized = false };
        }
        else if (presenter.State == OverlappedPresenterState.Maximized) memory = memory with { IsMaximized = true };
    }

    /// <summary>Minimized or hidden, the page stops: no microphone stays open for a window nobody sees.</summary>
    void ComeIntoView(bool isVisible)
    {
        if (isClosed || isInView == isVisible) return;
        isInView = isVisible;
        Run(isVisible && page is not null ? pages.GetValueOrDefault(page) : null);
        offerSheet?.Update();
    }

    void Leave()
    {
        if (isClosed) return;
        isClosed = true;
        current = null;
        Run(null);
        _ = editor.FlushAsync();
        memory.Save();
        ThemeService.Current.Changed -= OnTheme;
        services.State.PropertyChanged -= OnState;
        suite.Account.Changed -= OnAccount;
        Sounds.Changed -= ShowSoundLine;
    }

    // The page

    void Choose(string key)
    {
        visible = PageRegistry.Visible(services);
        if (visible.All(entry => entry.Key != key)) key = SettingsPages.First;
        if (page == key) return;
        // A change waiting in the page before does not get lost.
        _ = editor.FlushAsync();
        page = key;
        memory = memory with { Page = key };
        ShowPage();
        ShowSidebar();
        scroller.ChangeView(null, 0, null, true);
    }

    void ShowPage()
    {
        if (page is null) return;
        if (!pages.TryGetValue(page, out var view)) pages[page] = view = PageRegistry.Pages[page](services);
        var title = SettingsPages.Resolve(page).Title;
        bar.Subtitle = title;
        Run(null);
        // It may still be inside what the last page was shown in.
        if (holder.Child is StackPanel before) before.Children.Clear();
        var heading = UI.Text(title, TextRole.Display, 22);
        heading.Margin = new Thickness(0, 0, 0, 12);
        // The suite's page of the account has its own title.
        if (page == "account") heading.Visibility = Visibility.Collapsed;
        holder.Child = UI.Column(0, heading, view.Root);
        if (isInView) Run(view);
    }

    void Run(ISettingsPageView? view)
    {
        if (ReferenceEquals(running, view)) return;
        running?.Hidden();
        running = view;
        view?.Shown();
    }

    void ShowSidebar()
    {
        visible = PageRegistry.Visible(services);
        var hadFocus = root.XamlRoot is { } xaml && FocusManager.GetFocusedElement(xaml) is FrameworkElement { Tag: string } focused && sidebar.Children.Contains(focused);
        sidebar.Width = isRail ? RailWidth : SidebarWidth;
        sidebar.Children.Clear();
        string? group = null;
        var index = 0;
        foreach (var entry in visible)
        {
            if (entry.Group != group)
            {
                sidebar.Children.Add(isRail ? (group is null ? new Grid() : UI.Rule()) : GroupTitle(entry.Group, group is null));
                group = entry.Group;
            }
            sidebar.Children.Add(Entry(entry, ++index));
        }
        if (hadFocus) sidebar.Children.OfType<NuToggle>().FirstOrDefault(toggle => toggle.IsChecked == true)?.Focus(FocusState.Programmatic);
    }

    static TextBlock GroupTitle(string group, bool isFirst)
    {
        var title = UI.Text(group.ToUpperInvariant(), TextRole.Label);
        title.Margin = new Thickness(10, isFirst ? 2 : 12, 10, 2);
        AutomationProperties.SetName(title, group);
        AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level2);
        return title;
    }

    NuToggle Entry(SettingsPage entry, int index)
    {
        var icon = UI.Icon(Glyphs.Page(entry.Key), 15);
        icon.ClearValue(IconElement.ForegroundProperty);
        var words = new TextBlock { Text = entry.Title, TextTrimming = TextTrimming.CharacterEllipsis };
        var toggle = new NuToggle
        {
            Navigation = true, Tag = entry.Key, IsChecked = entry.Key == page, Content = isRail ? icon : UI.Row(8, icon, words),
            HorizontalAlignment = HorizontalAlignment.Stretch, MinHeight = 32, Padding = new Thickness(10, 5, 10, 5),
            HorizontalContentAlignment = isRail ? HorizontalAlignment.Center : HorizontalAlignment.Left,
        };
        AutomationProperties.SetName(toggle, entry.Title);
        AutomationProperties.SetItemStatus(toggle, entry.Key == page ? "Página actual" : "");
        AutomationProperties.SetPositionInSet(toggle, index);
        AutomationProperties.SetSizeOfSet(toggle, visible.Count);
        if (isRail) ToolTipService.SetToolTip(toggle, entry.Title);
        toggle.Click += (_, _) =>
        {
            // A click on the one that is open leaves it on.
            toggle.IsChecked = true;
            if (entry.Key == page) return;
            var from = visible.ToList().FindIndex(each => each.Key == page);
            Sounds.Play(DevyatSounds.Page(from, index - 1));
            Choose(entry.Key);
        };
        return toggle;
    }

    /// <summary>A page that was in view may be gone, or one may have come.</summary>
    void PagesChanged()
    {
        if (isClosed || page is null || PageRegistry.Visible(services).SequenceEqual(visible)) return;
        if (PageRegistry.Visible(services).All(entry => entry.Key != page)) Choose(SettingsPages.First);
        else ShowSidebar();
    }

    // What the engine says

    void OnState(object? sender, PropertyChangedEventArgs e)
    {
        switch (e.PropertyName)
        {
            case nameof(DevyatState.ErrorText) or nameof(DevyatState.NoticeText): ShowMessages(); break;
            case nameof(DevyatState.Primary) or nameof(DevyatState.PrimaryText) or nameof(DevyatState.PanelClock) or nameof(DevyatState.PhaseText):
                ShowRecording();
                break;
            case nameof(DevyatState.Lights): PagesChanged(); break;
            case nameof(DevyatState.IsBusy): offerSheet?.Update(); break;
        }
    }

    void OnAccount() => PagesChanged();

    void ShowRecording()
    {
        var state = services.State;
        clock.Text = $"{state.PhaseText} · {state.PanelClock}";
        if (record.Content is TextBlock words && words.Text != state.PrimaryText)
        {
            words.Text = state.PrimaryText;
            UI.Describe(record, state.PrimaryText, null);
            AutomationProperties.SetName(record, state.PrimaryText);
        }
        record.IsEnabled = state.Primary != PrimaryAction.None;
    }

    void ShowMessages()
    {
        messages.Children.Clear();
        Message(BannerRole.Danger, services.State.ErrorText, isError: true);
        Message(BannerRole.Info, services.State.NoticeText, isError: false);
        messages.Padding = messages.Children.Count == 0 ? new Thickness(0) : new Thickness(16, 8, 16, 12);
    }

    void ShowSoundLine()
    {
        if (Sounds.ShowsNotice == soundLine.Children.Count > 0) return;
        soundLine.Children.Clear();
        soundLine.Padding = new Thickness(0);
        if (!Sounds.ShowsNotice) return;
        var banner = new NuBanner { Role = BannerRole.Info, Message = "Los sonidos de la interfaz están encendidos", ActionTitle = "Silenciar", CanClose = true };
        banner.ActionInvoked += (_, _) =>
        {
            Sounds.Mute();
            Sounds.CloseNotice();
        };
        banner.Closed += (_, _) => Sounds.CloseNotice();
        soundLine.Padding = new Thickness(16, 12, 16, 0);
        soundLine.Children.Add(banner);
    }

    void Message(BannerRole role, string? text, bool isError)
    {
        if (text is null) return;
        var banner = new NuBanner { Role = role, Message = text, CanClose = true };
        banner.Closed += (_, _) => services.DismissMessage(isError);
        messages.Children.Add(banner);
        if (isError && RecordingRemedies.Of(services) is { Count: > 0 } remedies)
        {
            var row = UI.Row(8, [.. remedies.Select(remedy => UI.Button(remedy.Title, remedy.Run))]);
            row.Margin = new Thickness(0, 8, 0, 0);
            messages.Children.Add(row);
        }
        banner.Announce();
    }

    // The theme

    void OnTheme(bool skinChanged)
    {
        if (isClosed) return;
        ApplyTheme();
        ApplyIcon();
        if (!skinChanged) return;
        // The colors follow on their own; the type and the shapes of another skin need new controls.
        var place = scroller.VerticalOffset;
        var focused = root.XamlRoot is { } xaml && FocusManager.GetFocusedElement(xaml) is Control { FocusState: not FocusState.Unfocused } control
            ? (Name: AutomationProperties.GetName(control), State: control.FocusState) : default;
        Run(null);
        pages.Clear();
        ShowPage();
        ShowSidebar();
        ShowMessages();
        DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, () =>
        {
            if (isClosed) return;
            scroller.UpdateLayout();
            scroller.ChangeView(null, place, null, true);
            // The keyboard goes on from the same control.
            if (focused.Name is { Length: > 0 } name) Named(holder, name)?.Focus(focused.State);
        });
    }

    static Control? Named(DependencyObject parent, string name)
    {
        for (var index = 0; index < VisualTreeHelper.GetChildrenCount(parent); index++)
        {
            var child = VisualTreeHelper.GetChild(parent, index);
            if (child is Control { IsTabStop: true } control && AutomationProperties.GetName(control) == name) return control;
            if (Named(child, name) is { } found) return found;
        }
        return null;
    }

    void ApplyTheme()
    {
        var theme = ThemeService.Current;
        WindowChrome.Apply(this, root);
        root.Background = theme.Brush("backdrop");
        sidebarHost.Background = theme.Brush("surface");
        sidebarHost.BorderBrush = theme.Brush("line");
        lines.Visibility = theme.Roles.Skin == ThemeSkin.Terminal && !theme.HighContrast ? Visibility.Visible : Visibility.Collapsed;
        clock.FontFamily = theme.UiFont;
    }

    void ApplyIcon()
    {
        var icon = ThemeService.Current.Preferences.Icon;
        AppIcon.Apply(this, icon, Path.Combine(AppContext.BaseDirectory, "Assets", "icons"), "devyat", Path.Combine(services.Paths.Support, "icons"));
        bar.Mark = NuMark.FromFile(Path.Combine(AppContext.BaseDirectory, "Assets", "icons", icon.Id(), "mark-20@3x.png"));
    }
}
