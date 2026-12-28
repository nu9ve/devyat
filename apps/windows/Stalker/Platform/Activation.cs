using Microsoft.Windows.AppLifecycle;
using Microsoft.Windows.AppNotifications;
using Stalker.Core;
using Windows.ApplicationModel.Activation;

namespace Stalker.Platform;

/// <summary>What brought Stalker here. Every arrival only shows something: none records, writes nor stops.</summary>
public abstract record Arrival
{
    /// <summary>Opened by hand, or with a flag it does not know.</summary>
    public sealed record Plain : Arrival;
    /// <summary>With the session of the person: only the icon.</summary>
    public sealed record AtLogin : Arrival;
    /// <summary>
    /// <c>--background</c>, as the suite's agent opens it to hand it an action, or a link that names nothing: only the icon too.
    /// </summary>
    public sealed record Background : Arrival;
    public sealed record Panel : Arrival;
    /// <summary>A page of Configuración: `--page` or <c>stalker://</c>.</summary>
    public sealed record Page(string Key) : Arrival;
    /// <summary>A click on a notice, with its target as it came: <see cref="SessionNotices.Folder"/> checks it.</summary>
    public sealed record Notice(string? Target) : Arrival;
}

/// <summary>Reads an activation, of this process or of another that Program redirected here.</summary>
public static class Activation
{
    public static Arrival Read(AppActivationArguments? activation, IReadOnlyList<string> arguments) => activation?.Data switch
    {
        IProtocolActivatedEventArgs link => Links.Page(link.Uri?.OriginalString) is { } page ? new Arrival.Page(page.Key) : new Arrival.Background(),
        AppNotificationActivatedEventArgs notice => new Arrival.Notice(Notifier.TargetOf(notice.Arguments)),
        _ when activation?.Kind == ExtendedActivationKind.StartupTask => new Arrival.AtLogin(),
        // Without a package a link and the flags come in the command line, of the other process when it was redirected.
        ILaunchActivatedEventArgs { Arguments: { Length: > 0 } line } => Of(Split(line)),
        _ => Of(arguments),
    };

    static Arrival Of(IReadOnlyList<string> arguments)
    {
        if (Links.FromArguments(arguments) is { } linked) return new Arrival.Page(linked.Key);
        if (arguments.Any(one => one.StartsWith(Links.Scheme + ":", StringComparison.OrdinalIgnoreCase))) return new Arrival.Background();
        if (Value(arguments, "--page") is { } key) return SettingsPages.Find(key) is { } page ? new Arrival.Page(page.Key) : new Arrival.Plain();
        if (arguments.Contains("--panel")) return new Arrival.Panel();
        return arguments.Contains(LoginStartup.Flag) ? new Arrival.Background() : new Arrival.Plain();
    }

    public static string? Value(IReadOnlyList<string> arguments, string name)
    {
        for (var index = 0; index + 1 < arguments.Count; index++)
            if (arguments[index] == name) return arguments[index + 1];
        return null;
    }

    /// <summary>A command line in its parts; quotes keep the spaces of a path.</summary>
    static List<string> Split(string line)
    {
        var parts = new List<string>();
        var part = new System.Text.StringBuilder();
        var isQuoted = false;
        foreach (var letter in line + " ")
        {
            if (letter == '"') isQuoted = !isQuoted;
            else if (letter == ' ' && !isQuoted)
            {
                if (part.Length > 0) parts.Add(part.ToString());
                part.Clear();
            }
            else part.Append(letter);
        }
        return parts;
    }
}
