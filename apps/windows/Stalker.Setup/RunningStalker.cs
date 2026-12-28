using System.ComponentModel;
using System.Diagnostics;
using System.Text.Json;
using Nu9ve.Engine;
using Stalker.Core;

namespace Stalker.Setup;

/// <summary>
/// El Stalker instalado que está abierto, y si algún Stalker graba. Windows no actualiza un paquete en uso, y cerrarlo a
/// la fuerza cortaría una grabación: aquí se le pide que se cierre como lo hace Windows al apagar, y nunca mientras graba.
/// </summary>
static class RunningStalker
{
    /// <summary>La clase de la ventana oculta de la app (Stalker/Platform/MessageWindow.cs), donde escucha el fin de la sesión.</summary>
    const string MessageClass = "stalker.messages";
    const string App = "Stalker.exe";
    const string Recording = "Stalker empezó a grabar. No lo cierro: detén la grabación y vuelve a intentar.";
    const int LargestSignal = 64 * 1024;

    static readonly string? signal = SignalFile();

    /// <summary>Los procesos del paquete instalado: la app, su motor, y el motor que haya abierto otra app.</summary>
    public static List<RunningProcess> Processes() =>
        SetupNative.Processes(path => path.Contains($@"\WindowsApps\{StalkerSetup.Identity}_", StringComparison.OrdinalIgnoreCase));

    public static bool IsApp(RunningProcess process) => Path.GetFileName(process.Path).Equals(App, StringComparison.OrdinalIgnoreCase);

    /// <summary>
    /// La señal de grabación de la suite (nu9ve-recording-v1), de cualquier Stalker, instalado o de la consola: existe
    /// mientras prepara, graba o guarda, y vale sólo si el proceso que la escribió sigue abierto.
    /// </summary>
    public static bool IsRecording()
    {
        if (signal is null) return false;
        try
        {
            using var file = new FileStream(signal, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            if (file.Length > LargestSignal) return false;
            using var document = JsonDocument.Parse(file);
            var record = document.RootElement;
            return record.GetProperty("state").GetString() is "preparing" or "recording" or "finalizing"
                && SetupNative.StartTime(record.GetProperty("pid").GetUInt32()) is { } start
                && EngineRegistryRecord.FileTimeToUnixMicroseconds(start) == record.GetProperty("process_start_us").GetUInt64();
        }
        catch (Exception error) when (error is FileNotFoundException or DirectoryNotFoundException) { return false; }
        // Alguien la está escribiendo: por si acaso, graba. Se vuelve a mirar enseguida.
        catch (Exception error) when (error is IOException or UnauthorizedAccessException) { return true; }
        catch (Exception error) when (error is JsonException or KeyNotFoundException or InvalidOperationException or FormatException) { return false; }
    }

    /// <summary>Cierra la app con calma y espera. Null cuando ya no está; si no, por qué. Tarda: fuera del hilo de la ventana.</summary>
    public static string? Close(RunningProcess app)
    {
        if (IsRecording()) return Recording;
        var window = SetupNative.FindWindow(MessageClass, app.Id);
        if (window == 0) return "No pude pedirle a Stalker que se cierre. Elige Salir en su ícono, junto al reloj.";
        var engines = Processes().Where(process => process.Parent == app.Id).Select(process => process.Id).ToArray();

        if (SetupNative.Send(window, SetupNative.WM_QUERYENDSESSION, 0, SetupNative.ENDSESSION_CLOSEAPP, TimeSpan.FromSeconds(5)) is not { } agrees)
            return "Stalker no responde. Elige Salir en su ícono, junto al reloj, y vuelve a intentar.";
        // Tiene algo por guardar, como una nota de voz: lo guarda y se cierra solo.
        if (agrees == 0)
            return WaitUntilGone([app.Id, .. engines], TimeSpan.FromMinutes(2)) ? null : "Stalker sigue guardando. Espera a que termine y vuelve a intentar.";
        if (IsRecording())
        {
            SetupNative.Send(window, SetupNative.WM_ENDSESSION, 0, SetupNative.ENDSESSION_CLOSEAPP, TimeSpan.FromSeconds(5));
            return Recording;
        }

        // El motor guarda y sale; la app se queda, porque al apagar es Windows quien la termina. Aquí nos toca a nosotros,
        // y sólo cuando su motor ya no está: al irse la app se lo llevaría.
        SetupNative.Send(window, SetupNative.WM_ENDSESSION, 1, SetupNative.ENDSESSION_CLOSEAPP, TimeSpan.FromSeconds(10));
        if (!WaitUntilGone(engines, TimeSpan.FromSeconds(15)))
        {
            SetupNative.Send(window, SetupNative.WM_ENDSESSION, 0, SetupNative.ENDSESSION_CLOSEAPP, TimeSpan.FromSeconds(5));
            return "El motor de Stalker sigue trabajando. Elige Salir en su ícono, junto al reloj, y vuelve a intentar.";
        }
        if (!Processes().Any(process => process.Id == app.Id && IsApp(process))) return null;
        try
        {
            using var process = Process.GetProcessById((int)app.Id);
            process.Kill();
            process.WaitForExit(TimeSpan.FromSeconds(5));
        }
        catch (Exception error) when (error is ArgumentException or InvalidOperationException) { } // Ya se fue.
        catch (Win32Exception) { return "Windows no me dejó cerrar Stalker. Elige Salir en su ícono, junto al reloj."; }
        return WaitUntilGone([app.Id], TimeSpan.FromSeconds(5)) ? null : "Stalker no se cerró. Elige Salir en su ícono, junto al reloj.";
    }

    static bool WaitUntilGone(uint[] processes, TimeSpan limit)
    {
        var watch = Stopwatch.StartNew();
        while (Processes().Any(process => processes.Contains(process.Id)))
        {
            if (watch.Elapsed > limit) return false;
            Thread.Sleep(200);
        }
        return true;
    }

    static string? SignalFile()
    {
        try { return StalkerPaths.Current().Suite.Recording is { } folder ? Path.Combine(folder, "stalker.json") : null; }
        catch (StalkerPathsException) { return null; }
    }
}
