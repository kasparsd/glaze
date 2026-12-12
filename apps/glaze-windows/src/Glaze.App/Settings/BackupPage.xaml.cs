using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;

namespace Glaze.App.Settings;

/// <summary>The pane for one backup: everything that belongs to that backup lives here.</summary>
public sealed partial class BackupPage : Page
{
    public BackupPage() => InitializeComponent();

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        var row = (RowModel)e.Parameter;
        var backblaze = row.Destination == "Backblaze";
        TypeText.Text = backblaze ? "Backblaze" : "Glaze server";
        AccountText.Text = backblaze ? "alex@example.com" : "backup.example.com";
        LastCard.Header = backblaze ? "Last upload" : "Last backup";
        LastText.Text = row.Line.Replace("Backed up ", "").Replace("Uploaded ", "");
        FoldersExpander.Description = backblaze ? "Glaze uploads these folders. Changes apply to the next upload." : "Glaze backs up these folders. Changes apply to your next backup.";
        foreach (var path in new[] { @"C:\Users\alex\Documents", @"C:\Users\alex\Pictures", @"E:\Photos SSD\Archive" })
            FoldersExpander.Items.Add(new SettingsCard { Header = path, Content = new Button { Content = "Remove" } });

        // A page-level condition: InfoBar, as Fluent describes in-page status.
        foreach (var p in row.Problems)
            Problems.Children.Add(new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Message = p });
        foreach (var a in row.Absent)
            Problems.Children.Add(new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Informational, Message = a });
    }
}
