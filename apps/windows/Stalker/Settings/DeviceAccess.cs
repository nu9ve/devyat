using Microsoft.UI.Dispatching;
using Windows.Security.Authorization.AppCapabilityAccess;

namespace Stalker.Settings;

/// <summary>
/// Whether Windows lets Stalker use the microphone or the camera, and when the person changes it. It opens neither.
/// </summary>
sealed class DeviceAccess : IDisposable
{
    /// <summary>The capabilities of Windows, by their name.</summary>
    public const string Microphone = "microphone", Camera = "webcam";
    /// <summary>The pages of Windows with their switches.</summary>
    public static readonly Uri MicrophoneSettings = new("ms-settings:privacy-microphone"), CameraSettings = new("ms-settings:privacy-webcam");

    readonly AppCapability? capability;
    readonly DispatcherQueue dispatcher;
    readonly Action changed;

    /// <param name="name"><see cref="Microphone"/> or <see cref="Camera"/>.</param>
    /// <param name="changed">In the interface's thread.</param>
    public DeviceAccess(string name, DispatcherQueue dispatcher, Action changed)
    {
        this.dispatcher = dispatcher;
        this.changed = changed;
        try
        {
            capability = AppCapability.Create(name);
            capability.AccessChanged += OnChanged;
        }
        // Without the service there is nothing to say: opening the device tells.
        catch (Exception error) when (IsOfWindows(error)) { capability = null; }
        Look();
    }

    public bool IsBlocked { get; private set; }

    void OnChanged(AppCapability sender, AppCapabilityAccessChangedEventArgs e) => dispatcher.TryEnqueue(() =>
    {
        var before = IsBlocked;
        Look();
        if (IsBlocked != before) changed();
    });

    void Look()
    {
        try { IsBlocked = capability?.CheckAccess() is AppCapabilityAccessStatus.DeniedByUser or AppCapabilityAccessStatus.DeniedBySystem; }
        catch (Exception error) when (IsOfWindows(error)) { IsBlocked = false; }
    }

    public void Dispose()
    {
        if (capability is null) return;
        try { capability.AccessChanged -= OnChanged; }
        catch (Exception error) when (IsOfWindows(error)) { }
    }

    static bool IsOfWindows(Exception error) =>
        error is System.Runtime.InteropServices.COMException or UnauthorizedAccessException or InvalidOperationException or ArgumentException;
}
