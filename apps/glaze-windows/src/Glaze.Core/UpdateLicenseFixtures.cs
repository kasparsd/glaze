namespace Glaze.Core;

/// <summary>
/// Named update and license scenarios for <c>--update &lt;name&gt;</c> and <c>--license &lt;name&gt;</c>, the same ones the
/// macOS snapshots use (GlazeSnapshot/main.swift: <c>settings-updates-*</c> and <c>settings-license-*</c>), plus a few
/// states only the Windows page shows. Nothing here reads the network or the disk.
/// </summary>
public static class UpdateLicenseFixtures
{
    /// <summary>The fixed "now" of these fixtures, so output is deterministic: 2026-12-12 15:20:00 UTC.</summary>
    public static DateTimeOffset Now { get; } = new(2026, 12, 12, 15, 20, 0, TimeSpan.Zero);

    // MARK: Updates

    /// <summary>The changelog the fixtures ship (the real one is CHANGELOG.md at the repository root).</summary>
    public static Changelog FixtureChangelog { get; } = Changelog.Parse("""
        ## 0.2.0 — 2026-12-20
        Glaze now updates itself, and shows you what changed before you install.

        - Backups switch to the new version on their own, after finishing what they're doing.
        - **Fixed:** the menu no longer shows an old upload time after waking from sleep.

        ## 0.1.0 — 2026-12-12
        The first test release of Glaze for Windows.

        - Take over from the Backblaze app: Glaze carries on uploading the same folders to the same account.
        - Restore files… browses everything Glaze uploaded, including earlier versions.
        - The notification area icon shows at a glance whether your files are safe.
        """);

    private static readonly DateTimeOffset Dec20 = new(2026, 12, 20, 0, 0, 0, TimeSpan.Zero);

    public static UpdateOffer Offer { get; } = new("0.2.0", "420", """
        Glaze now updates itself, and shows you what changed before you install.

        - Backups switch to the new version on their own, after finishing what they're doing.
        - **Fixed:** the menu no longer shows an old upload time after waking from sleep.
        """, Date: Dec20);

    /// <summary>An update marked critical in the feed.</summary>
    public static UpdateOffer ImportantOffer { get; } = new("0.2.1", "425", """
        Fixes a problem that could stop uploads to Backblaze after the computer woke from sleep.

        - **Important:** install this soon if Glaze uploads to Backblaze.
        """, IsCritical: true, Date: Dec20.AddDays(1));

    /// <summary>A long release: the notes carry a subheading and several bullets.</summary>
    public static UpdateOffer LongOffer { get; } = new("0.3.0", "460", """
        Restores are faster, and your own server can now keep more versions.

        - Restore files… opens large backups in a moment instead of a minute.
        - Choose how long your own server keeps deleted files.
        - **Fixed:** a drive that was unplugged mid-upload no longer shows as missing.

        ### For your own server
        - Recovery keys can be printed from Settings.
        - The server checks its storage once a week and tells you if something is wrong.
        """, Date: new DateTimeOffset(2027, 1, 14, 0, 0, 0, TimeSpan.Zero));

    private static UpdateState Updater(UpdatePhase phase, string version = "0.1.0", string build = "412", string? updatedFrom = null) =>
        new(phase, version, build, FixtureChangelog, updatedFrom, LastCheck: Now.AddHours(-3));

    public static IReadOnlyList<string> UpdateNames { get; } =
    [
        "idle", "checking", "available", "downloading", "preparing", "ready", "installing", "up-to-date", "after-update",
        "unavailable", "long-notes", "important", "failed", "engine-newer",
    ];

    /// <summary>The state called <paramref name="name"/>; throws <see cref="ArgumentException"/> when there is none.</summary>
    public static UpdateState Update(string name) => name.ToLowerInvariant() switch
    {
        "idle" => Updater(UpdatePhase.Idle),
        "checking" => Updater(UpdatePhase.Checking),
        "available" => Updater(UpdatePhase.Available(Offer)),
        "downloading" => Updater(UpdatePhase.Downloading(Offer, 0.4)),
        "preparing" => Updater(UpdatePhase.Preparing(Offer, null)),
        "ready" => Updater(UpdatePhase.ReadyToInstall(Offer)),
        "installing" => Updater(UpdatePhase.Installing(Offer)),
        "up-to-date" => Updater(UpdatePhase.UpToDate(Now)),
        "after-update" => Updater(UpdatePhase.Idle, "0.2.0", "420", updatedFrom: "0.1.0"),
        "unavailable" => Updater(UpdatePhase.Idle) with { UnavailableReason = UpdateText.UnavailableInBuild },
        "long-notes" => Updater(UpdatePhase.Available(LongOffer), "0.2.0", "420"),
        "important" => Updater(UpdatePhase.Available(ImportantOffer)),
        "failed" => Updater(UpdatePhase.Failed("The update server couldn’t be reached.")),
        "engine-newer" => Updater(UpdatePhase.Idle) with { EngineNeedsUpdate = true },
        _ => throw new ArgumentException($"No update fixture called \"{name}\". Known: {string.Join(", ", UpdateNames)}.", nameof(name)),
    };

