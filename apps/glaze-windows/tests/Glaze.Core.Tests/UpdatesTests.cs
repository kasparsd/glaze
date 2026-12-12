using Glaze.Core;

namespace Glaze.Core.Tests;

[TestClass]
public sealed class UpdatesTests
{
    private static readonly DateTimeOffset Now = UpdateLicenseFixtures.Now;

    private static UpdatesPaneModel Pane(string fixture) => UpdatesPaneModel.From(UpdateLicenseFixtures.Update(fixture), Now);

    [TestMethod]
    public void EveryFixtureBuilds()
    {
        foreach (var name in UpdateLicenseFixtures.UpdateNames) Assert.IsNotNull(Pane(name), name);
        Assert.ThrowsExactly<ArgumentException>(() => UpdateLicenseFixtures.Update("nope"));
    }

    [TestMethod]
    public void ChangelogParsesBlocksInOrder()
    {
        var log = UpdateLicenseFixtures.FixtureChangelog;
        Assert.HasCount(2, log.Releases);
        var r = log.Release("0.2.0")!;
        Assert.AreEqual("2026-12-20", r.Date);
        CollectionAssert.AreEqual(
            new[] { ChangelogBlockKind.Paragraph, ChangelogBlockKind.Bullet, ChangelogBlockKind.Bullet },
            r.Blocks.Select(b => b.Kind).ToArray());
        Assert.StartsWith("**Fixed:**", r.Blocks[2].Text);
    }

    [TestMethod]
    public void ChangelogSkipsUnreleasedAndJoinsWrappedLines()
    {
        var log = Changelog.Parse("Intro\n\n## Unreleased\n- not yet\n\n## [0.3.0] (2027-01-01)\nA long\nsentence.\n\n### More\n- one\n  continued\n");
        Assert.HasCount(1, log.Releases);
        var r = log.Releases[0];
        Assert.AreEqual("0.3.0", r.Version);
        Assert.AreEqual("2027-01-01", r.Date);
        Assert.AreEqual("A long sentence.", r.Blocks[0].Text);
        Assert.AreEqual(ChangelogBlockKind.Heading, r.Blocks[1].Kind);
        Assert.AreEqual("one continued", r.Blocks[2].Text);
    }

    [TestMethod]
    public void ChangelogFeedNotesWithoutHeadingBecomeOneRelease()
    {
        var log = Changelog.Parse("Fixes a thing.\n\n- **Important:** do it.", "0.2.1");
        Assert.AreEqual("0.2.1", log.Releases.Single().Version);
        Assert.HasCount(2, log.Releases.Single().Blocks);
    }

    [TestMethod]
    public void VersionsCompareNumerically()
    {
        Assert.IsGreaterThan(0, Changelog.Compare("0.10.0", "0.9.1"));
        Assert.AreEqual(0, Changelog.Compare("1.0", "1.0.0"));
        Assert.IsLessThan(0, Changelog.Compare("0.1.0", "0.2.0"));
        var log = UpdateLicenseFixtures.FixtureChangelog;
        Assert.AreEqual("0.2.0", log.ReleasesAfter("0.1.0", "0.2.0").Single().Version);
        Assert.AreEqual("0.1.0", log.ReleasesThrough("0.1.0").Single().Version);
    }

    [TestMethod]
    public void InlineMarkdown()
    {
        var spans = Glaze.Core.InlineMarkdown.Parse("**Fixed:** the `menu` is *fast*, see [notes](https://x.y/z) and snake_case_name.");
        Assert.AreEqual(InlineStyle.Bold, spans[0].Style);
        Assert.AreEqual("Fixed:", spans[0].Text);
        Assert.IsTrue(spans.Any(s => s is { Style: InlineStyle.Code, Text: "menu" }));
        Assert.IsTrue(spans.Any(s => s is { Style: InlineStyle.Italic, Text: "fast" }));
        Assert.IsTrue(spans.Any(s => s is { Style: InlineStyle.Link, Url: "https://x.y/z" }));
        Assert.AreEqual("snake_case_name.", spans[^1].Text.TrimStart(' ', 'a', 'n', 'd'));
        Assert.IsFalse(spans.Any(s => s.Style == InlineStyle.Italic && s.Text.Contains("case")));
    }

