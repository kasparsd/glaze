using System.Globalization;
using Glaze.Core;

namespace Glaze.Core.Tests;

[TestClass]
public static class AssemblyHooks
{
    // Reproducible wording: "30,345" whatever the machine's culture.
    [AssemblyInitialize]
    public static void Initialize(TestContext _) => Strings.DisplayCulture = CultureInfo.GetCultureInfo("en-US");
}

/// <summary>Builders for the state tests: a set-up Glaze backup unless a test says otherwise.</summary>
internal static class T
{
    public static readonly DateTimeOffset Now = Fixtures.Now;

    public static double Ago(double seconds) => Now.ToUnixTimeSeconds() - seconds;

    public static DateTimeOffset At(double secondsAgo) => Strings.FromEpoch(Ago(secondsAgo));

    public static BackupStatus Backup(
        string name = "a", bool? registered = true, string? destination = "glaze", string? recovery = "ready",
        string[]? sources = null, int pending = 0, double? lastBackupAt = null, double? lastCompletePassAt = null,
        HealthProblem[]? health = null, string? label = null, int files = 0, AbsentSource[]? absent = null) => new()
    {
        Name = name, Registered = registered, Destination = destination, Recovery = recovery,
        Sources = sources ?? [@"C:\h"], Pending = pending, Files = files, LastBackupAt = lastBackupAt,
        LastCompletePassAt = lastCompletePassAt, Health = health ?? [], Label = label, AbsentSources = absent ?? [],
    };

    public static HealthProblem Health(string condition, string? detail = null, string? kind = null) =>
        new() { Condition = condition, Detail = detail, ReportedKind = kind };

    public static DaemonStatus Idle => new() { Running = true, State = "idle", Paused = false };
    public static DaemonStatus Uploading => new() { Running = true, State = "uploading" };
    public static DaemonStatus Stopped => new() { Running = false, State = "stopped" };

    public static StatusReport Report(DaemonStatus? daemon, params BackupStatus[] backups) => new() { Daemon = daemon, Backups = backups };
    public static StatusReport Report(params BackupStatus[] backups) => Report(Idle, backups);

    public static OverallState Derive(params BackupStatus[] backups) => OverallState.Derive(Report(backups));
}
