using Nu9ve.Stage;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Setup;
using Devyat.Core;
using Windows.Foundation;

namespace Devyat.Setup;

/// <summary>El Setup de devyat: una caja de campaña de acero negro, o su cartel impreso.</summary>
static class DevyatSetup
{
    public const string Identity = "app.nu9ve.devyat";
    const string Modern = "original", Poster = "devyat";
    /// <summary>El color de fábrica de devyat (App.xaml.cs de la app).</summary>
    const string BaseColor = "#C8102E";

    /// <summary>Los estilos, como los nombra <c>--skin</c>.</summary>
    public static readonly string[] Skins = [Modern, Poster];

    static string Asset(string style, string name) => Path.Combine(AppContext.BaseDirectory, "Assets", style, name);

    /// <summary>El <c>.ico</c> generado, con todos sus tamaños; sin él, el del estilo, de 72 px.</summary>
    static string Icon(string style)
    {
        var made = Look(style).IcoPath(Path.Combine(AppContext.BaseDirectory, "Assets", "icons"));
        return File.Exists(made) ? made : Asset(style, "app.ico");
    }

    /// <summary>El ícono de la app que corresponde a cada estilo. Ojo: el «original» de la suite es el devyat, y el Moderno es Bender.</summary>
    static AppIconStyle Look(string style) => style == Poster ? AppIconStyle.Original : AppIconStyle.Bender;

    /// <summary>El estilo elegido, en el tema que devyat lee al abrir: sólo cambia el ícono; lo demás se queda como esté.</summary>
    static void Keep(StageStyle style)
    {
        Storage.Configure("devyat", DevyatPaths.QaVariable, developmentBuild: false);
        var saved = ThemePreferences.Parse(Storage.Read("theme.json"), ThemePreferences.For(BaseColor));
        Storage.Write("theme.json", (saved with { Icon = Look(style.Id) }).ToJson());
    }

    static readonly string[] effects = ["hover0", "hover1", "hover2", "select", "shift", "start", "tick0", "tick1", "tick2", "tick3", "tick4", "tick5", "tick6", "tick7", "tick8", "tick9", "done", "back", "open"];

    static StageTrack Track(string style, double beat) =>
        new(Asset(style, "calma.m4a"), Asset(style, "lleno.m4a"), Asset(style, "efectos.m4a"), beat * 4, beat * 64, beat, 3.2, effects);

    static readonly (string Label, string Text) credits =
        ("Atribuciones", "Windows App SDK, .NET y Win2D (MIT, Microsoft) · las bibliotecas de Rust del motor, con sus licencias. Dibujos y música: devyat.");

    // Microsoft lets an app carry these parts if whoever installs it agrees to terms that protect them.
    static readonly (string Label, string Text) terms =
        ("Términos", "Lleva partes del runtime de Visual C++ de Microsoft. Al instalar aceptas sus términos: visualstudio.microsoft.com/license-terms/vs2022-cruntime. También están en Acerca de devyat, Licencias de terceros.");

    /// <param name="isDemo">Sin paquete: no instala nada, y lo dice.</param>
    public static StageSpec Spec(bool isDemo) => new()
    {
        Voice = new("devyat", TrustScript: @"vendor\nu9ve-core\scripts\windows\trust-dev-cert.ps1", DataFolder: @"Videos\devyat"),
        Identity = Identity,
        // Hasta el 28 de diciembre de 2026 se llamó Stalker, y para Windows ése es otro paquete.
        Former = ["app.nu9ve.stalker"],
        Before = Blocker.Wait,
        Departure = (session, exit) => CaseScene.Depart(session, exit, exit.Style.Id == Poster),
        Styles =
        [
            new()
            {
                Id = Modern, Label = "Moderno", AppName = "devyat", Icon = Icon(Modern), Picture = Asset("original", "icono.png"),
                Scene = () => new CaseScene("original", printed: false), Track = Track("original", 60 / 108.0),
                Install = "Instalar", Open = "Abrir devyat",
                Look = new()
                {
                    Ink = 0xF1EFEA, Paper = 0x202224, Accent = 0xFF4A4A, Line = 0x6B7074, Selected = 0x43201F, Go = (0xFF7A72, 0xE23030, 0x1C0303), Radius = 3,
                    TitleFont = "Bahnschrift", TitleSize = 29,
                },
            },
            new()
            {
                Id = Poster, Label = "Cartel", AppName = "devyat", Icon = Icon(Poster), Picture = Asset("devyat", "icono.png"),
                Scene = () => new CaseScene("devyat", printed: true), Track = Track("devyat", 60 / 100.0),
                Install = "Instalar", Open = "Abrir devyat",
                Look = new()
                {
                    Ink = 0x1C1710, Paper = 0xE6D9B8, Accent = 0xA81C14, Line = 0x85784F, Selected = 0xD3C290, Go = (0xB4241A, 0xA01A12, 0xFFFFFF), Radius = 0,
                    TitleFont = "Bahnschrift", TitleSize = 31, BodyFont = "Bahnschrift", BodySize = 14.5,
                },
            },
        ],
        Page = new Rect(144, 356, 474, 304),
        Buttons = new Point(515, 352),
        Outline =
        [
            new(200, 6), new(560, 6), new(560, 104), new(660, 104), new(660, 204), new(704, 204), new(738, 232), new(738, 728), new(712, 756),
            new(48, 756), new(22, 728), new(22, 232), new(56, 204), new(104, 204), new(104, 104), new(200, 104),
        ],
        Drag = [new Rect(44, 20, 672, 306), new Rect(44, 326, 62, 390), new Rect(654, 326, 62, 390), new Rect(106, 688, 548, 32)],
        What = "Graba pantalla, cámara y voz para editar después.",
        Facts = [("Dónde", "Sólo para tu usuario, sin administrador"), ("Tus datos", "Tus sesiones quedan en Videos\\devyat")],
        Details = isDemo
            ? [("Demostración", "Esta ventana sólo enseña cómo se instala devyat: no escribe nada en tu equipo."), credits, terms]
            :
            [
                ("Qué cambia", "Se instala como paquete de Windows, sólo para tu usuario. Se quita desde Configuración, Aplicaciones; tus sesiones y tus ajustes se quedan."),
                ("Permisos", "Windows te avisa cuando devyat usa el micrófono o la cámara, y los apagas en Configuración, Privacidad. Iniciar con Windows queda apagado hasta que tú lo enciendas."),
                ("Internet", "Instalar no usa internet y no se instala nada más."),
                ("Si devyat está abierto", "Te lo digo antes de cerrarlo. Mientras graba, espero: nunca corto una grabación."),
                credits, terms,
            ],
        Doing = "Los broches saltan al terminar.",
        Later = "Lo cambias cuando quieras en Configuración, Apariencia.",
        Keep = Keep,
    };
}
