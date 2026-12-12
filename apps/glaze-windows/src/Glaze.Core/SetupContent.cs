namespace Glaze.Core;

/// <summary>
/// The words of the setup window. The wording is the macOS app's (Strings.swift, SetupView.swift);
/// Windows swaps the OS terms (computer, system tray, administrator permission) and writes buttons in
/// sentence case. A Backblaze upload is never called a backup.
/// </summary>
public static class SetupText
{
    public const string WindowTitle = "Set up Glaze";

    public const string WelcomeTitle = "Welcome to Glaze";
    public const string WelcomeIntro = "Glaze keeps a copy of your files in your Backblaze account or on your own server. You can also get files back from a backup you already have.";
    public const string WelcomeQuestion = "What would you like to do?";
    public const string NotBuiltTitle = "This isn’t built yet";
    public const string NotBuiltDetail = "For now, Glaze can only start a new backup.";

    public const string TakeoverTitle = "Take over from the Backblaze app";
    public const string TakeoverIntro = "No sign-in needed. Glaze reads the backup already on this computer and carries it on.";
    public const string FoundHeader = "Found on this computer";
    public const string AlreadyUploaded = "Already uploaded";
    public const string ChangedSince = "Changed since";
    public const string TakeoverChecking = "Reading the backup…";
    public const string TakeoverApplying = "Taking over…";

    // Windows differs here: the Backblaze client is a service, so Glaze stops it (as administrator) instead of asking the
    // person to quit an app. Docs: windows-app.md, "Why" 1.
    public const string StepCheck = "Check the existing backup";
    public const string StepCheckDetail = "Glaze only reads it. Nothing changes yet.";
    public const string StepStop = "Stop the Backblaze service";
    public const string StepStopDetail = "Glaze turns off Backblaze’s background service. Only one app can run this backup.";
    public const string StepCarryOn = "Take over";
    public const string StepCarryOnDetail = "Files already uploaded aren’t sent again.";

    public const string TakeoverStillRunning = "The Backblaze app is still running. Exit it from the system tray, then try again.";
    public const string TakeoverDeclined = "Windows didn’t give Glaze permission. Select Check backup and choose Yes when Windows asks.";
    public const string TakeoverNotFound = "Glaze couldn’t find the Backblaze app’s backup on this computer.";
    public const string TakeoverNothingThere = "The Backblaze app hasn’t uploaded anything yet, so there’s nothing to take over. Go back and start a new backup.";
    public const string TakeoverFailed = "Glaze couldn’t take over this backup.";
    public const string TakeoverFoldersDetail = "Files Backblaze already has aren’t sent again. Your whole home folder is a good start.";
    public const string TakeoverDoneDetail = "Glaze has taken over from the Backblaze app and uploads this backup now. Keep that app closed.";

    public const string BackblazeTitle = "Backblaze";
    public const string BackblazeDetail = "Upload to your Backblaze Personal Backup account.";
    public const string BackblazeBesideDetail = "This starts a new backup beside the Backblaze app. To replace the app, go back and choose Take over.";
    public const string GlazeServerTitle = "My Glaze server";
    public const string GlazeServerDetail = "Back up to a server you or someone you trust runs. Only you hold the key to your files.";
    public const string AboutBackblaze = "About Backblaze";
    public const string AboutBackblazeUrl = "https://www.backblaze.com/";
    public const string HowToSetUpServer = "How to set one up";
    public const string HowToSetUpServerUrl = "https://github.com/kasparsd/glaze/blob/main/docs/apps/server.md";

    public const string ServerHeader = "Server";
    public const string ServerPlaceholder = "https://backup.example.com";
    public const string EmailHeader = "Email";
    public const string EmailPlaceholder = "name@example.com";
    public const string PasswordHeader = "Password";
    public const string NameHeader = "Name";
    public const string CodeHeader = "Code";
    public const string CodePlaceholder = "6 digits";
    public const string SendNewCode = "Send a new code";
    public const string SentNewOne = "Sent a new one.";
    public const string NameTaken = "You already have a backup with this name.";
    public const string SigningIn = "Signing in…";
    public const string Checking = "Checking…";
    public const string BadPassword = "That password didn’t work. Please try again.";
    public const string BadCode = "That code didn’t work. Please try again.";
    public const string BadTextedCode = "That code didn’t work. Enter the new one we just texted you.";

