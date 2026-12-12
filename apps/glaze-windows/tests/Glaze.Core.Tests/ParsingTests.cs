using System.Text.Json;
using Glaze.Core;

namespace Glaze.Core.Tests;

[TestClass]
public sealed class ParsingTests
{
    private static string Data(string name) => File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "TestData", name));

    private const string DocumentedJson = """
    {
      "v": 1,
      "daemon": {"running": true, "pid": 4242, "state": "idle", "paused": false,
                  "started_at": 1765200000, "last_error": null},
      "backups": [
        {"name": "default", "registered": true, "server": "https://backup.example.com",
         "destination": "glaze", "recovery": "ready", "sources": ["C:\\Users\\alex"],
         "files": 120345, "uploaded": 120300, "pending": 45, "rejected": 0,
         "last_backup_at": 1765203600,
         "health": [{"condition": "pending", "detail": "45 files waiting"}]}
      ]
    }
    """;

    [TestMethod]
    public void ParsesTheDocumentedExample()
    {
        var r = StatusReport.Parse(DocumentedJson);
        Assert.AreEqual(1, r.V);
        Assert.AreEqual(4242, r.Daemon?.Pid);
        Assert.AreEqual("idle", r.Daemon?.State);
        Assert.IsNull(r.Daemon?.LastError);
        Assert.AreEqual(1765200000d, r.Daemon?.StartedAt);
        var b = r.Backups.Single();
        Assert.AreEqual("default", b.Name);
        Assert.AreEqual("https://backup.example.com", b.Server);
        Assert.AreEqual("glaze", b.Destination);
        CollectionAssert.AreEqual(new[] { @"C:\Users\alex" }, b.Sources.ToArray());
        Assert.AreEqual(120345, b.Files);
        Assert.AreEqual(45, b.Pending);
        Assert.AreEqual(1765203600d, b.LastBackupAt);
        Assert.AreEqual(new HealthProblem { Condition = "pending", Detail = "45 files waiting" }, b.Health.Single());
        Assert.IsEmpty(b.Problems, "pending is progress, not a problem");
        Assert.AreEqual("45 files waiting", b.PendingText);
        Assert.AreEqual("backup.example.com", b.DestinationName);
    }

    [TestMethod]
    public void IgnoresUnknownFieldsAndMissingOptionals()
    {
        var r = StatusReport.Parse("""
        {"v": 2, "future": {"x": 1},
         "daemon": {"running": false, "state": "stopped", "new_field": [1,2]},
         "backups": [{"name": "photos", "brand_new": true, "last_backup_at": null,
                      "health": [{"condition": "x_y", "extra": 1}]}]}
        """);
        Assert.AreEqual(2, r.V);
        Assert.IsNull(r.Daemon?.Pid);
        var b = r.Backups.Single();
        Assert.IsNull(b.Server);
        Assert.IsNull(b.Destination);
        Assert.IsNull(b.LastBackupAt);
        Assert.AreEqual(0, b.Files);
        Assert.IsEmpty(b.Sources);
        Assert.IsTrue(b.IsRegistered);
        CollectionAssert.AreEqual(new[] { "x y" }, b.ProblemTexts().ToArray());
    }

    [TestMethod]
    public void AnEmptyObjectParses()
    {
        var r = StatusReport.Parse("{}");
        Assert.IsEmpty(r.Backups);
        Assert.IsNull(r.Daemon);
        Assert.IsFalse(r.IsNewerThanSupported);
    }

    [TestMethod]
    public void NullsAreTreatedAsMissing()
    {
        var r = StatusReport.Parse("""{"v": null, "daemon": null, "backups": [{"name": null, "files": null, "pending": null, "sources": null, "health": null, "absent_sources": null}]}""");
        var b = r.Backups.Single();
        Assert.AreEqual("default", b.Name);
        Assert.AreEqual(0, b.Files);
        Assert.AreEqual(0, b.Pending);
        Assert.IsEmpty(b.Sources);
        Assert.IsEmpty(b.Health);
        Assert.IsEmpty(b.AbsentSources);
        var n = StatusReport.Parse("""{"backups": null}""");
        Assert.IsEmpty(n.Backups);
    }

    [TestMethod]
    public void BadOutputThrowsAJsonException()
    {
        Assert.Throws<JsonException>(() => StatusReport.Parse("not json"));
        Assert.Throws<JsonException>(() => StatusReport.Parse("null"));
        Assert.Throws<JsonException>(() => StatusReport.Parse("""{"backups": "x"}"""));
        Assert.Throws<JsonException>(() => StatusReport.Parse(""));
    }

    [TestMethod]
    public void ParsesUtf8Bytes()
    {
        var r = StatusReport.Parse(System.Text.Encoding.UTF8.GetBytes(DocumentedJson));
        Assert.HasCount(1, r.Backups);
    }

    [TestMethod]
    public void ParsesRealOutputOfAFreshDataFolder()
    {
        var r = StatusReport.Parse(Data("status-real-empty.json"));
        Assert.AreEqual(1, r.V);
        Assert.AreEqual("0.1.0", r.EngineVersion);
        Assert.AreEqual(false, r.Daemon?.Running);
        Assert.AreEqual("stopped", r.Daemon?.State);
        Assert.IsEmpty(r.Backups);
        Assert.AreEqual(OverallState.NotSetUp, OverallState.Derive(r));
    }

    [TestMethod]
    public void ParsesRealOutputOfAScannedButUnregisteredBackup()
    {
        var r = StatusReport.Parse(Data("status-real-unregistered.json"));
        var b = r.Backups.Single();
        Assert.AreEqual("x", b.Name);
        Assert.AreEqual(false, b.Registered);
        Assert.AreEqual("glaze", b.Destination);
        Assert.AreEqual("unregistered", b.Recovery);
        Assert.IsNull(b.LastBackupAt);
        Assert.IsNull(b.LastCompletePassAt);
        CollectionAssert.AreEqual(new[] { "unregistered", "stale" }, b.Health.Select(h => h.Condition).ToArray());
        Assert.IsTrue(b.Health.All(h => h.ReportedKind == "problem"));
        Assert.IsFalse(b.IsRegistered);
        Assert.AreEqual(OverallState.NotSetUp, OverallState.Derive(r));
        Assert.IsEmpty(r.RegisteredBackups);
    }

    [TestMethod]
    public void ANewerContractVersionStillParsesAndAsksForAnUpdate()
    {
        var r = StatusReport.Parse("""{"v": 2, "backups": []}""");
        Assert.IsTrue(r.IsNewerThanSupported);
        Assert.IsFalse(StatusReport.Parse("""{"v": 1}""").IsNewerThanSupported);
        Assert.IsFalse(StatusReport.Parse("{}").IsNewerThanSupported);
    }

    [TestMethod]
    public void DaemonRunningAnotherEngineVersionIsNoticed()
    {
        Assert.IsTrue(StatusReport.Parse("""{"engine_version": "0.2.0", "daemon": {"running": true, "state": "idle", "version": "0.1.0"}}""").DaemonRunsOtherVersion);
        Assert.IsFalse(StatusReport.Parse("""{"engine_version": "0.2.0", "daemon": {"running": true, "state": "idle", "version": "0.2.0"}}""").DaemonRunsOtherVersion);
        Assert.IsFalse(StatusReport.Parse("""{"engine_version": "0.2.0", "daemon": {"running": true, "state": "idle"}}""").DaemonRunsOtherVersion, "unknown versions never count");
        Assert.IsFalse(StatusReport.Parse("""{"engine_version": "0.2.0", "daemon": {"running": false, "state": "stopped", "version": "0.1.0"}}""").DaemonRunsOtherVersion);
    }

    [TestMethod]
    public void DaemonFlags()
    {
        Assert.IsTrue(new DaemonStatus { State = "paused" }.IsPaused);
        Assert.IsTrue(new DaemonStatus { Paused = true, State = "idle" }.IsPaused);
        Assert.IsTrue(new DaemonStatus { Running = false, State = "idle" }.IsStopped);
        Assert.IsTrue(new DaemonStatus { State = "stopped" }.IsStopped);
        Assert.IsTrue(new DaemonStatus { State = "scanning" }.IsWorking);
        Assert.IsTrue(new DaemonStatus { State = "uploading" }.IsWorking);
        Assert.IsFalse(new DaemonStatus { State = "idle" }.IsWorking);
    }

    [TestMethod]
    public void HealthKindComesFromTheEngineFirst()
    {
        Assert.AreEqual(ConditionKind.Progress, T.Health("stale", "x", "progress").Kind);
        Assert.AreEqual(ConditionKind.Problem, T.Health("pending", "x", "problem").Kind);
        Assert.AreEqual(ConditionKind.Informational, T.Health("brand_new", "x", "info").Kind);
        Assert.AreEqual(ConditionKind.Problem, T.Health("brand_new", "x", "problem").Kind);
    }

    [TestMethod]
    public void HealthKindFallsBackToTheTableWithoutKindAndForUnknownKinds()
    {
        Assert.AreEqual(ConditionKind.Progress, T.Health("pending").Kind);
        Assert.AreEqual(ConditionKind.Informational, T.Health("unverified").Kind);
        Assert.AreEqual(ConditionKind.Informational, T.Health("drive_absent").Kind);
        Assert.AreEqual(ConditionKind.Problem, T.Health("drives").Kind);
        Assert.AreEqual(ConditionKind.Problem, T.Health("never_heard_of_it").Kind, "an unknown condition is never hidden");
        Assert.AreEqual(ConditionKind.Progress, T.Health("pending", kind: "from_the_future").Kind, "unknown kind: classify by name");
        Assert.AreEqual(ConditionKind.NotSetUp, T.Health("unregistered", kind: "problem").Kind);
    }

    [TestMethod]
    public void KindIsReadFromThePayload()
    {
        var r = StatusReport.Parse("""
        {"v":1,"daemon":{"running":true,"state":"idle"},"backups":[{"name":"PC","registered":true,"destination":"glaze","sources":["C:\\h"],
         "last_backup_at":1765203600,
         "health":[{"condition":"pending","kind":"progress","detail":"45 files waiting"},{"condition":"mystery","kind":"info","detail":"fyi"}]}]}
        """);
        CollectionAssert.AreEqual(new[] { "progress", "info" }, r.Backups[0].Health.Select(h => h.ReportedKind).ToArray());
        Assert.IsEmpty(r.Backups[0].Problems);
        Assert.AreEqual(OverallState.BackedUp(Strings.FromEpoch(1765203600)), OverallState.Derive(r));
    }

    [TestMethod]
    public void ProblemWording()
    {
        Assert.AreEqual("No backup for 2 days", T.Health("stale", "last complete backup 2d0h ago >24h").Text);
        Assert.AreEqual("No backup for 27 hours", T.Health("stale", "no backup in 27h05").Text);
        Assert.AreEqual("No upload for 27 hours", T.Health("stale", "no backup in 27h05").TextFor(backblaze: true));
        Assert.AreEqual("No recent backup", T.Health("stale", "weird").Text);
        Assert.AreEqual("No completed backup yet", T.Health("stale", "no completed backup recorded").Text);
        Assert.AreEqual("No completed upload yet", T.Health("stale", "No completed backup recorded").TextFor(backblaze: true));
        Assert.AreEqual("3 files couldn’t be uploaded", T.Health("rejected", "3 files rejected").Text);
        Assert.AreEqual("Some files couldn’t be uploaded", T.Health("rejected").Text);
        Assert.AreEqual("1 file couldn't be read", T.Health("unreadable", "1 file can't be read").Text);
        Assert.AreEqual("1,204 files couldn't be read", T.Health("unreadable", "1,204 files can't be read").Text);
        Assert.AreEqual("Some files couldn't be read", T.Health("unreadable").Text);
        Assert.AreEqual("Recovery key not set up", T.Health("recovery", "recovery key not set up (escrowed)").Text);
        Assert.AreEqual("Recovery catalog not published", T.Health("catalog").Text);
        Assert.AreEqual("recovery catalog publication pending for 1h", T.Health("catalog", "recovery catalog publication pending for 1h").Text);
        Assert.AreEqual("This backup belongs to another computer", T.Health("moved", "registered by host X").Text);
        Assert.AreEqual("something new broke", T.Health("future_thing", "something new broke").Text);
        Assert.AreEqual("future thing", T.Health("future_thing").Text);
    }

    [TestMethod]
    public void AbsentDriveNames()
    {
        Assert.AreEqual("Photos SSD", new AbsentSource { Path = @"E:\Photos SSD", Label = "Photos SSD" }.DisplayName);
        Assert.AreEqual("Archive", new AbsentSource { Path = @"E:\Archive", Label = @"E:\Archive" }.DisplayName, "a label that is a path is not friendly");
        Assert.AreEqual("Archive", new AbsentSource { Path = "/Volumes/Archive", Label = "/Volumes/Archive" }.DisplayName);
        Assert.AreEqual("share", new AbsentSource { Path = @"\\nas\share", Label = null }.DisplayName);
        Assert.AreEqual("Photos", new AbsentSource { Path = @"F:\Photos\", Label = "" }.DisplayName);
        Assert.AreEqual("E:", new AbsentSource { Path = @"E:\", Label = null }.DisplayName, "a bare drive is its letter");
    }

    [TestMethod]
    public void DestinationNames()
    {
        Assert.AreEqual("Backblaze", T.Backup(destination: "backblaze").DestinationName);
        Assert.AreEqual("Glaze server", new BackupStatus { Name = "a" }.DestinationName);
        Assert.AreEqual("nas.local", new BackupStatus { Name = "a", Server = "https://nas.local:8443/x" }.DestinationName);
        Assert.AreEqual("production", new BackupStatus { Name = "a", Server = "production" }.DestinationName);
    }

    [TestMethod]
    public void ADisplayNamePrefersTheLabel()
    {
        Assert.AreEqual("Home NAS", T.Backup(name: "Home-NAS", label: "Home NAS").DisplayName);
        Assert.AreEqual("Home-NAS", T.Backup(name: "Home-NAS").DisplayName);
        Assert.AreEqual("Home-NAS", T.Backup(name: "Home-NAS", label: "").DisplayName);
    }

    [TestMethod]
    public void LastActivityTextHasNoVerb()
    {
        Assert.AreEqual("5 minutes ago", T.Backup(lastBackupAt: T.Ago(300)).LastActivityText(T.Now));
        Assert.AreEqual("Not finished yet", T.Backup().LastActivityText(T.Now));
    }
}
