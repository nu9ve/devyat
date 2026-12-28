using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Engine;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Stalker.Core;

namespace Stalker.IconPanel;

/// <summary>
/// The project and the country of the session, also of the one that is recording: they count until it stops. What is typed
/// goes to the engine a moment after the last letter, and before anything that uses it (<see cref="FlushAsync"/>); the
/// engine's own text never replaces what somebody is writing.
/// </summary>
sealed class ProjectFields
{
    static readonly TimeSpan Pause = TimeSpan.FromMilliseconds(400);
    /// <summary>How long the engine has to show what it accepted.</summary>
    static readonly TimeSpan Patience = TimeSpan.FromSeconds(2);

    readonly AppServices services;
    readonly TextBox name = new() { PlaceholderText = "Proyecto (opcional)", MinWidth = 0 };
    readonly TextBox country = new() { PlaceholderText = "País", MinWidth = 0, MaxLength = 8 };
    readonly TextBlock hint = UI.Text("", TextRole.Muted, 12);
    readonly DropDownButton suggestions = new() { Content = "Sugerencias", FontSize = 12, Padding = new Thickness(8, 2, 8, 2) };
    readonly NuButton retitle;
    readonly DispatcherQueueTimer pause;
    /// <summary>What the fields had when they and the engine last agreed.</summary>
    (string Name, string Country) agreed = ("", "");
    TimeSpan? sentAt;
    bool isEdited;
    Task sending = Task.CompletedTask;
    IReadOnlyList<string> offered = [];

    public ProjectFields(AppServices services, Action askRetitle)
    {
        this.services = services;
        foreach (var field in new[] { name, country })
        {
            field.FontFamily = ThemeService.Current.UiFont;
            field.TextChanged += (_, _) => Edited();
            field.LostFocus += (_, _) => _ = FlushAsync();
        }
        AutomationProperties.SetName(name, "Proyecto, opcional");
        AutomationProperties.SetName(country, "País");
        hint.TextWrapping = TextWrapping.NoWrap;
        hint.TextTrimming = TextTrimming.CharacterEllipsis;
        hint.VerticalAlignment = VerticalAlignment.Center;
        suggestions.FontFamily = ThemeService.Current.UiFont;
        AutomationProperties.SetName(suggestions, "Sugerencias de proyecto");
        retitle = UI.Button("Poner proyecto a la última sesión…", askRetitle);
        pause = services.Dispatcher.CreateTimer();
        pause.Interval = Pause;
        pause.IsRepeating = false;
        pause.Tick += (_, _) => _ = FlushAsync();
        Root = UI.Column(6,
            UI.Columns((name, new GridLength(1, GridUnitType.Star)), (country, new GridLength(72))),
            UI.Columns((hint, new GridLength(1, GridUnitType.Star)), (suggestions, GridLength.Auto)),
            retitle);
    }

    public FrameworkElement Root { get; }

    void Edited()
    {
        // WinUI tells it also of what is written from here, and later.
        if ((name.Text, country.Text) == agreed) return;
        isEdited = true;
        pause.Stop();
        pause.Start();
    }

    /// <summary>Sends what is waiting. It does not fail: an error goes where every error of the panel does.</summary>
    public Task FlushAsync()
    {
        pause.Stop();
        if (!isEdited) return sending;
        isEdited = false;
        agreed = (name.Text, country.Text);
        return sending = SendAsync(sending, agreed.Name, agreed.Country);
    }

    async Task SendAsync(Task before, string project, string where)
    {
        await before;
        try
        {
            await services.Client.ProjectSetAsync(project, where);
            sentAt = GlobalHotKeys.Now;
        }
        catch (OperationCanceledException) { }
        catch (EngineException error) { services.State.ShowError(error); }
    }

    /// <param name="isOpening">The panel is opening: nobody is writing yet.</param>
    public void Update(bool isOpening = false)
    {
        var state = services.State;
        var project = state.Project;
        var canEdit = state.IsConnected && state.Phase is not (RecordingPhase.Preparing or RecordingPhase.Stopping);
        name.IsEnabled = country.IsEnabled = suggestions.IsEnabled = canEdit;
        Follow((project.Name, project.Country), isOpening);
        if (hint.Text != state.ProjectHint)
        {
            hint.Text = state.ProjectHint;
            ToolTipService.SetToolTip(hint, state.ProjectHint);
        }
        if (!ReferenceEquals(offered, project.Suggestions)) Offer(project.Suggestions);
        suggestions.Visibility = offered.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        retitle.Visibility = state.RetitleText is null ? Visibility.Collapsed : Visibility.Visible;
        if (state.RetitleText is { } text && retitle.Content is TextBlock label && label.Text != text)
        {
            label.Text = text;
            AutomationProperties.SetName(retitle, text);
            ToolTipService.SetToolTip(retitle, text);
        }
    }

    void Follow((string Name, string Country) engine, bool isOpening)
    {
        if (isEdited || !sending.IsCompleted) return;
        if (engine == agreed) { sentAt = null; return; }
        if (sentAt is { } at && GlobalHotKeys.Now - at < Patience) return;
        // The engine tidies what it gets; that must not move the letters under somebody's hands.
        if (!isOpening && (name.FocusState != FocusState.Unfocused || country.FocusState != FocusState.Unfocused)) return;
        sentAt = null;
        agreed = engine;
        name.Text = engine.Name;
        country.Text = engine.Country;
    }

    void Offer(IReadOnlyList<string> names)
    {
        offered = names;
        var menu = new MenuFlyout();
        foreach (var one in names)
        {
            var item = new MenuFlyoutItem { Text = one };
            item.Click += (_, _) => Use(one);
            menu.Items.Add(item);
        }
        suggestions.Flyout = menu;
    }

    void Use(string project)
    {
        name.Text = project;
        // The country goes with the last one, unless somebody already wrote another.
        if (country.Text.Length == 0 && services.State.Project.Last is { } last) country.Text = last.Country;
        Edited();
        _ = FlushAsync();
    }
}
