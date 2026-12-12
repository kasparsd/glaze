namespace Glaze.Core;

/// <summary>
/// The one-glance answer to "am I protected?". Port of OverallState.swift without the macOS-only
/// Full Disk Access state: Windows has no such permission, so a <c>full_disk_access</c> condition
/// from the engine is an ordinary problem and reads as "Needs attention".
/// </summary>
public enum HealthKind
{
    /// <summary>Every registered backup is a Glaze server and healthy. The only green state.</summary>
    BackedUp,
    BackingUp,
    /// <summary>Nothing has finished uploading yet; the first pass is under way.</summary>
    FirstBackup,
    Paused,
    /// <summary>Every upload is to Backblaze: shown as uploaded, never as backed up, and never green.</summary>
    UploadedToBackblaze,
    /// <summary>A Glaze server backup is healthy, and a Backblaze upload goes alongside it. Never green.</summary>
    BackedUpAndUploaded,
    /// <summary>The backup was registered by another computer.</summary>
    MovedToAnotherComputer,
    NeedsAttention,
    NotSetUp,
    /// <summary>Registered, but setup was interrupted before any folder was chosen.</summary>
    NeedsSetupFinish,
    DaemonStopped,
}

public sealed record OverallState(HealthKind Kind)
{
    /// <summary>Files left (BackingUp, FirstBackup).</summary>
    public int FilesLeft { get; init; }

    /// <summary>BackedUp, BackedUpAndUploaded: the latest Glaze backup.</summary>
    public DateTimeOffset? LastBackupAt { get; init; }

    /// <summary>UploadedToBackblaze, BackedUpAndUploaded: the latest Backblaze upload.</summary>
    public DateTimeOffset? LastUploadAt { get; init; }

    /// <summary>MovedToAnotherComputer, NeedsSetupFinish: the backup's name (the id <c>--profile</c> takes).</summary>
    public string? Backup { get; init; }

    /// <summary>NeedsAttention: why.</summary>
    public string? Reason { get; init; }

    public static OverallState BackedUp(DateTimeOffset? lastBackupAt) => new(HealthKind.BackedUp) { LastBackupAt = lastBackupAt };
    public static OverallState BackingUp(int filesLeft) => new(HealthKind.BackingUp) { FilesLeft = filesLeft };
    public static OverallState FirstBackup(int filesLeft) => new(HealthKind.FirstBackup) { FilesLeft = filesLeft };
    public static OverallState Paused { get; } = new(HealthKind.Paused);
    public static OverallState UploadedToBackblaze(DateTimeOffset? lastUploadAt) => new(HealthKind.UploadedToBackblaze) { LastUploadAt = lastUploadAt };
    public static OverallState BackedUpAndUploaded(DateTimeOffset? lastBackupAt, DateTimeOffset? lastUploadAt) =>
        new(HealthKind.BackedUpAndUploaded) { LastBackupAt = lastBackupAt, LastUploadAt = lastUploadAt };
    public static OverallState MovedToAnotherComputer(string backup) => new(HealthKind.MovedToAnotherComputer) { Backup = backup };
    public static OverallState NeedsAttention(string reason) => new(HealthKind.NeedsAttention) { Reason = reason };
    public static OverallState NotSetUp { get; } = new(HealthKind.NotSetUp);
    public static OverallState NeedsSetupFinish(string backup) => new(HealthKind.NeedsSetupFinish) { Backup = backup };
    public static OverallState DaemonStopped { get; } = new(HealthKind.DaemonStopped);

    /// <summary>
    /// Derives the state. <paramref name="report"/>: the last successfully parsed status.
    /// <paramref name="fetchError"/>: why the last refresh failed (binary missing, bad output, ...).
    /// </summary>
    public static OverallState Derive(StatusReport? report, string? fetchError = null)
    {
        if (fetchError is not null) return NeedsAttention(fetchError);
        if (report is null) return NotSetUp;
        var active = report.Backups.Where(b => b.IsRegistered).ToList();
        if (active.Count == 0) return NotSetUp;

        // With no folders anywhere there is nothing to back up and a daemon has nothing to run. One
        // unfinished backup beside working ones is a problem to fix, not a reason to block the rest.
        if (active.All(b => b.HasNoSources)) return NeedsSetupFinish(active[0].Name);
        if (active.FirstOrDefault(b => b.IsMoved) is { } moved) return MovedToAnotherComputer(moved.Name);

        var daemon = report.Daemon;
        if (daemon?.IsStopped == true) return DaemonStopped;
        if (daemon?.IsPaused == true) return Paused;

        var working = daemon?.IsWorking == true;
        // With several backups, say which one has the problem.
        var problems = active.SelectMany(b =>
        {
            IEnumerable<string> texts = b.HasNoSources ? ["No folders chosen yet"] : b.ProblemTexts(working);
            return active.Count > 1 ? texts.Select(t => $"{b.DisplayName}: {t}") : texts;
        }).ToList();
        if (problems.Count > 0)
        {
            var extra = problems.Count - 1;
            return NeedsAttention(extra > 0 ? $"{problems[0]} (and {extra} more)" : problems[0]);
        }
        if (!string.IsNullOrEmpty(daemon?.LastError)) return NeedsAttention(daemon.LastError);

        var pending = active.Sum(b => b.Pending);
        var firstBackup = active.Any(b => b.LastProtectedAt is null && (b.Pending > 0 || b.IsFirstBackupInProgress(working)));
        if (firstBackup) return FirstBackup(pending);
        if (working) return BackingUp(pending);

        var glaze = active.Where(b => !b.IsBackblaze).ToList();
        var backblaze = active.Where(b => b.IsBackblaze).ToList();
        static DateTimeOffset? Latest(List<BackupStatus> list)
        {
            var times = list.Select(b => b.LastProtectedAt).OfType<double>().ToList();
            return times.Count == 0 ? null : Strings.FromEpoch(times.Max());
        }
        // A Glaze backup that has never completed isn't "backed up", whatever sits beside it.
        if (glaze.Any(b => b.LastProtectedAt is null)) return FirstBackup(pending);
        // Green only when every registered backup is a Glaze destination (a Backblaze upload is "uploaded", never "backed up").
        if (backblaze.Count == 0) return BackedUp(Latest(glaze));
        if (glaze.Count == 0) return UploadedToBackblaze(Latest(backblaze));
        return BackedUpAndUploaded(Latest(glaze), Latest(backblaze));
    }

    /// <summary>The state's id in the conformance files and in logs: lower-case words joined by hyphens.</summary>
    public string Id => Kind switch
    {
        HealthKind.BackedUp => "backed-up",
        HealthKind.BackingUp => "backing-up",
        HealthKind.FirstBackup => "first-backup",
        HealthKind.Paused => "paused",
        HealthKind.UploadedToBackblaze => "uploaded-to-backblaze",
        HealthKind.BackedUpAndUploaded => "backed-up-and-uploaded",
        HealthKind.MovedToAnotherComputer => "moved",
        HealthKind.NeedsAttention => "needs-attention",
        HealthKind.NotSetUp => "not-set-up",
        HealthKind.NeedsSetupFinish => "needs-setup-finish",
        HealthKind.DaemonStopped => "daemon-stopped",
        _ => throw new InvalidOperationException(),
    };

    public string Headline => Strings.Headline(Kind);

    public string Detail(DateTimeOffset now) => Strings.Detail(this, now);

    /// <summary>The name for the tray icon's tooltip and screen readers: "Glaze, Your files are backed up".</summary>
    public string AccessibleName => $"Glaze, {Headline}";
}
