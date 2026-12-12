using Glaze.Core;

namespace Glaze.Core.Tests;

/// <summary>Mirrored from the macOS MenuStatusTests, plus what the Windows tray adds (tone, primary action, Pause, Restore).</summary>
[TestClass]
public sealed class MenuStatusTests
{
    private static MenuStatus Status(BackupStatus[] backups, bool working = false, DaemonStatus? daemon = null)
    {
        var r = T.Report(daemon ?? T.Idle, backups);
        return MenuStatus.From(OverallState.Derive(r), backups, working, T.Now);
    }

    [TestMethod]
    public void AHealthyBackupIsOneLineUnderTheHeadlineWithNoDetail()
    {
        var s = Status([T.Backup("PC", files: 10, lastBackupAt: T.Ago(300))]);
        Assert.IsNull(s.Detail);
        CollectionAssert.AreEqual(new[] { "PC · Backed up 5 minutes ago" }, s.Rows.Select(r => r.Title).ToArray());
        Assert.IsEmpty(s.Rows[0].Problems);
    }

    [TestMethod]
    public void AMovedConditionIsNotRepeatedUnderTheBackup()
    {
        var b = T.Backup("PC", lastBackupAt: T.Ago(60), health: [T.Health("moved", "registered by host X", "problem")]);
        var s = Status([b]);
        Assert.AreEqual("Take over this backup to back up this computer", s.Detail);
        Assert.IsEmpty(s.Rows[0].Problems);
    }

    [TestMethod]
    public void NeedsAttentionSaysTheReasonOnceUnderTheBackup()
    {
        var b = T.Backup("PC", lastBackupAt: T.Ago(60), health: [T.Health("unreadable", @"1 file can't be read: first C:\h\x", "problem")]);
        var s = Status([b]);
        Assert.IsNull(s.Detail);
        CollectionAssert.AreEqual(new[] { "1 file couldn't be read" }, s.Rows[0].Problems.ToArray());
    }

    [TestMethod]
    public void NeedsAttentionKeepsItsDetailWhenNoBackupLineSaysIt()
    {
        var r = T.Report(new DaemonStatus { Running = true, State = "idle", LastError = "disk full" }, T.Backup("PC", lastBackupAt: T.Ago(60)));
        var s = MenuStatus.From(r, null, T.Now);
        Assert.AreEqual("disk full", s.Detail);
        var e = MenuStatus.From(null, "boom", T.Now);
        Assert.AreEqual("boom", e.Detail);
    }

    [TestMethod]
    public void TheDetailStaysWhenItAddsSomething()
    {
        Assert.AreEqual("Resume to keep your files protected",
            Status([T.Backup("PC", lastBackupAt: T.Ago(60))], daemon: new DaemonStatus { Running = true, State = "paused" }).Detail);
        Assert.AreEqual("Choose the folders to back up to start",
            Status([T.Backup("PC", sources: [])], daemon: T.Stopped).Detail);
    }

    [TestMethod]
    public void BackingUpHasADetailOnlyWhenNoCountIsOnTheBackupLine()
    {
        var b = T.Backup("PC", files: 100, pending: 60, lastBackupAt: T.Ago(60));
        Assert.IsNull(Status([b], working: true, daemon: T.Uploading).Detail);
        Assert.AreEqual("Looking for changes…", Status([T.Backup("PC", lastBackupAt: T.Ago(60))], working: true, daemon: T.Uploading).Detail);
    }

    [TestMethod]
    public void ProgressReplacesTheWaitingCountWhileWorking()
    {
        var b = T.Backup("PC", files: 100, pending: 60, lastBackupAt: null, health: [T.Health("pending", "first backup in progress", "progress")]);
        var s = Status([b], working: true, daemon: T.Uploading);
        Assert.AreEqual("PC · Not backed up yet · 40% done", s.Rows[0].Title);
        Assert.IsNull(s.Detail);
        // While idle it says how many are waiting instead.
        Assert.AreEqual("PC · Not backed up yet · 60 files waiting", Status([b]).Rows[0].Title);
    }

    [TestMethod]
    public void BackblazeRowsSayUploadedNeverBackedUp()
    {
        var never = T.Backup("bb", destination: "backblaze", recovery: "unsupported", lastBackupAt: null);
        var done = T.Backup("bb", destination: "backblaze", recovery: "unsupported", lastBackupAt: T.Ago(1500));
        Assert.AreEqual("Nothing uploaded yet", MenuStatus.Line(never, false, T.Now));
        Assert.AreEqual("Uploaded 25 minutes ago", MenuStatus.Line(done, false, T.Now));
        Assert.AreEqual("Uploaded 25 minutes ago · 5 files waiting", MenuStatus.Line(T.Backup("bb", destination: "backblaze", lastBackupAt: T.Ago(1500), pending: 5), false, T.Now));
    }

    [TestMethod]
    public void RowsUseTheLabelAndKeepTheNameAsTheId()
    {
        var s = Status([T.Backup("Home-NAS", label: "Home NAS", lastBackupAt: T.Ago(300))]);
        Assert.AreEqual("Home-NAS", s.Rows[0].Id);
        Assert.AreEqual("Home NAS · Backed up 5 minutes ago", s.Rows[0].Title);
    }

