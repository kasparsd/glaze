using System.Globalization;

namespace Glaze.Core;

// Supporter licenses (docs/approach/licensing.md). A license is voluntary and enforces nothing: it only removes the
// "Unregistered" marking. This file ports the states and wording of License.swift and LicenseController.swift. Token
// verification (Ed25519, base58) is not ported yet: the Windows scaffold works from fixtures, see LicenseEntry.Stub.
// Spelling: "license", as the macOS app and the docs write it, not "licence".

/// <summary>Glaze's stable product id in license tokens. Never a display name.</summary>
public static class LicenseProduct
{
    public const string Glaze = "backups";
}

/// <summary>What a token says, as signed by the server. Only Kid, Lid, Products and Pt are required.</summary>
/// <param name="Pt">Paid through, a UTC day "YYYY-MM-DD".</param>
/// <param name="Plan">Plan id, such as "family". Shown when present.</param>
/// <param name="To">The display name the buyer gave.</param>
/// <param name="Email">Optional. The buyer's email address (3 to 254 characters, contains "@"): what Find my license and Manage subscription ask for. Shown so people remember which address they bought with. Whoever reads a token must refuse a present email that breaks those rules, as the server does (conformance/license/v1.json).</param>
public sealed record LicensePayload(string Kid, string Lid, IReadOnlyList<string> Products, string Pt,
    string? Plan = null, int? Seats = null, string? To = null, long? Iat = null, string? Email = null)
{
    public bool Covers(string product) => Products.Contains("*") || Products.Contains(product);

    public DateOnly? PaidThrough => LicenseDay.Parse(Pt);
}

/// <summary>Why a token can't be used. The server's words.</summary>
public enum LicenseFailure { Malformed, UnsupportedVersion, UnknownKey, BadSignature }

public enum LicenseStateKind { Unregistered, Supporter, Ended, OtherApp, NotValid }

/// <summary>What the app shows for a license.</summary>
public sealed record LicenseState(LicenseStateKind Kind, LicensePayload? Payload = null, LicenseFailure? Failure = null)
{
    /// <summary>Days after <c>pt</c> during which a license still counts as current. The app adds it, not the server.</summary>
    public const int GraceDays = 30;

    public static LicenseState Unregistered { get; } = new(LicenseStateKind.Unregistered);
    public static LicenseState Supporter(LicensePayload p) => new(LicenseStateKind.Supporter, p);
    public static LicenseState Ended(LicensePayload p) => new(LicenseStateKind.Ended, p);
    public static LicenseState OtherApp(LicensePayload p) => new(LicenseStateKind.OtherApp, p);
    public static LicenseState NotValid(LicenseFailure f) => new(LicenseStateKind.NotValid, Failure: f);

    /// <summary>The state for a checked token, this app's product id and today (UTC).</summary>
    public static LicenseState Of(LicensePayload payload, string product, DateOnly today)
    {
        if (!payload.Covers(product)) return OtherApp(payload);
        return payload.PaidThrough is { } through && today <= through.AddDays(GraceDays) ? Supporter(payload) : Ended(payload);
    }

    /// <summary>Every state except a current supporter license shows the quiet "Unregistered" marking.</summary>
    public bool ShowsMarking => Kind != LicenseStateKind.Supporter;
}

