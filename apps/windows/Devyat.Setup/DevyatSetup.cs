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

    public static StageSpec Spec(bool isDemo)
    {
        StageSpec Page(StageLanguage language) => Spec(isDemo, language, (es, en) => language.Say(es, en));
        var setup = Page(StageLanguage.Es);
        // La app se distribuye en español. Los dos idiomas se pueden probar en la demo.
        return isDemo ? setup with { LanguagePicker = (new Point(473, 352), Page) } : setup;
    }

    const string Terms = "visualstudio.microsoft.com/license-terms/vs2022-cruntime";

    static StageSpec Spec(bool isDemo, StageLanguage language, Func<string, string, string> say) => new()
    {
        Language = language,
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
                Id = Modern, Label = say("Moderno", "Modern"), AppName = "devyat", Icon = Icon(Modern), Picture = Asset("original", "icono.png"),
                Scene = () => new CaseScene("original", printed: false), Track = Track("original", 60 / 108.0),
                Open = say("Abrir devyat", "Open devyat"),
                Look = new()
                {
                    Ink = 0xF1EFEA, Paper = 0x202224, Accent = 0xFF4A4A, Line = 0x6B7074, Selected = 0x43201F, Go = (0xFF7A72, 0xE23030, 0x1C0303), Radius = 3,
                    TitleFont = "Bahnschrift", TitleSize = 29,
                },
            },
            new()
            {
                Id = Poster, Label = say("Cartel", "Poster"), AppName = "devyat", Icon = Icon(Poster), Picture = Asset("devyat", "icono.png"),
                Scene = () => new CaseScene("devyat", printed: true), Track = Track("devyat", 60 / 100.0),
                Open = say("Abrir devyat", "Open devyat"),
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
        What = say("Graba pantalla, cámara y voz para editar después.", "Record screen, camera and voice to edit later."),
        Facts =
        [
            (say("Dónde", "Where"), say("Sólo para tu usuario de Windows", "For your Windows account only")),
            (say("Tus datos", "Your data"), say(@"Tus sesiones quedan en Videos\devyat", @"Your sessions stay in Videos\devyat")),
        ],
        Details =
        [
            (say("Qué cambia", "What changes"), isDemo
                ? say("La demostración no instala devyat ni modifica tus grabaciones.", "The demo does not install devyat or change your recordings.")
                : say("Puedes quitar devyat desde Configuración › Aplicaciones. Tus sesiones y ajustes se conservan.",
                    "Remove devyat in Settings › Apps. Your sessions and settings are kept.")),
            (say("Permisos", "Permissions"), say("Controla el micrófono y la cámara en Configuración › Privacidad. El inicio con Windows es opcional.",
                "Manage microphone and camera access in Settings › Privacy. Starting devyat with Windows is optional.")),
            ("Internet", say("La instalación funciona sin conexión.", "Setup works offline.")),
            (say("Si devyat está abierto", "If devyat is open"), say("El instalador espera a que termines de grabar. Después puedes pedirle que cierre devyat.",
                "Setup waits for you to finish recording. You can then ask it to close devyat.")),
            (say("Atribuciones", "Credits"), say("Windows App SDK, .NET y Win2D (MIT, Microsoft). Las bibliotecas de Rust del motor incluyen sus licencias. Dibujos y música de devyat.",
                "Windows App SDK, .NET and Win2D (MIT, Microsoft). Rust libraries include their licenses. Art and music by devyat.")),
            (say("Términos", "Terms"), say($"Lleva partes del runtime de Visual C++ de Microsoft. Al instalar aceptas sus términos ({Terms}). También están en Acerca de devyat, Licencias de terceros.",
                $"Includes parts of the Microsoft Visual C++ runtime. By installing you agree to its terms ({Terms}). See also About devyat, Third-party licenses.")),
        ],
        Doing = say("La caja se abre al terminar.", "The case opens at the end."),
        Later = say("Puedes cambiar el ícono en Configuración › Apariencia.", "Change the icon in Settings › Appearance."),
        Keep = Keep,
    };
}
