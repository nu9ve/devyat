using System.Globalization;
using Nu9ve.Format;

namespace Stalker.Core;

/// <summary>What Stalker says of its state, in the words of the Mac (<c>Views.swift</c>, <c>StalkerApp.swift</c>).</summary>
public static class StalkerText
{
    /// <summary>The Mac's <c>screen.mov</c>.</summary>
    const string ScreenFile = "screen.mp4";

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

    /// <summary>What the preset records.</summary>
    public static string Source(RecordingPreset preset)
    {
        var extra = preset.ActiveAdditionalDisplays.Count == 0 ? "" : $" + {preset.ActiveAdditionalDisplays.Count} pantalla(s)";
        return preset.CaptureMode switch
        {
            CaptureMode.Display => (preset.DisplayId is null ? "Pantalla principal" : "Pantalla guardada") + extra,
            CaptureMode.Window => preset.WindowTitle ?? "Selecciona una ventana en Configuración",
            _ => $"Región {Region(preset.Region.Rect)}",
        };
    }

    /// <summary>«1280 × 720 pt», also the label of the region selector.</summary>
    public static string Region(RectD region) =>
        string.Create(CultureInfo.InvariantCulture, $"{(long)region.Width} × {(long)region.Height} pt");

    /// <param name="nameOf">The name of an app by its id; without it, the id is shown.</param>
    public static string SystemAudio(RecordingPreset preset, Func<string, string?>? nameOf = null)
    {
        const string all = "Todo lo que suena → " + ScreenFile;
        var names = string.Join(", ", preset.SystemAudioApps.Select(id => nameOf?.Invoke(id) ?? id));
        return preset.SystemAudioScope switch
        {
            SystemAudioScope.OnlyApps => $"Sólo: {(names.Length == 0 ? "elige apps en Configuración" : names)}",
            SystemAudioScope.ExcludeApps when names.Length > 0 => $"Todo excepto: {names}",
            _ => all,
        };
    }

    public static string Voice(VoiceProcessing voice)
    {
        var input = voice.Channel is { } channel ? $"Entrada {channel + 1} mono" : "Todas las entradas";
        var level = voice.Level switch
        {
            VoiceLevelMode.Manual => string.Create(CultureInfo.InvariantCulture, $"ganancia {voice.GainDb:+0.0;-0.0;+0.0} dB"),
            VoiceLevelMode.Auto => string.Create(CultureInfo.InvariantCulture, $"auto a {voice.TargetDb:0} dB"),
            _ => "nivel original",
        };
        return $"{input} · {level}{(voice.Limiter && voice.IsActive ? " · limitador" : "")} → mic.wav";
    }

    public static string Input(InputCaptureSettings input)
    {
        if (!input.IsEnabled) return "Teclado, mouse y portapapeles: no se registran";
        var parts = new List<string>(3);
        if (input.Keyboard != KeyboardCapture.Off) parts.Add(input.Keyboard == KeyboardCapture.All ? "teclas y texto" : "atajos");
        var mouse = new[] { (input.Clicks, "clics"), (input.Scroll, "scroll"), (input.Cursor, "cursor") }
            .Where(signal => signal.Item1).Select(signal => signal.Item2).ToArray();
        if (mouse.Length > 0) parts.Add(string.Join('/', mouse));
        if (input.Clipboard != ClipboardCapture.Off)
            parts.Add(input.Clipboard == ClipboardCapture.Preview ? "portapapeles + texto" : "portapapeles");
        return string.Join(" · ", parts) + " → events.ndjson";
    }

    /// <summary>«~\Videos\Stalker · 120 GB libres · ≈ 340 min».</summary>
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
        ? "El motor de Stalker se cerró y la grabación se cortó. Lo grabado queda en sesiones incompletas."
        : "El motor de Stalker se cerró; se vuelve a abrir solo.";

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

public enum MeterZone { Good, High, Clipping }

/// <summary>A level in dBFS on a meter.</summary>
public static class MeterMath
{
    /// <summary>0…1 of the bar, on a scale of −60…0 dB; null, an inactive meter, is 0.</summary>
    public static double Fill(double? db) => db is { } level && !double.IsNaN(level) ? Math.Clamp((level + 60) / 60, 0, 1) : 0;

    /// <summary>The bars of the note's bubble, which move with a normal voice.</summary>
    public static double NoteFill(double? db) => db is { } level && !double.IsNaN(level) ? Math.Clamp((level + 55) / 43, 0, 1) : 0;

    public static MeterZone Zone(double db) => db > -3 ? MeterZone.Clipping : db > -12 ? MeterZone.High : MeterZone.Good;
}
