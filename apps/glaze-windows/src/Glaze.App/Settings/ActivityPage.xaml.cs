using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;

namespace Glaze.App.Settings;

public sealed partial class ActivityPage : Page
{
    public ActivityPage() => InitializeComponent();

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        var status = (AppStatus)e.Parameter;
        // A condition that needs the person: an InfoBar with its action, as Fluent describes in-page status.
        foreach (var row in status.Rows)
            foreach (var problem in row.Problems)
                Issues.Children.Add(new InfoBar
                {
                    IsOpen = true, IsClosable = true, Severity = InfoBarSeverity.Warning,
                    Title = row.Name, Message = problem,
                    ActionButton = new Button { Content = "Back up now" },
                });
        AllClear.Visibility = Issues.Children.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
    }
}
