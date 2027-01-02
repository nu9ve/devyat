using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Devyat.Core;
using Devyat.Platform;
using Devyat.Settings.Parts;

namespace Devyat.Settings.Pages;

/// <summary>Inicio: devyat with the session of Windows, and the recordings that were cut.</summary>
public sealed class StartupPage : PageBase
{
    readonly SwitchRow login;
    readonly NuButton openWindows;
    readonly SwitchRow asks;
    readonly SectionCard recovery;
    readonly NuEmptyState none = new() { Message = "Ninguna sesión incompleta.", Glyph = Glyphs.Check, Compact = true };
    readonly NuButton show;
    bool isSetting;

    public StartupPage(AppServices services) : base(services)
    {
        login = new("Abrir devyat al iniciar sesión", SetLogin, "Leyendo…") { IsEnabled = false };
        openWindows = UI.Button("Abrir Inicio en Configuración de Windows", () => _ = Windows.System.Launcher.LaunchUriAsync(new Uri("ms-settings:startupapps")));
        openWindows.Visibility = Visibility.Collapsed;
        var start = new SectionCard("Inicio",
            "Se abre en el área de notificación, sin ventanas. Restaura el proyecto pendiente y la última sesión, y detecta sesiones incompletas; una grabación interrumpida no se reinicia sola.")
            .Add(login).Add(openWindows);
        asks = new("Avisar cuando haya una versión nueva", on => Updates.Checker.Automatic = on);
        var versions = new SectionCard("Versiones",
            "devyat pregunta a GitHub una vez al día, sin mandar nada tuyo, y nunca mientras grabas. No descarga ni instala por su cuenta.")
            .Add(asks).Add(new UpdateLine().Root);
        show = UI.Button("Mostrar sesiones incompletas…", () => { if (State.Unfinished.Count > 0) Services.Shell.RevealAll(State.Unfinished); }, glyph: Glyphs.Folder);
        recovery = new SectionCard("Recuperación",
            "Las sesiones incompletas conservan sus fuentes. Usa devyat-engine voice, backup o highlights para recuperar sus archivos aparte.",
            Notes.IconButton(Glyphs.Refresh, "Buscar sesiones incompletas", () => Services.Run(client => client.RecoveryRefreshAsync())))
            .Add(none).Add(show);
        Root = Under(start, versions, recovery);
    }

    public override void Shown()
    {
        base.Shown();
        asks.Set(Updates.Checker.Automatic);
        // Windows may have changed it since the last time.
        ReadLogin();
        if (State is { IsConnected: true, IsBusy: false }) Services.Run(client => client.RecoveryRefreshAsync());
    }

    protected override bool Follows(string? property) => property is nameof(DevyatState.Unfinished);

    protected override void Refresh()
    {
        var count = State.Unfinished.Count;
        recovery.Count = count;
        none.Visibility = count == 0 ? Visibility.Visible : Visibility.Collapsed;
        show.Visibility = count == 0 ? Visibility.Collapsed : Visibility.Visible;
        if ((show.Content as StackPanel)?.Children.OfType<TextBlock>().FirstOrDefault() is not { } words) return;
        words.Text = count == 1 ? "Mostrar 1 sesión incompleta…" : $"Mostrar {count} sesiones incompletas…";
        AutomationProperties.SetName(show, words.Text);
    }

    async void ReadLogin()
    {
        if (!isSetting) ShowLogin(await LoginStartup.StateAsync());
    }

    async void SetLogin(bool on)
    {
        isSetting = true;
        login.IsEnabled = false;
        try { ShowLogin(await LoginStartup.SetAsync(on)); }
        finally { isSetting = false; }
    }

    void ShowLogin(LoginStartupState state)
    {
        login.Set(state == LoginStartupState.On);
        login.IsEnabled = state is LoginStartupState.On or LoginStartupState.Off;
        openWindows.Visibility = state == LoginStartupState.DisabledByUser ? Visibility.Visible : Visibility.Collapsed;
        login.Help = state switch
        {
            LoginStartupState.DisabledByUser => "Lo apagaste en Windows (Configuración › Aplicaciones › Inicio o el Administrador de tareas). Sólo ahí vuelve a encenderse.",
            LoginStartupState.ByPolicy => "Lo decide una directiva de tu organización.",
            LoginStartupState.Unavailable when Storage.IsQa => "En QA devyat no toca el inicio de sesión.",
            LoginStartupState.Unavailable => "Windows no dejó leer este ajuste.",
            _ => null,
        };
    }
}
