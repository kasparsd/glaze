using Glaze.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;

namespace Glaze.App.Setup;

/// <summary>"What would you like to do?" (first run). The same four answers as the macOS welcome screen.</summary>
public sealed partial class WelcomePage : Page, ISetupPage
{
    SetupSession _session = null!;
    bool _refreshing;

    public WelcomePage() => InitializeComponent();

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        _session = (SetupSession)e.Parameter;
        var s = _session.State;
        _refreshing = true;
        foreach (var intent in s.Intents)
        {
            var title = SetupText.IntentTitle(intent, s.HasBackblazeApp);
            var detail = SetupText.IntentDetail(intent, s.HasBackblazeApp);
            var content = new StackPanel { Spacing = 0 };
            content.Children.Add(new TextBlock { Text = title });
            content.Children.Add(new TextBlock { Text = detail, Style = (Style)Resources["DetailText"] });
            var radio = new RadioButton { Content = content, Tag = intent, Margin = new Thickness(0, 0, 0, 4) };
            AutomationProperties.SetName(radio, $"{title}. {detail}");
            Intents.Items.Add(radio);
        }
        _refreshing = false;
        Refresh(s);
        Loaded += (_, _) => (Intents.ContainerFromIndex(Intents.SelectedIndex) as Control)?.Focus(FocusState.Programmatic);
    }

    void OnSelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_refreshing || Intents.SelectedItem is not RadioButton { Tag: SetupIntent intent }) return;
        _session.SetIntent(intent);
    }

    public void Refresh(SetupState s)
    {
        _refreshing = true;
        Intents.SelectedIndex = s.Intents.ToList().IndexOf(s.Intent);
        _refreshing = false;
        NotBuilt.Title = SetupText.NotBuiltTitle;
        NotBuilt.Message = SetupText.NotBuiltDetail;
        NotBuilt.IsOpen = s.ShowNotBuilt;
    }
}
