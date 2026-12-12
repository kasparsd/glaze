using Glaze.Core;

namespace Glaze.Core.Tests;

/// <summary>State derivation, mirrored from the macOS StateAndStringTests, HealthKindTests and MultipleBackupTests.</summary>
[TestClass]
public sealed class OverallStateTests
{
    private static DateTimeOffset Ago(double s) => T.At(s);

    [TestMethod]
    public void BackedUpUsesTheNewestBackup()
    {
        var s = T.Derive(T.Backup("a", lastBackupAt: T.Ago(300)), T.Backup("b", lastBackupAt: T.Ago(60)));
        Assert.AreEqual(OverallState.BackedUp(Ago(60)), s);
    }

    [TestMethod]
    public void PendingHealthDoesNotStopItBeingBackedUp()
    {
        var b = T.Backup(pending: 3, lastBackupAt: T.Ago(5), health: [T.Health("pending")]);
        Assert.AreEqual(HealthKind.BackedUp, T.Derive(b).Kind);
    }

    [TestMethod]
    public void BackingUpCountsFilesAcrossBackups()
    {
        var r = T.Report(T.Uploading, T.Backup("a", pending: 40, lastBackupAt: T.Ago(60)), T.Backup("b", pending: 5, lastBackupAt: T.Ago(60)));
        var s = OverallState.Derive(r);
        Assert.AreEqual(OverallState.BackingUp(45), s);
        Assert.AreEqual("45 files left", s.Detail(T.Now));
        Assert.AreEqual("1 file left", OverallState.BackingUp(1).Detail(T.Now));
        Assert.AreEqual("Looking for changes…", OverallState.BackingUp(0).Detail(T.Now));
        var scanning = T.Report(new DaemonStatus { Running = true, State = "scanning" }, T.Backup("a"));
        Assert.AreEqual(OverallState.BackingUp(0), OverallState.Derive(scanning));
    }

    [TestMethod]
    public void Paused()
    {
        Assert.AreEqual(OverallState.Paused, OverallState.Derive(T.Report(new DaemonStatus { State = "paused", Paused = true }, T.Backup())));
        Assert.AreEqual(OverallState.Paused, OverallState.Derive(T.Report(new DaemonStatus { State = "idle", Paused = true }, T.Backup())));
    }

    [TestMethod]
    public void NeedsAttentionSaysTheFirstReasonAndHowManyMore()
    {
        var one = T.Backup(health: [T.Health("fda", "Needs something")]);
        Assert.AreEqual(OverallState.NeedsAttention("Needs something"), T.Derive(one));
        var two = T.Backup(health: [T.Health("fda", "Needs something"), T.Health("stale", "No backup for 9 days")]);
        Assert.AreEqual(OverallState.NeedsAttention("Needs something (and 1 more)"), T.Derive(two));
        var err = T.Report(new DaemonStatus { Running = true, State = "idle", LastError = "disk full" }, T.Backup());
        Assert.AreEqual(OverallState.NeedsAttention("disk full"), OverallState.Derive(err));
        Assert.AreEqual(OverallState.NeedsAttention("boom"), OverallState.Derive(null, "boom"));
        Assert.AreEqual(OverallState.NeedsAttention("boom"), OverallState.Derive(T.Report(T.Backup()), "boom"), "a fetch error wins over an old report");
    }

    [TestMethod]
    public void WithSeveralBackupsTheProblemNamesTheBackup()
    {
        var sick = T.Backup("g", label: "Garage", lastBackupAt: T.Ago(60), health: [T.Health("rejected", "3 files rejected")]);
        var ok = T.Backup("h", lastBackupAt: T.Ago(60));
        Assert.AreEqual(OverallState.NeedsAttention("Garage: 3 files couldn’t be uploaded"), T.Derive(sick, ok));
    }

    [TestMethod]
    public void OneUnfinishedBackupDoesNotBlockTheOthers()
    {
        var unfinished = T.Backup("new", sources: [], label: "New one");
        var working = T.Backup("nas", lastBackupAt: T.Ago(60));
        Assert.AreEqual(OverallState.NeedsAttention("New one: No folders chosen yet"), T.Derive(working, unfinished));
        Assert.AreEqual(OverallState.NeedsSetupFinish("new"), T.Derive(unfinished));
    }

