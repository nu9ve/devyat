using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Stalker.Platform;

namespace Stalker.IconPanel;

/// <summary>The voice notes in the panel: take or end one, what it hears, and the last three.</summary>
sealed class NotesSection
{
    const int Shown = 3;

    readonly AppServices services;
    readonly RecentNotes notes;
    readonly ITrayActions actions;
    readonly NuButton take;
    readonly TextBlock takeText;
    readonly TextBlock hint;
    readonly TextBlock words = UI.Text("", TextRole.Muted, 12);
    readonly TextBlock problem = UI.Colored("", "danger", 12);
    readonly StackPanel list = UI.Column(6);

    public NotesSection(AppServices services, RecentNotes notes, ITrayActions actions)
    {
        this.services = services;
        this.notes = notes;
        this.actions = actions;
        take = UI.Button("Nota de voz", actions.ToggleNote, glyph: "\uE720");
        takeText = (TextBlock)((StackPanel)take.Content).Children[1];
        words.MaxLines = 3;
        words.TextTrimming = TextTrimming.CharacterEllipsis;
        AutomationProperties.SetLiveSetting(words, AutomationLiveSetting.Polite);
        hint = UI.Text("", TextRole.Muted, 12);
        hint.TextAlignment = TextAlignment.Right;
        hint.VerticalAlignment = VerticalAlignment.Center;
        Root = UI.Column(6, UI.Columns((take, GridLength.Auto), (hint, new GridLength(1, GridUnitType.Star))), words, problem, list);
        Fill();
    }

    public FrameworkElement Root { get; }

    public void Update()
    {
        var state = services.State;
        var now = state.Notes;
        take.IsEnabled = state.CanToggleNote;
        hint.Text = services.NoteKeys is { } keys ? $"{keys}: toca o mantén" : "";
        var title = state.IsCapturingNote ? "Terminar nota" : "Nota de voz";
        if (takeText.Text != title)
        {
            takeText.Text = title;
            AutomationProperties.SetName(take, title);
            ToolTipService.SetToolTip(take, title);
        }
        PanelView.Write(words, !state.IsCapturingNote ? now.Status
            : now.LiveText.Length > 0 ? $"«{Tail(now.LiveText)}»"
            : now.GetsText ? "Grabando. El texto llega al guardarla." : "Grabando sin transcripción");
        PanelView.Write(problem, now.Problem);
    }

    /// <summary>The end of what it hears is what somebody wants to check.</summary>
    static string Tail(string text)
    {
        const int most = 160;
        if (text.Length <= most) return text;
        var start = text.Length - most;
        return "…" + text[(char.IsLowSurrogate(text[start]) ? start + 1 : start)..].TrimStart();
    }

    /// <summary>The list again, when the notes changed.</summary>
    public void Fill()
    {
        list.Children.Clear();
        foreach (var note in notes.Items.Take(Shown)) list.Children.Add(Row(note));
        list.Visibility = list.Children.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    Grid Row(VoiceNote note)
    {
        var text = UI.Text(RecentNotes.Text(note), note.Text is { Length: > 0 } ? TextRole.Body : TextRole.Muted, 13);
        text.TextWrapping = TextWrapping.NoWrap;
        text.TextTrimming = TextTrimming.CharacterEllipsis;
        var detail = UI.Text(RecentNotes.Detail(note), TextRole.Muted, 11);
        detail.TextWrapping = TextWrapping.NoWrap;
        detail.TextTrimming = TextTrimming.CharacterEllipsis;
        var name = RecentNotes.Title(note);
        var row = UI.Columns((UI.Column(0, text, detail), new GridLength(1, GridUnitType.Star)),
            (Small("\uE8B7", "Mostrar en el Explorador", name, () => services.Shell.Reveal(RecentNotes.Place(note)), RecentNotes.Place(note).Length > 0), GridLength.Auto),
            (Small("\uE74D", "Borrar la nota", name, () => actions.DeleteNote(note), note.CanDelete), GridLength.Auto));
        row.ColumnSpacing = 4;
        return row;
    }

    static NuButton Small(string glyph, string title, string note, Action action, bool isEnabled)
    {
        var icon = UI.Icon(glyph, 12);
        // The color of the button, which changes with it.
        icon.ClearValue(IconElement.ForegroundProperty);
        var button = new NuButton { Content = icon, Padding = new Thickness(7, 5, 7, 5), MinWidth = 0, MinHeight = 0, IsEnabled = isEnabled, VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetName(button, $"{title}: {note}");
        ToolTipService.SetToolTip(button, title);
        button.Click += (_, _) => action();
        return button;
    }
}
