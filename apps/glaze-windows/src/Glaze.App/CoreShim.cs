// TEMPORARY stand-in for Glaze.Core (being written by another agent). Delete this file when
// src/Glaze.Core has the real types and switch Glaze.App.csproj to a ProjectReference; the only
// other file that touches these types is AppStatus.cs.
namespace Glaze.Core;

public enum Tone { Ok, Working, Warning, Error, Neutral }

public enum PrimaryAction { SetUp, FinishSetup, TakeOver, Start, Resume, BackUpNow, None }

public sealed record MenuRow(string Id, string Title, IReadOnlyList<string> Problems, IReadOnlyList<string> AbsentDrives);

public sealed record MenuStatus(
    string Headline, string? Detail, IReadOnlyList<MenuRow> Rows, Tone Tone, PrimaryAction Primary,
    bool ShowsPause, bool IsPaused, bool CanRestore, bool IsWorking);

public static class Strings
{
    public const string BackUpNow = "Back up now";
    public const string Working = "Working…";
    public const string PauseBackups = "Pause backups";
    public const string ResumeBackups = "Resume backups";
    public const string RestoreFiles = "Restore files…";
    public const string Settings = "Settings";
    public const string ExitGlaze = "Exit Glaze";
    public const string SetUp = "Set up Glaze…";
    public const string FinishSetup = "Finish setting up Glaze…";
    public const string TakeOver = "Take over backup…";
    public const string Start = "Start Glaze backups";
}

public static class Fixtures
{
    public static readonly DateTimeOffset Now = new(2026, 12, 12, 14, 0, 0, TimeSpan.Zero);
    static readonly string[] None = [];
    const string Pc = "ALEX-LAPTOP";

    static MenuRow Row(string id, string line, string[]? problems = null, string[]? absent = null) =>
        new(id, $"{id} · {line}", problems ?? None, absent ?? None);

    public static IReadOnlyDictionary<string, MenuStatus> All { get; } = new Dictionary<string, MenuStatus>
    {
        ["backed-up"] = new("Backed up", null, [Row(Pc, "Backed up 5 minutes ago")], Tone.Ok, PrimaryAction.BackUpNow, true, false, true, false),
        ["backing-up"] = new("Backing up…", null, [Row(Pc, "Backed up 3 hours ago · 99% done")], Tone.Working, PrimaryAction.BackUpNow, true, false, true, true),
        ["needs-attention"] = new("Needs attention", null,
            [Row(Pc, "Backed up 9 days ago · 45 files waiting", ["No backup for 9 days. Check that this computer can reach your server."], ["Photos SSD not connected — will back up when plugged in"])],
            Tone.Warning, PrimaryAction.BackUpNow, true, false, true, false),
        ["daemon-stopped"] = new("Glaze isn’t running", "Backups are stopped on this computer.", [Row(Pc, "Backed up 2 days ago")], Tone.Error, PrimaryAction.Start, false, false, true, false),
        ["not-set-up"] = new("Glaze isn’t set up", "Set up a backup to protect this computer’s files.", [], Tone.Neutral, PrimaryAction.SetUp, false, false, false, false),
        ["drive-absent"] = new("Backed up", null, [Row(Pc, "Backed up 20 minutes ago", null, ["Photos SSD not connected — will back up when plugged in"])], Tone.Ok, PrimaryAction.BackUpNow, true, false, true, false),
        ["several-backups"] = new("Backed up", null,
            [Row("Home NAS", "Backed up 5 minutes ago"), Row("Photos offsite", "Backed up 2 hours ago"), Row("Work documents", "Uploaded 25 minutes ago")],
            Tone.Ok, PrimaryAction.BackUpNow, true, false, true, false),
        ["mixed-destinations"] = new("Backed up", null,
            [Row("Home NAS", "Backed up 5 minutes ago"), Row("Work documents", "Uploaded 25 minutes ago")],
            Tone.Ok, PrimaryAction.BackUpNow, true, false, true, false),
    };

    public static MenuStatus Get(string name) =>
        All.TryGetValue(name, out var s) ? s : throw new ArgumentException($"Unknown fixture '{name}'. Known: {string.Join(", ", All.Keys)}");

    /// Stand-in for BackupStatus.IsBackblaze, keyed by row id.
    public static bool IsBackblaze(string rowId) => rowId is "Work documents" or "Photos offsite";
}
