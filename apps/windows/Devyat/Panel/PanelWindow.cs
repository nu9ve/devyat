using Microsoft.UI.Dispatching;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Engine;
using Nu9ve.Sound;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Devyat.Core;
using Devyat.Platform;
using Devyat.Settings;
using Windows.Graphics;

namespace Devyat.IconPanel;

/// <summary>
/// The panel of the icon: it opens beside it, on whatever side the taskbar is, and goes away with Esc or when the person
/// goes elsewhere. There is one, made the first time and hidden after that, with no button in the taskbar. The questions of
/// the app that have no window of their own are asked here.
/// </summary>
sealed partial class PanelWindow : Window
{
    const double Width = 360, Gap = 8;
    /// <summary>Room for a question, when the panel is shorter.</summary>
    const double DialogHeight = 420;
    /// <summary>The press on the icon already closed the panel; its click, a moment later, must not open it again.</summary>
    static readonly TimeSpan SamePress = TimeSpan.FromMilliseconds(400);

    readonly AppServices services;
    readonly RecentNotes notes;
    readonly ITrayActions actions;
    readonly nint handle;
    readonly Grid root = new();
    readonly ScrollViewer scroller = new()
    {
        HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, HorizontalScrollMode = ScrollMode.Disabled,
        VerticalScrollBarVisibility = ScrollBarVisibility.Auto, IsTabStop = false,
    };
    PanelView view;
    RectD? icon;
    NuDialog? dialog;
    TimeSpan? leftAt;
    /// <summary>It came by itself, without the keyboard: a press anywhere else puts it away.</summary>
    readonly DispatcherQueueTimer elsewhere;
    bool wasPressed;
    bool isClosing;

    public PanelWindow(AppServices services, RecentNotes notes, ITrayActions actions)
    {
        this.services = services;
        this.notes = notes;
        this.actions = actions;
        handle = WindowChrome.Handle(this);
        Title = "devyat";
        var presenter = OverlappedPresenter.CreateForContextMenu();
        presenter.IsAlwaysOnTop = true;
        presenter.IsResizable = presenter.IsMaximizable = presenter.IsMinimizable = false;
        presenter.SetBorderAndTitleBar(true, false);
        AppWindow.SetPresenter(presenter);
        AppWindow.IsShownInSwitchers = false;
        CaptureExclusion.Apply(this);

        elsewhere = services.Dispatcher.CreateTimer();
        elsewhere.Interval = TimeSpan.FromMilliseconds(50);
        elsewhere.Tick += (_, _) => LookElsewhere();

        AutomationProperties.SetName(root, "Panel de devyat");
        root.Background = ThemeService.Current.Brush("backdrop");
        root.Children.Add(scroller);
        Content = root;
        view = Fill();
        WindowChrome.Apply(this, root);

        root.KeyDown += (_, e) =>
        {
            // A list or a menu that is open takes its own Esc before, and a button its Enter. A name that is typed is not an order.
            if (e.Key == Windows.System.VirtualKey.Enter && !e.Handled && dialog is null && e.OriginalSource is not (TextBox or ComboBox or ComboBoxItem))
            {
                e.Handled = true;
                view.Press();
            }
            if (e.Key != Windows.System.VirtualKey.Escape) return;
            e.Handled = true;
            Hide();
        };
        WindowKeys.Add(root, (0xBC, () => services.Shell.OpenSettings()), ('W', Hide), ('Q', services.Shell.Quit));
        WindowKeys.AddScene(root, services.Shell);
        Activated += (_, e) =>
        {
            if (e.WindowActivationState != WindowActivationState.Deactivated)
            {
                // It has the keyboard now: leaving it is what closes it.
                elsewhere.Stop();
                services.TellInFront();
            }
            if (e.WindowActivationState != WindowActivationState.Deactivated || !IsOpen || Win32.GetForegroundWindow() == handle) return;
            leftAt = GlobalHotKeys.Now;
            Hide();
        };
        AppWindow.Closing += (_, e) =>
        {
            // Alt+F4 closes the panel, not the window: devyat goes on.
            if (isClosing) return;
            e.Cancel = true;
            Hide();
        };
        ThemeService.Current.Changed += OnTheme;
        Closed += (_, _) =>
        {
            isClosing = true;
            ThemeService.Current.Changed -= OnTheme;
            view.Hidden();
        };
    }

