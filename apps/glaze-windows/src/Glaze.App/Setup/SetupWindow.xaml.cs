using Glaze.App.Native;
using Glaze.Core;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Windows.Graphics;
using Windows.System;

namespace Glaze.App.Setup;

/// <summary>
/// The setup window: a normal window (Mica, the Windows App SDK TitleBar, fixed 640 x 650) with one page
/// per step in a <see cref="Frame"/>, and Back, Next and Cancel at the bottom right, the order of a Windows
/// wizard (https://learn.microsoft.com/en-us/windows/apps/design/ and the Windows wizard guidance
/// https://learn.microsoft.com/en-us/windows/win32/uxguide/win-wizards). Enter is Next, Esc is Cancel.
///
/// The step counter is plain text ("Step 2 of 4"), not a control: WinUI has no stepper, and PipsPager is
/// for paging through a carousel of equal items, not for a wizard whose length depends on the path.
/// </summary>
public sealed partial class SetupWindow : Window
{
    readonly SetupSession _session;
    readonly SetupSimulator _simulator;
    bool _forceClose;
    bool _asking;
    SetupStepKind? _shownStep;

    public SetupWindow(SetupSession session, Cli cli)
    {
        _session = session;
        _simulator = new SetupSimulator(session, Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread(), Close);
        InitializeComponent();
        SystemBackdrop = new MicaBackdrop();
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(AppTitleBar);
        if (cli.Theme is "light" or "dark")
            Root.RequestedTheme = cli.Theme == "dark" ? ElementTheme.Dark : ElementTheme.Light;

        // Fixed size in effective pixels, centred in the work area: a setup window isn't resized.
        var (_, work, scale) = Placement.MonitorAt(Placement.CursorRect());
        var w = Math.Min((int)(640 * scale), work.Width - 20);
        var h = Math.Min((int)(650 * scale), work.Height - 20);
        AppWindow.MoveAndResize(new RectInt32(work.X + (work.Width - w) / 2, work.Y + (work.Height - h) / 2, w, h));
        if (AppWindow.Presenter is OverlappedPresenter p) { p.IsResizable = false; p.IsMaximizable = false; }
        AppWindow.Closing += OnClosing;

        var shield = ShieldIcon.Get();
        NoteShield.Source = shield;
        NextShield.Source = shield;

        _session.Changed += Redraw;
        Redraw();
    }

    SetupState State => _session.State;

    void Redraw()
    {
        var s = State;
        var h = SetupContent.Header(s);
        TitleText.Text = h.Title;
        SubtitleText.Text = h.Subtitle;
        HeaderGlyph.Glyph = Glyph(s);
        var progress = SetupContent.Progress(s);
        StepText.Text = progress?.ToString() ?? "";
        StepText.Visibility = progress is null ? Visibility.Collapsed : Visibility.Visible;
        AutomationProperties.SetName(AppTitleBar, SetupText.WindowTitle);

        var b = SetupContent.Buttons(s, _session.CanGoBack);
        BackButton.Visibility = b.ShowBack ? Visibility.Visible : Visibility.Collapsed;
        BackButton.IsEnabled = b.BackEnabled;
        NextButton.Visibility = b.ShowNext ? Visibility.Visible : Visibility.Collapsed;
        NextButton.IsEnabled = b.NextEnabled;
        NextLabel.Text = b.NextLabel;
        // A button that makes Windows ask for permission carries the shield; its label says what it does.
        var shield = b.NextNeedsAdministrator && NextShield.Source is not null;
        NextShield.Visibility = shield ? Visibility.Visible : Visibility.Collapsed;
        AutomationProperties.SetName(NextButton, b.NextNeedsAdministrator ? b.NextLabel + ". Windows will ask for permission." : b.NextLabel);
        NextButton.Style = (Style)Application.Current.Resources[b.NextIsDestructive ? "DefaultButtonStyle" : "AccentButtonStyle"];
        CancelButton.Visibility = b.ShowCancel ? Visibility.Visible : Visibility.Collapsed;
        CancelButton.IsEnabled = b.CancelEnabled;

        var note = SetupContent.AdministratorNote(s) ?? SetupContent.AlreadyGivenNote(s);
        NoteRow.Visibility = note is null ? Visibility.Collapsed : Visibility.Visible;
        NoteText.Text = note ?? "";
        NoteShield.Visibility = SetupContent.AdministratorNote(s) is null ? Visibility.Collapsed : Visibility.Visible;

        // One page per step. The code, and finishing (the folders page, locked), stay on their page.
        var page = PageFor(s.Step);
        var kind = s.Step;
        if (ContentFrame.Content?.GetType() != page)
        {
            ContentFrame.Navigate(page, _session, new EntranceNavigationTransitionInfo());
            _shownStep = kind;
        }
        else if (ContentFrame.Content is ISetupPage current) current.Refresh(s);
    }

