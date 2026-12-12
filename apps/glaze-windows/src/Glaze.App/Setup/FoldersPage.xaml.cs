using Glaze.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;

namespace Glaze.App.Setup;

/// <summary>
/// The folders to protect. Also the page shown while the backup starts (locked, with a busy line), as on
/// macOS. "Add folder…" will open a FolderPicker once this is wired to the engine; the scaffold adds the
/// next of a few sample folders so the list can be seen growing.
/// </summary>
public sealed partial class FoldersPage : Page, ISetupPage
{
    static readonly string[] Samples =
        [@"C:\Users\alex\Documents", @"C:\Users\alex\Pictures", @"E:\Photos", @"C:\Users\alex\Desktop", @"D:\Projects"];

    SetupSession _session = null!;
    IReadOnlyList<SetupFolder>? _shown;

    public FoldersPage() => InitializeComponent();

    public static Visibility Show(string? text) => string.IsNullOrEmpty(text) ? Visibility.Collapsed : Visibility.Visible;
    public static string RemoveName(string path) => $"Remove {path}";

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        _session = (SetupSession)e.Parameter;
        FoldersHeader.Text = SetupText.FoldersHeader;
        AddLabel.Text = SetupText.AddFolder;
        NoFolders.Text = SetupText.NoFolders;
        Refresh(_session.State);
        Loaded += (_, _) => AddButton.Focus(FocusState.Programmatic);
    }

    public void Refresh(SetupState s)
    {
        var starting = s.Step == SetupStepKind.Finishing;
        if (_shown is null || !_shown.SequenceEqual(s.Folders))
        {
            FolderList.ItemsSource = s.Folders.ToList();
            _shown = s.Folders;
        }
        FolderList.Visibility = s.Folders.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        NoFolders.Visibility = s.Folders.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        FolderList.IsEnabled = !starting;
        AddButton.IsEnabled = !starting;

        SameAs.Visibility = s.IsAdd && s.ExistingBackups.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        SameAs.Content = SetupText.SameFoldersAs;
        SameAs.IsEnabled = !starting;
        SameAsMenu.Items.Clear();
        foreach (var b in s.ExistingBackups)
        {
            var item = new MenuFlyoutItem { Text = b.DisplayName, Tag = b };
            item.Click += (_, _) => _session.AddFoldersFrom(b);
            SameAsMenu.Items.Add(item);
        }

        ErrorBar.Message = s.Error ?? "";
        ErrorBar.IsOpen = s.Error is not null;
        BusyRow.Visibility = starting ? Visibility.Visible : Visibility.Collapsed;
        BusyText.Text = s.BusyText;
        Note.Visibility = starting ? Visibility.Collapsed : Visibility.Visible;
        Note.Text = SetupContent.StartedDetail(s);
    }

    void OnRemove(object sender, RoutedEventArgs e)
    {
        if (((FrameworkElement)sender).Tag is string path) _session.RemoveFolder(path);
    }

    void OnAdd(object sender, RoutedEventArgs e)
    {
        var next = Samples.FirstOrDefault(p => !_session.State.Folders.Any(f => f.Path == p));
        if (next is not null) _session.AddFolder(next);
    }
}
