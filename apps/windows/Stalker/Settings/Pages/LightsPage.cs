using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Engine;
using Nu9ve.Format;
using Nu9ve.Theme;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Stalker.Settings.Parts;

namespace Stalker.Settings.Pages;

/// <summary>
/// Luces: the bridges and their pairing, the looks with the favorites, the look that goes on while it records, and each
/// light. Everything goes through the suite's agent. The page is only there while an agent serves lights.
/// </summary>
public sealed class LightsPage : PageBase
{
    /// <summary>In the list: no look while it records.</summary>
    const string None = "";
    /// <summary>Where Windows says what may use the network.</summary>
    static readonly Uri Firewall = new("windowsdefender://network");

    readonly Holder problem = new() { IsVisible = false };
    readonly Holder refused = new() { IsVisible = false };
    readonly SectionCard bridges;
    readonly RowList<(LightBridge Bridge, LightsPairing? Pairing)> bridgeRows;
    readonly RowList<LightProtocol> protocols;
    readonly SectionCard looks;
    readonly RowList<LightLook> lookRows;
    readonly TextBlock missing = Notes.Muted("");
    readonly TextField title;
    readonly SwitchRow forSuite;
    readonly NuButton save;
    readonly ChoiceRow<string> onAir;
    readonly SectionCard onAirCard;
    readonly SectionCard targets;
    readonly RowList<LightTarget> targetRows;
    readonly SectionCard reading;
    readonly NuEmptyState readingText = new() { Message = "Leyendo las luces del agente…", Glyph = Glyphs.Page("lights"), Compact = true };
    readonly Refresher refresher;
    readonly Part[] known;

    LightsView? view;
    string newTitle = "";
    bool isForSuite;
    /// <summary>The problem whose notice the person closed.</summary>
    string? closedProblem;

    public LightsPage(AppServices services) : base(services)
    {
        refresher = new(ReadAsync);
        reading = new SectionCard("Luces", null, Notes.IconButton(Glyphs.Refresh, "Volver a leer las luces", refresher.Ask)) { IsLoading = true }.Add(readingText);

        bridgeRows = new(row => row.Bridge.Id, BridgeRow, "El agente no encontró ningún puente Hue en la red.", Glyphs.Page("lights"));
        protocols = new(protocol => protocol.Name, protocol => Notes.Banner(BannerRole.Danger, $"{protocol.Name}: {protocol.Error}"));
        bridges = new SectionCard("Puentes", "El puente Hue se empareja una vez: el agente guarda su llave y es el único que le habla.").Add(bridgeRows, protocols);

        lookRows = new(look => look.Id, LookRow, "Todavía no hay looks. Deja el cuarto como lo quieres y guárdalo abajo.", Glyphs.Star);
        title = new("Nombre del look nuevo", _ => null, text =>
        {
            newTitle = text.Trim();
            ShowSave();
        }, showsName: true, width: 240, maximumLength: LightLook.MaximumTitle);
        forSuite = new("Para toda la suite", on => isForSuite = on, info: "En la suite lo ven todas las apps, y nüün también lo edita; si no, sólo Stalker.");
        save = UI.Button("Guardar lo que hay ahora", Save);
        looks = new SectionCard("Looks",
            "Un look es cómo quedan todas las luces del cuarto. «Poner» lo aplica; la estrella lo hace favorito: va primero en Stalker y, en el Launchpad, a la segunda fila de pads. Asigna looks, prender o el brillo a un control en Controles; una escena puede poner un look con lights en scenes.json. Mientras grabas, cada cambio va a scene.ndjson.")
            .Add(lookRows).Add(missing).Add(UI.Rule()).Add(title, forSuite).Add(save);

        onAir = new("Look mientras grabas", id => Settings.Set(SettingKeys.OnAirLook, id.Length == 0 ? null : id, all => all with { OnAirLook = id.Length == 0 ? null : id }));
        onAirCard = new SectionCard("Al grabar",
            "Al empezar a grabar, Stalker pone este look, como el letrero «EN EL AIRE». Al detener, todo vuelve a como estaba, con transición lenta. Si cambias una luz a mano mientras grabas, se queda como la dejaste.")
            .Add(onAir);

        targetRows = new(target => target.Id, TargetRow, "El agente no ve ninguna luz.", Glyphs.Light);
        targets = new SectionCard("Luces",
            "Cada grupo y cada luz que ve el agente. Los botones bajan y suben el brillo de 25 en 25 %. Sólo se muestra lo que el aparato confirmó.")
            .Add(targetRows);

        known = [bridges, looks, onAirCard, targets];
        Root = Under([problem, refused, reading, .. known]);
    }

    protected override bool IsOfPreset => false;

    public override void Shown()
    {
        base.Shown();
        refresher.Ask();
    }

