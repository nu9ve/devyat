using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Nu9ve.Agent;
using Nu9ve.Engine;
using Nu9ve.Theme;
using Nu9ve.WinUI.Agent;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Stalker.Settings.Parts;

namespace Stalker.Settings.Pages;

/// <summary>
/// Controles: the suite's agent, the MIDI controller with its map as it is lit now, and what Stalker does, each with the
/// control that asks for it and «Aprender».
/// </summary>
public sealed class ControlsPage : PageBase
{
    /// <summary>In the list: no controller.</summary>
    const string None = "";
    /// <summary>Between two readings of the catalog: the lights and the clock of a recording change a lot.</summary>
    static readonly TimeSpan CatalogPause = TimeSpan.FromMilliseconds(300);

    readonly AgentOffer? offer;
    readonly ValueRow agentState = new("Estado");
    // Controlador
    readonly SwitchRow uses;
    readonly TextBlock suitePage = Notes.Muted("La página de la suite del controlador ya puede grabar y tomar notas con Stalker. Enciende esto para tener además la página de Stalker en el controlador.");
    readonly ValueRow who = new("Quién lo maneja");
    readonly ValueRow connected = new("Conectado");
    readonly ChoiceRow<string> port;
    readonly ValueRow profile = new("Perfil");
    readonly ValueRow lastMessage = new("Último mensaje", isExact: true);
    readonly NuButton test;
    readonly NuButton factory;
    readonly StackPanel tools;
    readonly Holder problem = new() { IsVisible = false };
    // Mapa
    readonly SectionCard mapCard;
    readonly ControllerMap map = new();
    // Aprender
    readonly SectionCard learning;
    readonly StackPanel learningRows = new() { Spacing = 8 };
    const string MapTitle = "Mapa";
    (string? Installed, string? Carried) versions;
    readonly KeyboardAccelerator escape = new() { Key = Windows.System.VirtualKey.Escape, IsEnabled = false };
    ControllerLearning? shownLearning;
    // Acciones
    readonly StackPanel groups = new() { Spacing = 16 };
    readonly List<(string Title, RowList<Row> Rows)> shownGroups = [];
    readonly Refresher refresher;
    readonly Refresher portsReader;

    ActionsCatalog catalog = new();
    IReadOnlyDictionary<string, string> actions = new Dictionary<string, string>();
    IReadOnlyList<string> ports = [];

    /// <summary>An action with what its buttons can do now.</summary>
    sealed record Row(ActionRow Action, bool CanLearn, bool CanRemove);

    public ControlsPage(AppServices services) : base(services)
    {
        offer = SuiteServices.Of(services).Offer;
        refresher = new(ReadAsync, CatalogPause);
        portsReader = new(ReadPortsAsync, CatalogPause);

        var agent = new SectionCard("Agente de la suite",
            "Stalker funciona sin él. Con el agente, el controlador sirve a varias apps de la suite y Stalker puede poner las luces. Nunca se instala solo.")
            .Add(agentState);
        if (offer is not null) agent.Add(new AgentOfferInline(offer));

        uses = new("Usar un controlador MIDI", on => Do(client => client.ControllerSetEnabledAsync(on)));
        port = new("Conectado", name => { if (name != None) Do(client => client.ControllerUseAsync(name)); });
        test = UI.Button("Probar LEDs", () => Do(client => client.ControllerTestLightsAsync()));
        factory = UI.Button("Volver a fábrica…", RestoreFactory);
        tools = UI.Row(8, test, factory);
        var device = new SectionCard("Controlador MIDI",
            "Apagado, Stalker no abre ningún puerto MIDI. Encendido, sólo escucha lo que mandas. Con el agente de la suite, el aparato sirve a varias apps: la página sigue a la app que está al frente y, mientras Stalker graba, «Record» y «Click» siguen siendo suyos. Las luces las pinta el agente. Windows da el aparato a un solo programa a la vez: para «Aprender», el agente se lo presta a Stalker un momento, y vuelve solo.")
            .Add(uses).Add(suitePage).Add(who, connected, port, profile, lastMessage).Add(tools).Add(problem);

        mapCard = new SectionCard(MapTitle, "Lo que muestra el controlador ahora. El borde punteado es un control que parpadea o late. Los controles se asignan abajo, con «Aprender».").Add(map);
        learning = new SectionCard("Aprender").Add(learningRows);
        learning.IsVisible = false;
        Root = Under(agent, device, mapCard, learning, new Holder(groups));

        // While it learns, Escape cancels that and does not close the window: this one is nearer to the focus than the window's.
        escape.Invoked += (_, e) => { e.Handled = true; CancelLearning(); };
        Root.KeyboardAcceleratorPlacementMode = KeyboardAcceleratorPlacementMode.Hidden;
        Root.KeyboardAccelerators.Add(escape);
    }