    public const string RecoveryKeyExplanation = "Keep this somewhere safe, like a password manager. With your sign-in, it restores your files on a new computer.";
    public const string NewRecoveryKeyExplanation = "Your previous recovery key no longer works. Keep this one somewhere safe, like a password manager.";
    public const string RecoverySaved = "I’ve saved my recovery key";
    public const string Copy = "Copy";
    public const string Copied = "Copied";
    public const string SaveAsText = "Save as text…";
    public const string Saved = "Saved";
    public const string NewKeyTitle = "Create a new recovery key?";
    public const string NewKeyDetail = "Your current recovery key will stop working as soon as the new one is created. The new key is shown once, so have somewhere ready to save it.";
    public const string NewKeyDetailFirst = "This backup has no recovery key yet. The new key is shown once, so have somewhere ready to save it.";
    public const string CreatingKey = "Creating your new recovery key…";
    public const string KeyNotSavedTitle = "Your recovery key hasn’t been saved yet";
    public const string KeyNotSavedDetail = "Without it you can’t restore your files on a new computer. Select Cancel to go back to the key, or close now and find it under Show recovery key… in the Glaze tray menu until you’ve saved it.";
    public const string CloseAnyway = "Close anyway";

    public const string FoldersHeader = "Folders";
    public const string AddFolder = "Add folder…";
    public const string SameFoldersAs = "Same folders as";
    public const string Remove = "Remove";
    public const string NoFolders = "No folders chosen";
    public const string BackgroundHint = "Glaze backs up in the background. You can close this window once it has started.";
    public const string BackblazeDoneDetail = "Glaze uploads these folders to your Backblaze account.";
    public const string Finishing = "Working…";

    public const string KeepTitle = "Keep Glaze in view";
    public const string KeepIntro = "Windows hides the icon of a new app in the overflow. Pin the Glaze icon to see how your backup is doing at a glance.";
    public const string KeepHowTitle = "How to pin the Glaze icon";
    public const string KeepHow = "Select the arrow (^) at the right of the taskbar, then drag the Glaze icon out onto the taskbar.";
    public const string KeepSettingsTitle = "Taskbar settings";
    public const string KeepSettingsDetail = "Settings › Personalization › Taskbar › Other system tray icons. Turn Glaze on.";
    public const string KeepOpenSettings = "Open taskbar settings";
    public const string TaskbarSettingsUri = "ms-settings:taskbar";
    public const string StartAtSignInTitle = "Start Glaze when I sign in";
    public const string StartAtSignInDetail = "Backups run in the background whether or not this is on. It only starts the tray icon.";
    public const string StartAtSignInName = "Start Glaze when I sign in";

    /// <summary>The caption under a button that starts the elevated helper. Windows asks once.</summary>
    public const string AdminTakeover = "Windows will ask for permission once. Glaze needs administrator rights to read the Backblaze backup and to stop its service.";
    public const string AdminSignIn = "Windows will ask for permission once, when you sign in. Glaze needs administrator rights to set up its background service.";
    public const string AdminFolders = "Windows will ask for permission once, when you start. Glaze needs administrator rights to record the folders for its background service.";
    public const string AdminNewKey = "Windows will ask for permission once. Glaze needs administrator rights to change the backup’s keys.";
    public const string AdminAlreadyGiven = "Windows has already given Glaze permission, so it won’t ask again.";

    public const string Next = "Next";
    public const string Back = "Back";
    public const string Cancel = "Cancel";
    public const string Done = "Done";

    public static string ChallengePrompt(string type) => type switch
    {
        "password" => "Enter your password",
        "totp" => "Enter the 6-digit code from your authenticator app",
        "sms" => "We texted you a code",
        "email" => "We emailed you a code",
        _ => "Enter your verification code",
    };

    public static string IntentTitle(SetupIntent intent, bool hasBackblazeApp) => intent switch
    {
        SetupIntent.Takeover => "Take over from the Backblaze app",
        SetupIntent.Backup => hasBackblazeApp ? "Start a new backup" : "Back up this computer",
        SetupIntent.Restore => "Restore files",
        _ => "Replace a computer",
    };

    public static string IntentDetail(SetupIntent intent, bool hasBackblazeApp) => intent switch
    {
        SetupIntent.Takeover => "Carry on this computer’s backup without uploading everything again.",
        SetupIntent.Backup => hasBackblazeApp ? "Upload everything again, beside the Backblaze app." : "Start a new backup.",
        SetupIntent.Restore => "Get files from any computer on your account. This computer isn’t backed up.",
        _ => "Bring your old computer’s files here and carry on its backup.",
    };