    /// <summary>Its revision grows when what <c>lights_view</c> gives is another.</summary>
    protected override bool Follows(string? property)
    {
        if (property is nameof(StalkerState.Lights) or nameof(StalkerState.IsConnected)) refresher.Ask();
        return property is nameof(StalkerState.Lights) or nameof(StalkerState.IsConnected);
    }

    protected override void Refresh()
    {
        var now = State.Lights;
        if (now.Problem is null) closedProblem = null;
        Say(problem, BannerRole.Danger, now.Problem == closedProblem ? null : now.Problem);
        reading.IsVisible = view is null;
        foreach (var card in known)
        {
            card.IsVisible = view is not null;
            card.IsEnabled = State.IsConnected;
        }
        refused.IsVisible = view?.LocalNetworkRefused == true;
        if (refused.IsVisible)
            refused.Content ??= Notes.Banner(BannerRole.Warning,
                "Windows no deja al agente usar la red local, así que no ve el puente ni los Kasa. Permite «nu9ve» en el firewall, al menos en redes privadas.",
                "Abrir el firewall", () => _ = Windows.System.Launcher.LaunchUriAsync(Firewall));
        if (view is null) return;

        bridges.Count = view.Bridges.Count;
        bridges.IsLoading = now.Pairing is not null;
        bridgeRows.Set(view.Bridges.Select(bridge => (bridge, now.Pairing?.Bridge == bridge.Id ? now.Pairing : null)).ToArray());
        protocols.Set(view.Protocols.Where(protocol => protocol.Error is { Length: > 0 }).ToArray());

        looks.Count = view.Looks.Count;
        lookRows.Set(view.Looks.OrderByDescending(look => look.Favorite).ToArray());
        missing.Text = "Elegidos que ya no existen: " + string.Join(", ", view.Missing);
        missing.Visibility = view.Missing.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        ShowSave();

        var chosen = Settings.Settings.OnAirLook ?? None;
        var options = new List<(string, string)> { (None, "Ninguno") };
        options.AddRange(view.Looks.Select(look => (look.Id, look.Title)));
        if (chosen != None && view.Looks.All(look => look.Id != chosen)) options.Add((chosen, $"{chosen} (ya no existe)"));
        onAir.Set(options, chosen);

        targets.Count = view.Targets.Count;
        targetRows.Set(view.Targets);
    }

    void Say(Holder place, BannerRole role, string? text)
    {
        place.IsVisible = text is not null;
        if (text is null) place.Content = null;
        else if ((place.Content as NuBanner)?.Message != text)
        {
            var banner = Notes.Banner(role, text);
            banner.CanClose = true;
            banner.Closed += (_, _) =>
            {
                closedProblem = text;
                Refresh();
            };
            place.Content = banner;
        }
    }

    async Task ReadAsync()
    {
        if (!IsShown || !State.IsConnected) return;
        try
        {
            view = await Services.Client.LightsViewAsync();
            if (IsShown) Refresh();
        }
        catch (OperationCanceledException) { }
        catch (EngineException error)
        {
            if (!IsShown) return;
            // What was read before stays in view.
            State.ShowError($"No se pudieron leer las luces: {StalkerErrors.Text(error)}");
            reading.IsLoading = false;
            readingText.Message = "No se pudieron leer las luces.";
        }
    }

    void Run(string action, string argument) => Do(client => client.ActionRunAsync(action, argument, ActionSources.Panel));

    // The bridges

    FrameworkElement BridgeRow((LightBridge Bridge, LightsPairing? Pairing) row)
    {
        var (bridge, pairing) = row;
        var name = bridge.Name.Length > 0 ? bridge.Name : bridge.Id;
        var state = bridge.State switch
        {
            BridgeState.Paired => "emparejado",
            BridgeState.NeedsPairing => "falta emparejar",
            _ => "no contesta",
        };
        var words = UI.Column(1, ListRow.Title(name),
            bridge.State == BridgeState.Paired ? Notes.Muted(Join(bridge.Model, state)) : UI.Colored(Join(bridge.Model, state), "danger", 12));
        if (pairing is not null)
        {
            words.Children.Add(Notes.Muted(pairing.Message is { Length: > 0 } message ? message : "Pulsa el botón redondo del puente. Hay 30 segundos."));
            return ListRow.Create(null, words, name, Ring($"Emparejando {name}"), UI.Button("Cancelar", () => Do(client => client.LightsPairCancelAsync())));
        }
        if (bridge.State == BridgeState.Paired) return ListRow.Create(null, words, name);
        words.Children.Add(Notes.Muted("Pulsa el botón redondo del puente después de hacer clic; hay 30 segundos."));
        var pair = UI.Button("Emparejar", () => Do(client => client.LightsPairAsync(bridge.Id)), prominent: true);
        Notes.Name(pair, $"Emparejar {name}");
        return ListRow.Create(null, words, name, pair);
    }

