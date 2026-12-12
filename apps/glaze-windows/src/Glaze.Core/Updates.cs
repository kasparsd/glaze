using System.Globalization;

namespace Glaze.Core;

// App updates (docs/approach/app-updates.md). Port of Updates.swift with Windows wording: WinSparkle plays Sparkle's part
// and the app's own Settings > Updates page plays the user driver. Nothing here talks to an updater: the types are what
// the page shows, so they can be tested and driven by fixtures.

/// <summary>An update the feed offers: what people decide on.</summary>
/// <param name="Version">"0.2.0", what people read.</param>
/// <param name="Build">"420", what the feed compares.</param>
/// <param name="Notes">That release's notes from the feed, Markdown (its CHANGELOG.md section). Null until they arrive.</param>
/// <param name="IsCritical">The feed marks it critical: a fix people should not put off.</param>
public sealed record UpdateOffer(string Version, string Build, string? Notes = null, bool IsCritical = false, DateTimeOffset? Date = null)
{
    /// <summary>The notes as a release, for the same view the bundled changelog uses.</summary>
    public ChangelogRelease? Release
    {
        get
        {
            if (Notes is null) return null;
            var parsed = Changelog.Parse(Notes, Version);
            return parsed.Release(Version) ?? parsed.Releases.FirstOrDefault();
        }
    }
}

public enum UpdatePhaseKind { Idle, Checking, UpToDate, Available, Downloading, Preparing, ReadyToInstall, Installing, Failed }

/// <summary>Where an update is. The updater moves it; the page only shows it and answers.</summary>
/// <param name="Progress">0..1 while downloading or preparing, or null while the size is unknown.</param>
public sealed record UpdatePhase(UpdatePhaseKind Kind, UpdateOffer? Offer = null, double? Progress = null, DateTimeOffset? CheckedAt = null, string? Error = null)
{
    public static UpdatePhase Idle { get; } = new(UpdatePhaseKind.Idle);
    public static UpdatePhase Checking { get; } = new(UpdatePhaseKind.Checking);
    public static UpdatePhase UpToDate(DateTimeOffset checkedAt) => new(UpdatePhaseKind.UpToDate, CheckedAt: checkedAt);
    public static UpdatePhase Available(UpdateOffer o) => new(UpdatePhaseKind.Available, o);
    public static UpdatePhase Downloading(UpdateOffer o, double? progress) => new(UpdatePhaseKind.Downloading, o, progress);
    public static UpdatePhase Preparing(UpdateOffer o, double? progress) => new(UpdatePhaseKind.Preparing, o, progress);
    public static UpdatePhase ReadyToInstall(UpdateOffer o) => new(UpdatePhaseKind.ReadyToInstall, o);
    public static UpdatePhase Installing(UpdateOffer o) => new(UpdatePhaseKind.Installing, o);
    public static UpdatePhase Failed(string message) => new(UpdatePhaseKind.Failed, Error: message);

    /// <summary>Busy: no new check, and the button that starts one is disabled.</summary>
    public bool IsBusy => Kind is UpdatePhaseKind.Checking or UpdatePhaseKind.Downloading or UpdatePhaseKind.Preparing or UpdatePhaseKind.Installing;
}

/// <summary>What the person chose for an offered update.</summary>
public enum UpdateAction { None, DownloadAndInstall, RestartToUpdate, Later, Skip, Cancel, TryAgain }

/// <summary>Everything the Updates page needs to know, as the updater and the app report it.</summary>
public sealed record UpdateState(
    UpdatePhase Phase,
    string CurrentVersion = "0.1.0",
    string Build = "412",
    Changelog? Changelog = null,
    string? UpdatedFrom = null,
    DateTimeOffset? LastCheck = null,
    bool CanCheck = true,
    bool AutoCheck = true,
    bool AutoDownload = false,
    bool AllowsAutomaticUpdates = true,
    /// <summary>This build has no feed or key (a local build): nothing checks.</summary>
    string? UnavailableReason = null,
    /// <summary>The backup engine on this computer is newer than Glaze (Strings.updateGlazeNote on the Mac).</summary>
    bool EngineNeedsUpdate = false)
{
    public bool IsAvailable => UnavailableReason is null;
}