    [TestMethod]
    public void IdleShowsVersionAndLastCheck()
    {
        var p = Pane("idle");
        Assert.AreEqual("Glaze 0.1.0 (412)", p.VersionHeader);
        Assert.AreEqual("Last checked 3 hours ago", p.StatusText);
        Assert.IsNull(p.News);
        Assert.IsTrue(p.CheckEnabled);
        Assert.IsFalse(p.Checking);
        Assert.AreEqual(NavBadge.None, p.Badge);
        Assert.IsTrue(p.ShowsAutomatic && p.ShowsAutoDownload && p.AutoCheck && !p.AutoDownload);
        Assert.HasCount(1, p.History); // 0.2.0 is not part of 0.1.0
    }

    [TestMethod]
    public void CheckingDisablesTheButtonAndSaysSo()
    {
        var p = Pane("checking");
        Assert.AreEqual("Checking for updates…", p.StatusText);
        Assert.IsTrue(p.Checking);
        Assert.IsFalse(p.CheckEnabled);
    }

    [TestMethod]
    public void UpToDateNamesTheCheck()
    {
        Assert.AreEqual("Glaze is up to date. Checked just now.", Pane("up-to-date").StatusText);
    }

    [TestMethod]
    public void AvailableOffersDownloadAndInstall()
    {
        var p = Pane("available");
        var n = p.News!;
        Assert.AreEqual(NoticeSeverity.Informational, n.Severity);
        Assert.AreEqual("Glaze 0.2.0 is available", n.Title);
        Assert.AreEqual(UpdateText.Reassurance, n.Message);
        Assert.AreEqual(UpdateAction.DownloadAndInstall, n.Primary);
        Assert.AreEqual(UpdateAction.Skip, n.Secondary);
        Assert.IsTrue(n.Closable); // Later
        Assert.IsFalse(p.CheckEnabled);
        Assert.AreEqual(NavBadge.Update, p.Badge);
        var notes = p.NewsNotes.Single();
        Assert.AreEqual("What’s new in Glaze 0.2.0", notes.Header);
        Assert.AreEqual("Released 20 Dec 2026.", notes.Description);
        Assert.HasCount(3, notes.Blocks);
    }

    [TestMethod]
    public void ImportantUpdateIsAWarningAndBadgesAsImportant()
    {
        var p = Pane("important");
        Assert.AreEqual(NoticeSeverity.Warning, p.News!.Severity);
        Assert.AreEqual("Important update: Glaze 0.2.1", p.News.Title);
        Assert.StartsWith("Marked important", p.News.Message);
        Assert.AreEqual(NavBadge.Important, p.Badge);
    }

    [TestMethod]
    public void DownloadingShowsProgressAndCancel()
    {
        var n = Pane("downloading").News!;
        Assert.AreEqual("Downloading Glaze 0.2.0…", n.Title);
        Assert.IsTrue(n.ShowsProgress);
        Assert.AreEqual(0.4, n.Progress);
        Assert.AreEqual(UpdateAction.Cancel, n.Primary);
        Assert.IsFalse(n.Closable);
        Assert.IsNull(Pane("preparing").News!.Progress);
    }

    [TestMethod]
    public void ReadyToInstallOffersRestart()
    {
        var n = Pane("ready").News!;
        Assert.AreEqual(NoticeSeverity.Success, n.Severity);
        Assert.AreEqual("Glaze 0.2.0 is ready to install", n.Title);
        Assert.AreEqual(UpdateAction.RestartToUpdate, n.Primary);
        Assert.IsTrue(n.Closable);
        Assert.AreEqual("Restart to update", UpdateText.ActionLabel(n.Primary));
        var installing = Pane("installing").News!;
        Assert.AreEqual("Installing Glaze 0.2.0…", installing.Title);
        Assert.IsTrue(installing.ShowsProgress);
    }

