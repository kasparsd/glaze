using Glaze.App.Native;
using Microsoft.UI;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Dwm;
using WinRT.Interop;

namespace Glaze.App.Flyout;

/// <summary>
/// The tray flyout. A notification-area icon has no standard flyout control, so this is a WinUI
/// window without a title bar (a context-menu presenter: no caption, no taskbar button, rounded
/// corners and shadow from DWM) that sits against the taskbar like Windows' own tray flyouts do,
/// with the system's flyout material (desktop acrylic) and only standard controls inside. It closes
/// when it loses focus or on Esc. Notification-area guidance:
/// https://learn.microsoft.com/en-us/windows/win32/uxguide/winenv-notification (AGENTS.md rule 6).
/// </summary>
public sealed partial class FlyoutWindow : Window
{
    const double WidthDip = 360;
    readonly AppStatus _status;
    readonly Cli _cli;
    readonly Action _openSettings, _exit;
    readonly HWND _hwnd;
    long _closedAt;
    bool _wasActive;
    double _placedHeightDip;
    RectInt32 _anchor;

    public FlyoutWindow(AppStatus status, Cli cli, Action openSettings, Action exit)
    {
        _status = status; _cli = cli; _openSettings = openSettings; _exit = exit;
        InitializeComponent();

        SystemBackdrop = new DesktopAcrylicBackdrop();
        _hwnd = new HWND(WindowNative.GetWindowHandle(this));
        var presenter = OverlappedPresenter.Create();
        presenter.SetBorderAndTitleBar(true, false);
        presenter.IsResizable = false;
        presenter.IsMaximizable = false;
        presenter.IsMinimizable = false;
        presenter.IsAlwaysOnTop = true;
        AppWindow.SetPresenter(presenter);
        AppWindow.IsShownInSwitchers = false;
        var round = DWM_WINDOW_CORNER_PREFERENCE.DWMWCP_ROUND;
        unsafe { var hr = PInvoke.DwmSetWindowAttribute(_hwnd, DWMWINDOWATTRIBUTE.DWMWA_WINDOW_CORNER_PREFERENCE, &round, sizeof(DWM_WINDOW_CORNER_PREFERENCE)); Diag.Log($"dwm corner hr={hr.Value:x}"); }

        if (_cli.Theme is "light" or "dark")
            Root.RequestedTheme = _cli.Theme == "dark" ? ElementTheme.Dark : ElementTheme.Light;
        Backups.ItemTemplate = (DataTemplate)Root.Resources[_cli.InfoBars ? "BackupBlockInfoBar" : "BackupBlock"];

        Bind();
        Activated += (_, e) =>
        {
            Diag.Log($"flyout activation {e.WindowActivationState}");
            if (e.WindowActivationState != WindowActivationState.Deactivated) _wasActive = true;
            // Light dismiss: only once the flyout has really been active, so a start-up race can't close it.
            else if (_wasActive && !_cli.KeepOpen) Dismiss();
        };
        Stack.SizeChanged += (_, _) => { if (IsOpen && Math.Abs(Stack.ActualHeight - _placedHeightDip) > 0.5) Place(); };
    }

    public static Visibility Show(string? text) => string.IsNullOrEmpty(text) ? Visibility.Collapsed : Visibility.Visible;

    public static Visibility ShowAny(IReadOnlyList<string> items) => items.Count > 0 ? Visibility.Visible : Visibility.Collapsed;

    public bool IsOpen => AppWindow.IsVisible;

    /// <summary>True just after the flyout closed because the user clicked the tray icon: that click must not reopen it.</summary>
    public bool JustClosed => Environment.TickCount64 - _closedAt < 300;

