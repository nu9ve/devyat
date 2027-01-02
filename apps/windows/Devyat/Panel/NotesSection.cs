using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Devyat.Core;
using Devyat.Platform;

namespace Devyat.IconPanel;

/// <summary>The voice notes in the panel: take or end one, what it hears, and the last one. The others are in the menu of the icon.</summary>
sealed class NotesSection
{
    readonly AppServices services;
    readonly RecentNotes notes;
    readonly ITrayActions actions;
    readonly PanelButton take;
    readonly TextBlock words = UI.Text("", TextRole.Muted, 12);
    readonly TextBlock problem = UI.Colored("", "danger", 12);
    readonly Border last = new();

    public NotesSection(AppServices services, RecentNotes notes, ITrayActions actions)
    {
        this.services = services;
        this.notes = notes;
        this.actions = actions;
        take = new("Nota de voz", actions.ToggleNote);
        words.MaxLines = 3;
        words.TextTrimming = TextTrimming.CharacterEllipsis;
        AutomationProperties.SetLiveSetting(words, AutomationLiveSetting.Polite);
        Root = UI.Column(8, take.Root, words, problem, last);
        Fill();
    }

    public FrameworkElement Root { get; }

    public void Update()
    {
        var state = services.State;
        var now = state.Notes;
        take.Root.IsEnabled = state.CanToggleNote;
        take.Title = state.IsCapturingNote ? "Terminar nota" : "Nota de voz";
        take.Keys = services.NoteKeys;
        ToolTipService.SetToolTip(take.Root, services.NoteKeys is { } keys ? $"{keys}: toca, o mantén mientras hablas" : null);
        PanelUI.Write(words, !state.IsCapturingNote ? now.Status
            : now.LiveText.Length > 0 ? $"«{Tail(now.LiveText)}»"
            : now.GetsText ? "Grabando. El texto llega al guardarla." : "Grabando sin transcripción");
        PanelUI.Write(problem, now.Problem);
    }

    /// <summary>The end of what it hears is what somebody wants to check.</summary>
    static string Tail(string text)
    {
        const int most = 160;
        if (text.Length <= most) return text;
        var start = text.Length - most;
        return "…" + text[(char.IsLowSurrogate(text[start]) ? start + 1 : start)..].TrimStart();
    }

    /// <summary>The last one again, when the notes changed.</summary>
    public void Fill()
    {
        last.Child = notes.Items.Count > 0 ? Row(notes.Items[0]) : null;
        PanelUI.Show(last, last.Child is not null);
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