    [TestMethod]
    public void ARegisteredBackupWithoutFoldersNeedsSetupFinishEvenWhenTheDaemonIsStopped()
    {
        var b = T.Backup("Mac", sources: []);
        Assert.AreEqual(OverallState.NeedsSetupFinish("Mac"), OverallState.Derive(T.Report(T.Stopped, b)));
        Assert.AreEqual(OverallState.NeedsSetupFinish("Mac"), T.Derive(b));
        Assert.AreEqual(OverallState.DaemonStopped, OverallState.Derive(T.Report(T.Stopped, T.Backup("Mac"))));
    }

    [TestMethod]
    public void BackblazeOnlyIsUploadedAndNeverGreen()
    {
        var bb = T.Backup("bb", destination: "backblaze", recovery: "unsupported", lastBackupAt: T.Ago(1500),
            health: [T.Health("unverified", "Backblaze destination: restore is unverified")]);
        var s = T.Derive(bb);
        Assert.AreEqual(OverallState.UploadedToBackblaze(Ago(1500)), s);
        Assert.AreEqual("Uploaded to Backblaze", s.Headline);
        Assert.AreEqual("Uploaded 25 minutes ago", s.Detail(T.Now));
        Assert.AreEqual(Tone.Working, MenuStatus.ToneOf(s.Kind));
        Assert.AreNotEqual(Tone.Ok, MenuStatus.ToneOf(s.Kind));
        // Mixed: never green, even when the Glaze backup is fine.
        var g = T.Backup("g", lastBackupAt: T.Ago(60));
        var mixed = T.Derive(bb, g);
        Assert.AreEqual(OverallState.BackedUpAndUploaded(Ago(60), Ago(1500)), mixed);
        Assert.AreEqual("Backed up to your server", mixed.Headline);
        Assert.AreEqual("Backed up 1 minute ago · Uploaded to Backblaze 25 minutes ago", mixed.Detail(T.Now));
        // A Glaze backup that never completed isn't "backed up" whatever sits beside it.
        Assert.AreEqual(OverallState.FirstBackup(0), T.Derive(bb, T.Backup("g", lastBackupAt: null)));
    }

    [TestMethod]
    public void BackblazeWordingNeverSaysBackedUpOrHedges()
    {
        var upload = OverallState.UploadedToBackblaze(Ago(60));
        foreach (var t in new[] { upload.Headline, upload.Detail(T.Now), OverallState.UploadedToBackblaze(null).Detail(T.Now) })
        {
            Assert.DoesNotContain("backed up", t.ToLowerInvariant(), t);
            foreach (var hedge in new[] { "experimental", "pending", "beta", "unofficial", "unverified", "still protects", "license" })
            {
                Assert.DoesNotContain(hedge, t.ToLowerInvariant(), t);
            }
        }
        Assert.AreEqual("Backup finished", Strings.BackUpNowFinished(anyBackblaze: false));
        Assert.AreEqual("Upload finished", Strings.BackUpNowFinished(anyBackblaze: true));
    }

    [TestMethod]
    public void AGreenStateNeedsEveryBackupToBeGlazeAndHealthy()
    {
        var g = T.Backup("g", lastBackupAt: T.Ago(60));
        var bb = T.Backup("bb", destination: "backblaze", recovery: "unsupported", lastBackupAt: T.Ago(120));
        Assert.AreEqual(HealthKind.BackedUp, T.Derive(g).Kind);
        Assert.AreEqual(HealthKind.BackedUpAndUploaded, T.Derive(g, bb).Kind);
        var sick = T.Backup("g", lastBackupAt: T.Ago(60), health: [T.Health("rejected", "3 files rejected")]);
        Assert.AreEqual(OverallState.NeedsAttention("g: 3 files couldn’t be uploaded"), T.Derive(sick, bb));
    }