public enum NoticeSeverity { Informational, Success, Warning, Error }

/// <summary>An InfoBar: what the page says at the top.</summary>
/// <param name="Primary">The button in the bar.</param>
/// <param name="Secondary">A quiet second choice (Skip this version), shown as a link under the message.</param>
/// <param name="Closable">The bar's close button. On an offer it is "Later".</param>
/// <param name="ShowsProgress">A ProgressBar under the message; <see cref="Progress"/> null means indeterminate.</param>
public sealed record NoticeModel(
    NoticeSeverity Severity, string Title, string Message,
    UpdateAction Primary = UpdateAction.None, UpdateAction Secondary = UpdateAction.None,
    bool Closable = false, bool ShowsProgress = false, double? Progress = null);

/// <summary>Release notes to show as formatted text.</summary>
public sealed record NotesModel(string Header, string? Description, IReadOnlyList<ChangelogBlock> Blocks, string? EmptyText = null);

public enum NavBadge { None, Update, Important }

/// <summary>What Settings &gt; Updates shows for one <see cref="UpdateState"/>, in the page's fixed order: notices, news, version, history, automatic updates.</summary>
public sealed record UpdatesPaneModel(
    NoticeModel? Engine,
    NoticeModel? News,
    /// <summary>The notes of the offered update, or what changed since the last version after an update.</summary>
    IReadOnlyList<NotesModel> NewsNotes,
    string VersionHeader,
    string StatusText,
    bool ShowsCheck,
    bool CheckEnabled,
    bool Checking,
    IReadOnlyList<NotesModel> History,
    bool ShowsAutomatic,
    bool AutoCheck,
    bool ShowsAutoDownload,
    bool AutoDownloadEnabled,
    bool AutoDownload,
    string Footer,
    NavBadge Badge)
{
    public static UpdatesPaneModel From(UpdateState s, DateTimeOffset now)
    {
        var phase = s.Phase;
        var offer = phase.Offer;
        NoticeModel? news = null;
        var newsNotes = new List<NotesModel>();

        if (offer is not null)
        {
            news = UpdateText.OfferNotice(phase, offer);
            var release = offer.Release;
            newsNotes.Add(new NotesModel(
                UpdateText.WhatsInHeader(offer.Version),
                offer.Date is { } d ? UpdateText.Released(d) : null,
                release?.Blocks ?? [],
                release is { IsEmpty: false } ? null : UpdateText.NoNotes));
        }
        else if (phase.Kind == UpdatePhaseKind.Failed)
        {
            news = new NoticeModel(NoticeSeverity.Error, UpdateText.CheckFailedTitle, phase.Error ?? "", Primary: UpdateAction.TryAgain);
        }
        else if (WhatsNew(s) is { Count: > 0 } changed && s.UpdatedFrom is { } from)
        {
            news = new NoticeModel(NoticeSeverity.Success, UpdateText.UpdatedTitle(s.CurrentVersion), UpdateText.UpdatedDetail(from), Closable: true);
            foreach (var r in changed)
                newsNotes.Add(new NotesModel(UpdateText.ReleaseTitle(r), null, r.Blocks));
        }

        var history = s.Changelog?.ReleasesThrough(s.CurrentVersion).Select(r => new NotesModel(UpdateText.ReleaseTitle(r), null, r.Blocks)).ToArray() ?? [];

        var badge = offer is null ? NavBadge.None : offer.IsCritical ? NavBadge.Important : NavBadge.Update;

        return new UpdatesPaneModel(
            Engine: s.EngineNeedsUpdate ? new NoticeModel(NoticeSeverity.Warning, UpdateText.UpdateGlazeTitle, UpdateText.UpdateGlazeNote) : null,
            News: s.IsAvailable ? news : null,
            NewsNotes: s.IsAvailable ? newsNotes : [],
            VersionHeader: UpdateText.VersionHeader(s.CurrentVersion, s.Build),
            StatusText: UpdateText.Status(s, now),
            ShowsCheck: s.IsAvailable,
            CheckEnabled: s.CanCheck && !phase.IsBusy && offer is null,
            Checking: phase.Kind == UpdatePhaseKind.Checking,
            History: history,
            ShowsAutomatic: s.IsAvailable,
            AutoCheck: s.AutoCheck,
            ShowsAutoDownload: s.AllowsAutomaticUpdates,
            AutoDownloadEnabled: s.AutoCheck,
            AutoDownload: s.AutoDownload,
            Footer: UpdateText.Footer,
            Badge: s.IsAvailable ? badge : NavBadge.None);
    }

    /// <summary>
    /// Right after an update: what changed since the version this computer had before, newest first (or this version's
    /// own notes if the old version isn't listed). Empty otherwise.
    /// </summary>
    public static IReadOnlyList<ChangelogRelease> WhatsNew(UpdateState s)
    {
        if (s.Changelog is not { } log || s.UpdatedFrom is not { } from) return [];
        var since = log.ReleasesAfter(from, s.CurrentVersion);
        if (since.Count > 0) return since;
        return log.Release(s.CurrentVersion) is { } own ? [own] : [];
    }
}

