using Glaze.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Windows.System;

namespace Glaze.App.Setup;

/// <summary>
/// The last step. Windows puts a new notification-area icon in the overflow (^), hidden: this explains
/// how to pin it, opens the Settings page for it, and offers to start Glaze when the person signs in.
/// The service backs up either way; only the tray icon depends on that toggle.
/// </summary>
public sealed partial class KeepInViewPage : Page, ISetupPage
{
    SetupSession _session = null!;
    bool _refreshing;

    public KeepInViewPage() => InitializeComponent();

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        _session = (SetupSession)e.Parameter;
        HowCard.Header = SetupText.KeepHowTitle;
        HowCard.Description = SetupText.KeepHow;
        TaskbarCard.Header = SetupText.KeepSettingsTitle;
        TaskbarCard.Description = SetupText.KeepSettingsDetail;
        OpenSettings.Content = SetupText.KeepOpenSettings;
        StartCard.Header = SetupText.StartAtSignInTitle;
        StartCard.Description = SetupText.StartAtSignInDetail;
        AutomationProperties.SetName(StartToggle, SetupText.StartAtSignInName);
        Refresh(_session.State);
        Loaded += (_, _) => OpenSettings.Focus(FocusState.Programmatic);
    }

    public void Refresh(SetupState s)
    {
        _refreshing = true;
        Started.Text = SetupContent.StartedLine(s);
        StartToggle.IsOn = s.StartAtSignIn;
        _refreshing = false;
    }

    void OnToggled(object sender, RoutedEventArgs e)
    {
        if (!_refreshing) _session.SetStartAtSignIn(StartToggle.IsOn);
    }

    async void OnOpenSettings(object sender, RoutedEventArgs e)
    {
        try { await Launcher.LaunchUriAsync(new Uri(SetupText.TaskbarSettingsUri)); }
        catch (Exception ex) { Diag.Log($"open taskbar settings: {ex.Message}"); }
    }
}
