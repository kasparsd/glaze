using Glaze.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Windows.ApplicationModel.DataTransfer;

namespace Glaze.App.Setup;

/// <summary>
/// The recovery key, shown once. The check box gates Next, so the key isn't skipped. Copy puts it on the
/// clipboard; "Save as text…" will open a FileSavePicker once this is wired to the engine (the scaffold
/// only says Saved).
/// </summary>
public sealed partial class RecoveryKeyPage : Page, ISetupPage
{
    SetupSession _session = null!;
    bool _refreshing, _copied, _saved;

    public RecoveryKeyPage() => InitializeComponent();

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        _session = (SetupSession)e.Parameter;
        SavedBox.Content = SetupText.RecoverySaved;
        AutomationProperties.SetName(SavedBox, SetupText.RecoverySaved);
        Refresh(_session.State);
        Loaded += (_, _) => CopyButton.Focus(FocusState.Programmatic);
    }

    public void Refresh(SetupState s)
    {
        _refreshing = true;
        var key = s.RecoveryKey ?? "";
        KeyText.Text = string.Join("\n", SetupRules.RecoveryKeyRows(key).Select(r => string.Join("   ", r)));
        AutomationProperties.SetName(KeyText, "Recovery key: " + key.Replace('-', ' '));
        WarningBar.Message = s.RecoveryWarning ?? "";
        WarningBar.IsOpen = s.RecoveryWarning is not null;
        CopyLabel.Text = _copied ? SetupText.Copied : SetupText.Copy;
        CopyGlyph.Glyph = _copied ? "\uE73E" : "\uE8C8";
        SaveLabel.Text = _saved ? SetupText.Saved : SetupText.SaveAsText;
        SaveGlyph.Glyph = _saved ? "\uE73E" : "\uE74E";
        SavedBox.IsChecked = s.RecoveryConfirmed;
        _refreshing = false;
    }

    void OnCopy(object sender, RoutedEventArgs e)
    {
        try
        {
            var data = new DataPackage();
            data.SetText(_session.State.RecoveryKey ?? "");
            Clipboard.SetContent(data);
        }
        catch (Exception ex) { Diag.Log($"clipboard: {ex.Message}"); }
        _copied = true;
        Refresh(_session.State);
    }

    // FileSavePicker (initialised with the window handle) goes here; the file's text is SetupContent.RecoveryKeyFile.
    void OnSave(object sender, RoutedEventArgs e)
    {
        _saved = true;
        Refresh(_session.State);
    }

    void OnSavedChanged(object sender, RoutedEventArgs e)
    {
        if (!_refreshing) _session.SetRecoveryConfirmed(SavedBox.IsChecked == true);
    }
}
