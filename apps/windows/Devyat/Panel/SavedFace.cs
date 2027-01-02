using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Theme;
using Nu9ve.WinUI.Controls;
using Devyat.Core;

namespace Devyat.IconPanel;

/// <summary>The session just saved: how long it is, what each file holds and where it is.</summary>
sealed class SavedFace
{
    readonly TextBlock title = UI.Text("", TextRole.Muted);
    readonly TextBlock clock = UI.Text("", TextRole.Display, 44);
    readonly TextBlock project = UI.Text("", TextRole.Heading, 15);
    readonly StackPanel files = UI.Column(8), warnings = UI.Column(6);
    readonly NuBanner notice = new() { Role = BannerRole.Info, CanClose = true };
    readonly PanelButton reveal, retitle;
    SessionSummary? shown;

    public SavedFace(AppServices services, ProblemPart problem, Action askRetitle)
    {
        var state = services.State;
        AutomationProperties.SetLiveSetting(title, AutomationLiveSetting.Polite);
        AutomationProperties.SetHeadingLevel(clock, AutomationHeadingLevel.None);
        notice.Closed += (_, _) => services.DismissMessage(isError: false);
        reveal = new("Mostrar en el Explorador", () => services.Shell.Reveal(state.LastSession?.Path ?? ""), isMain: true);
        retitle = new("Ponerle proyecto…", askRetitle);
        var again = new PanelButton("Grabar otra", () =>
        {
            if (state.ErrorText is not null) services.DismissMessage(isError: true);
            state.SeeSession();
        });
        Root = UI.Column(16, UI.Column(4, title, clock, project), files, warnings, problem.Root, notice, UI.Column(8, reveal.Root, again.Root, retitle.Root));
    }

    public StackPanel Root { get; }
    public Control Main => reveal.Root;

    public void Update(DevyatState state, bool isOpening)
    {
        if (state.LastSession is not { Summary: { } summary } last) return;
        PanelUI.Write(project, last.Project?.Name);
        PanelUI.Tell(notice, state.NoticeText, isOpening);
        PanelUI.Show(retitle.Root, last.CanRetitle);
        retitle.Title = last.Project is null ? "Ponerle proyecto…" : "Cambiar su proyecto…";
        if (ReferenceEquals(shown, summary)) return;
        shown = summary;
        clock.Text = summary.Clock;
        AutomationProperties.SetName(clock, $"Duración: {summary.Clock}");
        title.Text = summary.Failure is null ? "Grabación guardada" : "La grabación se cortó";
        if (!isOpening) PanelUI.Announce(title);
        files.Children.Clear();
        foreach (var file in summary.Files)
        {
            var name = PanelUI.Line(TextRole.Muted, 12);
            name.Text = file.Name;
            files.Children.Add(UI.Columns((UI.Text(file.Title), new GridLength(1, GridUnitType.Star)), (name, GridLength.Auto)));
        }
        PanelUI.Show(files, files.Children.Count > 0);
        warnings.Children.Clear();
        foreach (var one in summary.Warnings) warnings.Children.Add(new NuBanner { Role = BannerRole.Warning, Message = one });
        PanelUI.Show(warnings, warnings.Children.Count > 0);
    }
}