    [TestMethod]
    public void AnAbsentDriveIsACalmLineOnItsRow()
    {
        var b = T.Backup("PC", lastBackupAt: T.Ago(60), absent: [new AbsentSource { Path = @"E:\Photos SSD", Label = "Photos SSD" }]);
        CollectionAssert.AreEqual(new[] { "Photos SSD not connected \u2014 will back up when plugged in" }, Status([b]).Rows[0].AbsentDrives.ToArray());
    }

    [TestMethod]
    public void ThePrimaryActionFollowsTheState()
    {
        Assert.AreEqual(PrimaryAction.SetUp, MenuStatus.PrimaryOf(HealthKind.NotSetUp));
        Assert.AreEqual(PrimaryAction.FinishSetup, MenuStatus.PrimaryOf(HealthKind.NeedsSetupFinish));
        Assert.AreEqual(PrimaryAction.TakeOver, MenuStatus.PrimaryOf(HealthKind.MovedToAnotherComputer));
        Assert.AreEqual(PrimaryAction.Start, MenuStatus.PrimaryOf(HealthKind.DaemonStopped));
        Assert.AreEqual(PrimaryAction.Resume, MenuStatus.PrimaryOf(HealthKind.Paused));
        foreach (var k in new[] { HealthKind.BackedUp, HealthKind.BackingUp, HealthKind.FirstBackup, HealthKind.NeedsAttention,
                     HealthKind.UploadedToBackblaze, HealthKind.BackedUpAndUploaded })
        {
            Assert.AreEqual(PrimaryAction.BackUpNow, MenuStatus.PrimaryOf(k), k.ToString());
        }
    }

    [TestMethod]
    public void PauseIsOfferedOnlyWhereBackupsCanRun()
    {
        foreach (var k in Enum.GetValues<HealthKind>())
        {
            var state = k switch
            {
                HealthKind.NotSetUp => OverallState.NotSetUp,
                HealthKind.NeedsSetupFinish => OverallState.NeedsSetupFinish("a"),
                HealthKind.MovedToAnotherComputer => OverallState.MovedToAnotherComputer("a"),
                HealthKind.DaemonStopped => OverallState.DaemonStopped,
                HealthKind.Paused => OverallState.Paused,
                _ => new OverallState(k),
            };
            var s = MenuStatus.From(state, [], false, T.Now);
            var expected = k is not (HealthKind.NotSetUp or HealthKind.NeedsSetupFinish or HealthKind.MovedToAnotherComputer or HealthKind.DaemonStopped);
            Assert.AreEqual(expected, s.ShowsPause, k.ToString());
            Assert.AreEqual(k == HealthKind.Paused, s.IsPaused, k.ToString());
        }
    }

    [TestMethod]
    public void RestoreNeedsARegisteredGlazeBackup()
    {
        Assert.IsTrue(Status([T.Backup(lastBackupAt: T.Ago(60))]).CanRestore);
        Assert.IsFalse(Status([T.Backup(destination: "backblaze", lastBackupAt: T.Ago(60))]).CanRestore);
        Assert.IsTrue(Status([T.Backup("bb", destination: "backblaze", lastBackupAt: T.Ago(60)), T.Backup("g", lastBackupAt: T.Ago(60))]).CanRestore);
        Assert.IsFalse(MenuStatus.From(null, null, T.Now).CanRestore);
    }

    [TestMethod]
    public void IsWorkingFollowsTheDaemon()
    {
        var b = T.Backup(lastBackupAt: T.Ago(60), pending: 3);
        Assert.IsTrue(MenuStatus.From(T.Report(T.Uploading, b), null, T.Now).IsWorking);
        Assert.IsFalse(MenuStatus.From(T.Report(T.Idle, b), null, T.Now).IsWorking);
    }

    [TestMethod]
    public void FromAReportShowsOnlyRegisteredBackups()
    {
        var unregistered = T.Backup("x", registered: false);
        var ok = T.Backup("a", lastBackupAt: T.Ago(60));
        var s = MenuStatus.From(T.Report(unregistered, ok), null, T.Now);
        CollectionAssert.AreEqual(new[] { "a" }, s.Rows.Select(r => r.Id).ToArray());
    }

    [TestMethod]
    public void ToneNeverMakesBackblazeGreen()
    {
        Assert.AreEqual(Tone.Ok, MenuStatus.ToneOf(HealthKind.BackedUp));
        foreach (var k in Enum.GetValues<HealthKind>().Where(k => k != HealthKind.BackedUp))
        {
            Assert.AreNotEqual(Tone.Ok, MenuStatus.ToneOf(k), k.ToString());
        }
        Assert.AreEqual(Tone.Warning, MenuStatus.ToneOf(HealthKind.NeedsAttention));
        Assert.AreEqual(Tone.Neutral, MenuStatus.ToneOf(HealthKind.Paused));
    }

    [TestMethod]
    public void EveryFixtureRendersWithoutAnEmptyHeadline()
    {
        foreach (var (name, _, _) in Fixtures.All)
        {
            var s = Fixtures.Menu(name);
            Assert.IsFalse(string.IsNullOrWhiteSpace(s.Headline), name);
            Assert.IsFalse(string.IsNullOrWhiteSpace(Strings.PrimaryLabel(s.Primary)), name);
        }
    }
}
