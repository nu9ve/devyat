using Nu9ve.Theme;
using Stalker.Core;
using Stalker.Settings.Parts;

namespace Stalker.Settings.Pages;

/// <summary>Teclado y mouse: what goes to <c>events.ndjson</c>, and in which apps nothing does.</summary>
public sealed class InputPage : PageBase
{
    /// <summary>A preset takes no more.</summary>
    const int MaximumApps = 50;

    readonly ChoiceRow<KeyboardCapture> keyboard;
    readonly Holder terminals;
    readonly SwitchRow clicks;
    readonly SwitchRow scroll;
    readonly SwitchRow cursor;
    readonly ChoiceRow<ClipboardCapture> clipboard;
    readonly SectionCard what;
    readonly ItemList excluded;
    readonly SectionCard apps;

    public InputPage(AppServices services) : base(services)
    {
        keyboard = new("Teclado", chosen => Edit(input => input with { Keyboard = chosen }),
            [(KeyboardCapture.Off, "No registrar"), (KeyboardCapture.Shortcuts, "Sólo atajos y teclas especiales"), (KeyboardCapture.All, "Todo, incluido el texto")]);
        terminals = new(Notes.Banner(BannerRole.Warning,
            "Las terminales no avisan cuándo escribes una contraseña: lo que teclees en sudo o ssh también se guarda. Excluye tu terminal si las usas."));
        clicks = new("Clics", on => Edit(input => input with { Clicks = on }), "Botón, doble clic, Ctrl+clic y posición.");
        scroll = new("Scroll", on => Edit(input => input with { Scroll = on }));
        cursor = new("Posición del cursor", on => Edit(input => input with { Cursor = on }), "Para zooms que siguen al mouse en Clipper.");
        clipboard = new("Portapapeles", chosen => Edit(input => input with { Clipboard = chosen }),
            [(ClipboardCapture.Off, "No registrar"), (ClipboardCapture.Names, "Tipo y nombres de archivo"), (ClipboardCapture.Preview, "Además vista previa corta del texto")]);
        what = new SectionCard("Qué se registra",
            "Se guarda en events.ndjson dentro de la sesión, en el mismo reloj que el video. No se registra nada en los campos de contraseña que Windows reconoce ni mientras una app excluida está al frente. «Sólo atajos» guarda el ritmo de tecleo sin el texto. El portapapeles registra Ctrl+C, Ctrl+X y Ctrl+V con el tipo de contenido y los nombres de los archivos del Explorador, nunca rutas, pesos ni lo que parece clave o token.")
            .Add(keyboard, terminals, clicks, scroll, cursor, clipboard)
            .Add(Notes.Muted("Con una ventana de administrador al frente, Windows no deja ver el teclado ni el mouse: ese tramo queda como un hueco en events.ndjson."));

        excluded = new("Ninguna app excluida.", Glyphs.App, "Excluir otra app", "Dejar de excluir",
            id => Edit(input => input with { ExcludedApps = [.. Without(input, id), id] }),
            id => Edit(input => input with { ExcludedApps = Without(input, id) }),
            "No hay más apps abiertas.");
        apps = new SectionCard("Apps excluidas",
            "Mientras una de estas apps está al frente no se registra teclado, mouse ni portapapeles. Para añadir una, ábrela primero.", excluded.AddButton)
            .Add(excluded);
        Root = Under(what, apps);
    }

    public override void Shown()
    {
        base.Shown();
        Sources.Refresh();
    }

    protected override void Refresh()
    {
        var input = Preset.Preset.Input;
        what.IsEnabled = apps.IsEnabled = Preset.CanEdit;
        keyboard.Set(input.Keyboard);
        terminals.IsVisible = input.Keyboard == KeyboardCapture.All;
        clicks.Set(input.Clicks);
        scroll.Set(input.Scroll);
        cursor.Set(input.Cursor);
        clipboard.Set(input.Clipboard);
        apps.IsVisible = input.IsEnabled;
        apps.Count = input.ExcludedApps.Count;
        excluded.Set(input.ExcludedApps.Select(id => new ListItem(id, Sources.AppName(id))).ToArray(),
            Sources.Current.Apps.Where(app => !input.ExcludedApps.Contains(app.Id, StringComparer.OrdinalIgnoreCase))
                .Select(app => new ListItem(app.Id, app.Name)).ToArray());
        excluded.AddButton.IsEnabled = input.ExcludedApps.Count < MaximumApps;
    }

    void Edit(Func<InputCaptureSettings, InputCaptureSettings> change) => Preset.Edit(preset => preset with { Input = change(preset.Input) });

    static string[] Without(InputCaptureSettings input, string id) =>
        input.ExcludedApps.Where(other => !string.Equals(other, id, StringComparison.OrdinalIgnoreCase)).ToArray();
}