/// <summary>The words of Settings &gt; Updates and the tray menu. Windows spelling: sentence-case buttons, "this computer".</summary>
public static class UpdateText
{
    public const string Reassurance = "Backups keep running during the update. Your folders, settings and recovery keys stay as they are.";
    public const string NoNotes = "No notes came with this update.";
    public const string UnavailableInBuild = "This build of Glaze doesn't check for updates.";
    public const string CheckFailedTitle = "Couldn’t check for updates";
    public const string UpdateGlazeTitle = "Update Glaze to see everything";
    public const string UpdateGlazeNote = "This computer's backup engine is newer than Glaze. Update Glaze to see everything.";
    /// <summary>The tray menu's one-line version.</summary>
    public const string UpdateGlazeMenuNote = "Update Glaze to see everything (Settings > Updates)";
    public const string Footer = "Glaze checks about once a day and asks before installing, unless you turn on automatic installs. Every update must carry the developer's signature, or it isn't installed. Checks go only to Glaze's own releases and send the app's version, nothing about your backups.";

    public const string CheckForUpdates = "Check for updates";
    public const string ReleaseNotes = "Release notes";
    public const string CheckAutomatically = "Check for updates automatically";
    public const string DownloadAutomatically = "Download and install updates automatically";
    public const string AutomaticUpdates = "Automatic updates";

    public static string ActionLabel(UpdateAction a) => a switch
    {
        UpdateAction.DownloadAndInstall => "Download and install",
        UpdateAction.RestartToUpdate => "Restart to update",
        UpdateAction.Later => "Later",
        UpdateAction.Skip => "Skip this version",
        UpdateAction.Cancel => "Cancel",
        UpdateAction.TryAgain => "Try again",
        _ => "",
    };

    public static string VersionHeader(string version, string build) =>
        version.Length == 0 ? "Development build" : build.Length == 0 ? $"Glaze {version}" : $"Glaze {version} ({build})";

    public static string WhatsInHeader(string version) => $"What’s new in Glaze {version}";
    public static string UpdatedTitle(string version) => $"Glaze was updated to {version}";
    public static string UpdatedDetail(string from) => $"You had {from}. Here’s what changed.";

    public static string ReleaseTitle(ChangelogRelease r) => $"Glaze {r.Version}" + (r.Date is null ? "" : $" — {Changelog.DisplayDate(r.Date)}");