    // MARK: Licenses

    public const string Token = "PSS14ZnWQjH7bUqvRkM9e2xTcPd8LsYfNa3GhVyDz5CtXoBw6EiKrAu1SmJ";

    public static LicensePayload FamilyPayload { get; } =
        new("2026a", "01JF0000000000000000000000", ["backups"], "2027-12-20", "family", 6, "The Bērziņš family", 1_765_500_000, "jane@example.com");

    public static LicensePayload PersonalPayload { get; } =
        new("2026a", "01JF0000000000000000000003", ["backups"], "2027-12-20", "personal", 1, "Alex Berzins", 1_765_500_000);

    public static LicensePayload OtherAppPayload { get; } =
        new("2026a", "01JF0000000000000000000001", ["passwords"], "2027-12-20", "passwords", 1, "The Bērziņš family", 1_765_500_000, "jane@example.com");

    /// <summary>A token with only the required fields: no plan, name, seats or issue time.</summary>
    public static LicensePayload MinimalPayload { get; } = new("2026a", "01JF0000000000000000000002", ["*"], "2027-12-20");

    public static IReadOnlyList<string> LicenseNames { get; } =
    [
        "unregistered", "supporter", "supporter-personal", "supporter-minimal", "ending-soon", "ended", "other-app", "not-valid",
        "entry-error", "from-link", "link-added", "check-up-to-date", "check-renewed", "check-failed", "checking", "replace", "remove",
    ];

    private static LicenseView Lic(LicenseState state, string? token = Token, string? result = null, LicenseDraft? draft = null) =>
        new(state, token, result, Today: LicenseDay.Today(Now), Draft: draft);

    /// <summary>The state called <paramref name="name"/>; throws <see cref="ArgumentException"/> when there is none.</summary>
    public static LicenseView License(string name)
    {
        var family = LicenseState.Supporter(FamilyPayload);
        var until = FamilyPayload.Pt;
        return name.ToLowerInvariant() switch
        {
            "unregistered" => Lic(LicenseState.Unregistered, token: null),
            "supporter" => Lic(family),
            "supporter-personal" => Lic(LicenseState.Supporter(PersonalPayload)),
            "supporter-minimal" => Lic(LicenseState.Supporter(MinimalPayload)),
            // Paid through 20 days from now: the grace period is not what this is about, the renewal is.
            "ending-soon" => Lic(LicenseState.Supporter(FamilyPayload with { Pt = "2026-12-31" })),
            "ended" => Lic(LicenseState.Ended(FamilyPayload with { Pt = "2026-10-20" })),
            "other-app" => Lic(LicenseState.OtherApp(OtherAppPayload)),
            "not-valid" => Lic(LicenseState.NotValid(LicenseFailure.BadSignature)),
            // Add license refused the pasted text.
            "entry-error" => Lic(LicenseState.Unregistered, token: null,
                draft: new LicenseDraft("PSS14ZnWQjH7bUqvRkM9e2xTcPd8LsYfNa3GhVyDz", Error: LicenseText.FailureReason(LicenseFailure.BadSignature))),
            // A link while another valid license is stored: the box is filled and asks before replacing.
            "from-link" => Lic(family, draft: new LicenseDraft(Token, Note: LicenseText.LinkReplaceNote, Replacing: true)),
            "link-added" => Lic(family, result: LicenseText.AddedFromLink),
            "check-up-to-date" => Lic(family, result: LicenseText.UpToDate(until)),
            "check-renewed" => Lic(family, result: LicenseText.Renewed(until)),
            "check-failed" => Lic(family) with { LastError = LicenseText.CheckFailed },
            "checking" => Lic(family) with { IsChecking = true },
            // Use a different license… pressed.
            "replace" => Lic(family, draft: new LicenseDraft(Replacing: true)),
            "remove" => Lic(family, draft: new LicenseDraft(ConfirmsRemoval: true)),
            _ => throw new ArgumentException($"No license fixture called \"{name}\". Known: {string.Join(", ", LicenseNames)}.", nameof(name)),
        };
    }
}