    static Type PageFor(SetupStepKind step) => step switch
    {
        SetupStepKind.Welcome => typeof(WelcomePage),
        SetupStepKind.Takeover => typeof(TakeoverPage),
        SetupStepKind.SignIn => typeof(SignInPage),
        SetupStepKind.Code => typeof(CodePage),
        SetupStepKind.RecoveryKey => typeof(RecoveryKeyPage),
        SetupStepKind.Folders or SetupStepKind.Finishing => typeof(FoldersPage),
        SetupStepKind.NewKeyIntro => typeof(NewKeyIntroPage),
        _ => typeof(KeepInViewPage),
    };

    // Segoe Fluent Icons: informational glyphs beside the title.
    static string Glyph(SetupState s) => s.Step switch
    {
        SetupStepKind.Welcome => "",      // Cloud
        SetupStepKind.Takeover => "",     // Sync
        SetupStepKind.SignIn or SetupStepKind.Code => s.IsAdd ? "" : "", // Add / Contact
        SetupStepKind.RecoveryKey or SetupStepKind.NewKeyIntro => "", // Permissions (key)
        SetupStepKind.Folders or SetupStepKind.Finishing => "", // Folder
        _ => "",                          // Pin
    };

    void OnBack(object sender, RoutedEventArgs e) => _session.Back();

    void OnNext(object sender, RoutedEventArgs e) => _simulator.Run(_session.Next());

    void OnCancel(object sender, RoutedEventArgs e) => _ = RequestCloseAsync();

    // Enter is Next and Esc is Cancel (a wizard's default and cancel buttons), unless a control that
    // uses the key has focus: a focused button, link, check box or list takes Enter for itself.
    void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Handled) return;
        if (e.Key == VirtualKey.Escape && CancelButton.Visibility == Visibility.Visible && CancelButton.IsEnabled)
        {
            e.Handled = true;
            _ = RequestCloseAsync();
        }
        else if (e.Key == VirtualKey.Enter && NextButton.IsEnabled && NextButton.Visibility == Visibility.Visible
                 && FocusManager.GetFocusedElement(Content.XamlRoot) is not (ButtonBase or ListViewItem or ComboBox or ToggleSwitch))
        {
            e.Handled = true;
            _simulator.Run(_session.Next());
        }
    }

    /// <summary>
    /// Cancel, Esc and the close button all end here. With a recovery key on screen that was never confirmed
    /// it asks first: without the key a new computer can't restore the files (SetupSheet's "Your recovery key
    /// hasn't been saved yet"). Window.Close() skips AppWindow.Closing, so Cancel asks for itself.
    /// </summary>
    async Task RequestCloseAsync()
    {
        if (_forceClose || !State.HasUnsavedRecoveryKey) { _forceClose = true; Close(); return; }
        if (_asking) return;
        _asking = true;
        var dialog = new ContentDialog
        {
            XamlRoot = Content.XamlRoot,
            RequestedTheme = Root.RequestedTheme,
            Title = SetupText.KeyNotSavedTitle,
            Content = new TextBlock { Text = SetupText.KeyNotSavedDetail, TextWrapping = TextWrapping.Wrap },
            PrimaryButtonText = SetupText.CloseAnyway,
            CloseButtonText = SetupText.Cancel,
            // A destructive choice is never the default.
            DefaultButton = ContentDialogButton.Close,
        };
        var result = await dialog.ShowAsync();
        _asking = false;
        if (result == ContentDialogResult.Primary) { _forceClose = true; Close(); }
    }

    void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (_forceClose || !State.HasUnsavedRecoveryKey) return;
        args.Cancel = true;
        _ = RequestCloseAsync();
    }
}
