using Nu9ve.Engine;
using Stalker.Core;
using System.ComponentModel;
using System.Globalization;

namespace Stalker.IconPanel;

/// <summary>
/// The last voice notes, for the panel and the menu of the icon, which cannot wait for the engine. Read when an engine
/// answers, when a note ends and when the lists change, also by an assistant. An engine without notes leaves it empty and
/// says nothing: nobody asked for anything.
/// </summary>
public sealed class RecentNotes
{
    /// <summary>As many as the menu shows.</summary>
    const int Limit = 8;

    readonly AppServices services;
    NotePhase phase;
    long listChanges;
    bool isReading, isStale;

    public RecentNotes(AppServices services)
    {
        this.services = services;
        services.State.PropertyChanged += OnState;
        services.NotesChanged += Refresh;
    }

    public IReadOnlyList<VoiceNote> Items { get; private set; } = [];
    public event Action? Changed;

    /// <summary>Where the notes are: beside one of them, or where the first one will be.</summary>
    public string Folder => FolderOf(Items, services.State);

    public static string FolderOf(IReadOnlyList<VoiceNote> notes, StalkerState state) =>
        notes.Where(note => note.Origin is null).Select(note => note.Folder is { Length: > 0 } folder ? Path.GetDirectoryName(Path.TrimEndingDirectorySeparator(folder)) : null)
            .FirstOrDefault(folder => folder is not null) ?? Path.Combine(state.Library.OutputDirectory, "Notes");

    void OnState(object? sender, PropertyChangedEventArgs change)
    {
        if (change.PropertyName == nameof(StalkerState.IsConnected) && services.State.IsConnected) Refresh();
        if (change.PropertyName != nameof(StalkerState.Notes)) return;
        if (listChanges != services.State.Notes.ListChanges)
        {
            listChanges = services.State.Notes.ListChanges;
            // Configuración may have them open too.
            services.TellNotesChanged();
        }
        var before = phase;
        phase = services.State.Notes.Phase;
        // Also when only its words changed: the text of the last one arrives after it is saved.
        if (phase == NotePhase.Idle && before != NotePhase.Idle || phase == NotePhase.Idle && Items.Any(note => note.Transcribing)) Refresh();
    }

    public async void Refresh()
    {
        if (isReading) { isStale = true; return; }
        isReading = true;
        try
        {
            do
            {
                isStale = false;
                Items = await services.Client.NotesRecentAsync(Limit);
                Changed?.Invoke();
            }
            while (isStale);
        }
        catch (OperationCanceledException) { }
        catch (EngineException) { }
        finally { isReading = false; }
    }

    // The words of a note

    /// <summary>As much as the title of a note says.</summary>
    const int Cut = 48;

    /// <summary>What it says, or why it says nothing.</summary>
    public static string Text(VoiceNote note) =>
        note.Text is { Length: > 0 } text ? OneLine(text) : note.Transcribing ? "Transcribiendo…" : note.Transcribed ? "Sin texto" : "Sin transcripción";

    /// <summary>«10:42 · 0:35 · Falta la toma del puente».</summary>
    public static string Title(VoiceNote note)
    {
        var text = Text(note);
        if (text.Length > Cut) text = text[..(char.IsHighSurrogate(text[Cut - 2]) ? Cut - 2 : Cut - 1)].TrimEnd() + "…";
        return string.Join(" · ", new[] { When(note), Length(note), note.Origin, text }.OfType<string>());
    }

    /// <summary>What the menu's title cuts, in lines of a menu: up to four.</summary>
    public static IReadOnlyList<string> Lines(VoiceNote note)
    {
        const int width = 64, most = 4;
        var text = Text(note);
        if (text.Length <= Cut) return [];
        var lines = new List<string>();
        while (text.Length > 0 && lines.Count < most)
        {
            var end = text.Length <= width ? text.Length : text.LastIndexOf(' ', width);
            if (end <= 0) end = width;
            var isLast = lines.Count == most - 1 && end < text.Length;
            lines.Add(text[..end] + (isLast ? "…" : ""));
            text = text[end..].TrimStart();
        }
        return lines;
    }

    /// <summary>What to select in Explorer: its audio, or its folder; empty when there is nothing here.</summary>
    public static string Place(VoiceNote note) => note.Audio is { Length: > 0 } audio && File.Exists(audio) ? audio : note.Folder ?? "";

    public static string Detail(VoiceNote note) => string.Join(" · ", new[]
    {
        note.Origin, When(note), Length(note), note.ByAssistant ? "por un asistente" : null, note.TopicTitle ?? note.Topic, note.Project?.Name,
        note.Session is null ? null : "en una sesión", note.Language,
        // `source:` is for the apps, and where it is from is said already.
        string.Join(' ', note.Tags.Where(tag => !tag.StartsWith("source:", StringComparison.Ordinal))),
    }.Where(part => !string.IsNullOrEmpty(part)));

    /// <summary>One without audio was written, by an assistant or an automation.</summary>
    static string Length(VoiceNote note) => !note.Typed && (note.HasAudio || note.Seconds > 0 || note.Origin is not null) ? StalkerText.ShortClock(note.Seconds) : "escrita";

    static string? When(VoiceNote note) => When(note.CreatedAt);

    /// <summary>«10:42», or with its day when it is not of today; null when it is not a date.</summary>
    public static string? When(string? at)
    {
        if (!DateTimeOffset.TryParse(at, CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal, out var created)) return null;
        var here = created.ToLocalTime();
        var time = here.ToString("t", CultureInfo.CurrentCulture);
        return here.Date == DateTime.Today ? time : $"{here.ToString("d MMM", CultureInfo.CurrentCulture)}, {time}";
    }

    static string OneLine(string text) => string.Join(' ', text.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries));
}