    [TestMethod]
    public void AfterAnUpdateShowsWhatChanged()
    {
        var p = Pane("after-update");
        Assert.AreEqual("Glaze 0.2.0 (420)", p.VersionHeader);
        Assert.AreEqual("Glaze was updated to 0.2.0", p.News!.Title);
        Assert.AreEqual("You had 0.1.0. Here’s what changed.", p.News.Message);
        Assert.AreEqual(NoticeSeverity.Success, p.News.Severity);
        Assert.AreEqual("Glaze 0.2.0 — 20 Dec 2026", p.NewsNotes.Single().Header);
        Assert.HasCount(2, p.History);
    }

    [TestMethod]
    public void AfterAnUpdateFromAnUnlistedVersionShowsOwnNotes()
    {
        var s = UpdateLicenseFixtures.Update("after-update") with { UpdatedFrom = "0.0.5" };
        Assert.HasCount(2, UpdatesPaneModel.WhatsNew(s));
        var s2 = s with { UpdatedFrom = "0.2.0" };
        Assert.HasCount(1, UpdatesPaneModel.WhatsNew(s2)); // not listed after: its own
    }

    [TestMethod]
    public void FailedCheckIsAnErrorWithTryAgain()
    {
        var n = Pane("failed").News!;
        Assert.AreEqual(NoticeSeverity.Error, n.Severity);
        Assert.AreEqual("Couldn’t check for updates", n.Title);
        Assert.AreEqual("The update server couldn’t be reached.", n.Message);
        Assert.AreEqual(UpdateAction.TryAgain, n.Primary);
    }

    [TestMethod]
    public void BuildWithoutAFeedDoesNotCheck()
    {
        var p = Pane("unavailable");
        Assert.AreEqual("This build of Glaze doesn't check for updates.", p.StatusText);
        Assert.IsFalse(p.ShowsCheck);
        Assert.IsFalse(p.ShowsAutomatic);
        Assert.IsNull(p.News);
    }

    [TestMethod]
    public void EngineNewerThanGlazeSaysSo()
    {
        var e = Pane("engine-newer").Engine!;
        Assert.AreEqual(NoticeSeverity.Warning, e.Severity);
        Assert.AreEqual("This computer's backup engine is newer than Glaze. Update Glaze to see everything.", e.Message);
        Assert.IsNull(Pane("idle").Engine);
    }

    [TestMethod]
    public void AutomaticDownloadsNeedAutomaticChecks()
    {
        var s = UpdateLicenseFixtures.Update("idle") with { AutoCheck = false };
        var p = UpdatesPaneModel.From(s, Now);
        Assert.IsFalse(p.AutoDownloadEnabled);
        var none = UpdatesPaneModel.From(s with { AllowsAutomaticUpdates = false }, Now);
        Assert.IsFalse(none.ShowsAutoDownload);
    }

    [TestMethod]
    public void NoteWithoutBodyIsSaid()
    {
        var s = UpdateLicenseFixtures.Update("idle") with { Phase = UpdatePhase.Available(new UpdateOffer("0.2.0", "420")) };
        var notes = UpdatesPaneModel.From(s, Now).NewsNotes.Single();
        Assert.AreEqual(UpdateText.NoNotes, notes.EmptyText);
    }

    [TestMethod]
    public void MenuWording()
    {
        Assert.AreEqual("Check for updates…", UpdateText.MenuItemTitle(UpdatePhase.Idle));
        var s = UpdateLicenseFixtures.Update("available");
        Assert.AreEqual("Update available…", UpdateText.MenuItemTitle(s.Phase));
        Assert.AreEqual("Glaze 0.2.0 is available", UpdateText.MenuNote(s));
        var ready = UpdateLicenseFixtures.Update("ready");
        Assert.AreEqual("Install update…", UpdateText.MenuItemTitle(ready.Phase));
        Assert.AreEqual("Glaze 0.2.0 installs when Glaze quits", UpdateText.MenuNote(ready));
        Assert.AreEqual("Important update: Glaze 0.2.1", UpdateText.MenuNote(UpdateLicenseFixtures.Update("important")));
        Assert.AreEqual("Glaze was updated to 0.2.0", UpdateText.MenuNote(UpdateLicenseFixtures.Update("after-update")));
        Assert.IsNull(UpdateText.MenuNote(UpdateLicenseFixtures.Update("idle")));
    }
}