    /// <summary>The word for what the folders are for: a Backblaze destination uploads, never "backs up".</summary>
    public static string FoldersQuestion(bool backblaze) => backblaze ? "What should Glaze upload?" : "What should Glaze back up?";
}

/// <summary>The title block of a step.</summary>
public sealed record SetupHeader(string Title, string Subtitle);

/// <summary>What the footer buttons say and whether they work.</summary>
public sealed record SetupButtons(
    bool ShowBack, bool BackEnabled,
    string NextLabel, bool NextEnabled, bool NextNeedsAdministrator, bool NextIsDestructive,
    bool ShowNext, bool ShowCancel, bool CancelEnabled);

/// <summary>"Step 2 of 4". Null where a count would mislead (the welcome page, short side flows).</summary>
public sealed record SetupProgress(int Index, int Count)
{
    public override string ToString() => $"Step {Index} of {Count}";
}

public static class SetupContent
{
    public static SetupHeader Header(SetupState s)
    {
        switch (s.Step)
        {
            case SetupStepKind.Welcome:
                return new(SetupText.WelcomeTitle, SetupText.WelcomeIntro);
            case SetupStepKind.Takeover:
                return new(SetupText.TakeoverTitle, SetupText.TakeoverIntro);
            case SetupStepKind.SignIn:
                return s.IsAdd
                    ? new("Add a backup", "Where should Glaze keep it? Your other backups carry on as they are.")
                    : new("Back up this computer", "Where should Glaze keep your backup?");
            case SetupStepKind.Code:
                return new("Verify your sign-in", SetupText.ChallengePrompt(s.CodeType) + ".");
            case SetupStepKind.RecoveryKey:
                return s.Purpose == SetupPurpose.NewRecoveryKey
                    ? new("Your new recovery key", SetupText.NewRecoveryKeyExplanation)
                    : new("Your recovery key", SetupText.RecoveryKeyExplanation);
            case SetupStepKind.NewKeyIntro:
                return new(SetupText.NewKeyTitle, s.NoRecoveryKeyYet ? SetupText.NewKeyDetailFirst : SetupText.NewKeyDetail);
            case SetupStepKind.Folders:
            case SetupStepKind.Finishing:
                if (s.IsAdd) return new($"What should go in “{s.EffectiveName}”?", "A folder can be in more than one backup, so you have a second copy somewhere else.");
                var q = SetupText.FoldersQuestion(s.IsBackblaze);
                if (s.TookOver) return new(q, SetupText.TakeoverFoldersDetail);
                if (s.Purpose == SetupPurpose.FinishSetup)
                    return new(q, "Your backup is registered, but no folders are chosen yet. Your whole home folder is a good start.");
                return new(q, "Choose the folders to protect. Your whole home folder is a good start.");
            case SetupStepKind.KeepInView:
                return new(SetupText.KeepTitle, SetupText.KeepIntro);
            default:
                return new("", "");
        }
    }

    /// <summary>
    /// The step counter. It starts after the welcome page, which asks where the person is going, so the
    /// count is the length of the path they chose: sign in, recovery key, folders, keep in view; or
    /// takeover, folders, keep in view. Starting the backup (Finishing) is part of the folders step.
    /// </summary>
    public static SetupProgress? Progress(SetupState s)
    {
        if (s.Purpose is SetupPurpose.AddBackup or SetupPurpose.NewRecoveryKey || s.Step == SetupStepKind.Welcome) return null;
        var path = new List<SetupStepKind>();
        if (s.Purpose == SetupPurpose.Setup)
        {
            if (s.Intent == SetupIntent.Takeover || s.TookOver) path.Add(SetupStepKind.Takeover);
            else path.AddRange([SetupStepKind.SignIn, SetupStepKind.RecoveryKey]);
        }
        path.AddRange([SetupStepKind.Folders, SetupStepKind.KeepInView]);
        var at = s.Step switch { SetupStepKind.Code => SetupStepKind.SignIn, SetupStepKind.Finishing => SetupStepKind.Folders, var k => k };
        var i = path.IndexOf(at);
        return i < 0 ? null : new SetupProgress(i + 1, path.Count);
    }

    /// <summary>
    /// The caption that says Windows will ask for permission, on the steps whose button starts the elevated
    /// helper (see <see cref="SetupButtons.NextNeedsAdministrator"/>); null elsewhere.
    /// </summary>
    public static string? AdministratorNote(SetupState s)
    {
        if (!Buttons(s, false).NextNeedsAdministrator) return null;
        return s.Step switch
        {
            SetupStepKind.Takeover => SetupText.AdminTakeover,
            SetupStepKind.SignIn => SetupText.AdminSignIn,
            SetupStepKind.Folders => SetupText.AdminFolders,
            SetupStepKind.NewKeyIntro => SetupText.AdminNewKey,
            _ => null,
        };
    }

