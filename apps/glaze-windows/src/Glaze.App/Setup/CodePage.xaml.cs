using Glaze.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;

namespace Glaze.App.Setup;

/// <summary>
/// The second factor (<c>totp</c>, <c>sms</c> or <c>email</c>). Its own page, not fields locked under the
/// sign-in as on macOS: a Windows wizard asks one thing per page, and Back returns to the details.
/// </summary>
public sealed partial class CodePage : Page, ISetupPage
{
    SetupSession _session = null!;
    bool _refreshing;

    public CodePage() => InitializeComponent();

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        _session = (SetupSession)e.Parameter;
        CodeBox.Header = SetupText.CodeHeader;
        CodeBox.PlaceholderText = SetupText.CodePlaceholder;
        ResendLink.Content = SetupText.SendNewCode;
        Refresh(_session.State);
        Loaded += (_, _) => CodeBox.Focus(FocusState.Programmatic);
    }

    public void Refresh(SetupState s)
    {
        _refreshing = true;
        var where = s.Choice == DestinationChoice.Backblaze ? "Backblaze" : SetupRules.ValidateServerUrl(s.ServerUrl)?.Host ?? "your server";
        WhoText.Text = $"Signing in as {s.Email} to {where}.";
        if (CodeBox.Text != s.Answer) CodeBox.Text = s.Answer;
        CodeBox.IsEnabled = !s.IsBusy;
        ErrorBar.Message = s.Error ?? "";
        ErrorBar.IsOpen = s.Error is not null;
        var sms = s.CodeType == "sms";
        ResendLink.Visibility = sms && !s.CodeResent ? Visibility.Visible : Visibility.Collapsed;
        ResendLink.IsEnabled = !s.IsBusy;
        ResentText.Text = sms && s.CodeResent ? SetupText.SentNewOne : "";
        BusyRow.Visibility = s.IsBusy ? Visibility.Visible : Visibility.Collapsed;
        BusyText.Text = s.BusyText;
        _refreshing = false;
    }

    void OnCode(object sender, TextChangedEventArgs e) { if (!_refreshing) _session.SetAnswer(CodeBox.Text); }

    void OnResend(object sender, RoutedEventArgs e) => _ = ResendAsync();

    async Task ResendAsync()
    {
        if (_session.ResendCode() == SetupRequest.None) return;
        await Task.Delay(800);
        _session.Set(s => s with { IsBusy = false });
    }
}
