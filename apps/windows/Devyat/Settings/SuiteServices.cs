using System.Runtime.CompilerServices;
using Nu9ve.Account;
using Nu9ve.Agent;
using Nu9ve.WinUI;

namespace Devyat.Settings;

/// <summary>
/// The suite's account and the offer of its agent, one of each for the app. Neither is in <see cref="AppServices"/>, so
/// they are made here the first time somebody asks for them.
/// </summary>
sealed class SuiteServices
{
    /// <summary>The agent an app carries beside it (nu9ve-agent-v1 §3).</summary>
    const string AgentFileName = "nu9ve.exe";

    static readonly ConditionalWeakTable<AppServices, SuiteServices> made = new();

    public static SuiteServices Of(AppServices services) => made.GetValue(services, app => new SuiteServices(app));

    SuiteServices(AppServices services)
    {
        var paths = services.Paths;
        IAgentLink? link = !SuiteAccountStore.MayShow(paths.IsQa) ? null
            : paths.Suite.Engines is { } engines ? new AgentLink(engines) : AgentLink.Standard();
        Account = new SuiteAccountStore(link is null ? null : new AccountClient(link));

        var binary = Path.Combine(AppContext.BaseDirectory, AgentFileName);
        // A QA run without folders of its own for the agent would reach the person's.
        if (!File.Exists(binary) || (paths.IsQa && paths.Suite.Agent is null)) return;
        var environment = paths.Suite.Agent is { } folder ? new Dictionary<string, string> { ["NU9VE_AGENT_DIR"] = folder } : null;
        runner = AgentProcess.Runner(binary, environment);
        Offer = new AgentOffer("devyat", runner,
            // Not Cuenta: the agent devyat carries has no account module.
            new AgentOfferText("devyat", "Configuración › Controles y Luces."),
            AgentOfferMemory.InFile(Path.Combine(Storage.Root, "agent-offer.txt")));
    }

    public SuiteAccountStore Account { get; }
    /// <summary>Null when the app does not carry the agent.</summary>
    public AgentOffer? Offer { get; }

    readonly AgentRunner? runner;
    bool isStarted;

    /// <summary>The version of the agent that is installed and of the one devyat carries; null what is not known.</summary>
    public async Task<(string? Installed, string? Carried)> VersionsAsync()
    {
        if (runner is null) return default;
        try
        {
            var said = System.Text.Json.Nodes.JsonNode.Parse((await runner(["agent", "state"])).Stdout);
            return ((string?)said?["installed"]?["version"], (string?)said?["bundled"]?["version"]);
        }
        catch (Exception error) when (error is AgentCommandException or System.Text.Json.JsonException or InvalidOperationException) { return default; }
    }

    /// <summary>Once in each run of the app: an older agent is replaced by the one devyat carries, and without any the sheet offers it. Installing one always waits for the person.</summary>
    public async void Start()
    {
        if (isStarted || Offer is null) return;
        isStarted = true;
        await Offer.StartAsync();
    }
}
