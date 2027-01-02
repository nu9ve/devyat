using System.Text.Json;
using System.Text.Json.Nodes;
using Nu9ve.Engine;

namespace Devyat.Core;

/// <summary>The codes of devyat's engine that the app acts on, besides those of <see cref="EngineErrorCodes"/>.</summary>
public static class DevyatErrorCodes
{
    /// <summary>There is little space: ask, and record again confirming it (<see cref="LowSpace"/>).</summary>
    public const string LowSpace = "low_space";
    /// <summary>A long file needs a cut, with its <c>duration_s</c>.</summary>
    public const string NeedsCut = "needs_cut";
}

/// <summary>The errors of a recording that did not start which have their fix in the panel.</summary>
public static class RecordingObstacles
{
    /// <summary>The preset records a window and none is chosen.</summary>
    public const string SourceMissing = "source_missing";
    /// <summary>Windows does not let devyat hear the microphone.</summary>
    public const string MicrophoneBlocked = "microphone_blocked";
    /// <summary>The input of the preset is not connected.</summary>
    public const string MicrophoneMissing = "microphone_missing";
    /// <summary>There is no input at all.</summary>
    public const string NoMicrophone = "no_microphone";

    public static bool Has(string? code) => code is SourceMissing or MicrophoneBlocked or MicrophoneMissing or NoMicrophone;
}

/// <summary>What <see cref="DevyatErrorCodes.LowSpace"/> says.</summary>
public sealed record LowSpace(long AvailableBytes, double EstimatedMinutes)
{
    /// <summary>Null when the error is another one.</summary>
    public static LowSpace? From(EngineException error) => error.Code != DevyatErrorCodes.LowSpace ? null
        : new((long)DevyatErrors.Number(error, "available_bytes"), DevyatErrors.Number(error, "estimated_minutes"));
}

/// <summary>An engine's error in words for the person.</summary>
public static class DevyatErrors
{
    /// <summary>
    /// The engine's own message, already in Spanish; one of these for what this client or the protocol say, which is in
    /// English and for a developer.
    /// </summary>
    public static string Text(EngineException error) => error.Code switch
    {
        EngineErrorCodes.EngineMissing => "Falta el motor de devyat (devyat-engine.exe). Vuelve a instalar la app.",
        EngineErrorCodes.StartupFailed => "El motor de devyat se cerró al iniciar.",
        EngineErrorCodes.StartupTimeout => "El motor de devyat no respondió al iniciar.",
        EngineErrorCodes.IncompatibleEngine or EngineErrorCodes.ProtocolVersion or EngineErrorCodes.UnknownMethod =>
            "El motor de devyat es de otra versión. Cierra devyat y vuelve a abrirlo; si sigue igual, instálalo de nuevo.",
        EngineErrorCodes.NotPorted => "Esto todavía no está en devyat para Windows.",
        EngineErrorCodes.EngineBusy => "devyat está ocupado. Intenta otra vez en un momento.",
        EngineErrorCodes.Timeout or EngineErrorCodes.ResponseTimeout => "El motor de devyat tardó demasiado en responder.",
        EngineErrorCodes.ConnectionLost or EngineErrorCodes.EngineUnavailable => "devyat perdió la conexión con su motor.",
        EngineErrorCodes.PeerUser or EngineErrorCodes.UnsafeEndpoint => "Otro programa responde en lugar del motor de devyat.",
        EngineErrorCodes.InvalidResponse or EngineErrorCodes.ResponseTooLarge or EngineErrorCodes.InvalidRequest
            or EngineErrorCodes.RequestTooLarge => "devyat y su motor no se entendieron.",
        _ => error.FromEngine && !string.IsNullOrWhiteSpace(error.Message) ? error.Message : "Algo falló en devyat.",
    };

    /// <summary>Whether the engine is not there, instead of having refused something.</summary>
    public static bool IsDisconnection(EngineException error) => !error.FromEngine
        && error.Code is EngineErrorCodes.ConnectionLost or EngineErrorCodes.EngineUnavailable;

    /// <summary>The length of the file, from <see cref="DevyatErrorCodes.NeedsCut"/>; null in another error.</summary>
    public static double? CutDuration(EngineException error) =>
        error.Code == DevyatErrorCodes.NeedsCut ? Number(error, "duration_s") : null;

    internal static double Number(EngineException error, string key) =>
        error.Details[key] is JsonValue value && value.GetValueKind() == JsonValueKind.Number
            && double.TryParse(value.ToJsonString(), System.Globalization.NumberStyles.Float,
                System.Globalization.CultureInfo.InvariantCulture, out var number) ? number : 0;
}
