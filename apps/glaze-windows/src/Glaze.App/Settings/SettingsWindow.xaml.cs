using Glaze.App.Native;
using Glaze.Core;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;

namespace Glaze.App.Settings;

/// <summary>
/// The Settings window: Mica, the Windows App SDK TitleBar and a left NavigationView, as Windows
/// Settings is built (https://learn.microsoft.com/en-us/windows/apps/design/controls/navigationview).
/// App-wide panes first, then a Backups section with one item per backup and "Add backup".
/// </summary>
public sealed partial class SettingsWindow : Window
{
    readonly AppStatus _status;
    readonly UpdatesController _updates;
    readonly LicenseController _license;

    public SettingsWindow(AppStatus status, Cli cli)
    {
        _status = status;
        _updates = new UpdatesController(UpdateLicenseFixtures.Update(cli.Update));
        _license = new LicenseController(UpdateLicenseFixtures.License(cli.License));
        InitializeComponent();
        SystemBackdrop = new MicaBackdrop();
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(AppTitleBar);
        if (cli.Theme is "light" or "dark")
            Root.RequestedTheme = cli.Theme == "dark" ? ElementTheme.Dark : ElementTheme.Light;

        // Backups, in front of "Add backup".
        var at = Nav.MenuItems.IndexOf(AddItem);
        foreach (var row in status.Rows)
        {
            var item = new NavigationViewItem
            {
                Content = row.Name,
                Tag = row,
                Icon = new FontIcon { Glyph = row.Destination == "Backblaze" ? "\uE753" : "\uEDA2" }, // Cloud / HardDrive
            };
            if (row.Problems.Count > 0)
                item.InfoBadge = new InfoBadge { Style = (Style)Application.Current.Resources["CautionIconInfoBadgeStyle"] };
            ToolTipService.SetToolTip(item, row.Destination is null ? row.Name : $"{row.Name} · {row.Destination}");
            Nav.MenuItems.Insert(at++, item);
        }
        var issues = status.Rows.Sum(r => r.Problems.Count);
        if (issues > 0)
            ActivityItem.InfoBadge = new InfoBadge { Value = issues, Style = (Style)Application.Current.Resources["AttentionValueInfoBadgeStyle"] };

        // A dot on Updates while an update waits (a warning dot for an important one).
        ShowUpdateBadge();
        _updates.Changed += ShowUpdateBadge;

        // Size in effective pixels, within the work area, centred.
        var (_, work, scale) = Placement.MonitorAt(Placement.CursorRect());
        var w = Math.Min((int)(1000 * scale), work.Width - 40);
        var h = Math.Min((int)(720 * scale), work.Height - 40);
        AppWindow.MoveAndResize(new RectInt32(work.X + (work.Width - w) / 2, work.Y + (work.Height - h) / 2, w, h));

        Nav.SelectedItem = Pick(cli.Pane);
    }

    void ShowUpdateBadge()
    {
        UpdatesItem.InfoBadge = _updates.Model.Badge switch
        {
            NavBadge.Update => new InfoBadge { Style = (Style)Application.Current.Resources["AttentionDotInfoBadgeStyle"] },
            NavBadge.Important => new InfoBadge { Style = (Style)Application.Current.Resources["CautionDotInfoBadgeStyle"] },
            _ => null,
        };
    }

    NavigationViewItem Pick(string pane)
    {
        if (pane.StartsWith("backup", StringComparison.OrdinalIgnoreCase))
        {
            var index = pane.Contains(':') && int.TryParse(pane.Split(':')[1], out var n) ? n : 0;
            var backups = Nav.MenuItems.OfType<NavigationViewItem>().Where(i => i.Tag is RowModel).ToList();
            if (backups.Count > 0) return backups[Math.Min(index, backups.Count - 1)];
        }
        return Nav.MenuItems.Concat(Nav.FooterMenuItems).OfType<NavigationViewItem>().FirstOrDefault(i => i.Tag as string == pane)
            ?? Nav.MenuItems.OfType<NavigationViewItem>().First();
    }

    void OnPaneToggle(TitleBar sender, object args) => Nav.IsPaneOpen = !Nav.IsPaneOpen;

    void OnSelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (args.SelectedItem is not NavigationViewItem item) return;
        Nav.Header = item.Tag is RowModel ? ((RowModel)item.Tag).Name : item.Content;
        switch (item.Tag)
        {
            case RowModel row: ContentFrame.Navigate(typeof(BackupPage), row); break;
            case "general": ContentFrame.Navigate(typeof(GeneralPage)); break;
            case "performance": ContentFrame.Navigate(typeof(PerformancePage)); break;
            case "activity": ContentFrame.Navigate(typeof(ActivityPage), _status); break;
            case "restore": ContentFrame.Navigate(typeof(RestorePage)); break;
            case "add": ContentFrame.Navigate(typeof(AddBackupPage)); break;
            case "updates": ContentFrame.Navigate(typeof(UpdatesPage), _updates); break;
            case "license": ContentFrame.Navigate(typeof(LicensePage), _license); break;
        }
    }
}