    public bool IsOpen { get; private set; }

    PanelView Fill()
    {
        var made = new PanelView(services, notes, actions, AskRetitle);
        made.Root.SizeChanged += (_, _) => { if (IsOpen) Place(); };
        scroller.Content = made.Root;
        return made;
    }

    /// <summary>A skin changes the shapes and the fonts, and those are taken when a control is made.</summary>
    void OnTheme(bool isAnotherSkin)
    {
        WindowChrome.Apply(this, root);
        if (!isAnotherSkin) return;
        _ = view.FlushAsync();
        view.Hidden();
        view = Fill();
        if (IsOpen) view.Shown();
    }

    // Open and close

    /// <summary>The click on the icon.</summary>
    public void Toggle(RectD? at)
    {
        if (IsOpen) Hide();
        else if (leftAt is not { } left || GlobalHotKeys.Now - left > SamePress) Show(at);
    }

    /// <summary>Opens it beside the icon, or brings it to the front.</summary>
    /// <param name="isQuiet">Nobody asked for it: the keyboard stays where it was.</param>
    public void Show(RectD? at, bool isQuiet = false)
    {
        if (isClosing) return;
        if (IsOpen)
        {
            if (!isQuiet) Front();
            return;
        }
        IsOpen = true;
        leftAt = null;
        icon = at;
        view.Shown();
        scroller.ChangeView(null, 0, null, true);
        // Its height is known once it is laid out, and that happens on screen: nobody sees it until it is in its place.
        Cloak(true);
        Place();
        AppWindow.Show(!isQuiet);
        if (isQuiet)
        {
            // A press that was already down is of something else.
            wasPressed = true;
            elsewhere.Start();
        }
        else Front();
        DispatcherQueue.TryEnqueue(DispatcherQueuePriority.Low, () =>
        {
            if (IsOpen)
            {
                Place();
                if (!isQuiet) view.Focus(FocusState.Programmatic);
            }
            Cloak(false);
        });
    }

    void LookElsewhere()
    {
        var isPressed = Win32.IsMouseDown();
        var isNew = isPressed && !wasPressed;
        wasPressed = isPressed;
        if (!isNew) return;
        Win32.GetCursorPos(out var point);
        var (place, size) = (AppWindow.Position, AppWindow.Size);
        if (!new RectD(place.X, place.Y, size.Width, size.Height).Contains(new PointD(point.X, point.Y))) Hide();
    }

    public void Hide()
    {
        if (!IsOpen) return;
        IsOpen = false;
        // A question without an answer is a no.
        dialog?.Hide();
        elsewhere.Stop();
        view.Hidden();
        AppWindow.Hide();
        if (!services.State.IsBusy) services.State.SeeSession();
        _ = view.FlushAsync();
    }

    public Task FlushAsync() => view.FlushAsync();

    public new void Close()
    {
        Hide();
        isClosing = true;
        base.Close();
    }

    void Front()
    {
        Activate();
        Win32.SetForegroundWindow(handle);
    }

    void Cloak(bool on)
    {
        var value = on ? 1 : 0;
        _ = Win32.DwmSetWindowAttribute(handle, Win32.DWMWA_CLOAK, ref value, sizeof(int));
    }

    // Its place

