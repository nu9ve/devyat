using System.Text.Json;
using System.Text.Json.Nodes;
using Nu9ve.Engine;

namespace Stalker.Core;

/// <summary>The codes of Stalker's engine that the app acts on, besides those of <see cref="EngineErrorCodes"/>.</summary>
public static class StalkerErrorCodes
{
    /// <summary>There is little space: ask, and record again confirming it (<see cref="LowSpace"/>).</summary>
    public const string LowSpace = "low_space";
    /// <summary>A long file needs a cut, with its <c>duration_s</c>.</summary>
    public const string NeedsCut = "needs_cut";
}

/// <summary>What <see cref="StalkerErrorCodes.LowSpace"/> says.</summary>
public sealed record LowSpace(long AvailableBytes, double EstimatedMinutes)
{
    /// <summary>Null when the error is another one.</summary>
    public static LowSpace? From(EngineException error) => error.Code != StalkerErrorCodes.LowSpace ? null
        : new((long)StalkerErrors.Number(error, "available_bytes"), StalkerErrors.Number(error, "estimated_minutes"));
}

/// <summary>An engine's error in words for the person.</summary>
public static class StalkerErrors
{
    /// <summary>
    /// The engine's own message, already in Spanish; one of these for what this client or the protocol say, which is in
    /// English and for a developer.
    /// </summary>
    public static string Text(EngineException error) => error.Code switch
    {
        EngineErrorCodes.EngineMissing => "Falta el motor de Stalker (stalker-engine.exe). Vuelve a instalar la app.",
        EngineErrorCodes.StartupFailed => "El motor de Stalker se cerró al iniciar.",
        EngineErrorCodes.StartupTimeout => "El motor de Stalker no respondió al iniciar.",
        EngineErrorCodes.IncompatibleEngine or EngineErrorCodes.ProtocolVersion or EngineErrorCodes.UnknownMethod =>
            "El motor de Stalker es de otra versión. Cierra Stalker y vuelve a abrirlo; si sigue igual, instálalo de nuevo.",
        EngineErrorCodes.NotPorted => "Esto todavía no está en Stalker para Windows.",
        EngineErrorCodes.EngineBusy => "Stalker está ocupado. Intenta otra vez en un momento.",
        EngineErrorCodes.Timeout or EngineErrorCodes.ResponseTimeout => "El motor de Stalker tardó demasiado en responder.",
        EngineErrorCodes.ConnectionLost or EngineErrorCodes.EngineUnavailable => "Stalker perdió la conexión con su motor.",
        EngineErrorCodes.PeerUser or EngineErrorCodes.UnsafeEndpoint => "Otro programa responde en lugar del motor de Stalker.",
        EngineErrorCodes.InvalidResponse or EngineErrorCodes.ResponseTooLarge or EngineErrorCodes.InvalidRequest
            or EngineErrorCodes.RequestTooLarge => "Stalker y su motor no se entendieron.",
        _ => error.FromEngine && !string.IsNullOrWhiteSpace(error.Message) ? error.Message : "Algo falló en Stalker.",
    };

    /// <summary>Whether the engine is not there, instead of having refused something.</summary>
    public static bool IsDisconnection(EngineException error) => !error.FromEngine
        && error.Code is EngineErrorCodes.ConnectionLost or EngineErrorCodes.EngineUnavailable;

    /// <summary>The length of the file, from <see cref="StalkerErrorCodes.NeedsCut"/>; null in another error.</summary>
    public static double? CutDuration(EngineException error) =>
        error.Code == StalkerErrorCodes.NeedsCut ? Number(error, "duration_s") : null;

    internal static double Number(EngineException error, string key) =>
        error.Details[key] is JsonValue value && value.GetValueKind() == JsonValueKind.Number
            && double.TryParse(value.ToJsonString(), System.Globalization.NumberStyles.Float,
                System.Globalization.CultureInfo.InvariantCulture, out var number) ? number : 0;
}