    [TestMethod]
    public void CatalogUnregisteredStaleRecoveryAndUnknownConditions()
    {
        Assert.AreEqual(OverallState.NeedsAttention("recovery catalog publication pending for 1h"),
            T.Derive(T.Backup(lastBackupAt: T.Ago(60), health: [T.Health("catalog", "recovery catalog publication pending for 1h")])));
        Assert.AreEqual(OverallState.NeedsAttention("Recovery catalog not published"),
            T.Derive(T.Backup(lastBackupAt: T.Ago(60), health: [T.Health("catalog")])));
        Assert.AreEqual(OverallState.NeedsAttention("No backup for 2 days"),
            T.Derive(T.Backup(health: [T.Health("stale", "last complete backup 2d0h ago >24h")])));
        Assert.AreEqual(OverallState.NeedsAttention("Recovery key not set up"),
            T.Derive(T.Backup(health: [T.Health("recovery", "recovery key not set up (data key escrowed with server)")])));
        Assert.AreEqual(OverallState.NeedsAttention("something new broke"),
            T.Derive(T.Backup(health: [T.Health("future_thing", "something new broke")])));
        Assert.AreEqual(OverallState.NotSetUp,
            T.Derive(T.Backup(registered: null, health: [T.Health("unregistered", "host not registered")])));
    }

    [TestMethod]
    public void NotSetUp()
    {
        Assert.AreEqual(OverallState.NotSetUp, OverallState.Derive(null));
        Assert.AreEqual(OverallState.NotSetUp, T.Derive());
        Assert.AreEqual(OverallState.NotSetUp, T.Derive(T.Backup(registered: false)));
    }

    [TestMethod]
    public void DaemonStopped()
    {
        Assert.AreEqual(OverallState.DaemonStopped, OverallState.Derive(T.Report(T.Stopped, T.Backup())));
        Assert.AreEqual(OverallState.DaemonStopped, OverallState.Derive(T.Report(new DaemonStatus { Running = false, State = "idle" }, T.Backup())));
    }

    [TestMethod]
    public void MovedBeatsEverythingButSetupFinish()
    {
        var b = T.Backup("Mac", lastBackupAt: T.Ago(60), health: [T.Health("moved", "registered by host X")]);
        Assert.AreEqual(OverallState.MovedToAnotherComputer("Mac"), T.Derive(b));
        Assert.AreEqual(OverallState.MovedToAnotherComputer("Mac"), OverallState.Derive(T.Report(T.Stopped, b)));
        Assert.AreEqual("This backup belongs to another computer", OverallState.MovedToAnotherComputer("Mac").Headline);
        CollectionAssert.AreEqual(new[] { "This backup belongs to another computer" }, b.ProblemTexts().ToArray());
    }

    [TestMethod]
    public void NoCompletedBackupIsProgressWhilePendingOrRunning()
    {
        var stale = T.Health("stale", "no completed backup recorded");
        var pending = T.Health("pending", "9 files waiting");
        var waiting = T.Backup(pending: 9, health: [stale, pending]);
        Assert.AreEqual(OverallState.FirstBackup(9), T.Derive(waiting));
        var running = T.Report(new DaemonStatus { Running = true, State = "scanning" }, T.Backup(health: [stale]));
        Assert.AreEqual(OverallState.FirstBackup(0), OverallState.Derive(running));
        Assert.AreEqual("First backup in progress", OverallState.FirstBackup(45).Headline);
        Assert.AreEqual("45 files left", OverallState.FirstBackup(45).Detail(T.Now));
        Assert.AreEqual("Getting ready…", OverallState.FirstBackup(0).Detail(T.Now));
        Assert.IsEmpty(waiting.ProblemTexts(daemonWorking: false));
        Assert.IsEmpty(T.Backup(health: [stale]).ProblemTexts(daemonWorking: true));
        // Idle with nothing pending: it really is stuck, so it stays a problem.
        Assert.AreEqual(OverallState.NeedsAttention("No completed backup yet"), T.Derive(T.Backup(health: [stale])));
        // A stale line for a backup that HAS completed before is a real problem.
        var old = T.Backup(pending: 3, lastBackupAt: T.Ago(9 * 86400), health: [T.Health("stale", "last complete backup 9d0h ago >24h")]);
        Assert.AreEqual(OverallState.NeedsAttention("No backup for 9 days"), T.Derive(old));
    }

    [TestMethod]
    public void TheEnginesInfoKindIsNotAProblem()
    {
        var r = T.Backup(lastBackupAt: T.Ago(60), health: [T.Health("reindexing", "rebuilding", "progress")]);
        Assert.AreEqual(HealthKind.BackedUp, T.Derive(r).Kind);
    }

