using Glaze.Core;

namespace Glaze.Core.Tests;

[TestClass]
public sealed class LicenseTests
{
    private static LicensePaneModel Pane(string fixture) => LicensePaneModel.From(UpdateLicenseFixtures.License(fixture));

    [TestMethod]
    public void EveryFixtureBuilds()
    {
        foreach (var name in UpdateLicenseFixtures.LicenseNames) Assert.IsNotNull(Pane(name), name);
        Assert.ThrowsExactly<ArgumentException>(() => UpdateLicenseFixtures.License("nope"));
    }

    [TestMethod]
    public void UnregisteredIsQuietAndOffersSupport()
    {
        var p = Pane("unregistered");
        Assert.AreEqual("Unregistered", p.StatusTitle);
        Assert.AreEqual("Glaze works fully without a license. A supporter license pays for its development and removes this note.", p.StatusDetail);
        Assert.IsNull(p.Notice);
        Assert.IsTrue(p.ShowsSupport);
        Assert.IsFalse(p.ShowsStored);
        Assert.IsFalse(p.ShowsCheck);
        Assert.AreEqual("Enter license…", p.EnterLabel);
    }

    [TestMethod]
    public void FamilySupporterShowsPlanRenewalAndName()
    {
        var p = Pane("supporter");
        Assert.AreEqual("Supporter license", p.StatusTitle);
        Assert.AreEqual("Family, through 20 December 2027 · The Bērziņš family", p.StatusDetail);
        Assert.IsTrue(p.StatusIsSupporter);
        Assert.IsFalse(p.ShowsSupport);
        Assert.IsTrue(p.ShowsStored);
        Assert.IsTrue(p.ShowsCheck);
        Assert.IsNull(p.Notice);
        Assert.AreEqual("Use a different license…", p.EnterLabel);
    }

    [TestMethod]
    public void PersonalAndMinimalSupporters()
    {
        Assert.AreEqual("Personal, through 20 December 2027 · Alex Berzins", Pane("supporter-personal").StatusDetail);
        Assert.AreEqual("Through 20 December 2027", Pane("supporter-minimal").StatusDetail);
    }

    [TestMethod]
    public void EndingSoonAsksForRenewalButStaysSupporter()
    {
        var p = Pane("ending-soon");
        Assert.IsTrue(p.StatusIsSupporter);
        Assert.AreEqual(NoticeSeverity.Informational, p.Notice!.Severity);
        Assert.AreEqual("Your supporter license is up for renewal", p.Notice.Title);
        Assert.AreEqual("It runs through 31 December 2026. Check license picks up a renewal, or manage your subscription.", p.Notice.Message);
        Assert.AreEqual(LicenseAction.ManageSubscription, p.NoticeAction);
        Assert.IsFalse(p.ShowsSupport);
    }

    [TestMethod]
    public void EndedIsMarkedWarnsAndOffersSupportAgain()
    {
        var p = Pane("ended");
        Assert.AreEqual(NoticeSeverity.Warning, p.Notice!.Severity);
        Assert.AreEqual("Supporter license ended", p.Notice.Title);
        Assert.AreEqual("It ran until 20 October 2026. Renewing removes the Unregistered note again.", p.Notice.Message);
        Assert.AreEqual("Unregistered", p.StatusTitle);
        Assert.IsTrue(p.ShowsSupport);
        Assert.IsTrue(p.ShowsCheck);
        Assert.IsTrue(p.ShowsStored);
    }

    [TestMethod]
    public void OtherAppAndNotValidAreExplainedAndUnregistered()
    {
        var other = Pane("other-app");
        Assert.AreEqual("This license is for another app", other.Notice!.Title);
        Assert.AreEqual("It doesn’t cover Glaze, so Glaze stays unregistered. Nothing else changes.", other.Notice.Message);
        Assert.AreEqual("Unregistered", other.StatusTitle);
        Assert.IsFalse(other.ShowsCheck);

        var bad = Pane("not-valid");
        Assert.AreEqual(NoticeSeverity.Error, bad.Notice!.Severity);
        Assert.AreEqual("This license can’t be read", bad.Notice.Title);
        Assert.AreEqual("The signature doesn’t match, so the text may have been changed or cut short.", bad.Notice.Message);
        Assert.IsTrue(bad.ShowsSupport);
    }

    [TestMethod]
    public void CheckResultsAreSaid()
    {
        Assert.AreEqual("Up to date. Paid through 20 December 2027.", Pane("check-up-to-date").Result);
        Assert.AreEqual("License renewed through 20 December 2027.", Pane("check-renewed").Result);
        Assert.AreEqual("License added from the link you opened.", Pane("link-added").Result);
        Assert.AreEqual("Couldn’t reach the license server. Your license is unchanged.", Pane("check-failed").Error);
        Assert.IsTrue(Pane("checking").Checking);
    }

