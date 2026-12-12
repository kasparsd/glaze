using Glaze.Core;

namespace Glaze.Core.Tests;

[TestClass]
public sealed class SetupTests
{
    static SetupSession Session(string fixture) => new(SetupFixtures.Get(fixture));

    static IEnumerable<string> AllWords(SetupState s)
    {
        var h = SetupContent.Header(s);
        yield return h.Title;
        yield return h.Subtitle;
        var b = SetupContent.Buttons(s, true);
        yield return b.NextLabel;
        yield return SetupContent.StartedLine(s);
        yield return SetupContent.StartedDetail(s);
        if (SetupContent.AdministratorNote(s) is { } n) yield return n;
    }

    [TestMethod]
    public void EveryNamedFixtureLoads()
    {
        foreach (var name in SetupFixtures.Names) Assert.IsNotNull(SetupFixtures.Get(name), name);
        Assert.ThrowsExactly<ArgumentException>(() => SetupFixtures.Get("nope"));
    }

    [TestMethod]
    public void NoFullDiskAccessStep()
    {
        // Windows has no equivalent consent page; the macOS step is not ported.
        CollectionAssert.DoesNotContain(Enum.GetNames<SetupStepKind>(), "FullDiskAccess");
        foreach (var name in SetupFixtures.Names)
            foreach (var w in AllWords(SetupFixtures.Get(name)))
                Assert.IsFalse(w.Contains("Full Disk", StringComparison.OrdinalIgnoreCase), $"{name}: {w}");
    }

    [TestMethod]
    public void WordingIsSentenceCaseAndNeverCallsAnUploadABackup()
    {
        foreach (var name in SetupFixtures.Names)
        {
            var s = SetupFixtures.Get(name);
            foreach (var w in AllWords(s))
            {
                Assert.IsFalse(w.Contains(" Mac", StringComparison.Ordinal) || w.Contains("menu bar", StringComparison.OrdinalIgnoreCase), $"{name}: {w}");
                if (s.IsBackblaze) Assert.IsFalse(w.Contains("backed up", StringComparison.OrdinalIgnoreCase), $"{name}: {w}");
            }
            var next = SetupContent.Buttons(s, false).NextLabel;
            Assert.AreEqual(next, next[..1] + next[1..].ToLowerInvariant().Replace("glaze", "Glaze"), $"{name}: {next}");
        }
        Assert.AreEqual("Start upload", SetupContent.Buttons(SetupFixtures.Get("folders"), false).NextLabel);
        Assert.AreEqual("Start backup", SetupContent.Buttons(SetupFixtures.Get("finish-folders"), false).NextLabel);
        Assert.AreEqual("What should Glaze upload?", SetupContent.Header(SetupFixtures.Get("folders")).Title);
        Assert.AreEqual("What should Glaze back up?", SetupContent.Header(SetupFixtures.Get("finish-folders")).Title);
    }

    [TestMethod]
    public void WelcomeOffersTakeoverOnlyWhenTheBackblazeAppIsInstalled()
    {
        CollectionAssert.AreEqual(new[] { SetupIntent.Backup, SetupIntent.Restore, SetupIntent.Replace }, SetupFixtures.Get("welcome").Intents.ToArray());
        var with = SetupFixtures.Get("welcome-backblaze-app");
        Assert.AreEqual(SetupIntent.Takeover, with.Intents[0]);
        Assert.AreEqual(SetupIntent.Takeover, with.Intent);
    }

    [TestMethod]
    public void WelcomeRoutesByIntentAndSaysWhenNotBuilt()
    {
        var a = Session("welcome-backblaze-app");
        Assert.AreEqual(SetupRequest.None, a.Next());
        Assert.AreEqual(SetupStepKind.Takeover, a.State.Step);

        var b = Session("welcome");
        b.Next();
        Assert.AreEqual(SetupStepKind.SignIn, b.State.Step);

        var c = Session("welcome");
        c.SetIntent(SetupIntent.Restore);
        c.Next();
        Assert.AreEqual(SetupStepKind.Welcome, c.State.Step);
        Assert.IsTrue(c.State.ShowNotBuilt);
        c.SetIntent(SetupIntent.Backup);
        Assert.IsFalse(c.State.ShowNotBuilt);
    }

