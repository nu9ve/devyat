using Devyat.Core;

namespace Devyat.Overlays;

internal enum NoteStage { Listening, Saving, Done }

/// <summary>Something wrong with the microphone, in words.</summary>
/// <param name="Blocks">As things are, nothing useful is being recorded.</param>
/// <param name="HasInputs">Another input could fix it.</param>
internal sealed record NoteProblem(string Text, bool Blocks, bool HasInputs)
{
    const string NoDevice = "No hay micrófono", NoSignal = "Sin señal";

    /// <summary>
    /// The engine's text as it is; or, if it gives one of the Mac's kinds, the Mac's words (<c>NoteMicProblem</c>).
    /// </summary>
    /// <param name="kind">One of <see cref="NoteProblemKinds"/>; without it, the text says it.</param>
    public static NoteProblem? From(string? problem, string? kind, string? input)
    {
        if (string.IsNullOrWhiteSpace(problem)) return null;
        var name = string.IsNullOrWhiteSpace(input) ? null : $"«{input}»";
        var text = problem switch
        {
            "no_device" => "No hay micrófono conectado.",
            "missing_chosen" => $"El micrófono del preset no está: se graba con {name ?? "el del sistema"}.",
            "silent" => $"Sin señal {(name is null ? "del micrófono" : $"de {name}")}: ¿está conectado y sin silenciar?",
            "quiet" => $"Se oye muy bajo{(name is null ? "" : $" en {name}")}: ¿es el micrófono que querías?",
            _ => problem.Trim(),
        };
        if (kind is not null)
            return new(text, kind is NoteProblemKinds.NoDevice or NoteProblemKinds.Silent, kind != NoteProblemKinds.NoDevice);
        var hasNoDevice = text.StartsWith(NoDevice, StringComparison.OrdinalIgnoreCase);
        return new(text, hasNoDevice || text.StartsWith(NoSignal, StringComparison.OrdinalIgnoreCase), !hasNoDevice);
    }
}

/// <summary>What the bubble says now.</summary>
/// <param name="HasText">The transcript is what was heard, not a word of the app.</param>
/// <param name="IsUnsaved">The note was not kept: no ✓.</param>
internal sealed record NoteWords(NoteStage Stage, string Title, string Transcript, bool HasText, string Footer, NoteProblem? Problem,
    string? Input, bool CanChooseInput, bool IsUnsaved)
{
    /// <summary>The words of a note that was not kept (<c>NoteDiscard</c>, <c>NotesModel.save</c>).</summary>
    static readonly string[] UnsavedWords =
        ["Nada que guardar", "Sin señal del micrófono", "Nota vacía", "Sin micrófono", "Nota sin guardar"];
    const int TailLength = 150;

    /// <param name="heard">The last text heard, which the state drops when the note ends.</param>
    /// <param name="keys">The shortcut of the notes; null when Windows did not give it.</param>
    public static NoteWords From(NotesState notes, string heard, bool inSession, string? keys)
    {
        var stage = notes.Phase switch
        {
            NotePhase.Capturing => NoteStage.Listening,
            NotePhase.Saving => NoteStage.Saving,
            _ => NoteStage.Done,
        };
        var isUnsaved = stage == NoteStage.Done && (notes.Discarded is not null || (notes.Flash is { } flash && UnsavedWords.Contains(flash)));
        var problem = NoteProblem.From(notes.Problem, notes.ProblemKind, notes.InputName);
        return new(stage,
            stage switch
            {
                NoteStage.Listening => inSession ? "Nota en la grabación" : "Nota de voz",
                NoteStage.Saving => "Guardando…",
                _ => string.IsNullOrWhiteSpace(notes.Flash) ? "Nota guardada" : notes.Flash,
            },
            heard.Length > 0 ? $"«{Tail(heard, TailLength)}»"
                : notes.GetsText ? "Grabando la nota. El texto llega al guardarla." : "Grabando la nota, sin transcripción.",
            heard.Length > 0,
            stage switch
            {
                NoteStage.Listening => Hint(notes, keys),
                NoteStage.Saving => "Escribiendo el audio de la nota",
                _ when isUnsaved => notes.Status ?? "",
                _ => notes.GetsText ? inSession ? "El texto llega cuando termine la grabación" : "La transcripción llega en un momento" : "Guardada con las notas de la biblioteca",
            },
            problem, stage == NoteStage.Listening ? notes.InputName : null,
            // The microphone of a session is the recording's, and a note that outlived one is offered none.
            !inSession && problem?.HasInputs == true && notes.Inputs.Count > 0, isUnsaved);
    }

    /// <summary>How long the last word stays: a microphone to fix, until a click or a while.</summary>
    public TimeSpan Stay => TimeSpan.FromMilliseconds(Problem?.Blocks == true ? 7_000 : IsUnsaved ? 1_600 : 850);

    static string Hint(NotesState notes, string? keys)
    {
        if (notes.Mode == NoteMode.Hold) return "Suelta para guardar · o un clic";
        return keys is null && notes.Trigger != NoteTriggers.Midi ? "Un clic para terminar" : DevyatText.NoteHint(notes.Trigger, keys ?? "");
    }

    /// <summary>The end of what was heard, cut at a word, so the newest ones are always in view.</summary>
    public static string Tail(string text, int limit)
    {
        var flat = text.ReplaceLineEndings(" ").Trim();
        if (flat.Length <= limit) return flat;
        var cut = flat[^limit..];
        var space = cut.IndexOf(' ');
        if (space >= 0) cut = cut[(space + 1)..];
        else if (char.IsLowSurrogate(cut[0])) cut = cut[1..];
        return "…" + cut;
    }
}

