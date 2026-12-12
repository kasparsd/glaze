using Glaze.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using CommunityToolkit.WinUI.Controls;

namespace Glaze.App.Settings;

/// <summary>
/// Settings > Updates (docs/approach/app-updates.md, "Where updates show"): the one place for updates, in the fixed order of
/// the macOS pane. News first, only when there is some (an InfoBar, with the release notes in a SettingsExpander below it);
/// then this computer's version with Check for updates; then every release; then the automatic-update toggles. Built from
/// SettingsCard, SettingsExpander, InfoBar, ProgressRing and ToggleSwitch, as Windows Settings is. The model decides what
/// shows; this page only maps it to controls.
/// </summary>
public sealed partial class UpdatesPage : Page
{
    UpdatesController _c = null!;
    bool _applying;

    public UpdatesPage() => InitializeComponent();

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        _c = (UpdatesController)e.Parameter;
        _c.Changed += Apply;
        Apply();
    }

    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        _c.Changed -= Apply;
        // What changed after an update shows until the page closes, then lives in Release notes.
        _c.AcknowledgeWhatsNew();
    }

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
        _applying = true;

        if (m.Engine is { } engine)
        {
            EngineBar.Severity = Severity(engine.Severity);
            EngineBar.Title = engine.Title;
            EngineBar.Message = engine.Message;
        }
        EngineBar.IsOpen = m.Engine is not null;

        ApplyNews(m.News);

        NewsNotesHost.Children.Clear();
        foreach (var notes in m.NewsNotes) NewsNotesHost.Children.Add(Expander(notes, expanded: true));

        VersionCard.Header = m.VersionHeader;
        VersionCard.Description = m.StatusText;
        VersionCard.IsEnabled = true;
        CheckButton.Visibility = m.ShowsCheck ? Visibility.Visible : Visibility.Collapsed;
        CheckButton.IsEnabled = m.CheckEnabled;
        // The accent button is the page's main action while there is nothing else to decide.
        Accent(CheckButton, m.News is null);
        CheckRing.IsActive = m.Checking;
        CheckRing.Visibility = m.Checking ? Visibility.Visible : Visibility.Collapsed;

        HistoryHost.Children.Clear();
        if (m.History.Count > 0)
        {
            var all = new SettingsExpander { Header = UpdateText.ReleaseNotes, Description = "Every release of Glaze up to this version.", IsExpanded = false };
            all.HeaderIcon = new FontIcon { Glyph = "" };
            foreach (var release in m.History) all.Items.Add(NotesCard(release, header: true));
            HistoryHost.Children.Add(all);
        }

        AutomaticHost.Visibility = m.ShowsAutomatic ? Visibility.Visible : Visibility.Collapsed;
        AutoCheckToggle.IsOn = m.AutoCheck;
        AutoDownloadCard.Visibility = m.ShowsAutoDownload ? Visibility.Visible : Visibility.Collapsed;
        AutoDownloadCard.IsEnabled = m.AutoDownloadEnabled;
        AutoDownloadToggle.IsOn = m.AutoDownload;
        FooterText.Text = m.Footer;

        _applying = false;
    }

    static void Accent(Button b, bool on)
    {
        if (on) b.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
        else b.ClearValue(FrameworkElement.StyleProperty);
    }

    void ApplyNews(NoticeModel? n)
    {
        if (n is null) { NewsBar.IsOpen = false; return; }
        NewsBar.Severity = Severity(n.Severity);
        NewsBar.Title = n.Title;
        NewsBar.Message = n.Message;
        NewsBar.IsClosable = n.Closable;

        NewsAction.Tag = n.Primary;
        NewsAction.Content = UpdateText.ActionLabel(n.Primary);
        Accent(NewsAction, n.Primary is UpdateAction.DownloadAndInstall or UpdateAction.RestartToUpdate or UpdateAction.TryAgain);
        NewsAction.Visibility = n.Primary == UpdateAction.None ? Visibility.Collapsed : Visibility.Visible;

        NewsProgress.Visibility = n.ShowsProgress ? Visibility.Visible : Visibility.Collapsed;
        NewsProgress.IsIndeterminate = n.ShowsProgress && n.Progress is null;
        NewsProgress.Value = (n.Progress ?? 0) * 100;
        SkipButton.Tag = n.Secondary;
        SkipButton.Content = UpdateText.ActionLabel(n.Secondary);
        SkipButton.Visibility = n.Secondary == UpdateAction.None ? Visibility.Collapsed : Visibility.Visible;
        NewsContent.Visibility = n.ShowsProgress || n.Secondary != UpdateAction.None ? Visibility.Visible : Visibility.Collapsed;
        NewsBar.IsOpen = true;
    }

    SettingsExpander Expander(NotesModel n, bool expanded)
    {
        var e = new SettingsExpander { Header = n.Header, Description = n.Description ?? "", IsExpanded = expanded };
        e.Items.Add(NotesCard(n, header: false));
        return e;
    }

    /// <summary>A full-width card holding formatted notes; with a header when it stands for one release in a list.</summary>
    static SettingsCard NotesCard(NotesModel n, bool header) => new()
    {
        Header = header ? n.Header : "",
        ContentAlignment = ContentAlignment.Vertical,
        HorizontalContentAlignment = HorizontalAlignment.Stretch,
        Content = ReleaseNotesView.Build(n.Blocks, n.EmptyText),
    };

    void OnNewsAction(object sender, RoutedEventArgs e)
    {
        if (NewsAction.Tag is UpdateAction a) _c.Respond(a);
    }

    void OnSkip(object sender, RoutedEventArgs e)
    {
        if (SkipButton.Tag is UpdateAction a) _c.Respond(a);
    }

    void OnNewsClosed(InfoBar sender, InfoBarClosedEventArgs args)
    {
        if (args.Reason == InfoBarCloseReason.CloseButton) _c.CloseNews();
    }

    void OnCheck(object sender, RoutedEventArgs e) => _c.Check();

    void OnAutoCheck(object sender, RoutedEventArgs e) { if (!_applying) _c.SetAutoCheck(AutoCheckToggle.IsOn); }

    void OnAutoDownload(object sender, RoutedEventArgs e) { if (!_applying) _c.SetAutoDownload(AutoDownloadToggle.IsOn); }
}
