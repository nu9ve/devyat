using Stalker.Core;
using Stalker.Settings.Pages;

namespace Stalker.Settings;

/// <summary>
/// The page of each key of <see cref="SettingsPages"/>. A page is made when it is first opened; to add one, write its file
/// in <c>Pages/</c> and put it here.
/// </summary>
public static class PageRegistry
{
    public static Dictionary<string, Func<AppServices, ISettingsPageView>> Pages { get; } = new()
    {
        ["recording"] = services => new RecordingPage(services),
        ["audio"] = services => new AudioPage(services),
        ["input"] = services => new InputPage(services),
        ["video"] = services => new VideoPage(services),
        ["notes"] = services => new NotesPage(services),
        ["camera"] = services => new CameraPage(services),
        ["scene"] = services => new ScenePage(services),
        ["lights"] = services => new LightsPage(services),
        ["controls"] = services => new ControlsPage(services),
        ["samples"] = services => new SamplesPage(services),
        ["storage"] = services => new StoragePage(services),
        ["startup"] = services => new StartupPage(services),
        ["appearance"] = services => new AppearancePage(services),
        ["account"] = services => new AccountPage(services),
    };

    /// <summary>
    /// The pages in view now: Luces needs lights, and Cuenta an agent that has the account.
    /// </summary>
    public static IReadOnlyList<SettingsPage> Visible(AppServices services) => SettingsPages.All.Where(page => page.Key switch
    {
        "lights" => services.State.Lights.Available,
        "account" => SuiteServices.Of(services).Account.IsAvailable,
        _ => Pages.ContainsKey(page.Key),
    }).ToArray();
}