internal static class LicenseDay
{
    public static DateOnly? Parse(string day) =>
        DateOnly.TryParseExact(day, "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out var d) ? d : null;

    public static DateOnly Today(DateTimeOffset now) => DateOnly.FromDateTime(now.UtcDateTime);
}

/// <summary>Why Add license refused a token.</summary>
public enum LicenseEntryErrorKind { Invalid, NotForThisApp, CantSave }

public sealed record LicenseEntryError(LicenseEntryErrorKind Kind, LicenseFailure? Failure = null)
{
    public string Message => LicenseText.EntryError(this);
}

/// <summary>
/// A stand-in for token verification until the verifier is ported: reads a pasted text the way the mock does. Anything
/// that starts with PSS1 and is long enough to be a license is accepted; PSS2 to PSS9 reads as a newer format; the rest
/// is "not a complete license". The real check gives the same answers for the cases in conformance/license/v1.json.
/// </summary>
public static class LicenseEntry
{
    public static LicenseEntryError? Stub(string text)
    {
        var t = new string(text.Where(c => !char.IsWhiteSpace(c)).ToArray());
        if (t.Length > 4096 || !t.StartsWith("PSS", StringComparison.Ordinal) || t.Length < 4)
            return new LicenseEntryError(LicenseEntryErrorKind.Invalid, LicenseFailure.Malformed);
        if (t[3] is >= '2' and <= '9')
            return new LicenseEntryError(LicenseEntryErrorKind.Invalid, LicenseFailure.UnsupportedVersion);
        if (t[3] != '1' || t.Length < 20)
            return new LicenseEntryError(LicenseEntryErrorKind.Invalid, LicenseFailure.Malformed);
        return null;
    }
}

/// <summary>What the Enter license dialog starts with. Only fixtures pass one.</summary>
/// <param name="NoteIsProblem">The note is a reason the link can't be added, not a question.</param>
/// <param name="Replacing">"Use a different license…" was pressed: the dialog opens while a license is stored.</param>
public sealed record LicenseDraft(string Text = "", string? Error = null, string? Note = null, bool NoteIsProblem = false, bool Replacing = false, bool ConfirmsRemoval = false);

/// <summary>Everything the License page needs to know.</summary>
/// <param name="Token">The stored token text, or null.</param>
/// <param name="Result">After Check license or a link worked: "Up to date. Paid through …". Stays until the next action.</param>
/// <param name="LastError">After a failed Check license.</param>
public sealed record LicenseView(
    LicenseState State,
    string? Token = null,
    string? Result = null,
    string? LastError = null,
    bool IsChecking = false,
    DateOnly? Today = null,
    LicenseDraft? Draft = null);

public enum LicenseAction { None, SupportGlaze, ManageSubscription }

/// <summary>What Settings &gt; License shows for one <see cref="LicenseView"/>.</summary>
/// <param name="Notice">An InfoBar for the states that need explaining: ending soon, ended, another app's license, unreadable.</param>
/// <param name="Email">Shown next to the status when the license carries one (supporter, ended, another app's).</param>
/// <param name="Result">A success InfoBar: what Check license or a link did.</param>
/// <param name="Error">An error InfoBar: Check license failed.</param>
public sealed record LicensePaneModel(
    string StatusTitle, string StatusDetail, bool StatusIsSupporter,
    NoticeModel? Notice, LicenseAction NoticeAction,
    string? Result, string? Error,
    bool ShowsCheck, bool Checking,
    bool ShowsSupport, bool ShowsStored,
    string EnterLabel, string EnterDescription,
    string? EnterNote,
    string? Email = null)
{
    /// <summary>How many days before the end of the paid year the page starts saying it is coming up.</summary>
    public const int EndingSoonDays = 30;

    public static LicensePaneModel From(LicenseView v)
    {
        var state = v.State;
        var today = v.Today ?? LicenseDay.Today(DateTimeOffset.UtcNow);
        var hasToken = v.Token is not null;
        var marked = state.ShowsMarking;

        NoticeModel? notice = null;
        var action = LicenseAction.None;
        switch (state.Kind)
        {
            case LicenseStateKind.Supporter when state.Payload?.PaidThrough is { } through && today >= through.AddDays(-EndingSoonDays):
                notice = new NoticeModel(NoticeSeverity.Informational, LicenseText.EndingSoonTitle, LicenseText.EndingSoonDetail(state.Payload.Pt));
                action = LicenseAction.ManageSubscription;
                break;
            case LicenseStateKind.Ended:
                notice = new NoticeModel(NoticeSeverity.Warning, LicenseText.StatusTitle(state), LicenseText.StatusDetail(state));
                break;
            case LicenseStateKind.OtherApp:
                notice = new NoticeModel(NoticeSeverity.Informational, LicenseText.StatusTitle(state), LicenseText.StatusDetail(state));
                break;
            case LicenseStateKind.NotValid:
                notice = new NoticeModel(NoticeSeverity.Error, LicenseText.StatusTitle(state), LicenseText.StatusDetail(state));
                break;
        }

        // The status row says what the license does for this computer: Unregistered for every state that doesn't count,
        // with the problem in the InfoBar above it. A current supporter license says who and until when.
        var supporter = state.Kind == LicenseStateKind.Supporter;
        var title = supporter ? LicenseText.StatusTitle(state) : LicenseText.UnregisteredTitle;
        var detail = supporter ? LicenseText.StatusDetail(state) : LicenseText.UnregisteredDetail;

        var showsCheck = hasToken && (state.Kind is LicenseStateKind.Supporter or LicenseStateKind.Ended);

        return new LicensePaneModel(
            title, detail, supporter,
            notice, action,
            v.Result, v.LastError,
            showsCheck, v.IsChecking,
            ShowsSupport: marked, ShowsStored: hasToken,
            EnterLabel: marked ? LicenseText.EnterLicense : LicenseText.UseDifferentLicense,
            EnterDescription: marked ? LicenseText.EnterDescription : LicenseText.ReplaceDescription,
            EnterNote: null,
            // The address the license was bought with, whenever the token was readable.
            Email: state.Payload?.Email is { Length: > 0 } email ? email : null);
    }
}

/// <summary>The words of Settings &gt; License and its dialogs. Sentence-case buttons.</summary>
public static class LicenseText
{
    /// <summary>The tray menu's one line while Glaze is unregistered.</summary>
    public const string MenuItem = "Unregistered · Support Glaze…";
    public const string UnregisteredTitle = "Unregistered";
    public const string UnregisteredDetail = "Glaze works fully without a license. A supporter license pays for its development and removes this note.";
    public const string PlanPersonal = "Personal, $9 a year";
    public const string PlanFamily = "Family, $18 a year";
    public const string SupportHeader = "Support Glaze";
    public const string SupportDescription = "A yearly subscription: Personal, $9 a year, or Family, $18 a year, for up to 6 computers in one household. Buying opens a checkout page in your browser.";
    public const string SupportButton = "Support Glaze…";
    public const string EnterLicense = "Enter license…";
    public const string UseDifferentLicense = "Use a different license…";
    public const string EnterHeader = "Enter a license";
    public const string EnterDescription = "Paste the license from your email.";
    public const string ReplaceDescription = "Adding a license replaces the current one.";
    public const string EnterPlaceholder = "Paste your license";
    public const string AddLicense = "Add license";
    public const string CheckLicense = "Check license";
    public const string CheckingLicense = "Checking the license";
    public const string ManageHeader = "Manage subscription";
    public const string ManageDescription = "Change the card, see invoices or cancel, on the payment page.";
    public const string ManageButton = "Manage subscription…";
    public const string RemoveHeader = "Remove license";
    public const string RemoveDescription = "Glaze works the same without it.";
    public const string RemoveButton = "Remove license…";
    public const string RemoveTitle = "Remove the license from this computer?";
    public const string RemoveDetail = "Glaze works the same without it. You can add it again from your license email.";
    public const string Remove = "Remove";
    public const string Cancel = "Cancel";
    public const string FindHeader = "Find my license";
    public const string FindDescription = "We email every license bought with your address.";
    public const string FindButton = "Find my license…";
    public const string CheckFailed = "Couldn’t reach the license server. Your license is unchanged.";
    public const string CheckRejected = "The license server doesn’t know this license. Your license is unchanged.";
    public const string CheckUnusable = "The license server sent a license this version of Glaze can’t use. Your license is unchanged. Updating Glaze may help.";
    public const string AddedFromLink = "License added from the link you opened.";
    public const string LinkReplaceNote = "From the license link you opened. Add it to replace the current license?";
    public const string EndingSoonTitle = "Your supporter license is up for renewal";

