using Glaze.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;

namespace Glaze.App.Setup;

/// <summary>
/// Taking over from the Backblaze app: what will happen, then what the read-only check found. The steps are
/// a plain list (a number, or a check once done), not a drawn stepper.
/// </summary>
public sealed partial class TakeoverPage : Page, ISetupPage
{
    public TakeoverPage() => InitializeComponent();

    protected override void OnNavigatedTo(NavigationEventArgs e) => Refresh(((SetupSession)e.Parameter).State);

    public void Refresh(SetupState s)
    {
        ProblemBar.Message = s.TakeoverProblem?.Message ?? "";
        ProblemBar.IsOpen = s.TakeoverProblem is not null;

        Steps.Items.Clear();
        var n = 0;
        foreach (var (title, detail, done) in SetupContent.TakeoverSteps(s))
        {
            n++;
            var row = new Grid { ColumnSpacing = 12, Margin = new Thickness(0, 0, 0, 6) };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(24) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            UIElement marker = done
                ? new FontIcon { Glyph = "\uE930", Style = (Style)Resources["DoneIcon"] } // CompletedSolid
                : new TextBlock { Text = n.ToString(), Style = (Style)Resources["NumberText"] };
            row.Children.Add(marker);
            var text = new StackPanel();
            text.Children.Add(new TextBlock { Text = title });
            text.Children.Add(new TextBlock { Text = detail, Style = (Style)Resources["DetailText"] });
            Grid.SetColumn(text, 1);
            row.Children.Add(text);
            AutomationProperties.SetName(row, $"Step {n}: {title}. {detail}{(done ? " Done." : "")}");
            Steps.Items.Add(row);
        }

        FoundPanel.Visibility = s.Findings is null ? Visibility.Collapsed : Visibility.Visible;
        if (s.Findings is { } f)
        {
            FoundHeader.Text = SetupText.FoundHeader;
            UploadedCard.Header = SetupText.AlreadyUploaded;
            UploadedText.Text = SetupRules.FilesAndSize(f.Unchanged, f.UnchangedBytes);
            ChangedCard.Header = SetupText.ChangedSince;
            ChangedText.Text = SetupRules.FilesAndSize(f.Changed, f.ChangedBytes);
        }
        BusyRow.Visibility = s.IsBusy ? Visibility.Visible : Visibility.Collapsed;
        BusyText.Text = s.BusyText;
    }
}
