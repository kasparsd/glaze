using System.Globalization;

namespace Glaze.Core;

/// <summary>
/// Human wording for Windows. Port of Strings.swift: the words are the macOS app's, with the OS terms
/// swapped (this computer, system tray, File Explorer) and button labels in sentence case. Everything
/// the user reads is built here so it can be tested.
/// </summary>
public static class Strings
{
    /// <summary>The culture numbers are written in. Null means the current culture; tests and screenshots set en-US.</summary>
    public static CultureInfo? DisplayCulture { get; set; }

    private static CultureInfo Culture => DisplayCulture ?? CultureInfo.CurrentCulture;

    // MARK: Menu and flyout labels (apps/mocks menuLabels('windows'))

    public const string SetUp = "Set up Glaze…";
    public const string FinishSetup = "Finish setting up Glaze…";
    public const string TakeOver = "Take over backup…";
    public const string Start = "Start Glaze backups";
    public const string Starting = "Starting…";
    public const string Resume = "Resume backups";
    public const string BackUpNow = "Back up now";
    public const string Working = "Working…";
    public const string Pause = "Pause backups";
    public const string ShowRecoveryKey = "Show recovery key…";
    public const string Restore = "Restore files…";
    public const string OpenLogs = "Open logs…";
    public const string Settings = "Settings";
    public const string Exit = "Exit Glaze";

    /// <summary>The label of the state's primary action. <paramref name="working"/>: a command is already running.</summary>
    public static string PrimaryLabel(PrimaryAction action, bool working = false) => action switch
    {
        PrimaryAction.SetUp => SetUp,
        PrimaryAction.FinishSetup => FinishSetup,
        PrimaryAction.TakeOver => TakeOver,
        PrimaryAction.Start => working ? Starting : Start,
        PrimaryAction.Resume => Resume,
        PrimaryAction.BackUpNow => working ? Working : BackUpNow,
        _ => "",
    };

    /// <summary>The result line of Back up now. A Backblaze upload is never called a backup.</summary>
    public static string BackUpNowFinished(bool anyBackblaze) => anyBackblaze ? "Upload finished" : "Backup finished";

    // MARK: Numbers and times

    /// <summary>30345 -> "30,345" (the display culture's grouping).</summary>
    public static string Count(int n) => n.ToString("N0", Culture);

    public static string Plural(int n, string one, string many) => $"{Count(n)} {(n == 1 ? one : many)}";

    public static DateTimeOffset FromEpoch(double seconds) => DateTimeOffset.UnixEpoch.AddSeconds(seconds);

    /// <summary>"just now", "5 minutes ago", "yesterday", "3 days ago"...</summary>
    public static string RelativeTime(DateTimeOffset date, DateTimeOffset now)
    {
        var s = (long)(now - date).TotalSeconds;
        if (s < 60) return "just now";
        var m = s / 60;
        if (m < 60) return m == 1 ? "1 minute ago" : $"{m} minutes ago";
        var h = m / 60;
        if (h < 24) return h == 1 ? "1 hour ago" : $"{h} hours ago";
        var d = h / 24;
        if (d == 1) return "yesterday";
        if (d < 30) return $"{d} days ago";
        var mo = d / 30;
        if (mo < 12) return mo == 1 ? "1 month ago" : $"{mo} months ago";
        var y = d / 365;
        return y <= 1 ? "1 year ago" : $"{y} years ago";
    }

    public static string LastBackup(DateTimeOffset? date, DateTimeOffset now) =>
        date is { } d ? $"Backed up {RelativeTime(d, now)}" : "Not backed up yet";

    /// <summary>The calm line for an unplugged drive.</summary>
    public static string DriveNotConnected(string name) => $"{name} not connected — will back up when plugged in";

    public static string FilesLeft(int n) => Plural(n, "file", "files") + " left";

    // MARK: Headlines and details (OverallState extension in Strings.swift)

    public static string Headline(HealthKind kind) => kind switch
    {
        HealthKind.BackedUp => "Your files are backed up",
        HealthKind.BackingUp => "Backing up…",
        HealthKind.FirstBackup => "First backup in progress",
        HealthKind.Paused => "Backups are paused",
        HealthKind.UploadedToBackblaze => "Uploaded to Backblaze",
        HealthKind.BackedUpAndUploaded => "Backed up to your server",
        HealthKind.MovedToAnotherComputer => "This backup belongs to another computer",
        HealthKind.NeedsAttention => "Needs attention",
        HealthKind.NotSetUp => "Glaze isn't set up yet",
        HealthKind.NeedsSetupFinish => "Setup isn't finished",
        HealthKind.DaemonStopped => "Glaze backups are stopped",
        _ => throw new ArgumentOutOfRangeException(nameof(kind)),
    };

    public static string Detail(OverallState state, DateTimeOffset now)
    {
        switch (state.Kind)
        {
            case HealthKind.BackedUp: return LastBackup(state.LastBackupAt, now);
            // The headline already says "Backing up…": the detail adds the count, not the same words.
            case HealthKind.BackingUp: return state.FilesLeft > 0 ? FilesLeft(state.FilesLeft) : "Looking for changes…";
            case HealthKind.FirstBackup: return state.FilesLeft > 0 ? FilesLeft(state.FilesLeft) : "Getting ready…";
            case HealthKind.Paused: return "Resume to keep your files protected";
            case HealthKind.UploadedToBackblaze:
                return state.LastUploadAt is { } u ? $"Uploaded {RelativeTime(u, now)}" : "Nothing uploaded yet";
            case HealthKind.BackedUpAndUploaded:
            {
                var s = LastBackup(state.LastBackupAt, now);
                var up = state.LastUploadAt is { } at ? $"Uploaded to Backblaze {RelativeTime(at, now)}" : "Uploaded to Backblaze";
                return $"{s} · {up}";
            }
            case HealthKind.MovedToAnotherComputer: return "Take over this backup to back up this computer";
            case HealthKind.NeedsAttention: return state.Reason ?? "";
            case HealthKind.NotSetUp: return "Sign in to start your first backup";
            case HealthKind.NeedsSetupFinish: return "Choose the folders to back up to start";
            case HealthKind.DaemonStopped: return "Backups are not running.";
            default: throw new ArgumentOutOfRangeException(nameof(state));
        }
    }
}
