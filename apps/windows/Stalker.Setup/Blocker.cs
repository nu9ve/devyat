using System.Globalization;
using System.IO.Compression;
using Nu9ve.Stage;

namespace Stalker.Setup;

/// <summary>Lo que hay que resolver antes de instalar Stalker, en palabras.</summary>
static class Blocker
{
    /// <summary>Lo que Windows usa además del paquete extendido: los bloques que prepara y el registro.</summary>
    const long Margin = 256L * 1024 * 1024;

    static (string Package, long Bytes)? measured;

    /// <summary>
    /// Lo que pregunta <see cref="StageSpec.Before"/>. La ventana lo mira cada segundo, espera y sigue sola; con Stalker
    /// abierto ofrece cerrarlo. Con <c>--quiet</c> nadie contesta: un Stalker abierto se cierra con calma, y con cualquier
    /// otra cosa no se instala.
    /// </summary>
    public static StageWait? Wait(string package)
    {
        if (measured?.Package != package) measured = (package, Unpacked(package));
        return Find(measured.Value.Bytes);
    }

    // Siempre el mismo: dos esperas iguales son la misma página.
    static readonly StageWaitAct close = new("Cerrar Stalker", "Cerrando Stalker", "Guarda lo que tenga pendiente y se cierra.",
        () => RunningStalker.Processes().Find(RunningStalker.IsApp) is { } app ? RunningStalker.Close(app) : null) { Unattended = true };

    /// <summary>Lo primero que impide instalar, o null. Mira procesos y archivos: fuera del hilo de la ventana.</summary>
    static StageWait? Find(long unpacked)
    {
        if (RunningStalker.IsRecording())
            return new("Stalker está grabando", "No toco una grabación. Detenla cuando quieras: en cuanto termine de guardarse, sigo aquí mismo.")
                { Unattended = "No toco una grabación: detenla, espera a que se guarde y vuelve a intentar." };
        var running = RunningStalker.Processes();
        if (running.Exists(RunningStalker.IsApp))
            return new("Stalker está abierto", "Windows no lo actualiza mientras se usa. Lo cierro con calma: si tiene una nota por guardar, primero la guarda.")
                { Act = close, Unattended = "Se volvió a abrir. Elige Salir en su ícono, junto al reloj, y vuelve a intentar." };
        if (running.Count > 0)
            return new("Otra app usa Stalker",
                $"Sigue abierto {string.Join(", ", running.Select(process => Path.GetFileName(process.Path)).Distinct())}, que abrió otra app, como nüün o un agente. Ciérrala y sigo aquí mismo; yo no la cierro.")
                { Unattended = "Cierra la app que abrió stalker-engine.exe, como nüün o un agente, y vuelve a intentar." };
        if (Free() is { } free && free < unpacked + Margin)
        {
            var need = $"Stalker necesita {Size(Math.Ceiling(Tenths(unpacked + Margin)))} en el disco de Windows y quedan {Size(Math.Floor(Tenths(free)))}. Libera lo que falta";
            return new("Falta espacio", $"{need} y sigo aquí mismo.") { Unattended = $"{need} y vuelve a intentar." };
        }
        return null;
    }

    /// <summary>Lo que ocupa el paquete ya extendido; 0 cuando no se puede leer, y entonces lo dice Windows.</summary>
    static long Unpacked(string package)
    {
        try
        {
            // El que trae el Setup puede no estar afuera todavía: se lee desde dentro.
            using var file = StageSetup.OpenPackage(package);
            if (file is null) return 0;
            using var zip = new ZipArchive(file);
            return zip.Entries.Sum(entry => entry.Length);
        }
        catch (Exception error) when (error is IOException or InvalidDataException or UnauthorizedAccessException) { return 0; }
    }

    static long? Free()
    {
        try { return new DriveInfo(Path.GetPathRoot(Environment.SystemDirectory)!).AvailableFreeSpace; }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException) { return null; }
    }

    // En décimas de GB, para que el texto no cambie en cada mirada.
    static double Tenths(long bytes) => bytes / 1073741824.0 * 10;

    static string Size(double tenths) => string.Format(CultureInfo.GetCultureInfo("es-MX"), "{0:0.0} GB", tenths / 10);
}
