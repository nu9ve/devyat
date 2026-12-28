using Microsoft.Windows.AppNotifications;
using Microsoft.Windows.AppNotifications.Builder;
using Nu9ve.WinUI;
using Stalker.Core;
using System.Runtime.InteropServices;

namespace Stalker.Platform;

/// <summary>
/// The system notifications of Stalker (nu9ve-notifications-v1): a saved session, one that failed and the ones that were
/// cut. None while a window of Stalker is in front, 30 an hour and then held and counted; Windows decides the rest (No
/// molestar, and its own switch). They are mute: the end of a recording already sounds.
/// </summary>
/// <remarks>
/// Without a package <c>Register</c> declares it for this person, as nüün does. A click arrives here with Stalker open; with
/// it closed, it starts Stalker, which reads it from its activation. Nothing shows in QA.
/// </remarks>
public static class Notifier
{
    /// <summary>The target of a notice that opens the panel.</summary>
    public const string Panel = "panel";
    const int PerHour = 30;
    const string Argument = "target", Group = "sessions";
    static readonly Queue<DateTimeOffset> sent = new();
    static int held;
    static bool isRegistered;

    /// <param name="open">Receives the target of a click, in any thread.</param>
    public static void Install(Action<string?> open)
    {
        if (isRegistered || Storage.IsQa) return;
        try
        {
            AppNotificationManager.Default.NotificationInvoked += (_, click) => open(TargetOf(click.Arguments));
            AppNotificationManager.Default.Register();
            isRegistered = true;
        }
        catch (Exception error) when (error is COMException or InvalidOperationException or UnauthorizedAccessException) { Failed(error); }
    }

    /// <summary>When Stalker closes: a later click starts it again.</summary>
    public static void Uninstall()
    {
        if (!isRegistered) return;
        isRegistered = false;
        try { AppNotificationManager.Default.Unregister(); }
        catch (Exception error) when (error is COMException or InvalidOperationException) { Failed(error); }
    }

    public static void Show(SessionNotice notice) => Show(notice.Title, notice.Body, notice.Id);

    /// <summary>In the interface's thread. Another with the same target replaces it.</summary>
    /// <param name="body">Already clean: without paths, and short.</param>
    public static void Show(string title, string body, string target)
    {
        if (!isRegistered || Win32.AppInFront()) return;
        var now = DateTimeOffset.Now;
        while (sent.Count > 0 && now - sent.Peek() > TimeSpan.FromHours(1)) sent.Dequeue();
        if (sent.Count >= PerHour)
        {
            held++;
            return;
        }
        sent.Enqueue(now);
        try
        {
            var builder = new AppNotificationBuilder().AddArgument(Argument, target).AddText(title).AddText(body).MuteAudio();
            if (held > 0) builder.AddText(held == 1 ? "1 aviso más en la última hora." : $"{held} avisos más en la última hora.");
            held = 0;
            var notification = builder.BuildNotification();
            notification.Tag = Tag(target);
            notification.Group = Group;
            // §5: an old one says nothing useful any more.
            notification.Expiration = now + TimeSpan.FromHours(12);
            AppNotificationManager.Default.Show(notification);
        }
        catch (Exception error) when (error is COMException or InvalidOperationException or ArgumentException) { Failed(error); }
    }

    /// <summary>What a clicked notice carries; null when it carries nothing.</summary>
    public static string? TargetOf(IDictionary<string, string>? arguments) =>
        arguments is not null && arguments.TryGetValue(Argument, out var target) ? target : null;

    /// <summary>A tag has at most 64 characters, and a path can have more.</summary>
    static string Tag(string target) =>
        Convert.ToHexStringLower(System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(target)))[..32];

    static void Failed(Exception error) => Storage.Write("last-notification-error.txt", $"{DateTimeOffset.UtcNow:O}\n{error}\n");
}