    protected override bool IsOfPreset => false;

    public override void Shown()
    {
        if (offer is not null) offer.Changed += ReadAgent;
        base.Shown();
        ReadAgent();
        refresher.Ask();
        portsReader.Ask();
    }

    public override void Hidden()
    {
        if (offer is not null) offer.Changed -= ReadAgent;
        // Nobody would see what it found.
        if (State.Controller.Learning is not null) CancelLearning();
        base.Hidden();
    }

    /// <summary>Any part of the state can change what an action says of itself.</summary>
    protected override bool Follows(string? property)
    {
        if (property is nameof(StalkerState.Engine) or nameof(StalkerState.IsConnected)) refresher.Ask();
        if (property is nameof(StalkerState.Controller) or nameof(StalkerState.IsConnected)) portsReader.Ask();
        return property is nameof(StalkerState.Controller) or nameof(StalkerState.IsConnected) or nameof(StalkerState.IsBusy);
    }

    protected override void Refresh()
    {
        ShowAgent();
        var now = State.Controller;
        var isConnected = State.IsConnected;
        uses.Set(now.Enabled);
        uses.IsEnabled = isConnected;
        suitePage.Visibility = Seen(!now.Enabled && now.SuiteLinked);

        // While it waits for it to come back, the device is still the agent's.
        var isAgent = now.Mode is ControllerMode.Agent or ControllerMode.Waiting;
        who.IsVisible = now.Enabled;
        who.Set(now.Mode switch
        {
            ControllerMode.Waiting => "Esperando al agente de la suite…",
            // Without a device there is no page to have.
            ControllerMode.Agent when now.Port is null => "El agente de la suite",
            ControllerMode.Agent => now.HasPage ? "El agente de la suite · Stalker tiene la página" : "El agente de la suite · otra app tiene la página",
            _ => "Stalker, directo (sin agente)",
        });
        // The agent decides which one it uses.
        connected.IsVisible = now.Enabled && isAgent;
        connected.Set(now.Port ?? "Ningún controlador");
        port.IsVisible = now.Enabled && !isAgent;
        port.IsEnabled = isConnected && now.Learning is null;
        ShowPorts(now);
        profile.IsVisible = now.Enabled && now.Port is not null;
        profile.Set((now.Profile is { } known ? $"{known.Vendor} {known.Name}".Trim() : "Genérico") + (now.HasFeedback ? " · con LEDs" : " · sin LEDs"));
        lastMessage.IsVisible = now.Enabled && now.LastMessage is { Length: > 0 };
        lastMessage.Set(now.LastMessage ?? "");
        tools.Visibility = Seen(now.Enabled && now.Port is not null);
        test.IsEnabled = isConnected && now.HasFeedback && !isAgent && now.Learning is null;
        factory.IsEnabled = isConnected && !State.IsBusy && now.Learning is null;
        problem.IsVisible = now.Problem is not null;
        if (now.Problem is null) problem.Content = null;
        else if ((problem.Content as NuBanner)?.Message != now.Problem) problem.Content = Notes.Banner(BannerRole.Danger, now.Problem);

        var isUsed = now.Enabled && now.Port is not null;
        mapCard.IsVisible = isUsed && ControllerMap.Has(now.Profile);
        if (mapCard.IsVisible)
        {
            mapCard.Title = $"{MapTitle} de {now.Profile!.Name}";
            map.Set(now.Profile!, now.Lights, actions);
        }
        ShowLearning(isUsed ? now.Learning : null);
        groups.Visibility = Seen(isUsed);
        ShowGroups(now);
    }

    static Visibility Seen(bool isSeen) => isSeen ? Visibility.Visible : Visibility.Collapsed;

    // The suite's agent. What it offers draws itself, and nothing once the agent runs.