    [TestMethod]
    public void TakeoverAsksForPermissionOnceThenCarriesOn()
    {
        var s = Session("takeover");
        var first = SetupContent.Buttons(s.State, s.CanGoBack);
        Assert.AreEqual("Check backup", first.NextLabel);
        Assert.IsTrue(first.NextNeedsAdministrator, "the first button starts the elevated helper");
        StringAssert.Contains(SetupContent.AdministratorNote(s.State), "ask for permission once");

        Assert.AreEqual(SetupRequest.CheckTakeover, s.Next());
        Assert.IsTrue(s.State.IsBusy);
        Assert.AreEqual(SetupRequest.None, s.Next(), "busy: a second press does nothing");
        s.CompleteTakeoverCheck(new TakeoverFindings(10, 9, 900, 1, 10), null);

        var second = SetupContent.Buttons(s.State, s.CanGoBack);
        Assert.AreEqual("Take over", second.NextLabel);
        Assert.IsFalse(second.NextNeedsAdministrator, "same elevated session: no second prompt");
        Assert.IsNull(SetupContent.AdministratorNote(s.State));
        Assert.IsNotNull(SetupContent.AlreadyGivenNote(s.State));

        Assert.AreEqual(SetupRequest.TakeOver, s.Next());
        Assert.IsFalse(SetupContent.Buttons(s.State, s.CanGoBack).CancelEnabled, "a takeover writes, so it can't be cancelled");
        Assert.IsFalse(s.CanGoBack);
        s.CompleteTakeover(null);
        Assert.AreEqual(SetupStepKind.Folders, s.State.Step);
        Assert.IsTrue(s.State.TookOver);
        Assert.IsTrue(s.State.IsBackblaze);
    }

    [TestMethod]
    public void DecliningThePermissionPromptKeepsTheShield()
    {
        var s = Session("takeover");
        s.Next();
        s.CompleteTakeoverCheck(null, new TakeoverProblem(SetupText.TakeoverDeclined, PermissionDeclined: true));
        Assert.IsFalse(s.State.ElevatedSessionOpen);
        Assert.IsTrue(SetupContent.Buttons(s.State, true).NextNeedsAdministrator);
        Assert.AreEqual("Check backup", SetupContent.Buttons(s.State, true).NextLabel);
    }

    [TestMethod]
    public void BackStepsToTheWelcomePageUnlessWorking()
    {
        var s = Session("takeover-found");
        Assert.IsTrue(s.CanGoBack);
        s.Back();
        Assert.AreEqual(SetupStepKind.Welcome, s.State.Step);
        Assert.IsNull(s.State.Findings);

        var add = Session("add-signin");
        Assert.IsFalse(add.CanGoBack, "adding a backup has no welcome page");
        Assert.IsFalse(Session("folders").CanGoBack, "the key is shown once; no way back to it");
    }

    [TestMethod]
    public void SignInNeedsAValidFormAndSkipsNothing()
    {
        var s = Session("welcome");
        s.Next();
        Assert.IsFalse(s.State.CanSignIn);
        s.SetEmail("alex@example.com");
        s.SetPassword("hunter22");
        Assert.IsTrue(s.State.CanSignIn);
        s.SetChoice(DestinationChoice.GlazeServer);
        Assert.IsFalse(s.State.CanSignIn, "a Glaze server needs a URL");
        s.SetServerUrl("backup.example.com");
        Assert.IsFalse(s.State.CanSignIn, "no scheme");
        s.SetServerUrl("https://backup.example.com");
        Assert.IsTrue(s.State.CanSignIn);

        Assert.AreEqual(SetupRequest.SignIn, s.Next());
        Assert.AreEqual("Signing in…", s.State.BusyText);
        s.CompleteSignInNeedsCode("totp");
        Assert.AreEqual(SetupStepKind.Code, s.State.Step);
        Assert.IsFalse(s.State.CanSubmitCode);
        s.SetAnswer("482");
        Assert.AreEqual(SetupRequest.SubmitCode, s.Next());
        s.CompleteRegistered(Key());
        Assert.AreEqual(SetupStepKind.RecoveryKey, s.State.Step);
        Assert.AreEqual("", s.State.Password, "the password is dropped once registered");
    }

    static string Key() => "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567";