    /// <summary>The note on a takeover step that has already been given permission: no second prompt.</summary>
    public static string? AlreadyGivenNote(SetupState s) =>
        s.Step == SetupStepKind.Takeover && s.Findings is not null && s.ElevatedSessionOpen ? SetupText.AdminAlreadyGiven : null;

    /// <param name="canGoBack">Whether the session can step back (<see cref="SetupSession.CanGoBack"/>).</param>
    public static SetupButtons Buttons(SetupState s, bool canGoBack)
    {
        // The step's primary action starts a command that needs administrator rights, and the helper isn't running yet.
        var admin = !s.ElevatedSessionOpen && s.Step switch
        {
            SetupStepKind.Takeover => s.Findings is null,
            SetupStepKind.SignIn => true,
            SetupStepKind.Folders => true,
            SetupStepKind.NewKeyIntro => true,
            _ => false,
        };
        var (label, enabled) = s.Step switch
        {
            SetupStepKind.Welcome => (SetupText.Next, true),
            SetupStepKind.Takeover => (s.Findings is null ? "Check backup" : "Take over", !s.IsBusy),
            SetupStepKind.SignIn => ("Sign in", s.CanSignIn),
            SetupStepKind.Code => (SetupText.Next, s.CanSubmitCode),
            SetupStepKind.RecoveryKey => (s.Purpose == SetupPurpose.NewRecoveryKey ? SetupText.Done : SetupText.Next, s.CanContinueRecovery),
            SetupStepKind.Folders => (s.IsBackblaze ? "Start upload" : "Start backup", s.Folders.Count > 0 && !s.IsBusy),
            SetupStepKind.Finishing => ("Starting…", false),
            SetupStepKind.NewKeyIntro => ("Create new key", !s.IsBusy),
            SetupStepKind.KeepInView => (SetupText.Done, true),
            _ => (SetupText.Next, false),
        };
        var last = s.Step == SetupStepKind.KeepInView;
        var starting = s.Step == SetupStepKind.Finishing;
        return new SetupButtons(
            ShowBack: canGoBack, BackEnabled: canGoBack,
            NextLabel: label, NextEnabled: enabled, NextNeedsAdministrator: admin,
            // A destructive button is never the default (Windows: button guidance); only Cancel stays on the keyboard.
            NextIsDestructive: s.Step == SetupStepKind.NewKeyIntro,
            ShowNext: true,
            ShowCancel: !last && !starting,
            CancelEnabled: !(s.IsBusy && (s.Step == SetupStepKind.NewKeyIntro || s.IsTakingOver)));
    }

    /// <summary>The rows of the takeover list: what each step is and whether it is done.</summary>
    public static IReadOnlyList<(string Title, string Detail, bool Done)> TakeoverSteps(SetupState s) =>
    [
        (SetupText.StepCheck, SetupText.StepCheckDetail, s.Findings is not null),
        (SetupText.StepStop, SetupText.StepStopDetail, false),
        (SetupText.StepCarryOn, SetupText.StepCarryOnDetail, false),
    ];

    /// <summary>What the finished page says about what Glaze does now.</summary>
    public static string StartedDetail(SetupState s) =>
        s.TookOver ? SetupText.TakeoverDoneDetail : s.IsBackblaze ? SetupText.BackblazeDoneDetail : SetupText.BackgroundHint;

    /// <summary>The first line of "Keep Glaze in view": the backup has started. Past tense, and an upload is never "backed up".</summary>
    public static string StartedLine(SetupState s) =>
        s.TookOver ? SetupText.TakeoverDoneDetail
        : s.IsBackblaze ? "Glaze has started uploading your folders to your Backblaze account."
        : "Glaze has started backing up your folders.";

    /// <summary>The text file behind "Save as text…". Only written where the person picks.</summary>
    public static string RecoveryKeyFile(string key, string? backup, string? server)
    {
        var lines = new List<string> { "Glaze recovery key", "" };
        if (backup is not null) lines.Add($"Backup: {backup}");
        if (server is not null) lines.Add($"Server: {server}");
        lines.AddRange([$"Key: {key}", "", "With your sign-in, this key restores your files on a new computer.",
                        "Keep it somewhere safe, away from the computer it protects."]);
        return string.Join("\r\n", lines) + "\r\n";
    }
}
