using Glaze.App.Native;
using Glaze.Core;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;
using WinRT.Interop;

namespace Glaze.App.Flyout;

/// <summary>
/// The tray icon's right-click menu: a WinUI <see cref="MenuFlyout"/>. A MenuFlyout needs an element
/// in a window to open from, and its popup is a window of its own, so it can sit outside that window.
/// This host is a 1 px, fully transparent, borderless window put at the click; the menu opens from it
/// and the host hides when the menu closes. Same Fluent menu (rounded corners, acrylic, keyboard,
/// light dismiss) as any in-app menu. Guidance:
/// https://learn.microsoft.com/en-us/windows/win32/uxguide/winenv-notification
/// </summary>
internal sealed class ContextMenuHost : Window
{
    readonly Grid _root = new();
    readonly MenuFlyout _menu = new();
    readonly HWND _hwnd;

    public ContextMenuHost(AppStatus status, Cli cli, Action openSettings, Action exit)
    {
        Content = _root;
        _hwnd = new HWND(WindowNative.GetWindowHandle(this));
        AppWindow.SetPresenter(OverlappedPresenter.CreateForContextMenu());
        AppWindow.IsShownInSwitchers = false;
        // The host only gives the menu something to open from; Windows won't make it smaller than its
        // minimum size, so make it fully transparent (layered, alpha 0). The menu popup is a window of its own.
        var ex = PInvoke.GetWindowLongPtr(_hwnd, WINDOW_LONG_PTR_INDEX.GWL_EXSTYLE);
        PInvoke.SetWindowLongPtr(_hwnd, WINDOW_LONG_PTR_INDEX.GWL_EXSTYLE, ex | (nint)(WINDOW_EX_STYLE.WS_EX_LAYERED | WINDOW_EX_STYLE.WS_EX_TRANSPARENT | WINDOW_EX_STYLE.WS_EX_TOOLWINDOW));
        PInvoke.SetLayeredWindowAttributes(_hwnd, default, 0, LAYERED_WINDOW_ATTRIBUTES_FLAGS.LWA_ALPHA);
        if (cli.Theme is "light" or "dark")
            _root.RequestedTheme = cli.Theme == "dark" ? ElementTheme.Dark : ElementTheme.Light;

        void Add(string text, string glyph, Action run, bool enabled = true)
        {
            var item = new MenuFlyoutItem { Text = text, IsEnabled = enabled, Icon = new FontIcon { Glyph = glyph } };
            item.Click += (_, _) => run();
            _menu.Items.Add(item);
        }

        if (status.Primary != PrimaryAction.None) Add(status.PrimaryLabel, status.PrimaryGlyph, () => { }, !status.IsWorking);
        if (status.ShowsPause || status.IsPaused) Add(status.PauseLabel, status.PauseGlyph, () => { });
        Add(Strings.RestoreFiles, "", () => { }, status.CanRestore);
        _menu.Items.Add(new MenuFlyoutSeparator());
        Add(Strings.Settings, "", openSettings);
        Add(Strings.ExitGlaze, "", exit);
        _menu.Opened += (_, _) => Diag.Log("menu opened");
        _menu.Closed += (_, _) => { Diag.Log("menu closed"); AppWindow.Hide(); };
        Activated += (_, e) => Diag.Log($"menu host activation {e.WindowActivationState}");
    }

    /// <summary>Open the menu with its corner at the click (screen pixels).</summary>
    public void Show(PointInt32 at)
    {
        Diag.Log($"menu show at {at.X},{at.Y}");
        AppWindow.MoveAndResize(new RectInt32(at.X, at.Y, 1, 1));
        AppWindow.Show();
        PInvoke.SetForegroundWindow(_hwnd);
        // The first time, the content isn't in the window yet: open the menu once it is.
        if (_root.IsLoaded) ShowMenu();
        else _root.Loaded += OnLoaded;
    }

    void OnLoaded(object sender, RoutedEventArgs e)
    {
        _root.Loaded -= OnLoaded;
        ShowMenu();
    }

    void ShowMenu()
    {
        _menu.ShowAt(_root, new FlyoutShowOptions { Placement = FlyoutPlacementMode.TopEdgeAlignedLeft, ShowMode = FlyoutShowMode.Standard });
    }
}
