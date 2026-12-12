using System.Globalization;
using Glaze.Core;

namespace Glaze.Core.Tests;

[TestClass]
public sealed class StringsTests
{
    private static string Rel(double secondsAgo) => Strings.RelativeTime(T.At(secondsAgo), T.Now);

    [TestMethod]
    public void RelativeTime()
    {
        Assert.AreEqual("just now", Rel(5));
        Assert.AreEqual("just now", Rel(59));
        Assert.AreEqual("1 minute ago", Rel(60));
        Assert.AreEqual("5 minutes ago", Rel(300));
        Assert.AreEqual("59 minutes ago", Rel(3599));
        Assert.AreEqual("1 hour ago", Rel(3600));
        Assert.AreEqual("3 hours ago", Rel(3 * 3600 + 5));
        Assert.AreEqual("23 hours ago", Rel(23 * 3600 + 3599));
        Assert.AreEqual("yesterday", Rel(86400 + 1));
        Assert.AreEqual("3 days ago", Rel(3 * 86400));
        Assert.AreEqual("29 days ago", Rel(29 * 86400));
        Assert.AreEqual("1 month ago", Rel(45 * 86400));
        Assert.AreEqual("11 months ago", Rel(335 * 86400));
        Assert.AreEqual("1 year ago", Rel(365 * 86400));
        Assert.AreEqual("2 years ago", Rel(800 * 86400));
    }

    [TestMethod]
    public void ADateInTheFutureReadsJustNow()
    {
        Assert.AreEqual("just now", Strings.RelativeTime(T.Now.AddMinutes(5), T.Now));
    }

    [TestMethod]
    public void RelativeTimeUsesTheInjectedNow()
    {
        var then = new DateTimeOffset(2026, 1, 1, 12, 0, 0, TimeSpan.Zero);
        Assert.AreEqual("2 hours ago", Strings.RelativeTime(then, then.AddHours(2)));
        // Time zones don't matter: it is an instant.
        Assert.AreEqual("2 hours ago", Strings.RelativeTime(then.ToOffset(TimeSpan.FromHours(2)), then.AddHours(2).ToOffset(TimeSpan.FromHours(-5))));
    }

    [TestMethod]
    public void LastBackupWording()
    {
        Assert.AreEqual("Backed up 5 minutes ago", Strings.LastBackup(T.At(300), T.Now));
        Assert.AreEqual("Not backed up yet", Strings.LastBackup(null, T.Now));
        Assert.AreEqual("Backed up 5 minutes ago", OverallState.BackedUp(T.At(300)).Detail(T.Now));
    }

    [TestMethod]
    public void NumbersUseTheDisplayCulture()
    {
        Assert.AreEqual("30,345", Strings.Count(30345));
        Assert.AreEqual("1 file", Strings.Plural(1, "file", "files"));
        Assert.AreEqual("0 files", Strings.Plural(0, "file", "files"));
        Assert.AreEqual("120,345 files", Strings.Plural(120345, "file", "files"));
        var before = Strings.DisplayCulture;
        try
        {
            Strings.DisplayCulture = CultureInfo.GetCultureInfo("de-DE");
            var s = Strings.Count(30345);
            // Invariant-globalization hosts have no German data: the grouping is then the invariant one.
            Assert.IsTrue(s is "30.345" or "30,345", s);
        }
        finally { Strings.DisplayCulture = before; }
    }

    [TestMethod]
    public void ButtonLabelsAreSentenceCaseWithTheWindowsWords()
    {
        Assert.AreEqual("Back up now", Strings.PrimaryLabel(PrimaryAction.BackUpNow));
        Assert.AreEqual("Working…", Strings.PrimaryLabel(PrimaryAction.BackUpNow, working: true));
        Assert.AreEqual("Resume backups", Strings.PrimaryLabel(PrimaryAction.Resume));
        Assert.AreEqual("Start Glaze backups", Strings.PrimaryLabel(PrimaryAction.Start));
        Assert.AreEqual("Starting…", Strings.PrimaryLabel(PrimaryAction.Start, working: true));
        Assert.AreEqual("Set up Glaze…", Strings.PrimaryLabel(PrimaryAction.SetUp));
        Assert.AreEqual("Finish setting up Glaze…", Strings.PrimaryLabel(PrimaryAction.FinishSetup));
        Assert.AreEqual("Take over backup…", Strings.PrimaryLabel(PrimaryAction.TakeOver));
        Assert.AreEqual("", Strings.PrimaryLabel(PrimaryAction.None));
        Assert.AreEqual("Pause backups", Strings.Pause);
        Assert.AreEqual("Restore files…", Strings.Restore);
        Assert.AreEqual("Settings", Strings.Settings);
        Assert.AreEqual("Exit Glaze", Strings.Exit);
        Assert.AreEqual("Show recovery key…", Strings.ShowRecoveryKey);
        Assert.AreEqual("Open logs…", Strings.OpenLogs);
    }