    async void ReadAgent()
    {
        ShowAgent();
        versions = await SuiteServices.Of(Services).VersionsAsync();
        if (IsShown) ShowAgent();
    }

    void ShowAgent() => agentState.Set(offer?.Presence switch
    {
        AgentPresence.Running => versions.Installed is { } running ? $"Corriendo · {running}" : "Corriendo",
        AgentPresence.Installed => versions.Installed is { } there ? $"Instalado ({there}), pero no corre" : "Instalado, pero no corre",
        AgentPresence.Outdated => versions is { Installed: { } old, Carried: { } carried } ? $"{old} · Stalker trae {carried}" : "Stalker trae una versión más nueva",
        AgentPresence.Absent => "No está instalado",
        _ when State.Controller.Mode == ControllerMode.Agent => "Corriendo",
        _ when offer is null => "Esta versión de Stalker no lo trae",
        _ => offer!.Phase == AgentOfferPhase.Unknown ? "Buscándolo…" : "No está instalado",
    });

    // The controller

    void ShowPorts(ControllerState now)
    {
        var names = now.Sources.Concat(ports).Where(name => name.Length > 0).Distinct().ToList();
        if (now.Port is { } current && !names.Contains(current)) names.Insert(0, current);
        var options = names.Select(name => (name, name)).ToList();
        if (now.Port is null) options.Insert(0, (None, names.Count == 0 ? "Ningún controlador" : "Elegir…"));
        port.Set(options, now.Port ?? None);
    }

    async void RestoreFactory()
    {
        if (Root.XamlRoot is not { } root) return;
        var question = $"Se reemplazan las de {State.Controller.Port ?? "este controlador"}.";
        if (!await NuDialog.ConfirmAsync(root, "¿Volver a las asignaciones de fábrica?", question, "Volver a fábrica", destructive: true)) return;
        await AskAsync(client => client.ControllerRestoreFactoryAsync());
        refresher.Ask();
    }

    // What it learns

    void Learn(ActionRow row) => Do(client => client.ControllerLearnAsync(row.Action, row.Argument));

    void CancelLearning() => Services.Run(client => client.ControllerLearnCancelAsync());

    async void Confirm()
    {
        await AskAsync(client => client.ControllerLearnConfirmAsync());
        refresher.Ask();
    }

    void ShowLearning(ControllerLearning? now)
    {
        // What is left of its time changes; the words do not.
        now = now is null ? null : now with { ExpiresMs = null };
        if (now == shownLearning) return;
        var isNew = shownLearning is null;
        shownLearning = now;
        escape.IsEnabled = now is not null;
        learning.IsVisible = now is not null;
        learningRows.Children.Clear();
        if (now is null) return;
        var cancel = UI.Button("Cancelar", CancelLearning);
        Control first = cancel;
        if (now.Step == LearningStep.Found)
        {
            var assign = UI.Button("Asignar", Confirm, prominent: true);
            learningRows.Children.Add(Told($"{now.Label ?? "El control"} → {now.Title}"));
            if (now.Displaces is { Length: > 0 } other) learningRows.Children.Add(Notes.Banner(BannerRole.Warning, $"Le quita «{other}»."));
            learningRows.Children.Add(UI.Row(8, assign, cancel));
            first = assign;
        }
        else
        {
            var isListening = now.Step == LearningStep.Listening;
            var ring = new ProgressRing { Width = 18, Height = 18, IsActive = true };
            AutomationProperties.SetName(ring, isListening ? "Escuchando" : "Preparando");
            learningRows.Children.Add(UI.Columns((ring, GridLength.Auto),
                (UI.Column(2, Told(isListening ? $"Pulsa o mueve el control para «{now.Title}»" : "No toques nada…"),
                    Notes.Muted(isListening ? "Esc cancela. Se cancela solo a los 15 s." : $"Buscando controles que se mueven solos, para «{now.Title}».")),
                    new GridLength(1, GridUnitType.Star)),
                (cancel, GridLength.Auto)));
        }
        // It was asked for further down the page. The keyboard comes too: Enter assigns and Escape cancels.
        if (isNew) learning.Root.StartBringIntoView();
        first.Loaded += (_, _) => first.Focus(FocusState.Programmatic);
    }