    [TestMethod]
    public void AnAbsentDriveIsACalmInfoLineAndStaysGreen()
    {
        var b = T.Backup(lastBackupAt: T.Ago(60),
            absent: [new AbsentSource { Path = @"E:\Photos SSD", Label = "Photos SSD" }],
            health: [T.Health("drive_absent", "Photos SSD not connected for 3d0h", "info")]);
        Assert.AreEqual(HealthKind.BackedUp, T.Derive(b).Kind);
        CollectionAssert.AreEqual(new[] { "Photos SSD not connected \u2014 will back up when plugged in" }, b.AbsentDriveTexts.ToArray());
        Assert.IsEmpty(b.Problems);
    }

    [TestMethod]
    public void AnOverdueDriveIsTheProblemAndNotRepeatedAsACalmLine()
    {
        var b = T.Backup(lastBackupAt: T.Ago(60),
            absent: [new AbsentSource { Path = @"E:\Photos SSD", Label = "Photos SSD" }, new AbsentSource { Path = @"F:\Spare", Label = "Spare" }],
            health: [T.Health("drives", "Photos SSD has not been connected for 8 days", "problem")]);
        Assert.AreEqual(OverallState.NeedsAttention("Photos SSD has not been connected for 8 days"), T.Derive(b));
        CollectionAssert.AreEqual(new[] { "Spare not connected \u2014 will back up when plugged in" }, b.AbsentDriveTexts.ToArray());
    }

    [TestMethod]
    public void BackedUpFollowsTheLastCompletePassElseTheLastUpload()
    {
        var pass = T.Backup(lastBackupAt: T.Ago(3600), lastCompletePassAt: T.Ago(300));
        Assert.AreEqual(OverallState.BackedUp(Ago(300)), T.Derive(pass));
        Assert.AreEqual("Backed up 5 minutes ago", pass.LastBackupText(T.Now));
        Assert.AreEqual(OverallState.BackedUp(Ago(3600)), T.Derive(T.Backup(lastBackupAt: T.Ago(3600))));
        Assert.AreEqual(OverallState.FirstBackup(45), T.Derive(T.Backup(pending: 45)), "no pass and no upload is a first backup");
    }

    [TestMethod]
    public void FullDiskAccessIsAnOrdinaryProblemOnWindows()
    {
        // The engine's macOS-only condition: there is no Windows state or button for it.
        var fda = T.Health("full_disk_access", "macOS is blocking access to Mail", "problem");
        var s = T.Derive(T.Backup(lastBackupAt: T.Ago(60), health: [fda]));
        Assert.AreEqual(OverallState.NeedsAttention("macOS is blocking access to Mail"), s);
        // An "operation not permitted" unreadable is not second-guessed into a permission state.
        var u = T.Health("unreadable", "1,204 files can't be read: first C:\\x (Operation not permitted)");
        Assert.AreEqual(OverallState.NeedsAttention("1,204 files couldn't be read"), T.Derive(T.Backup(lastBackupAt: T.Ago(60), health: [u])));
    }

    [TestMethod]
    public void EveryStateHasAHeadlineADetailAnIdAndAnAccessibleName()
    {
        OverallState[] all =
        [
            OverallState.BackedUp(null), OverallState.BackingUp(1), OverallState.FirstBackup(1), OverallState.Paused,
            OverallState.UploadedToBackblaze(null), OverallState.BackedUpAndUploaded(null, null),
            OverallState.MovedToAnotherComputer("a"), OverallState.NeedsAttention("x"), OverallState.NotSetUp,
            OverallState.NeedsSetupFinish("a"), OverallState.DaemonStopped,
        ];
        Assert.AreEqual(Enum.GetValues<HealthKind>().Length, all.Select(s => s.Kind).Distinct().Count());
        Assert.AreEqual(all.Length, all.Select(s => s.Id).Distinct().Count());
        Assert.AreEqual(all.Length, all.Select(s => s.Headline).Distinct().Count());
        foreach (var s in all)
        {
            Assert.IsFalse(string.IsNullOrWhiteSpace(s.Detail(T.Now)), s.Id);
            Assert.AreEqual("Glaze, " + s.Headline, s.AccessibleName);
        }
    }

    [TestMethod]
    public void TheStatesTheMenuUsesCompareByValue()
    {
        Assert.AreEqual(OverallState.NeedsAttention("x"), OverallState.NeedsAttention("x"));
        Assert.AreNotEqual(OverallState.NeedsAttention("x"), OverallState.NeedsAttention("y"));
        Assert.AreNotEqual(OverallState.BackingUp(1), OverallState.FirstBackup(1));
    }
}
