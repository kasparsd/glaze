using Glaze.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Windows.System;

namespace Glaze.App.Settings;

/// <summary>
/// Settings > License (docs/approach/licensing.md): a supporter license is voluntary and only removes the quiet "Unregistered"
/// note; nothing here gates a feature. A status card, an InfoBar for the states that need explaining, "Support Glaze…",
/// "Enter license…" (a ContentDialog), and the stored license's own cards. The model decides what shows. Fixture-driven.
/// </summary>
public sealed partial class LicensePage : Page
{
    LicenseController _c = null!;
    bool _dialogShown;

    public LicensePage() => InitializeComponent();

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        _c = (LicenseController)e.Parameter;
        _c.Changed += Apply;
        Apply();
    }

    protected override void OnNavigatedFrom(NavigationEventArgs e) => _c.Changed -= Apply;

    static InfoBarSeverity Severity(NoticeSeverity s) => s switch
    {
        NoticeSeverity.Success => InfoBarSeverity.Success,
        NoticeSeverity.Warning => InfoBarSeverity.Warning,
        NoticeSeverity.Error => InfoBarSeverity.Error,
        _ => InfoBarSeverity.Informational,
    };

    void Apply()
    {
        var m = _c.Model;

        if (m.Notice is { } n)
        {
            NoticeBar.Severity = Severity(n.Severity);
            NoticeBar.Title = n.Title;
            NoticeBar.Message = n.Message;
        }
        NoticeAction.Visibility = m.NoticeAction == LicenseAction.ManageSubscription ? Visibility.Visible : Visibility.Collapsed;
        NoticeBar.IsOpen = m.Notice is not null;

        ResultBar.Title = m.Result ?? "";
        ResultBar.IsOpen = m.Result is not null;
        ErrorBar.Title = m.Error ?? "";
        ErrorBar.IsOpen = m.Error is not null;

        StatusCard.Header = m.StatusTitle;
        StatusCard.Description = m.StatusDetail;
        StatusIcon.Glyph = m.StatusIsSupporter ? "" : ""; // HeartFill: a supporter; Heart: not (yet)
        CheckPanel.Visibility = m.ShowsCheck ? Visibility.Visible : Visibility.Collapsed;
        CheckButton.IsEnabled = !m.Checking;
        CheckRing.IsActive = m.Checking;
        CheckRing.Visibility = m.Checking ? Visibility.Visible : Visibility.Collapsed;

        EmailText.Text = m.Email ?? "";
        EmailCard.Visibility = m.Email is not null ? Visibility.Visible : Visibility.Collapsed;

        SupportHost.Visibility = m.ShowsSupport ? Visibility.Visible : Visibility.Collapsed;

        EnterCard.Header = m.EnterLabel.TrimEnd('…');
        EnterCard.Description = m.EnterDescription;
        EnterButton.Content = m.EnterLabel;
        ManageCard.Visibility = m.ShowsStored ? Visibility.Visible : Visibility.Collapsed;
        RemoveCard.Visibility = m.ShowsStored ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>A fixture can open a dialog as the page appears (an entry error, a link waiting for a yes, Remove).</summary>
    async void OnLoaded(object sender, RoutedEventArgs e)
    {
        if (_dialogShown) return;
        _dialogShown = true;
        if (_c.TakeDraft() is not { } draft) return;
        if (draft.ConfirmsRemoval) await ConfirmRemove();
        else if (draft.Text.Length > 0 || draft.Error is not null || draft.Note is not null || draft.Replacing) await Enter(draft);
    }

    async void OnEnter(object sender, RoutedEventArgs e) => await Enter(new LicenseDraft(Replacing: _c.Model.ShowsStored));

    async Task Enter(LicenseDraft draft)
    {
        var dialog = new EnterLicenseDialog(draft, _c.Model.ShowsStored) { XamlRoot = XamlRoot, RequestedTheme = ActualTheme };
        if (await dialog.ShowAsync() == ContentDialogResult.Primary) _c.Add(dialog.Text);
    }

    async void OnRemove(object sender, RoutedEventArgs e) => await ConfirmRemove();

    /// <summary>The one confirmation Settings > License has. The safe button is the default; Remove is the primary button.</summary>
    async Task ConfirmRemove()
    {
        var dialog = new ContentDialog
        {
            Title = LicenseText.RemoveTitle,
            Content = new TextBlock { Text = LicenseText.RemoveDetail, TextWrapping = TextWrapping.Wrap },
            PrimaryButtonText = LicenseText.Remove,
            CloseButtonText = LicenseText.Cancel,
            DefaultButton = ContentDialogButton.Close,
            XamlRoot = XamlRoot,
            RequestedTheme = ActualTheme,
        };
        if (await dialog.ShowAsync() == ContentDialogResult.Primary) _c.Remove();
    }

    void OnCheck(object sender, RoutedEventArgs e) => _c.Check();

    void OnResultClosed(InfoBar sender, InfoBarClosedEventArgs args) => _c.DismissResult();

    // Fixture scaffold: opens the real pages in the default browser, nothing else leaves the app.
    async void OnSupport(object sender, RoutedEventArgs e) => await Launcher.LaunchUriAsync(new Uri("https://my.psss.app/buy/family"));

    async void OnManage(object sender, RoutedEventArgs e) => await Launcher.LaunchUriAsync(new Uri("https://my.psss.app/manage"));
}
