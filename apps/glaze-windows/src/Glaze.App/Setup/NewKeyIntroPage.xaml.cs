using Glaze.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;

namespace Glaze.App.Setup;

/// <summary>"Create a new recovery key?": which backup, then the warning in the title block.</summary>
public sealed partial class NewKeyIntroPage : Page, ISetupPage
{
    public NewKeyIntroPage() => InitializeComponent();

    protected override void OnNavigatedTo(NavigationEventArgs e) => Refresh(((SetupSession)e.Parameter).State);

    public void Refresh(SetupState s)
    {
        BackupText.Text = s.BackupName;
        ErrorBar.Message = s.Error ?? "";
        ErrorBar.IsOpen = s.Error is not null;
        BusyRow.Visibility = s.IsBusy ? Visibility.Visible : Visibility.Collapsed;
        BusyText.Text = s.BusyText;
    }
}