    unsafe void Place()
    {
        Win32.POINT point;
        if (icon is { } at) point = new Win32.POINT { X = (int)at.MidX, Y = (int)at.MidY };
        else Win32.GetCursorPos(out point);
        var monitor = Win32.MonitorFromPoint(point, Win32.MONITOR_DEFAULTTONEAREST);
        var info = new Win32.MONITORINFO { cbSize = (uint)sizeof(Win32.MONITORINFO) };
        if (!Win32.GetMonitorInfoW(monitor, ref info)) return;
        var (screen, work) = (Of(info.rcMonitor), Of(info.rcWork));
        // First to that screen: the change of scale would move and resize it after.
        var middle = new PointD(AppWindow.Position.X + AppWindow.Size.Width / 2.0, AppWindow.Position.Y + AppWindow.Size.Height / 2.0);
        if (middle.X < screen.X || middle.X >= screen.Right || middle.Y < screen.Y || middle.Y >= screen.Bottom)
            AppWindow.Move(new PointInt32((int)work.X, (int)work.Y));
        var scale = Win32.GetDpiForMonitor(monitor, 0, out var dpi, out _) == 0 && dpi > 0 ? dpi / 96.0 : 1;
        var gap = Gap * scale;
        var height = view.Root.ActualHeight > 0 ? view.Root.ActualHeight : 560;
        if (dialog is not null) height = Math.Max(height, DialogHeight);
        // What the content needs, and then what the window takes with its border.
        var content = new SizeInt32((int)Math.Ceiling(Width * scale), (int)Math.Ceiling(Math.Min(height * scale, work.Height - 2 * gap)));
        if (AppWindow.ClientSize != content) AppWindow.ResizeClient(content);
        var outer = AppWindow.Size;
        var place = PanelPlacement.Of(icon, screen, work, new SizeD(outer.Width, outer.Height), gap);
        AppWindow.MoveAndResize(new RectInt32((int)Math.Round(place.X), (int)Math.Round(place.Y), (int)place.Width, (int)place.Height));
    }

    static RectD Of(Win32.RECT rect) => new(rect.Left, rect.Top, rect.Right - rect.Left, rect.Bottom - rect.Top);

    // The questions

    /// <summary>One at a time, with the panel open. Null when it went away without an answer.</summary>
    async Task<ContentDialogResult?> AskAsync(RectD? at, Func<XamlRoot, NuDialog> make)
    {
        Show(at ?? icon);
        if (!await IsLoadedAsync() || dialog is not null) return null;
        var asked = dialog = make(root.XamlRoot);
        try
        {
            Place();
            return await asked.ShowSafelyAsync();
        }
        finally
        {
            dialog = null;
            if (IsOpen) Place();
        }
    }

    async Task<bool> IsLoadedAsync()
    {
        if (root.IsLoaded && root.XamlRoot is not null) return true;
        var loaded = new TaskCompletionSource();
        void Done(object sender, RoutedEventArgs e) => loaded.TrySetResult();
        root.Loaded += Done;
        await Task.WhenAny(loaded.Task, Task.Delay(TimeSpan.FromSeconds(3)));
        root.Loaded -= Done;
        return root.XamlRoot is not null && IsOpen;
    }

    /// <summary>Whether to record anyway. Enter says no.</summary>
    public async Task<bool> ConfirmLowSpaceAsync(RectD? at, LowSpace space) =>
        await AskAsync(at, xaml => new NuDialog(xaml)
        {
            Title = DevyatText.LowSpaceTitle, Content = UI.Text(DevyatText.LowSpaceBody(services.State.Library.OutputDisplay, space)),
            PrimaryButtonText = DevyatText.LowSpaceConfirm, CloseButtonText = DevyatText.LowSpaceCancel, DefaultButton = ContentDialogButton.Close,
        }) == ContentDialogResult.Primary;

    public async Task<bool> ConfirmDeleteAsync() =>
        await AskAsync(null, xaml => new NuDialog(xaml)
        {
            Title = "¿Borrar esta nota?",
            Content = UI.Text("Sale de la lista de devyat y de las demás apps de la suite, y su texto se quita del registro de notas. La carpeta con el audio va a la Papelera de reciclaje."),
            PrimaryButtonText = "Borrar", DefaultButton = ContentDialogButton.Close,
        }) == ContentDialogResult.Primary;

    public void ShowAbout()
    {
        Sounds.Play(new SoundCue(SoundCueKind.WindowOpen));
        _ = AskAsync(null, About);
    }

    static NuDialog About(XamlRoot xaml) => new(xaml)
    {
        Title = "Acerca de devyat", CloseButtonText = NuText.Close, DefaultButton = ContentDialogButton.Close,
        Content = Identity(),
    };

