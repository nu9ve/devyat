using System.Globalization;
using Nu9ve.Format;

namespace Devyat.Core;

/// <summary>What devyat says of its state, in the words of the Mac (<c>Views.swift</c>, <c>DevyatApp.swift</c>).</summary>
public static class DevyatText
{
    public static string Phase(RecordingPhase phase) => phase switch
    {
        RecordingPhase.Idle => "Listo",
        RecordingPhase.Countdown => "Por empezar…",
        RecordingPhase.Preparing => "Preparando…",
        RecordingPhase.Recording => "Grabando",
        _ => "Guardando…",
    };

    /// <summary>«574 MB», as the sites that give the files count them.</summary>
    public static string Megabytes(long bytes) => string.Create(CultureInfo.InvariantCulture, $"{(bytes + 500_000) / 1_000_000} MB");

    /// <summary>«00:12:05», the panel's and the icon's.</summary>
    public static string Clock(double seconds)
    {
        var value = Seconds(seconds);
        return string.Create(CultureInfo.InvariantCulture, $"{value / 3600:00}:{value / 60 % 60:00}:{value % 60:00}");
    }

    /// <summary>«12:05», or «1:02:05» from an hour on: the one over the screen.</summary>
    public static string ShortClock(double seconds)
    {
        var value = Seconds(seconds);
        return value >= 3600
            ? string.Create(CultureInfo.InvariantCulture, $"{value / 3600}:{value / 60 % 60:00}:{value % 60:00}")
            : string.Create(CultureInfo.InvariantCulture, $"{value / 60}:{value % 60:00}");
    }

    static long Seconds(double seconds) => double.IsFinite(seconds) ? (long)Math.Clamp(seconds, 0, 1e9) : 0;

    /// <summary>«1280 × 720 pt», also the label of the region selector.</summary>
    public static string Region(RectD region) =>
        string.Create(CultureInfo.InvariantCulture, $"{(long)region.Width} × {(long)region.Height} pt");

    /// <summary>Which apps are heard, only when it is not everything.</summary>
    /// <param name="nameOf">The name of an app by its id; without it, the id is shown.</param>
    public static string? SystemAudio(RecordingPreset preset, Func<string, string?>? nameOf = null)
    {
        var names = string.Join(", ", preset.SystemAudioApps.Select(id => nameOf?.Invoke(id) ?? id));
        return preset.SystemAudioScope switch
        {
            SystemAudioScope.OnlyApps => names.Length == 0 ? "Ninguna app elegida" : $"Sólo {names}",
            SystemAudioScope.ExcludeApps when names.Length > 0 => $"Menos {names}",
            _ => null,
        };
    }

    /// <summary>The keys, clicks and clipboard that are written down; null when none is.</summary>
    public static string? Input(InputCaptureSettings input)
    {
        var parts = new List<string>(5);
        if (input.Keyboard != KeyboardCapture.Off) parts.Add(input.Keyboard == KeyboardCapture.All ? "teclas y texto" : "atajos");
        if (input.Clicks) parts.Add("clics");
        if (input.Scroll) parts.Add("scroll");
        if (input.Cursor) parts.Add("cursor");
        if (input.Clipboard != ClipboardCapture.Off) parts.Add(input.Clipboard == ClipboardCapture.Preview ? "portapapeles con su texto" : "portapapeles");
        if (parts.Count == 0) return null;
        var text = parts.Count == 1 ? parts[0] : $"{string.Join(", ", parts.SkipLast(1))} y {parts[^1]}";
        return char.ToUpperInvariant(text[0]) + text[1..];
    }

    /// <summary>How long there is room for: «≈ 40 min», «≈ 31 h»; null without an estimate.</summary>
    public static string? Room(SpaceState space) => space.EstimatedMinutes switch
    {
        null => null,
        < 120 and var minutes => $"≈ {Minutes(minutes)}",
        var minutes => string.Create(CultureInfo.InvariantCulture, $"≈ {(long)(minutes / 60)} h"),
    };

    /// <summary>«~\Videos\devyat · 120 GB libres · ≈ 340 min».</summary>
    public static string Space(string output, SpaceState space) =>
        $"{output} · {NumberText.Bytes(space.AvailableBytes ?? 0)} libres{(space.EstimatedMinutes is { } minutes ? $" · ≈ {Minutes(minutes)}" : "")}";

    public const string LowSpaceTitle = "Queda poco espacio para grabar";
    public const string LowSpaceConfirm = "Grabar de todos modos";
    public const string LowSpaceCancel = "Cancelar";

    /// <summary>The question before recording with little space.</summary>
    public static string LowSpaceBody(string output, LowSpace space) =>
        $"{output} tiene {NumberText.Bytes(space.AvailableBytes)} libres (≈ {Minutes(space.EstimatedMinutes)} con este preset). "
        + "Si se llena, la grabación se detiene y se guarda lo grabado.";

    static string Minutes(double minutes) => string.Create(CultureInfo.InvariantCulture, $"{(long)Math.Max(0, minutes)} min");

    /// <summary>What an engine that ended by itself means for the person.</summary>
    public static string Crash(EngineCrash crash) => crash.WasRecording
        ? "El motor de devyat se cerró y la grabación se cortó. Lo grabado queda en sesiones incompletas."
        : "El motor de devyat se cerró; se vuelve a abrir solo.";

    /// <summary>How to end the note being taken.</summary>
    /// <param name="trigger">What started it; null when it is not known.</param>
    public static string NoteHint(string? trigger, string keys) => trigger switch
    {
        NoteTriggers.HotKey => $"{keys} o un clic para terminar · si lo mantienes, suelta para guardar",
        NoteTriggers.Midi or "suite" => "El pad otra vez o un clic para terminar",
        _ => $"Un clic o {keys} para terminar",
    };

    public static string Overlay(OverlayMode mode) => mode switch
    {
        OverlayMode.Camera => "El recuadro de la cámara, con el tiempo",
        OverlayMode.Clock => "Sólo el tiempo, arriba",
        _ => "Nada",
    };
}

/// <summary>The bars of a voice, from a level in dBFS.</summary>
public static class VoiceBars
{
    /// <summary>What fills a bar of the note's bubble, and one of the recording's, which is small: a quiet input has to show in it.</summary>
    public const double NoteTop = -12, RecordingTop = -26;
    const double Floor = -55;

    /// <summary>0…1; null is an input that is not heard.</summary>
    public static double Fill(double? db, double top = NoteTop) =>
        db is { } level && !double.IsNaN(level) ? Math.Clamp((level - Floor) / (top - Floor), 0, 1) : 0;
}
