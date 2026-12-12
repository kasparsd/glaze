using Glaze.App.Flyout;
using Glaze.App.Native;
using Glaze.App.Settings;
using Glaze.App.Setup;
using Glaze.Core;
using Microsoft.UI.Xaml;
using Windows.Graphics;

namespace Glaze.App;

public partial class App : Application
{
    public static Cli Options { get; private set; } = Cli.Parse([]);
    public static AppStatus Status { get; private set; } = AppStatus.ForFixture("backed-up");

    FlyoutWindow? _flyout;       // created hidden and never closed: it keeps the process alive, like the tray icon
    TrayIcon? _tray;
    ContextMenuHost? _menu;
    SettingsWindow? _settings;
    SetupWindow? _setup;

    public App() => InitializeComponent();

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        Options = Cli.Parse([.. Environment.GetCommandLineArgs().Skip(1)]);
        Status = AppStatus.ForFixture(Options.Fixture);

        _tray = new TrayIcon(Tooltip(), IconFactory.Create(Status.Tone, 32));
        _flyout = new FlyoutWindow(Status, Options, OpenSettings, ExitApp);
        _menu = new ContextMenuHost(Status, Options, OpenSettings, ExitApp);
        _tray.Select += _ => ToggleFlyout();
        _tray.ContextMenu += p => _menu.Show(p);

        switch (Options.Open)
        {
            case OpenTarget.Flyout: ShowFlyoutAtIcon(); break;
            case OpenTarget.Menu: _menu.Show(IconPoint()); break;
            case OpenTarget.Settings: OpenSettings(); break;
            case OpenTarget.Setup: OpenSetup(); break;
        }
    }

    string Tooltip() => $"Glaze: {Status.Headline}";

    RectInt32 IconRect()
    {
        var found = _tray!.TryGetRect(out var r);
        Diag.Log($"tray icon rect found={found} {r.X},{r.Y} {r.Width}x{r.Height}");
        return found ? r : Placement.CursorRect();
    }

    PointInt32 IconPoint()
    {
        var r = IconRect();
        return new PointInt32(r.X + r.Width / 2, r.Y + r.Height / 2);
    }

    void ToggleFlyout()
    {
        if (_flyout!.IsOpen) _flyout.Dismiss();
        else if (!_flyout.JustClosed) ShowFlyoutAtIcon();
    }

    void ShowFlyoutAtIcon() => _flyout!.Open(IconRect());

    void OpenSettings()
    {
        _flyout?.Dismiss();
        if (_settings is null)
        {
            _settings = new SettingsWindow(Status, Options);
            _settings.Closed += (_, _) => _settings = null;
        }
        _settings.Activate();
    }

    /// <summary>The setup window, on one of the named setup fixtures (--setup). Not wired to the engine yet.</summary>
    void OpenSetup()
    {
        _flyout?.Dismiss();
        if (_setup is null)
        {
            _setup = new SetupWindow(new SetupSession(SetupFixtures.Get(Options.Setup)), Options);
            _setup.Closed += (_, _) => _setup = null;
        }
        _setup.Activate();
    }

    void ExitApp()
    {
        _tray?.Dispose();
        Environment.Exit(0);
    }
}