    public static string EndingSoonDetail(string pt) => $"It runs through {Date(pt)}. Check license picks up a renewal, or manage your subscription.";

    /// <summary>After Check license with nothing newer: "Up to date. Paid through 20 December 2027."</summary>
    public static string UpToDate(string day) => $"Up to date. Paid through {Date(day)}.";

    /// <summary>After Check license found a newer license.</summary>
    public static string Renewed(string day) => $"License renewed through {Date(day)}.";

    /// <summary>"Family": the plan id with a capital.</summary>
    public static string PlanName(string plan) => plan.Length == 0 ? plan : char.ToUpperInvariant(plan[0]) + plan[1..];

    /// <summary>"20 December 2027", in UTC and English so a license reads the same everywhere.</summary>
    public static string Date(string day) =>
        LicenseDay.Parse(day) is { } d ? d.ToString("d MMMM yyyy", CultureInfo.InvariantCulture) : day;

    public static string StatusTitle(LicenseState s) => s.Kind switch
    {
        LicenseStateKind.Unregistered => UnregisteredTitle,
        LicenseStateKind.Supporter => "Supporter license",
        LicenseStateKind.Ended => "Supporter license ended",
        LicenseStateKind.OtherApp => "This license is for another app",
        _ => "This license can’t be read",
    };

    public static string StatusDetail(LicenseState s)
    {
        switch (s.Kind)
        {
            case LicenseStateKind.Supporter:
            {
                var p = s.Payload!;
                // The plan and the name are optional in a token: without them, "Through 20 December 2027".
                var through = p.Plan is { } plan ? $"{PlanName(plan)}, through" : "Through";
                var name = (p.To ?? "").Trim();
                return $"{through} {Date(p.Pt)}" + (name.Length == 0 ? "" : $" · {name}");
            }
            case LicenseStateKind.Ended: return $"It ran until {Date(s.Payload!.Pt)}. Renewing removes the Unregistered note again.";
            case LicenseStateKind.OtherApp: return "It doesn’t cover Glaze, so Glaze stays unregistered. Nothing else changes.";
            case LicenseStateKind.NotValid: return FailureReason(s.Failure ?? LicenseFailure.Malformed);
            default: return UnregisteredDetail;
        }
    }

    public static string FailureReason(LicenseFailure f) => f switch
    {
        LicenseFailure.Malformed => "The text isn’t a complete license. Copy all of it, from PSS1 to the end.",
        LicenseFailure.UnsupportedVersion => "This license uses a newer format than this version of Glaze. Update Glaze.",
        LicenseFailure.UnknownKey => "This version of Glaze doesn’t know the key that signed it. Update Glaze.",
        _ => "The signature doesn’t match, so the text may have been changed or cut short.",
    };

    /// <summary>Why Add license refused a token.</summary>
    public static string EntryError(LicenseEntryError e) => e.Kind switch
    {
        LicenseEntryErrorKind.Invalid => FailureReason(e.Failure ?? LicenseFailure.Malformed),
        LicenseEntryErrorKind.NotForThisApp => "This license is for another app. It doesn’t cover Glaze, so it wasn’t added.",
        _ => "Glaze couldn’t save the license on this computer.",
    };
}
