namespace Glaze.Core;

/// <summary>One backup: "Name · Backed up 5 minutes ago", and any distinct problems under it.</summary>
public sealed record MenuRow(string Id, string Title, IReadOnlyList<string> Problems, IReadOnlyList<string> AbsentDrives);

/// <summary>How the state is drawn: never colour alone (each state has its own glyph), but the colour family.</summary>
public enum Tone { Ok, Working, Warning, Error, Neutral }

/// <summary>
/// The button the state leads with. macOS's "Allow Full Disk Access…" has no Windows equivalent and is
/// not here. <see cref="None"/> is for the app to use while it can't act at all (no engine found).
/// </summary>
public enum PrimaryAction { SetUp, FinishSetup, TakeOver, Start, Resume, BackUpNow, None }

/// <summary>
/// The status lines of the tray flyout and menu, kept short: the headline, at most one detail line,
/// then one line per backup. Pure logic so the rules can be tested; the app draws it. Port of MenuStatus.swift.
/// </summary>
public sealed record MenuStatus(
    string Headline,
    string? Detail,
    IReadOnlyList<MenuRow> Rows,
    Tone Tone,
    PrimaryAction Primary,
    bool ShowsPause,
    bool IsPaused,
    bool CanRestore,
    bool IsWorking,
    OverallState Overall)
{
    /// <summary>
    /// Builds the status from what the app already holds. <paramref name="backups"/> are the registered
    /// backups (<see cref="StatusReport.RegisteredBackups"/>). <paramref name="daemonWorking"/>: the
    /// daemon is scanning or uploading right now.
    /// </summary>
    public static MenuStatus From(OverallState overall, IReadOnlyList<BackupStatus> backups, bool daemonWorking, DateTimeOffset now)
    {
        IReadOnlyList<HealthProblem> Problems(BackupStatus b) => b.ActiveProblems(daemonWorking);

        // A condition the headline already names is not repeated under the backup.
        IReadOnlyList<string> Shown(BackupStatus b) =>
            [.. Problems(b).Where(p => !(overall.Kind == HealthKind.MovedToAnotherComputer && p.IsMoved)).Select(p => p.TextFor(b.IsBackblaze))];

        var detail = DetailOf(overall, now);
        // "Needs attention" with the reason already under a backup: say it once, under the backup.
        if (overall.Kind == HealthKind.NeedsAttention && overall.Reason is { } reason
            && backups.Any(b => Shown(b).Any(t => reason.Contains(t, StringComparison.Ordinal))))
        {
            detail = null;
        }

        IReadOnlyList<MenuRow> rows =
            [.. backups.Select(b => new MenuRow(b.Name, $"{b.DisplayName} · {Line(b, daemonWorking, now)}", Shown(b), b.AbsentDriveTexts))];

        return new MenuStatus(
            Headline: overall.Headline,
            Detail: detail,
            Rows: rows,
            Tone: ToneOf(overall.Kind),
            Primary: PrimaryOf(overall.Kind),
            ShowsPause: overall.Kind is not (HealthKind.NotSetUp or HealthKind.NeedsSetupFinish or HealthKind.MovedToAnotherComputer or HealthKind.DaemonStopped),
            IsPaused: overall.Kind == HealthKind.Paused,
            // Backups that can restore: registered Glaze destinations (a Backblaze upload restores in the official app).
            CanRestore: backups.Any(b => b.IsRegistered && !b.IsBackblaze),
            IsWorking: daemonWorking,
            Overall: overall);
    }

    /// <summary>Derives everything from the last report: the one call the app needs.</summary>
    public static MenuStatus From(StatusReport? report, string? fetchError, DateTimeOffset now) =>
        From(OverallState.Derive(report, fetchError), report?.RegisteredBackups ?? [], report?.DaemonIsWorking == true, now);

    public static Tone ToneOf(HealthKind kind) => kind switch
    {
        HealthKind.BackedUp => Tone.Ok,
        // Blue, as on the Mac: in progress, or uploaded but never green.
        HealthKind.BackingUp or HealthKind.FirstBackup or HealthKind.UploadedToBackblaze or HealthKind.BackedUpAndUploaded => Tone.Working,
        HealthKind.MovedToAnotherComputer or HealthKind.NeedsAttention or HealthKind.NeedsSetupFinish => Tone.Warning,
        _ => Tone.Neutral,
    };

    public static PrimaryAction PrimaryOf(HealthKind kind) => kind switch
    {
        HealthKind.NotSetUp => PrimaryAction.SetUp,
        HealthKind.NeedsSetupFinish => PrimaryAction.FinishSetup,
        HealthKind.MovedToAnotherComputer => PrimaryAction.TakeOver,
        HealthKind.DaemonStopped => PrimaryAction.Start,
        HealthKind.Paused => PrimaryAction.Resume,
        _ => PrimaryAction.BackUpNow,
    };

    /// <summary>
    /// What the headline doesn't say. Null when the backup lines already show it (last backup time,
    /// files waiting) or the headline is the whole story.
    /// </summary>
    internal static string? DetailOf(OverallState overall, DateTimeOffset now) => overall.Kind switch
    {
        HealthKind.BackedUp or HealthKind.UploadedToBackblaze or HealthKind.BackedUpAndUploaded or HealthKind.DaemonStopped => null,
        // The counts are on the backup lines.
        HealthKind.BackingUp or HealthKind.FirstBackup => overall.FilesLeft > 0 ? null : overall.Detail(now),
        _ => overall.Detail(now),
    };

    /// <summary>"Backed up 5 minutes ago", or progress while it runs: "Not backed up yet · 62% done".</summary>
    public static string Line(BackupStatus b, bool daemonWorking, DateTimeOffset now)
    {
        var last = b.LastBackupText(now);
        if (b.IsBackblaze)
        {
            last = last.Replace("Backed up", "Uploaded", StringComparison.Ordinal)
                .Replace("Not backed up yet", "Nothing uploaded yet", StringComparison.Ordinal);
        }
        if (daemonWorking && b.Pending > 0 && b.Files > 0)
        {
            return $"{last} · {Math.Max(0, (long)b.Files - b.Pending) * 100 / b.Files}% done";
        }
        return string.Join(" · ", new[] { last, b.PendingText }.OfType<string>());
    }
}
