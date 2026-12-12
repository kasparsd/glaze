namespace Glaze.Core;

/// <summary>
/// Named setup states for screenshots and tests, mirroring the macOS setup fixtures
/// (apps/glaze-macos/Sources/GlazeSnapshot/main.swift). Windows forms: C:\Users\alex, E:\ for an external
/// drive, ALEX-LAPTOP. Plus the Windows-only steps: <c>takeover-declined</c>, <c>keep-in-view</c>.
/// </summary>
public static class SetupFixtures
{
    const string Key = "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567";
    const string Email = "alex@example.com";
    const string Server = "https://backup.example.com";

    static readonly TakeoverFindings Found = new(InLog: 120_345, Unchanged: 120_102, UnchangedBytes: 412_000_000_000, Changed: 243, ChangedBytes: 1_300_000_000);

    static readonly ExistingBackup LaptopBackup = new("ALEX-LAPTOP", "ALEX-LAPTOP", true, [SetupDefaults.Home]);

    public static IReadOnlyList<string> Names { get; } =
    [
        "welcome", "welcome-backblaze-app", "takeover", "takeover-found", "takeover-running", "takeover-declined",
        "signin", "signin-busy", "signin-server", "password-error", "code", "code-sms-error", "folders", "takeover-folders",
        "recovery-key-after-signin", "recovery-key", "finish-folders", "new-key-intro", "new-key", "finishing",
        "keep-in-view", "add-signin", "add-folders",
    ];

    public static SetupState Get(string name)
    {
        var s = new SetupState();
        var signedIn = s with { ElevatedSessionOpen = true };
        return name switch
        {
            "welcome" => s,
            "welcome-backblaze-app" => s with { HasBackblazeApp = true, Intent = SetupIntent.Takeover },

            "takeover" => s with { Step = SetupStepKind.Takeover, HasBackblazeApp = true, Intent = SetupIntent.Takeover },
            "takeover-found" => signedIn with { Step = SetupStepKind.Takeover, HasBackblazeApp = true, Intent = SetupIntent.Takeover, Findings = Found },
            "takeover-running" => signedIn with
            {
                Step = SetupStepKind.Takeover, HasBackblazeApp = true, Intent = SetupIntent.Takeover, Findings = Found,
                TakeoverProblem = new TakeoverProblem(SetupText.TakeoverStillRunning),
            },
            // The person chose No in the UAC prompt: nothing ran, so the button still carries the shield.
            "takeover-declined" => s with
            {
                Step = SetupStepKind.Takeover, HasBackblazeApp = true, Intent = SetupIntent.Takeover,
                TakeoverProblem = new TakeoverProblem(SetupText.TakeoverDeclined, PermissionDeclined: true),
            },
            "takeover-folders" => signedIn with
            {
                Step = SetupStepKind.Folders, HasBackblazeApp = true, Intent = SetupIntent.Takeover, TookOver = true, Choice = DestinationChoice.Backblaze,
            },

            "signin" => s with { Step = SetupStepKind.SignIn, Email = Email, Password = "hunter22" },
            "signin-busy" => s with { Step = SetupStepKind.SignIn, Email = Email, Password = "hunter22", IsBusy = true, BusyText = SetupText.SigningIn },
            "signin-server" => s with { Step = SetupStepKind.SignIn, Choice = DestinationChoice.GlazeServer, ServerUrl = Server },
            "password-error" => s with { Step = SetupStepKind.SignIn, Email = Email, Error = SetupText.BadPassword },
            "code" => signedIn with
            {
                Step = SetupStepKind.Code, Choice = DestinationChoice.GlazeServer, ServerUrl = Server, Email = Email,
                Password = "hunter22", CodeType = "totp", Answer = "482",
            },
            "code-sms-error" => signedIn with
            {
                Step = SetupStepKind.Code, Email = Email, Password = "hunter22", CodeType = "sms", Error = SetupText.BadTextedCode,
            },

            // The key arrives at registration and is shown first, before the folders.
            "recovery-key-after-signin" => signedIn with { Step = SetupStepKind.RecoveryKey, RecoveryKey = Key },
            "recovery-key" => signedIn with { Step = SetupStepKind.RecoveryKey, RecoveryKey = Key, RecoveryConfirmed = true },

            "folders" => signedIn with
            {
                Step = SetupStepKind.Folders, Folders = [new(SetupDefaults.Home), new(@"E:\Photos\Family")],
            },
            "finishing" => signedIn with { Step = SetupStepKind.Finishing, IsBusy = true, BusyText = SetupText.Finishing },
            "keep-in-view" => signedIn with { Step = SetupStepKind.KeepInView, Folders = [new(SetupDefaults.Home)] },

            "finish-folders" => s with { Step = SetupStepKind.Folders, Purpose = SetupPurpose.FinishSetup, BackupName = "ALEX-LAPTOP", Choice = DestinationChoice.GlazeServer },
            "new-key-intro" => s with { Step = SetupStepKind.NewKeyIntro, Purpose = SetupPurpose.NewRecoveryKey, BackupName = "ALEX-LAPTOP" },
            "new-key" => signedIn with
            {
                Step = SetupStepKind.RecoveryKey, Purpose = SetupPurpose.NewRecoveryKey, BackupName = "ALEX-LAPTOP", RecoveryKey = Key,
            },

            "add-signin" => s with
            {
                Step = SetupStepKind.SignIn, Purpose = SetupPurpose.AddBackup, Choice = DestinationChoice.GlazeServer,
                ServerUrl = "https://offsite.example.com", DisplayName = "Photos offsite", ExistingBackups = [LaptopBackup],
            },
            "add-folders" => signedIn with
            {
                Step = SetupStepKind.Folders, Purpose = SetupPurpose.AddBackup, Choice = DestinationChoice.GlazeServer,
                Folders = [new(@"C:\Users\alex\Pictures", "Also in ALEX-LAPTOP")],
                DisplayName = "Photos offsite", ExistingBackups = [LaptopBackup],
            },
            _ => throw new ArgumentException($"Unknown setup fixture \"{name}\". Known: {string.Join(", ", Names)}"),
        };
    }
}
