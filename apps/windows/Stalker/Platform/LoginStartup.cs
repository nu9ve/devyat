using Microsoft.Win32;
using Microsoft.Windows.AppLifecycle;
using Nu9ve.WinUI;
using System.Runtime.InteropServices;
using StartupTask = Windows.ApplicationModel.StartupTask;
using StartupTaskState = Windows.ApplicationModel.StartupTaskState;

namespace Stalker.Platform;

/// <summary>What Configuración › Inicio shows of «Abrir Stalker al iniciar sesión».</summary>
public enum LoginStartupState
{
    Off,
    On,
    /// <summary>Turned off in Windows (Configuración › Aplicaciones › Inicio, or the Administrador de tareas): only there it comes back.</summary>
    DisabledByUser,
    /// <summary>A policy decides; the switch shows it and does not move.</summary>
    ByPolicy,
    /// <summary>QA, or Windows does not say.</summary>
    Unavailable,
}

/// <summary>
/// Stalker at login, only its icon (windows-app-v1 §8). With a package it is its startup task, declared disabled; without
/// one, a value of the person's <c>Run</c> key that starts this executable with <see cref="Flag"/>. What the person turned
/// off in Windows is theirs: it is read, and never written.
/// </summary>
/// <remarks>origen: nüün native/windows/Nuun/Platform/LoginStartup.cs.</remarks>
public static class LoginStartup
{
    /// <summary>The MSIX has to declare it with this name.</summary>
    public const string TaskId = "StalkerStartup";
    public const string Flag = "--background";
    const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
    const string ApprovedKey = @"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const string ValueName = "Stalker";

    static bool? startedAtLogin;

    /// <summary>The login started this process, not a person: nothing opens.</summary>
    public static bool StartedAtLogin => startedAtLogin ??= Detect();

    static bool Detect()
    {
        if (Environment.GetCommandLineArgs().Contains(Flag)) return true;
        try { return AppInstance.GetCurrent().GetActivatedEventArgs()?.Kind == ExtendedActivationKind.StartupTask; }
        catch (Exception error) when (error is COMException or InvalidOperationException) { return false; }
    }

    public static async Task<LoginStartupState> StateAsync()
    {
        if (Storage.IsQa) return LoginStartupState.Unavailable;
        if (!ProtocolRegistration.IsPackaged) return Try(RunState);
        try { return Of((await StartupTask.GetAsync(TaskId)).State); }
        catch (Exception error) when (error is COMException or ArgumentException or InvalidOperationException) { return Failed(error); }
    }

    /// <summary>Turns it on or off, and says how it ended: an «off» of the person or of a policy wins.</summary>
    public static async Task<LoginStartupState> SetAsync(bool on)
    {
        if (Storage.IsQa) return LoginStartupState.Unavailable;
        if (!ProtocolRegistration.IsPackaged) return Try(() => SetRun(on));
        try
        {
            var task = await StartupTask.GetAsync(TaskId);
            if (on) return Of(task.State == StartupTaskState.Disabled ? await task.RequestEnableAsync() : task.State);
            if (task.State == StartupTaskState.Enabled) task.Disable();
            return Of(task.State);
        }
        catch (Exception error) when (error is COMException or ArgumentException or InvalidOperationException) { return Failed(error); }
    }

    static LoginStartupState Of(StartupTaskState state) => state switch
    {
        StartupTaskState.Enabled => LoginStartupState.On,
        StartupTaskState.DisabledByUser => LoginStartupState.DisabledByUser,
        StartupTaskState.DisabledByPolicy or StartupTaskState.EnabledByPolicy => LoginStartupState.ByPolicy,
        _ => LoginStartupState.Off,
    };

    static LoginStartupState Failed(Exception error)
    {
        Storage.Write("last-startup-error.txt", $"{DateTimeOffset.UtcNow:O}\n{error}\n");
        return LoginStartupState.Unavailable;
    }

    // Without a package

    static string? Command => Environment.ProcessPath is { Length: > 0 } executable ? $"\"{executable}\" {Flag}" : null;

    static LoginStartupState Try(Func<LoginStartupState> action)
    {
        try { return action(); }
        catch (Exception error) when (error is UnauthorizedAccessException or IOException or System.Security.SecurityException) { return Failed(error); }
    }

    static LoginStartupState RunState()
    {
        using var run = Registry.CurrentUser.OpenSubKey(RunKey);
        if (run?.GetValue(ValueName) is not string current || current != Command) return LoginStartupState.Off;
        return IsOffInWindows() ? LoginStartupState.DisabledByUser : LoginStartupState.On;
    }

    static LoginStartupState SetRun(bool on)
    {
        if (Command is not { } command) return LoginStartupState.Unavailable;
        using var run = Registry.CurrentUser.CreateSubKey(RunKey);
        if (on)
        {
            run.SetValue(ValueName, command, RegistryValueKind.String);
            return IsOffInWindows() ? LoginStartupState.DisabledByUser : LoginStartupState.On;
        }
        // Only a copy of Stalker: a value of the same name of another program stays.
        if (run.GetValue(ValueName) is string current && ProtocolRegistration.OpensStalker(current)) run.DeleteValue(ValueName, throwOnMissingValue: false);
        return LoginStartupState.Off;
    }

    /// <summary>The Administrador de tareas keeps its own «off» for each value: the first byte is odd.</summary>
    static bool IsOffInWindows()
    {
        using var approved = Registry.CurrentUser.OpenSubKey(ApprovedKey);
        return approved?.GetValue(ValueName) is byte[] { Length: > 0 } flags && (flags[0] & 1) == 1;
    }
}
