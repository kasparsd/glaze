namespace Glaze.App;

public enum OpenTarget { None, Flyout, Settings, Menu, Setup }

/// <summary>
/// Glaze.App.exe --fixture &lt;name&gt; [--open flyout|settings|menu|setup] [--theme light|dark] [--pane &lt;id&gt;] [--setup &lt;name&gt;]
/// Testing aids until the app reads real status. Panes: general, performance, activity, restore, updates, license, backup[:n].
/// </summary>
public sealed record Cli(string Fixture, OpenTarget Open, string? Theme, string Pane, bool InfoBars, bool KeepOpen)
{
    /// <summary>--update &lt;name&gt;: the Updates pane's scenario (UpdateLicenseFixtures.UpdateNames). --pane updates.</summary>
    public string Update { get; init; } = "idle";

    /// <summary>--license &lt;name&gt;: the License pane's scenario (UpdateLicenseFixtures.LicenseNames). --pane license.</summary>
    public string License { get; init; } = "unregistered";

    /// <summary>--setup &lt;name&gt;: the setup window's state (SetupFixtures.Names). --open setup.</summary>
    public string Setup { get; init; } = "welcome";

    public static Cli Parse(string[] args)
    {
        string fixture = "backed-up", pane = "general";
        string? theme = null;
        var open = OpenTarget.None;
        bool infoBars = false, keepOpen = false;
        string update = "idle", license = "unregistered", setup = "welcome";
        for (var i = 0; i < args.Length; i++)
        {
            string Next() => i + 1 < args.Length ? args[++i] : throw new ArgumentException($"{args[i]} needs a value");
            switch (args[i])
            {
                case "--fixture": fixture = Next(); break;
                case "--open": open = Enum.Parse<OpenTarget>(Next(), ignoreCase: true); break;
                case "--theme": theme = Next(); break;
                case "--pane": pane = Next(); break;
                case "--update": update = Next(); break;
                case "--license": license = Next(); break;
                case "--setup": setup = Next(); break;
                case "--infobars": infoBars = true; break;      // experiment: problems as InfoBar
                case "--keep-open": keepOpen = true; break;     // flyout doesn't close when it loses focus (screenshots)
            }
        }
        return new Cli(fixture, open, theme, pane, infoBars, keepOpen) { Update = update, License = license, Setup = setup };
    }
}