    [TestMethod]
    public void DraftsOpenTheDialogs()
    {
        var entry = UpdateLicenseFixtures.License("entry-error").Draft!;
        Assert.AreEqual("The signature doesn’t match, so the text may have been changed or cut short.", entry.Error);
        var link = UpdateLicenseFixtures.License("from-link").Draft!;
        Assert.AreEqual("From the license link you opened. Add it to replace the current license?", link.Note);
        Assert.IsTrue(UpdateLicenseFixtures.License("replace").Draft!.Replacing);
        Assert.IsTrue(UpdateLicenseFixtures.License("remove").Draft!.ConfirmsRemoval);
        Assert.IsNull(UpdateLicenseFixtures.License("supporter").Draft);
    }

    [TestMethod]
    public void ThePaneShowsTheBuyerEmailWhenTheLicenseCarriesOne()
    {
        var today = new DateOnly(2027, 1, 1);
        LicensePaneModel Pane(LicenseState s) => LicensePaneModel.From(new LicenseView(s, UpdateLicenseFixtures.Token, Today: today));
        Assert.AreEqual("jane@example.com", Pane(LicenseState.Supporter(UpdateLicenseFixtures.FamilyPayload)).Email);
        Assert.AreEqual("jane@example.com", Pane(LicenseState.Ended(UpdateLicenseFixtures.FamilyPayload)).Email);
        Assert.AreEqual("jane@example.com", Pane(LicenseState.OtherApp(UpdateLicenseFixtures.FamilyPayload)).Email);
        Assert.IsNull(Pane(LicenseState.Supporter(UpdateLicenseFixtures.MinimalPayload)).Email);
        Assert.IsNull(Pane(LicenseState.Unregistered).Email);
    }

    [TestMethod]
    public void StateFollowsPaidThroughPlusGrace()
    {
        var p = UpdateLicenseFixtures.FamilyPayload; // pt 2027-12-20
        Assert.AreEqual(LicenseStateKind.Supporter, LicenseState.Of(p, "backups", new DateOnly(2027, 12, 20)).Kind);
        Assert.AreEqual(LicenseStateKind.Supporter, LicenseState.Of(p, "backups", new DateOnly(2028, 1, 19)).Kind);
        Assert.AreEqual(LicenseStateKind.Ended, LicenseState.Of(p, "backups", new DateOnly(2028, 1, 20)).Kind);
        Assert.AreEqual(LicenseStateKind.OtherApp, LicenseState.Of(UpdateLicenseFixtures.OtherAppPayload, "backups", new DateOnly(2027, 1, 1)).Kind);
        Assert.AreEqual(LicenseStateKind.Supporter, LicenseState.Of(UpdateLicenseFixtures.MinimalPayload, "backups", new DateOnly(2027, 1, 1)).Kind); // "*"
        Assert.AreEqual(LicenseStateKind.Ended, LicenseState.Of(p with { Pt = "2027-13-40" }, "backups", new DateOnly(2027, 1, 1)).Kind);
    }

    [TestMethod]
    public void MarkingShowsForEveryStateButASupporter()
    {
        Assert.IsTrue(LicenseState.Unregistered.ShowsMarking);
        Assert.IsTrue(LicenseState.NotValid(LicenseFailure.UnknownKey).ShowsMarking);
        Assert.IsFalse(LicenseState.Supporter(UpdateLicenseFixtures.FamilyPayload).ShowsMarking);
    }

    [TestMethod]
    public void EntryStubReadsPastedText()
    {
        Assert.IsNull(LicenseEntry.Stub(UpdateLicenseFixtures.Token));
        Assert.IsNull(LicenseEntry.Stub("  PSS14ZnWQjH7bUqvRkM9e\n2xTcPd8LsYfNa3 "));
        Assert.AreEqual(LicenseFailure.Malformed, LicenseEntry.Stub("hello")!.Failure);
        Assert.AreEqual(LicenseFailure.Malformed, LicenseEntry.Stub("PSS1abc")!.Failure);
        Assert.AreEqual(LicenseFailure.UnsupportedVersion, LicenseEntry.Stub("PSS2abcdef")!.Failure);
        Assert.AreEqual("The text isn’t a complete license. Copy all of it, from PSS1 to the end.", LicenseEntry.Stub("x")!.Message);
    }

    [TestMethod]
    public void Wording()
    {
        Assert.AreEqual("Unregistered · Support Glaze…", LicenseText.MenuItem);
        Assert.AreEqual("Family", LicenseText.PlanName("family"));
        Assert.AreEqual("20 December 2027", LicenseText.Date("2027-12-20"));
        Assert.AreEqual("garbage", LicenseText.Date("garbage"));
        Assert.AreEqual("This license is for another app. It doesn’t cover Glaze, so it wasn’t added.",
            LicenseText.EntryError(new LicenseEntryError(LicenseEntryErrorKind.NotForThisApp)));
    }
}