    void Bind()
    {
        var s = _status;
        ToneIcon.Glyph = s.ToneGlyph;
        ToneIcon.Foreground = (Brush)Root.Resources[s.Tone switch
        {
            Glaze.Core.Tone.Ok => "ToneOk", Glaze.Core.Tone.Working => "ToneWorking", Glaze.Core.Tone.Warning => "ToneWarning",
            Glaze.Core.Tone.Error => "ToneError", _ => "ToneNeutral",
        }];
        Headline.Text = s.Headline;
        Detail.Text = s.Detail ?? "";
        Detail.Visibility = Show(s.Detail);
        AutomationProperties.SetName(Header, s.Detail is null ? s.Headline : $"{s.Headline}. {s.Detail}");
        Backups.ItemsSource = s.Rows;
        BackupsSection.Visibility = s.Rows.Count > 0 ? Visibility.Visible : Visibility.Collapsed;

        PrimaryButton.Visibility = s.Primary == Glaze.Core.PrimaryAction.None ? Visibility.Collapsed : Visibility.Visible;
        PrimaryIcon.Glyph = s.PrimaryGlyph;
        PrimaryText.Text = s.PrimaryLabel;
        PrimaryButton.IsEnabled = !s.IsWorking;
        AutomationProperties.SetName(PrimaryButton, s.PrimaryLabel);

        PauseButton.Visibility = s.ShowsPause || s.IsPaused ? Visibility.Visible : Visibility.Collapsed;
        PauseIcon.Glyph = s.PauseGlyph;
        PauseText.Text = s.PauseLabel;
        AutomationProperties.SetName(PauseButton, s.PauseLabel);
        RestoreButton.IsEnabled = s.CanRestore;
        AutomationProperties.SetName(RestoreButton, "Restore files");
        AutomationProperties.SetName(SettingsButton, "Settings");
        AutomationProperties.SetName(ExitButton, "Exit Glaze");
    }

    /// <summary>Show the flyout beside the tray icon (screen pixels).</summary>
    public void Open(RectInt32 icon)
    {
        _anchor = icon;
        _wasActive = false;
        Place();
        AppWindow.Show();
        Activate();
        PInvoke.SetForegroundWindow(_hwnd);
        (_status.Primary == Glaze.Core.PrimaryAction.None ? SettingsButton : PrimaryButton.IsEnabled ? PrimaryButton : PauseButton)
            .Focus(FocusState.Programmatic);
    }

    /// <summary>Size to the content (at the fixed width, capped to the work area) and put it against the taskbar.</summary>
    void Place()
    {
        var (_, work, scale) = Placement.MonitorAt(_anchor);
        Stack.Measure(new Windows.Foundation.Size(WidthDip, double.PositiveInfinity));
        var heightDip = Stack.DesiredSize.Height;
        _placedHeightDip = heightDip;
        var w = (int)Math.Ceiling(WidthDip * scale);
        var h = Math.Min((int)Math.Ceiling(heightDip * scale), work.Height - (int)(24 * scale));
        var at = Placement.Flyout(_anchor, new SizeInt32(w, h));
        Diag.Log($"flyout anchor={_anchor.X},{_anchor.Y} {_anchor.Width}x{_anchor.Height} scale={scale} size={w}x{h} at={at.X},{at.Y}");
        // The visible frame is smaller than the window rectangle (DWM adds invisible resize borders):
        // grow the rectangle by the difference so the visible flyout is exactly where it was placed.
        var (l, t, r, b) = FrameInsets();
        AppWindow.MoveAndResize(new RectInt32(at.X - l, at.Y - t, w + l + r, h + t + b));
    }

    (int L, int T, int R, int B) FrameInsets()
    {
        if (!PInvoke.GetWindowRect(_hwnd, out var outer)) return default;
        RECT visible;
        unsafe { PInvoke.DwmGetWindowAttribute(_hwnd, DWMWINDOWATTRIBUTE.DWMWA_EXTENDED_FRAME_BOUNDS, &visible, (uint)sizeof(RECT)); }
        return (visible.left - outer.left, visible.top - outer.top, outer.right - visible.right, outer.bottom - visible.bottom);
    }

    public void Dismiss()
    {
        if (!AppWindow.IsVisible) return;
        _closedAt = Environment.TickCount64;
        AppWindow.Hide();
    }

    void OnEscape(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args) { Dismiss(); args.Handled = true; }
    void OnPrimary(object sender, RoutedEventArgs e) => Dismiss();   // no engine yet: the command is a no-op
    void OnPause(object sender, RoutedEventArgs e) => Dismiss();
    void OnRestore(object sender, RoutedEventArgs e) => Dismiss();
    void OnSettings(object sender, RoutedEventArgs e) { Dismiss(); _openSettings(); }
    void OnExit(object sender, RoutedEventArgs e) => _exit();
}
