using Microsoft.UI.Xaml;
using Nu9ve.WinUI.Account;

namespace Stalker.Settings.Pages;

/// <summary>Cuenta: the suite's own page, with the offer of the agent when Stalker carries it. It reads everything as it appears.</summary>
public sealed class AccountPage : ISettingsPageView
{
    public AccountPage(AppServices services)
    {
        var suite = SuiteServices.Of(services);
        Root = new AccountView(suite.Account, suite.Offer);
    }

    public FrameworkElement Root { get; }

    public void Shown() { }
    public void Hidden() { }
}