    static TextBlock Told(string text)
    {
        var words = UI.Colored(text, "ink", 15, strong: true);
        AutomationProperties.SetLiveSetting(words, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Assertive);
        return words;
    }

    // What Stalker does

    async Task ReadAsync()
    {
        if (!IsShown || !State.IsConnected || !State.Controller.Enabled) return;
        try
        {
            var mappings = Services.Client.ControllerMappingsAsync();
            catalog = await Services.Client.ActionsCatalogAsync();
            var titles = catalog.Groups.SelectMany(group => group.Rows).DistinctBy(row => (row.Action, row.Argument))
                .ToDictionary(row => (row.Action, row.Argument), row => row.Title);
            actions = (await mappings).Where(mapping => mapping.Control is not null).DistinctBy(mapping => mapping.Control)
                .ToDictionary(mapping => mapping.Control!, mapping => titles.GetValueOrDefault((mapping.Action, mapping.Argument)) ?? mapping.Action);
        }
        catch (OperationCanceledException) { return; }
        catch (EngineException error)
        {
            // An engine that left says it already.
            if (IsShown && !StalkerErrors.IsDisconnection(error)) State.ShowError(error);
            return;
        }
        if (IsShown) Refresh();
    }

    async Task ReadPortsAsync()
    {
        if (!IsShown || !State.IsConnected || State.Controller is not { Enabled: true, Mode: not (ControllerMode.Agent or ControllerMode.Waiting) }) return;
        try { ports = (await Services.Client.ControllerPortsAsync()).Ports; }
        // The state has the names too.
        catch (Exception error) when (error is EngineException or OperationCanceledException) { return; }
        if (IsShown) Refresh();
    }

    void ShowGroups(ControllerState now)
    {
        if (!shownGroups.Select(group => group.Title).SequenceEqual(catalog.Groups.Select(group => group.Title)))
        {
            shownGroups.Clear();
            groups.Children.Clear();
            foreach (var group in catalog.Groups)
            {
                var rows = new RowList<Row>(row => $"{row.Action.Action}|{row.Action.Argument}", ActionLine);
                shownGroups.Add((group.Title, rows));
                groups.Children.Add(new SectionCard(group.Title).Add(rows).Root);
            }
        }
        var isFree = State.IsConnected && !State.IsBusy && now.Learning is null;
        for (var index = 0; index < shownGroups.Count; index++)
            shownGroups[index].Rows.Set(catalog.Groups[index].Rows.Select(row => new Row(row, isFree && now.CanLearn, isFree && row.Mapping is not null)).ToArray());
    }

    FrameworkElement ActionLine(Row row)
    {
        var action = row.Action;
        var name = UI.Text(action.Title);
        var words = UI.Column(2, action.Keys is { Length: > 0 } keys ? UI.Row(8, name, UI.Keycap(keys)) : name,
            action.Mapping is { Length: > 0 } control ? UI.Text(control, TextRole.Body, 12) : Notes.Muted("Sin asignar"));

        var state = UI.Row(5, Swatch.Create(null, 8), Notes.Muted(action.StateTitle ?? action.State switch
        {
            ActionState.Active => "Activa",
            ActionState.Available => "Disponible",
            ActionState.Warning => "Atención",
            _ => "No disponible",
        }));
        // The word beside it says the same.
        ((Microsoft.UI.Xaml.Shapes.Shape)state.Children[0]).Fill = Nu9ve.WinUI.ThemeService.Current.Brush(action.State switch
        {
            ActionState.Active => "accent",
            ActionState.Available => "muted",
            ActionState.Warning => "warning",
            _ => "line",
        });
        state.MinWidth = 104;

        var learn = UI.Button("Aprender", () => Learn(action));
        Notes.Name(learn, $"Aprender: elegir el control de «{action.Title}»");
        learn.IsEnabled = row.CanLearn;
        var remove = Notes.IconButton(Glyphs.Remove, $"Quitar el control de «{action.Title}»", () => Remove(action), destructive: true);
        remove.IsEnabled = row.CanRemove;
        return ListRow.Create(null, words, action.Title, state, learn, remove);
    }

    async void Remove(ActionRow row)
    {
        await AskAsync(client => client.ControllerRemoveAsync(row.Action, row.Argument));
        refresher.Ask();
    }
}