    /// <summary>"Released 20 Dec 2026." in UTC, the day the feed gives.</summary>
    public static string Released(DateTimeOffset d) => $"Released {Day(d)}.";

    public static string Day(DateTimeOffset d) => d.UtcDateTime.ToString("d MMM yyyy", CultureInfo.InvariantCulture);

    /// <summary>The version row's description: what the last check found.</summary>
    public static string Status(UpdateState s, DateTimeOffset now)
    {
        if (s.UnavailableReason is { } reason) return reason;
        switch (s.Phase.Kind)
        {
            case UpdatePhaseKind.Checking: return "Checking for updates…";
            case UpdatePhaseKind.UpToDate:
                return $"Glaze is up to date. Checked {Strings.RelativeTime(s.Phase.CheckedAt ?? now, now)}.";
            default:
                return s.LastCheck is { } at ? $"Last checked {Strings.RelativeTime(at, now)}" : "Last checked never";
        }
    }

    /// <summary>The InfoBar for an update on offer, or on its way.</summary>
    public static NoticeModel OfferNotice(UpdatePhase phase, UpdateOffer o)
    {
        switch (phase.Kind)
        {
            case UpdatePhaseKind.Downloading:
                return new NoticeModel(NoticeSeverity.Informational, $"Downloading Glaze {o.Version}…", "", Primary: UpdateAction.Cancel, ShowsProgress: true, Progress: phase.Progress);
            case UpdatePhaseKind.Preparing:
                return new NoticeModel(NoticeSeverity.Informational, $"Checking and preparing Glaze {o.Version}…", "", ShowsProgress: true, Progress: phase.Progress);
            case UpdatePhaseKind.Installing:
                return new NoticeModel(NoticeSeverity.Informational, $"Installing Glaze {o.Version}…", "Glaze will reopen.", ShowsProgress: true);
            case UpdatePhaseKind.ReadyToInstall:
                return new NoticeModel(NoticeSeverity.Success, $"Glaze {o.Version} is ready to install",
                    "Glaze reopens in a few seconds. If you choose Later, it installs the next time Glaze quits.",
                    Primary: UpdateAction.RestartToUpdate, Closable: true);
            default:
                return o.IsCritical
                    ? new NoticeModel(NoticeSeverity.Warning, $"Important update: Glaze {o.Version}", "Marked important: please install it soon. " + Reassurance,
                        Primary: UpdateAction.DownloadAndInstall, Secondary: UpdateAction.Skip, Closable: true)
                    : new NoticeModel(NoticeSeverity.Informational, $"Glaze {o.Version} is available", Reassurance,
                        Primary: UpdateAction.DownloadAndInstall, Secondary: UpdateAction.Skip, Closable: true);
        }
    }

    // MARK: The tray menu (not wired in yet: the flyout and context menu are another change)

    /// <summary>The menu item: it names a found update, otherwise it's a plain check.</summary>
    public static string MenuItemTitle(UpdatePhase phase) => phase.Kind switch
    {
        UpdatePhaseKind.ReadyToInstall => "Install update…",
        UpdatePhaseKind.Available or UpdatePhaseKind.Downloading or UpdatePhaseKind.Preparing or UpdatePhaseKind.Installing => "Update available…",
        _ => "Check for updates…",
    };

    /// <summary>A status line for the menu while an update waits or right after one, null otherwise.</summary>
    public static string? MenuNote(UpdateState s) => s.Phase.Offer is { } o
        ? s.Phase.Kind switch
        {
            UpdatePhaseKind.Available => o.IsCritical ? $"Important update: Glaze {o.Version}" : $"Glaze {o.Version} is available",
            UpdatePhaseKind.Downloading or UpdatePhaseKind.Preparing => $"Downloading Glaze {o.Version}…",
            UpdatePhaseKind.ReadyToInstall => $"Glaze {o.Version} installs when Glaze quits",
            _ => null,
        }
        : s.UpdatedFrom is null ? null : $"Glaze was updated to {s.CurrentVersion}";
}