/// <summary>The bars of the waveform: the newest on the right; they settle into a line while the note is saved.</summary>
/// <param name="top">The level that fills one, in dBFS.</param>
internal sealed class WaveBars(int count, double top)
{
    /// <summary>In the bubble of a note, and beside the time of a recording.</summary>
    public const int OfNote = 36, OfRecording = 14;
    readonly double[] bars = new double[count];

    public IReadOnlyList<double> Values => bars;
    public bool AreAtRest => Array.TrueForAll(bars, bar => bar <= 0.001);

    /// <param name="db">Null, nothing is heard.</param>
    public void Push(double? db)
    {
        Array.Copy(bars, 1, bars, 0, bars.Length - 1);
        bars[^1] = VoiceBars.Fill(db, top);
    }

    public void Settle()
    {
        for (var index = 0; index < bars.Length; index++) bars[index] = bars[index] > 0.001 ? bars[index] * 0.7 : 0;
    }

    public void Clear() => Array.Clear(bars);
}

/// <summary>What goes behind the bubble.</summary>
internal enum NoteBackdrop
{
    None,
    /// <summary>A flat veil over the screen: nothing that moves, nor any picture of it.</summary>
    Veil,
    /// <summary>The wave and the softened screen, held still while the person speaks.</summary>
    Still,
    /// <summary>The same, and what is behind keeps moving.</summary>
    Live,
}

/// <summary>What of the note goes into the video that is being recorded. On the screen it is always whole.</summary>
/// <param name="Sweep">The wave and the softened screen.</param>
internal readonly record struct NoteInVideo(bool Bubble, bool Sweep)
{
    public static NoteInVideo Of(EngineSettings settings, bool isCapturing) =>
        isCapturing ? new(settings.NotesBubbleInVideo, settings.NotesSweepInVideo) : default;

    /// <summary>Whatever pictures the screen now, the note's own glass too, has some of the note in it.</summary>
    public bool IsPictured => Bubble || Sweep;
}

internal static class NoteBackdropPlan
{
    /// <summary>
    /// With some of the note in the video, what is behind has to be a picture from before it: a later one would have the
    /// note behind itself.
    /// </summary>
    /// <param name="hasEffects">Windows' transparency and animations are on, without high contrast or energy saver.</param>
    public static NoteBackdrop For(EngineSettings settings, NoteInVideo inVideo, bool hasEffects)
    {
        if (!settings.NotesBlur) return NoteBackdrop.None;
        if (!hasEffects) return NoteBackdrop.Veil;
        return settings.NotesLiveBackground && !inVideo.IsPictured ? NoteBackdrop.Live : NoteBackdrop.Still;
    }
}