    [TestMethod]
    public void SignInShowsTheShieldUntilTheHelperIsRunning()
    {
        Assert.IsTrue(SetupContent.Buttons(SetupFixtures.Get("signin"), true).NextNeedsAdministrator);
        Assert.IsFalse(SetupContent.Buttons(SetupFixtures.Get("code"), true).NextNeedsAdministrator);
        Assert.IsFalse(SetupContent.Buttons(SetupFixtures.Get("folders"), true).NextNeedsAdministrator);
        Assert.IsTrue(SetupContent.Buttons(SetupFixtures.Get("finish-folders"), true).NextNeedsAdministrator, "a resumed setup starts its own helper");
        Assert.IsTrue(SetupContent.Buttons(SetupFixtures.Get("new-key-intro"), true).NextNeedsAdministrator);
        Assert.IsFalse(SetupContent.Buttons(SetupFixtures.Get("keep-in-view"), true).NextNeedsAdministrator);
    }

    [TestMethod]
    public void RejectedPasswordStaysOnTheSignInPageWithTheError()
    {
        var s = Session("signin");
        s.Next();
        s.CompleteSignInFailed(SetupText.BadPassword);
        Assert.AreEqual(SetupStepKind.SignIn, s.State.Step);
        Assert.AreEqual(SetupText.BadPassword, s.State.Error);
        Assert.IsFalse(s.State.IsBusy);
        s.SetPassword("x");
        Assert.IsNull(s.State.Error, "typing clears the error");
    }

    [TestMethod]
    public void SmsCodeCanBeSentAgainOnlyForSms()
    {
        var sms = Session("code-sms-error");
        Assert.AreEqual(SetupRequest.SignIn, sms.ResendCode());
        Assert.IsTrue(sms.State.CodeResent);
        Assert.IsNull(sms.State.Error);
        Assert.AreEqual(SetupRequest.None, Session("code").ResendCode());
    }

    [TestMethod]
    public void RecoveryKeyGatesNextAndIsShownBeforeFolders()
    {
        var s = Session("recovery-key-after-signin");
        Assert.IsTrue(s.State.HasUnsavedRecoveryKey);
        Assert.IsFalse(SetupContent.Buttons(s.State, false).NextEnabled);
        Assert.AreEqual(SetupRequest.None, s.Next());
        Assert.AreEqual(SetupStepKind.RecoveryKey, s.State.Step);
        s.SetRecoveryConfirmed(true);
        Assert.IsFalse(s.State.HasUnsavedRecoveryKey);
        Assert.IsTrue(SetupContent.Buttons(s.State, false).NextEnabled);
        s.Next();
        Assert.AreEqual(SetupStepKind.Folders, s.State.Step);
    }

    [TestMethod]
    public void NewKeyFlowEndsInDoneAndHasNoStepCount()
    {
        var s = Session("new-key-intro");
        Assert.IsNull(SetupContent.Progress(s.State));
        var b = SetupContent.Buttons(s.State, false);
        Assert.AreEqual("Create new key", b.NextLabel);
        Assert.IsTrue(b.NextIsDestructive);
        Assert.AreEqual(SetupRequest.CreateNewKey, s.Next());
        s.CompleteNewKey(Key());
        Assert.AreEqual("Done", SetupContent.Buttons(s.State, false).NextLabel);
        s.SetRecoveryConfirmed(true);
        Assert.AreEqual(SetupRequest.Close, s.Next());
    }

    [TestMethod]
    public void FoldersStartTheBackupThenKeepGlazeInView()
    {
        var s = Session("folders");
        s.RemoveFolder(@"C:\Users\alex");
        s.RemoveFolder(@"E:\Photos\Family");
        Assert.IsFalse(SetupContent.Buttons(s.State, false).NextEnabled, "no folders, no start");
        s.AddFolder(@"E:\Photos");
        s.AddFolder(@"E:\Photos");
        Assert.AreEqual(1, s.State.Folders.Count);

        Assert.AreEqual(SetupRequest.StartBackup, s.Next());
        Assert.AreEqual(SetupStepKind.Finishing, s.State.Step);
        Assert.IsFalse(SetupContent.Buttons(s.State, false).ShowCancel);
        Assert.AreEqual(SetupRequest.None, s.CompleteBackupStarted());
        Assert.AreEqual(SetupStepKind.KeepInView, s.State.Step);
        Assert.AreEqual("Done", SetupContent.Buttons(s.State, false).NextLabel);
        Assert.IsFalse(SetupContent.Buttons(s.State, false).ShowCancel);
        Assert.AreEqual(SetupRequest.Close, s.Next());
    }

    [TestMethod]
    public void AddingABackupClosesWithoutKeepInView()
    {
        var s = Session("add-folders");
        Assert.AreEqual(SetupRequest.StartBackup, s.Next());
        Assert.AreEqual(SetupRequest.Close, s.CompleteBackupStarted());
        Assert.IsNull(SetupContent.Progress(s.State));
    }