    /// <summary>The icon the person chose, the name in the letter of the skin and the suite's mark: the Mac's.</summary>
    static StackPanel Identity()
    {
        var icon = new Image { Width = 72, Height = 72 };
        AutomationProperties.SetAccessibilityView(icon, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        var picture = Path.Combine(AppContext.BaseDirectory, "Assets", "icons", ThemeService.Current.Preferences.Icon.Id(), "icon-1024.png");
        if (File.Exists(picture)) icon.Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri(picture)) { DecodePixelWidth = 144 };
        var diagonal = new Microsoft.UI.Xaml.Shapes.Polygon
        {
            Points = [new(4, 0), new(28, 0), new(24, 4), new(0, 4)], Fill = ThemeService.Current.Brush("accent"), VerticalAlignment = VerticalAlignment.Center,
        };
        var mark = UI.Row(6, diagonal, UI.Text("Девять · dévyat'", TextRole.Muted, 12));
        AutomationProperties.SetName(mark, "Identidad Dévyat', nueve en ruso");
        var all = UI.Column(8, icon, UI.Text("devyat", TextRole.Display, 22), mark, UI.Text("Grabador local de pantalla, audio y eventos para editar en Clipper."),
            UI.Text($"Versión {Updates.Version}", TextRole.Mono), UI.Text("Windows " + Environment.OSVersion.Version.ToString(3), TextRole.Mono), new UpdateLine(isCentered: true).Root);
        // Only a packaged build has it (scripts/windows/package-msix.ps1).
        var notices = Path.Combine(AppContext.BaseDirectory, "ThirdParty.txt");
        if (File.Exists(notices)) all.Children.Add(UI.Button("Licencias de terceros", () => OpenNotices(notices)));
        foreach (var one in all.Children.OfType<FrameworkElement>())
        {
            one.HorizontalAlignment = HorizontalAlignment.Center;
            if (one is TextBlock words) words.TextAlignment = TextAlignment.Center;
        }
        return all;
    }

    /// <summary>Opens a copy: Windows does not let another program read inside an installed package.</summary>
    static void OpenNotices(string notices)
    {
        try
        {
            var copy = Path.Combine(Path.GetTempPath(), "devyat-licencias-de-terceros.txt");
            File.Copy(notices, copy, overwrite: true);
            // Notepad by name: opening the .txt by its extension can show no window and report nothing.
            try { System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("notepad.exe", $"\"{copy}\"") { UseShellExecute = true })?.Dispose(); }
            catch (System.ComponentModel.Win32Exception) { System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(copy) { UseShellExecute = true })?.Dispose(); }
        }
        // Nothing opens a .txt here, or it is open in a program that holds it: there is nothing to undo.
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or System.ComponentModel.Win32Exception) { }
    }

    async void AskRetitle()
    {
        var state = services.State;
        if (state is not { Phase: RecordingPhase.Idle, LastSession: { CanRetitle: true } last }) return;
        var now = last.Project;
        var usual = state.Project;
        var name = Field("Proyecto", now?.Name ?? (usual.Name.Length > 0 ? usual.Name : usual.Last?.Name ?? ""));
        var country = Field("País (MX)", now?.Country ?? (usual.Country.Length > 0 ? usual.Country : usual.Last?.Country ?? ""));
        var answer = await AskAsync(null, xaml => new NuDialog(xaml)
        {
            Title = now is null ? "Proyecto de la última sesión" : "Cambiar proyecto de la última sesión",
            Content = UI.Column(8, UI.Text("nüün comprobará archivo, planes y dependencias de Clipper. Al aplicar confirmas que no hay consumidores externos (Final Cut, Atlas u otros hosts) usando esta sesión y que reiniciaste las apps actualizadas. Un intento interrumpido puede requerir recuperación antes de continuar.", TextRole.Body, 13), name, country),
            PrimaryButtonText = "Confirmar y coordinar",
        });
        if (answer != ContentDialogResult.Primary || now is not null && (name.Text, country.Text) == (now.Name, now.Country)) return;
        try { await services.Client.RetitleLastAsync(name.Text, country.Text); }
        catch (OperationCanceledException) { }
        catch (EngineException error) { state.ShowError(error); }
    }

    static TextBox Field(string title, string text)
    {
        var box = new TextBox { Header = title, Text = text, FontFamily = ThemeService.Current.UiFont };
        AutomationProperties.SetName(box, title);
        return box;
    }
}