    static ProgressRing Ring(string name)
    {
        var ring = new ProgressRing { Width = 18, Height = 18, IsActive = true };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(ring, name);
        return ring;
    }

    static string Join(params string?[] words) => string.Join(" · ", words.Where(word => !string.IsNullOrEmpty(word)));

    // The looks

    FrameworkElement LookRow(LightLook look)
    {
        var origin = look.Origin switch
        {
            LookOrigin.Scene => "escena del puente",
            LookOrigin.Suite => "de la suite",
            _ => "de Stalker",
        };
        var favorite = Notes.IconButton(look.Favorite ? Glyphs.StarOn : Glyphs.Star,
            look.Favorite ? $"Quitar «{look.Title}» de favoritos" : $"Hacer favorito «{look.Title}»",
            () => Do(client => client.LightsLookFavoriteAsync(look.Id)));
        var put = UI.Button("Poner", () => Run(StalkerActions.SelectLook, LightsArguments.Look(look.Id)));
        Notes.Name(put, $"Poner «{look.Title}»");
        return ListRow.Create(Swatch.Create(ThemeColor.FromHex(look.Color)), look.Title,
            Join(origin, look.Favorite ? "favorito" : null, look.Active ? "puesto" : null), favorite, put, More(look));
    }

    NuButton More(LightLook look)
    {
        var more = Notes.IconButton(Glyphs.More, $"Más de «{look.Title}»", () => { });
        var menu = new MenuFlyout();
        void Add(string text, Action run)
        {
            var item = new MenuFlyoutItem { Text = text };
            item.Click += (_, _) => run();
            menu.Items.Add(item);
        }
        Add("Poner rápido", () => Run(StalkerActions.SelectLook, LightsArguments.Look(look.Id, LightsArguments.Fast)));
        Add("Poner lento", () => Run(StalkerActions.SelectLook, LightsArguments.Look(look.Id, LightsArguments.Slow)));
        Add("Poner de corte", () => Run(StalkerActions.SelectLook, LightsArguments.Look(look.Id, LightsArguments.Cut)));
        // A scene of the bridge is deleted in its own app.
        if (look.Origin != LookOrigin.Scene || look.Layer is not null)
        {
            menu.Items.Add(new MenuFlyoutSeparator());
            Add("Borrar…", () => Remove(look));
        }
        more.Flyout = menu;
        return more;
    }

    async void Remove(LightLook look)
    {
        if (Root.XamlRoot is not { } root) return;
        var question = look.Origin == LookOrigin.Suite ? $"«{look.Title}» desaparece de todas las apps de la suite. Las luces no cambian."
            : $"Se borra «{look.Title}». Las luces no cambian.";
        if (await NuDialog.ConfirmAsync(root, "¿Borrar el look?", question, "Borrar", destructive: true))
            Do(client => client.LightsLookRemoveAsync(look.Id));
    }

    void ShowSave() => save.IsEnabled = newTitle.Length > 0 && State.IsConnected;

    async void Save()
    {
        var asked = newTitle;
        if (asked.Length == 0) return;
        save.IsEnabled = false;
        if (await AskAsync(client => client.LightsLookSaveAsync(asked, isForSuite)) && newTitle == asked)
        {
            newTitle = "";
            title.Set("");
        }
        if (IsShown) ShowSave();
    }

    // The lights

    FrameworkElement TargetRow(LightTarget target)
    {
        var state = !target.Reachable ? "sin alcance"
            : !target.On ? "apagada"
            : target.Brightness is { } level ? $"prendida al {NumberText.Format(level, 0, "%")}" : "prendida";
        // The engine may say it already in its detail.
        var detail = target.Detail?.Contains(state, StringComparison.OrdinalIgnoreCase) == true ? target.Detail : Join(target.Detail, state);
        var down = Notes.IconButton("\uEC8A", $"Bajar 25 % el brillo de {target.Name}", () => Run(StalkerActions.LightsBrightness, LightsArguments.Step(target.Id, up: false)));
        var up = Notes.IconButton(Glyphs.Light, $"Subir 25 % el brillo de {target.Name}", () => Run(StalkerActions.LightsBrightness, LightsArguments.Step(target.Id, up: true)));
        var toggle = UI.Button(target.On ? "Apagar" : "Prender", () => Run(StalkerActions.ToggleLights, target.Id));
        toggle.MinWidth = 84;
        Notes.Name(toggle, $"{(target.On ? "Apagar" : "Prender")} {target.Name}");
        down.IsEnabled = up.IsEnabled = toggle.IsEnabled = target.Reachable;
        return ListRow.Create(Swatch.Create(target.On ? ThemeColor.FromHex(target.Color) : null), target.Name, detail, down, up, toggle);
    }
}
