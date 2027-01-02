using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Theme;
using Nu9ve.Updates;
using Nu9ve.WinUI.Controls;
using Devyat.Platform;

namespace Devyat.Settings;

/// <summary>In the panel, before choosing what to record, and it stops nothing. «Después» brings it back in three days.</summary>
sealed class UpdateNotice
{
    readonly NuBanner banner = new() { Role = BannerRole.Info };

    public UpdateNotice()
    {
        var checker = Updates.Checker;
        var skip = UI.Button("Omitir", checker.Skip);
        AutomationProperties.SetName(skip, "Omitir esta versión");
        ToolTipService.SetToolTip(skip, "Omitir esta versión");
        Root = UI.Column(8, banner, UI.Row(8, UI.Button("Descargar…", () =>
        {
            checker.Later();
            Updates.OpenDownloads();
        }), UI.Button("Después", checker.Later), skip));
        UpdateLine.Follow(Root, Refresh);
    }

    public StackPanel Root { get; }

    void Refresh()
    {
        var release = Updates.Checker.Notice;
        Root.Visibility = release is null ? Visibility.Collapsed : Visibility.Visible;
        if (release is not null) banner.Message = Updates.Title(release);
    }
}

/// <summary>
/// Acerca de and Configuración › Inicio: the newer version known, also when its notice was put off, or what the last check
/// said.
/// </summary>
sealed class UpdateLine
{
    readonly TextBlock words = UI.Text("", TextRole.Muted);
    readonly NuButton act;

    /// <param name="isCentered">In Acerca de, and to the side in Configuración.</param>
    public UpdateLine(bool isCentered = false)
    {
        AutomationProperties.SetLiveSetting(words, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        act = UI.Button("Buscar actualizaciones", () =>
        {
            if (Updates.Checker.Available is not null) Updates.OpenDownloads();
            else _ = Updates.Checker.CheckAsync();
        });
        words.HorizontalAlignment = act.HorizontalAlignment = isCentered ? HorizontalAlignment.Center : HorizontalAlignment.Left;
        words.TextAlignment = isCentered ? TextAlignment.Center : TextAlignment.Left;
        Root = UI.Column(6, words, act);
        Follow(Root, Refresh);
    }

    public StackPanel Root { get; }

    void Refresh()
    {
        var release = Updates.Checker.Available;
        var isAsking = Updates.Checker.Phase == UpdatePhase.Checking;
        var text = release is null ? Updates.Said ?? "" : Updates.Title(release);
        words.Visibility = text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        if (words.Text != text)
        {
            words.Text = text;
            if (text.Length > 0) IconPanel.PanelUI.Announce(words);
        }
        var title = release is not null ? "Descargar…" : isAsking ? "Buscando…" : "Buscar actualizaciones";
        act.Content = new TextBlock { Text = title };
        act.IsEnabled = !isAsking;
        AutomationProperties.SetName(act, title);
        ToolTipService.SetToolTip(act, release is not null
            ? "Abre la página de descargas. El instalador nuevo se pone sobre esta copia."
            : "Lee la lista pública de versiones en GitHub. No se manda nada tuyo.");
    }

    /// <summary>Only while it is in view.</summary>
    internal static void Follow(FrameworkElement element, Action refresh)
    {
        element.Loaded += (_, _) => { Updates.Checker.Changed += refresh; refresh(); };
        element.Unloaded += (_, _) => Updates.Checker.Changed -= refresh;
        refresh();
    }
}
