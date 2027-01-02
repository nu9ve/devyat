using Devyat.Core;

namespace Devyat.Settings;

/// <summary>The ways out of what stopped a recording, the main one first: the panel and Configuración put them next to the error.</summary>
static class RecordingRemedies
{
    public static IReadOnlyList<(string Title, Action Run)> Of(AppServices services) => services.State.Obstacle switch
    {
        RecordingObstacles.MicrophoneBlocked =>
        [
            ("Abrir Configuración de Windows", () => _ = Windows.System.Launcher.LaunchUriAsync(DeviceAccess.MicrophoneSettings)),
            WithoutVoice(services),
        ],
        RecordingObstacles.MicrophoneMissing => [("Usar el del sistema", () => PresetEditor.Of(services).Edit(preset => preset with { MicrophoneId = null }))],
        RecordingObstacles.NoMicrophone => [WithoutVoice(services)],
        // The window is chosen right above.
        _ => [],
    };

    static (string, Action) WithoutVoice(AppServices services) => ("Grabar sin voz", () =>
    {
        PresetEditor.Of(services).Edit(preset => preset with { MicrophoneEnabled = false });
        services.Shell.TogglePrimary(ActionSources.Panel);
    });
}