    [TestMethod]
    public void NoWordingNamesTheMacOrItsTerms()
    {
        var all = new List<string> { Strings.SetUp, Strings.FinishSetup, Strings.TakeOver, Strings.Start, Strings.Resume, Strings.BackUpNow,
            Strings.Pause, Strings.ShowRecoveryKey, Strings.Restore, Strings.OpenLogs, Strings.Settings, Strings.Exit };
        foreach (var k in Enum.GetValues<HealthKind>())
        {
            all.Add(Strings.Headline(k));
        }
        all.AddRange(Fixtures.All.SelectMany(f =>
        {
            var m = Fixtures.Menu(f.Name);
            return new[] { m.Detail ?? "" }.Concat(m.Rows.SelectMany(r => r.Problems.Concat(r.AbsentDrives).Append(r.Title)));
        }));
        foreach (var t in all)
        {
            foreach (var word in new[] { " Mac", "macOS", "menu bar", "Finder", "Full Disk Access", "Quit", "Preferences" })
            {
                Assert.DoesNotContain(word, t, $"\"{t}\" says \"{word}\"");
            }
        }
    }

    [TestMethod]
    public void UiStringsUseTheEllipsisCharacterNotThreeDots()
    {
        foreach (var t in new[] { Strings.SetUp, Strings.FinishSetup, Strings.TakeOver, Strings.Starting, Strings.Working, Strings.ShowRecoveryKey,
                     Strings.Restore, Strings.OpenLogs, Strings.Headline(HealthKind.BackingUp), OverallState.BackingUp(0).Detail(T.Now) })
        {
            Assert.DoesNotContain("...", t);
        }
    }

    [TestMethod]
    public void EachStateReadsAsExpected()
    {
        Assert.AreEqual("Your files are backed up", Strings.Headline(HealthKind.BackedUp));
        Assert.AreEqual("Backing up…", Strings.Headline(HealthKind.BackingUp));
        Assert.AreEqual("First backup in progress", Strings.Headline(HealthKind.FirstBackup));
        Assert.AreEqual("Backups are paused", Strings.Headline(HealthKind.Paused));
        Assert.AreEqual("Uploaded to Backblaze", Strings.Headline(HealthKind.UploadedToBackblaze));
        Assert.AreEqual("Backed up to your server", Strings.Headline(HealthKind.BackedUpAndUploaded));
        Assert.AreEqual("This backup belongs to another computer", Strings.Headline(HealthKind.MovedToAnotherComputer));
        Assert.AreEqual("Needs attention", Strings.Headline(HealthKind.NeedsAttention));
        Assert.AreEqual("Glaze isn't set up yet", Strings.Headline(HealthKind.NotSetUp));
        Assert.AreEqual("Setup isn't finished", Strings.Headline(HealthKind.NeedsSetupFinish));
        Assert.AreEqual("Glaze backups are stopped", Strings.Headline(HealthKind.DaemonStopped));
        Assert.AreEqual("Uploaded 25 minutes ago", OverallState.UploadedToBackblaze(T.At(1500)).Detail(T.Now));
        Assert.AreEqual("Nothing uploaded yet", OverallState.UploadedToBackblaze(null).Detail(T.Now));
        Assert.AreEqual("Uploaded to Backblaze", OverallState.BackedUpAndUploaded(null, null).Detail(T.Now).Split(" · ")[1]);
    }

    [TestMethod]
    public void FixturesUseWindowsPathsAndTheComputerName()
    {
        foreach (var (name, report, _) in Fixtures.All)
        {
            foreach (var path in report?.Backups.SelectMany(b => b.Sources.Concat(b.AbsentSources.Select(a => a.Path))) ?? [])
            {
                Assert.IsTrue(path.Length > 2 && path[1] == ':' && path[2] == '\\', $"{name}: {path}");
            }
        }
        Assert.AreEqual("ALEX-LAPTOP", Fixtures.Get("backed-up").Report!.Backups[0].Name);
    }
}