    [TestMethod]
    public void AddingChecksTheNameAndOffersTheSameFoldersAsAnother()
    {
        var s = Session("add-signin");
        s.SetEmail("alex@example.com");
        s.SetPassword("x");
        Assert.IsTrue(s.State.CanSignIn);
        s.SetDisplayName("alex-laptop");
        Assert.IsTrue(s.State.IsNameTaken);
        Assert.IsFalse(s.State.CanSignIn);
        s.SetDisplayName("");
        Assert.AreEqual("offsite.example.com", s.State.DefaultDisplayName);

        var f = Session("add-folders");
        f.AddFoldersFrom(f.State.ExistingBackups[0]);
        Assert.AreEqual(2, f.State.Folders.Count);
        f.AddFoldersFrom(f.State.ExistingBackups[0]);
        Assert.AreEqual(2, f.State.Folders.Count, "no duplicates");
    }

    [TestMethod]
    public void StepCountIsThePathTheyChose()
    {
        string P(string fixture) => SetupContent.Progress(SetupFixtures.Get(fixture))?.ToString() ?? "none";
        Assert.AreEqual("none", P("welcome"));
        Assert.AreEqual("Step 1 of 4", P("signin"));
        Assert.AreEqual("Step 1 of 4", P("code"), "the code belongs to the sign-in step");
        Assert.AreEqual("Step 2 of 4", P("recovery-key"));
        Assert.AreEqual("Step 3 of 4", P("folders"));
        Assert.AreEqual("Step 3 of 4", P("finishing"));
        Assert.AreEqual("Step 4 of 4", P("keep-in-view"));
        Assert.AreEqual("Step 1 of 3", P("takeover"));
        Assert.AreEqual("Step 1 of 3", P("takeover-running"));
        Assert.AreEqual("Step 2 of 3", P("takeover-folders"));
        Assert.AreEqual("Step 1 of 2", P("finish-folders"));
        Assert.AreEqual("none", P("add-signin"));
        Assert.AreEqual("none", P("new-key"));
    }

    [TestMethod]
    public void EveryStepHasAHeaderAndEscapeWorks()
    {
        foreach (var name in SetupFixtures.Names)
        {
            var s = SetupFixtures.Get(name);
            var h = SetupContent.Header(s);
            Assert.IsTrue(h.Title.Length > 0 && h.Subtitle.Length > 0, name);
            var b = SetupContent.Buttons(s, false);
            Assert.AreEqual(s.Step is not (SetupStepKind.KeepInView or SetupStepKind.Finishing), b.ShowCancel, name);
        }
    }

    [TestMethod]
    public void RecoveryKeyRowsAreBalanced()
    {
        var rows = SetupRules.RecoveryKeyRows(Key());
        Assert.AreEqual(2, rows.Count);
        Assert.AreEqual("ABCD", rows[0][0]);
        Assert.AreEqual(4, rows[1].Count);
        Assert.AreEqual(2, SetupRules.RecoveryKeyRows("ABCD-EFGH-IJKL-MNOP-QRST-UVWX").Count);
        Assert.AreEqual(3, SetupRules.RecoveryKeyRows("ABCDEFGHIJKLMNOPQRSTUVWX")[0].Count, "an unbroken key is cut into groups of four");
    }

    [TestMethod]
    public void SizesAndNames()
    {
        Assert.AreEqual("120,102 files, 412 GB", SetupRules.FilesAndSize(120_102, 412_000_000_000));
        Assert.AreEqual("243 files, 1.3 GB", SetupRules.FilesAndSize(243, 1_300_000_000));
        Assert.AreEqual("1 file, 84 KB", SetupRules.FilesAndSize(1, 84_000));
        Assert.AreEqual("ALEX-LAPTOP", SetupRules.SanitizeBackupName("ALEX-LAPTOP"));
        Assert.AreEqual("Alex-s-PC", SetupRules.SanitizeBackupName("Alex's PC"));
        Assert.AreEqual("my-pc", SetupRules.SanitizeBackupName("!!!"));
    }

    [TestMethod]
    public void KeyFileNamesNoSecretsButTheKey()
    {
        var text = SetupContent.RecoveryKeyFile(Key(), "ALEX-LAPTOP", "Backblaze");
        StringAssert.Contains(text, "Key: " + Key());
        StringAssert.Contains(text, "Backup: ALEX-LAPTOP");
        StringAssert.Contains(text, "\r\n");
    }
}
