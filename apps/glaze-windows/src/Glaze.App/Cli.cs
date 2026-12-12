namespace Glaze.App;

public enum OpenTarget { None, Flyout, Settings, Menu }

/// <summary>
/// Glaze.App.exe --fixture &lt;name&gt; [--open flyout|settings|menu] [--theme light|dark] [--pane &lt;id&gt;]
/// Testing aids until the app reads real status. Panes: general, performance, activity, restore, backup[:n].
/// </summary>
public sealed record Cli(string Fixture, OpenTarget Open, string? Theme, string Pane, bool InfoBars, bool KeepOpen)
{
    public static Cli Parse(string[] args)
    {
        string fixture = "backed-up", pane = "general";
        string? theme = null;
        var open = OpenTarget.None;
        bool infoBars = false, keepOpen = false;
        for (var i = 0; i < args.Length; i++)
        {
            string Next() => i + 1 < args.Length ? args[++i] : throw new ArgumentException($"{args[i]} needs a value");
            switch (args[i])
            {
                case "--fixture": fixture = Next(); break;
                case "--open": open = Enum.Parse<OpenTarget>(Next(), ignoreCase: true); break;
                case "--theme": theme = Next(); break;
                case "--pane": pane = Next(); break;
                case "--infobars": infoBars = true; break;      // experiment: problems as InfoBar
                case "--keep-open": keepOpen = true; break;     // flyout doesn't close when it loses focus (screenshots)
            }
        }
        return new Cli(fixture, open, theme, pane, infoBars, keepOpen);
    }
}
