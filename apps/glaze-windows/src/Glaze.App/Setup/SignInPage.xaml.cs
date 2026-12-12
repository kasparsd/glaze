using Glaze.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;

namespace Glaze.App.Setup;

/// <summary>Where the backup goes, and the sign-in for it: destination, then the fields that destination needs.</summary>
public sealed partial class SignInPage : Page, ISetupPage
{
    SetupSession _session = null!;
    bool _refreshing;

    public SignInPage() => InitializeComponent();

    StackPanel Choice(string title, string detail)
    {
        var p = new StackPanel();
        p.Children.Add(new TextBlock { Text = title });
        p.Children.Add(new TextBlock { Text = detail, Style = (Style)Resources["DetailText"] });
        return p;
    }

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        _session = (SetupSession)e.Parameter;
        var s = _session.State;
        var beside = !s.IsAdd && s.HasBackblazeApp;
        var bb = beside ? $"{SetupText.BackblazeDetail} {SetupText.BackblazeBesideDetail}" : SetupText.BackblazeDetail;
        BackblazeRadio.Content = Choice(SetupText.BackblazeTitle, bb);
        ServerRadio.Content = Choice(SetupText.GlazeServerTitle, SetupText.GlazeServerDetail);
        AutomationProperties.SetName(BackblazeRadio, $"{SetupText.BackblazeTitle}. {bb}");
        AutomationProperties.SetName(ServerRadio, $"{SetupText.GlazeServerTitle}. {SetupText.GlazeServerDetail}");
        ServerBox.PlaceholderText = SetupText.ServerPlaceholder;
        EmailBox.PlaceholderText = SetupText.EmailPlaceholder;
        Refresh(s);
        Loaded += (_, _) => (string.IsNullOrEmpty(_session.State.Email) ? (Control)EmailBox : PasswordBox).Focus(FocusState.Programmatic);
    }

    public void Refresh(SetupState s)
    {
        _refreshing = true;
        Destination.SelectedIndex = s.Choice == DestinationChoice.Backblaze ? 0 : 1;
        var server = s.Choice == DestinationChoice.GlazeServer;
        Link.Content = server ? SetupText.HowToSetUpServer : SetupText.AboutBackblaze;
        Link.NavigateUri = new Uri(server ? SetupText.HowToSetUpServerUrl : SetupText.AboutBackblazeUrl);
        ServerBox.Visibility = server ? Visibility.Visible : Visibility.Collapsed;
        if (ServerBox.Text != s.ServerUrl) ServerBox.Text = s.ServerUrl;
        if (EmailBox.Text != s.Email) EmailBox.Text = s.Email;
        if (PasswordBox.Password != s.Password) PasswordBox.Password = s.Password;
        NameBox.Visibility = s.IsAdd ? Visibility.Visible : Visibility.Collapsed;
        NameBox.PlaceholderText = s.DefaultDisplayName;
        if (NameBox.Text != s.DisplayName) NameBox.Text = s.DisplayName;
        NameTaken.Message = SetupText.NameTaken;
        NameTaken.IsOpen = s.IsNameTaken;
        ErrorBar.Message = s.Error ?? "";
        ErrorBar.IsOpen = s.Error is not null;
        foreach (var c in new Control[] { Destination, ServerBox, EmailBox, PasswordBox, NameBox }) c.IsEnabled = !s.IsBusy;
        BusyRow.Visibility = s.IsBusy ? Visibility.Visible : Visibility.Collapsed;
        BusyText.Text = s.BusyText;
        _refreshing = false;
    }

    void OnDestination(object sender, SelectionChangedEventArgs e)
    {
        if (_refreshing || Destination.SelectedItem is not RadioButton { Tag: string tag }) return;
        _session.SetChoice(tag == "Server" ? DestinationChoice.GlazeServer : DestinationChoice.Backblaze);
    }

    void OnServer(object sender, TextChangedEventArgs e) { if (!_refreshing) _session.SetServerUrl(ServerBox.Text); }
    void OnEmail(object sender, TextChangedEventArgs e) { if (!_refreshing) _session.SetEmail(EmailBox.Text); }
    void OnPassword(object sender, RoutedEventArgs e) { if (!_refreshing) _session.SetPassword(PasswordBox.Password); }
    void OnName(object sender, TextChangedEventArgs e) { if (!_refreshing) _session.SetDisplayName(NameBox.Text); }
}
