using System.Globalization;

namespace Glaze.Core;

// The setup flow, ported from apps/glaze-macos/Sources/GlazeCore/SetupCoordinator.swift as plain data and
// pure transitions. It holds no backup logic and calls no engine: the app asks for a request
// (SetupRequest), runs it (the scaffold simulates it) and reports the result back (Complete*).
//
// Differences from macOS, on purpose:
// - No Full Disk Access step: Windows has no equivalent consent page. (Controlled folder access is a
//   later roadmap item, docs/approach/windows-app.md "Later".)
// - Taking over, signing in, recording folders and making a recovery key are admin commands (the
//   service owns C:\ProgramData\Glaze), run through one elevated bzclient. State.ElevatedSessionOpen
//   says whether that helper is already running; a button that would start one carries the UAC shield.
// - A last "Keep Glaze in view" step, because Windows hides a new tray icon in the overflow.

/// <summary>What the window shows. The two-factor code is its own step here (macOS keeps it on the sign-in page).</summary>
public enum SetupStepKind
{
    /// <summary>First run: "What would you like to do?"</summary>
    Welcome,
    /// <summary>Carry on the official client's backup: a read-only check, then the takeover.</summary>
    Takeover,
    SignIn,
    /// <summary>The server asked for a second factor (<see cref="SetupState.CodeType"/>).</summary>
    Code,
    RecoveryKey,
    Folders,
    /// <summary>The folders page again, locked, while the backup is being started.</summary>
    Finishing,
    /// <summary>"Create a new recovery key?": the warning before <c>recovery setup</c> runs.</summary>
    NewKeyIntro,
    /// <summary>Where the tray icon is, and starting it at sign-in. The last step of a new setup.</summary>
    KeepInView,
}

/// <summary>What this run of the window is for.</summary>
public enum SetupPurpose
{
    /// <summary>Sign in and set up from the start.</summary>
    Setup,
    /// <summary>A backup is registered but has no folders (setup was interrupted).</summary>
    FinishSetup,
    /// <summary>Sign in to one more backup beside the existing ones.</summary>
    AddBackup,
    /// <summary>Show a new recovery key (<c>recovery setup</c>), or one never confirmed.</summary>
    NewRecoveryKey,
}

public enum DestinationChoice { Backblaze, GlazeServer }

/// <summary>The answer on the welcome page.</summary>
public enum SetupIntent
{
    /// <summary>Carry on the backup of the Backblaze app installed on this computer.</summary>
    Takeover,
    Backup,
    Restore,
    Replace,
}

/// <summary>What the app must run for the person. The result comes back through a <c>SetupSession.Complete*</c> method.</summary>
public enum SetupRequest { None, CheckTakeover, TakeOver, SignIn, SubmitCode, StartBackup, CreateNewKey, Close }

/// <summary>What the read-only check of the Backblaze app's backup found (<c>inherit --dry-run --json</c>).</summary>
public sealed record TakeoverFindings(int InLog, int Unchanged, long UnchangedBytes, int Changed, long ChangedBytes);

/// <summary>Why the check or the takeover stopped, in words for the person.</summary>
/// <param name="PermissionDeclined">Windows asked for permission and the person chose No.</param>
public sealed record TakeoverProblem(string Message, bool PermissionDeclined = false);

/// <summary>A folder in the backup. <paramref name="AlsoIn"/>: "Also in Backblaze", when another backup has it.</summary>
public sealed record SetupFolder(string Path, string? AlsoIn = null);

/// <summary>A backup that already exists, while adding another.</summary>
public sealed record ExistingBackup(string Name, string DisplayName, bool IsBackblaze, IReadOnlyList<string> Folders);

public sealed record SetupState
{
    public SetupStepKind Step { get; init; } = SetupStepKind.Welcome;
    public SetupPurpose Purpose { get; init; } = SetupPurpose.Setup;
    public SetupIntent Intent { get; init; } = SetupIntent.Backup;

    /// <summary>The official Backblaze app is installed, so taking over from it is offered.</summary>
    public bool HasBackblazeApp { get; init; }
    /// <summary>Continue was chosen for a flow that isn't built yet.</summary>
    public bool ShowNotBuilt { get; init; }

    // Takeover
    public TakeoverFindings? Findings { get; init; }
    public TakeoverProblem? TakeoverProblem { get; init; }
    public bool IsTakingOver { get; init; }
    /// <summary>This backup was taken over from the Backblaze app.</summary>
    public bool TookOver { get; init; }

    // Sign in
    public DestinationChoice Choice { get; init; } = DestinationChoice.Backblaze;
    public string ServerUrl { get; init; } = "";
    public string Email { get; init; } = "";
    /// <summary>Kept in memory only until the backup is registered, so a new text message can be asked for.</summary>
    public string Password { get; init; } = "";
    /// <summary>What a new backup is called ("" means where it goes).</summary>
    public string DisplayName { get; init; } = "";
    public IReadOnlyList<ExistingBackup> ExistingBackups { get; init; } = [];
    /// <summary>The backup the finish-setup and new-key purposes are about.</summary>
    public string BackupName { get; init; } = SetupDefaults.ComputerName;

    // Second factor
    /// <summary><c>totp</c>, <c>sms</c> or <c>email</c>.</summary>
    public string CodeType { get; init; } = "totp";
    public string Answer { get; init; } = "";
    /// <summary>A new text message was just asked for.</summary>
    public bool CodeResent { get; init; }

    // Recovery key
    public string? RecoveryKey { get; init; }
    /// <summary>The engine's note about the key on screen (<c>recovery setup --json</c> <c>warning</c>).</summary>
    public string? RecoveryWarning { get; init; }
    public bool RecoveryConfirmed { get; init; }
    /// <summary>The backup has no recovery key yet (<c>recovery</c> is <c>not_set_up</c>): the new-key page says so.</summary>
    public bool NoRecoveryKeyYet { get; init; }

    public IReadOnlyList<SetupFolder> Folders { get; init; } = [new(SetupDefaults.Home)];

    /// <summary>Shown on the current step; the person stays on that step.</summary>
    public string? Error { get; init; }
    public bool IsBusy { get; init; }
    /// <summary>What the busy line says: "Signing in…", "Reading the backup…".</summary>
    public string BusyText { get; init; } = "";

    /// <summary>The elevated bzclient is running: Windows already gave permission, so the next command asks no more.</summary>
    public bool ElevatedSessionOpen { get; init; }
    /// <summary>"Start Glaze when I sign in", on the last step.</summary>
    public bool StartAtSignIn { get; init; } = true;

    // MARK: Derived

    public bool IsAdd => Purpose == SetupPurpose.AddBackup;
    public bool IsBackblaze => TookOver || Choice == DestinationChoice.Backblaze;

    /// <summary>What the welcome page offers, in order. A new backup is always there.</summary>
    public IReadOnlyList<SetupIntent> Intents =>
        Enum.GetValues<SetupIntent>().Where(i => i != SetupIntent.Takeover || HasBackblazeApp).ToList();

    public string DefaultDisplayName
    {
        get
        {
            var host = SetupRules.ValidateServerUrl(ServerUrl)?.Host;
            var b = Choice == DestinationChoice.Backblaze ? "Backblaze" : host ?? "My server";
            var name = b;
            for (var n = 2; ExistingBackups.Any(e => string.Equals(e.DisplayName, name, StringComparison.OrdinalIgnoreCase)); n++)
                name = $"{b} {n}";
            return name;
        }
    }

    public string EffectiveName => string.IsNullOrWhiteSpace(DisplayName) ? DefaultDisplayName : DisplayName.Trim();

    /// <summary>Another backup already goes by this name.</summary>
    public bool IsNameTaken => IsAdd && ExistingBackups.Any(e => string.Equals(e.DisplayName, DisplayName.Trim(), StringComparison.OrdinalIgnoreCase));

    public bool CanSignIn =>
        !IsBusy && !IsNameTaken && !string.IsNullOrEmpty(Password) && SetupRules.LooksLikeEmail(Email)
        && (Choice == DestinationChoice.Backblaze || SetupRules.ValidateServerUrl(ServerUrl) is not null);

    public bool CanSubmitCode => !IsBusy && Answer.Length > 0;
    public bool CanContinueRecovery => RecoveryConfirmed;
    /// <summary>A key is on screen that the person hasn't confirmed saving.</summary>
    public bool HasUnsavedRecoveryKey => RecoveryKey is not null && !RecoveryConfirmed;
}

public static class SetupDefaults
{
    public const string ComputerName = "ALEX-LAPTOP";
    public const string Home = @"C:\Users\alex";
}

public static class SetupRules
{
    /// <summary>An http(s) URL with a host, or null.</summary>
    public static Uri? ValidateServerUrl(string text)
    {
        var t = text.Trim();
        if (t.Contains(' ') || !Uri.TryCreate(t, UriKind.Absolute, out var u)) return null;
        return (u.Scheme is "http" or "https") && u.Host.Length > 0 ? u : null;
    }

    public static bool LooksLikeEmail(string text)
    {
        var t = text.Trim();
        var parts = t.Split('@');
        return parts.Length == 2 && parts[0].Length > 0 && parts[1].Contains('.') && !t.Contains(' ');
    }

    /// <summary>Keeps <c>[A-Za-z0-9._-]</c>; anything else (runs of it) becomes a single <c>-</c>.</summary>
    public static string SanitizeBackupName(string raw, string fallback = "my-pc")
    {
        var sb = new System.Text.StringBuilder();
        var lastDash = false;
        foreach (var ch in raw)
        {
            var ok = ch < 128 && (char.IsAsciiLetterOrDigit(ch) || ch is '.' or '_' or '-');
            if (ok) { sb.Append(ch); lastDash = ch == '-'; }
            else if (!lastDash) { sb.Append('-'); lastDash = true; }
        }
        var trimmed = sb.ToString().Trim('-', '.');
        return trimmed.Length == 0 ? fallback : trimmed;
    }

    /// <summary>"ABCD-EFGH-…" to rows of groups for display: 8 groups read as 4 + 4, 6 as 3 + 3.</summary>
    public static IReadOnlyList<IReadOnlyList<string>> RecoveryKeyRows(string key, int? perRow = null)
    {
        var groups = key.Split('-', StringSplitOptions.RemoveEmptyEntries).ToList();
        if (groups.Count == 1 && groups[0].Length > 4)
        {
            var g = groups[0];
            groups = Enumerable.Range(0, (g.Length + 3) / 4).Select(i => g.Substring(i * 4, Math.Min(4, g.Length - i * 4))).ToList();
        }
        var n = perRow ?? (groups.Count <= 6 ? 3 : 4);
        var rows = new List<IReadOnlyList<string>>();
        for (var i = 0; i < groups.Count; i += n) rows.Add(groups.Skip(i).Take(n).ToList());
        return rows;
    }

    /// <summary>"12,345 files, 4 GB" (decimal units, as the engine counts).</summary>
    public static string FilesAndSize(int files, long bytes)
    {
        var n = Strings.Plural(files, "file", "files");
        return files == 0 ? n : $"{n}, {Size(bytes)}";
    }

    public static string Size(long bytes)
    {
        if (bytes < 1000) return Strings.Plural((int)bytes, "byte", "bytes");
        string[] units = ["KB", "MB", "GB", "TB"];
        var v = bytes / 1000.0;
        var u = 0;
        while (v >= 1000 && u < units.Length - 1) { v /= 1000; u++; }
        var culture = Strings.DisplayCulture ?? CultureInfo.CurrentCulture;
        return $"{v.ToString(u == 0 ? "0" : "0.#", culture)} {units[u]}";
    }
}

/// <summary>
/// The transitions between steps. Mutable holder of an immutable <see cref="SetupState"/>; the window
/// redraws on <see cref="Changed"/>. Everything the engine would do is a <see cref="SetupRequest"/>
/// out and a <c>Complete*</c> in.
/// </summary>
public sealed class SetupSession
{
    public SetupSession(SetupState initial) => State = initial;

    public SetupState State { get; private set; }

    public event Action? Changed;

    public void Set(Func<SetupState, SetupState> change)
    {
        State = change(State);
        Changed?.Invoke();
    }

    // MARK: Edits from the page

    // A setter that changes nothing does nothing: WinUI raises TextChanged after the page sets the text
    // itself, and that echo must not clear an error or redraw.
    void Edit(Func<SetupState, bool> same, Func<SetupState, SetupState> change)
    {
        if (!same(State)) Set(change);
    }

    public void SetIntent(SetupIntent intent) => Edit(s => s.Intent == intent && !s.ShowNotBuilt, s => s with { Intent = intent, ShowNotBuilt = false });
    public void SetChoice(DestinationChoice choice) => Edit(s => s.Choice == choice, s => s with { Choice = choice, Error = null });
    public void SetServerUrl(string v) => Edit(s => s.ServerUrl == v, s => s with { ServerUrl = v, Error = null });
    public void SetEmail(string v) => Edit(s => s.Email == v, s => s with { Email = v, Error = null });
    public void SetPassword(string v) => Edit(s => s.Password == v, s => s with { Password = v, Error = null });
    public void SetDisplayName(string v) => Edit(s => s.DisplayName == v, s => s with { DisplayName = v });
    public void SetAnswer(string v) => Edit(s => s.Answer == v, s => s with { Answer = v });
    public void SetRecoveryConfirmed(bool v) => Edit(s => s.RecoveryConfirmed == v, s => s with { RecoveryConfirmed = v });
    public void SetStartAtSignIn(bool v) => Edit(s => s.StartAtSignIn == v, s => s with { StartAtSignIn = v });
    public void AddFolder(string path) => Set(s => s.Folders.Any(f => f.Path == path) ? s : s with { Folders = [.. s.Folders, new SetupFolder(path)] });
    public void RemoveFolder(string path) => Set(s => s with { Folders = s.Folders.Where(f => f.Path != path).ToList() });

    /// <summary>"Same folders as" another backup.</summary>
    public void AddFoldersFrom(ExistingBackup backup) => Set(s =>
    {
        var have = s.Folders.Select(f => f.Path).ToHashSet(StringComparer.OrdinalIgnoreCase);
        return s with { Folders = [.. s.Folders, .. backup.Folders.Where(p => !have.Contains(p)).Select(p => new SetupFolder(p))] };
    });

    // MARK: Moving

    public bool CanGoBack
    {
        get
        {
            var s = State;
            return s.Step switch
            {
                SetupStepKind.Takeover => !s.IsTakingOver,
                SetupStepKind.Code => !s.IsBusy,
                SetupStepKind.SignIn => s.Purpose == SetupPurpose.Setup && !s.IsBusy,
                _ => false,
            };
        }
    }

    /// <summary>From the code, back to the details; from a first run's sign-in or takeover, back to the welcome page.</summary>
    public void Back()
    {
        if (!CanGoBack) return;
        Set(s => s.Step switch
        {
            SetupStepKind.Code => s with { Step = SetupStepKind.SignIn, Error = null, CodeResent = false, Answer = "", IsBusy = false },
            SetupStepKind.Takeover => s with { Step = SetupStepKind.Welcome, Findings = null, TakeoverProblem = null, IsBusy = false },
            _ => s with { Step = SetupStepKind.Welcome, Error = null },
        });
    }

    /// <summary>The primary button. Returns what the app must run, if anything.</summary>
    public SetupRequest Next()
    {
        var s = State;
        if (s.IsBusy) return SetupRequest.None;
        var request = SetupRequest.None;
        switch (s.Step)
        {
            case SetupStepKind.Welcome:
                if (s.Intent is SetupIntent.Restore or SetupIntent.Replace) Set(x => x with { ShowNotBuilt = true });
                else Set(x => x with { Step = s.Intent == SetupIntent.Takeover ? SetupStepKind.Takeover : SetupStepKind.SignIn });
                break;
            case SetupStepKind.Takeover when s.Findings is null:
                Set(x => x with { IsBusy = true, BusyText = SetupText.TakeoverChecking, TakeoverProblem = null });
                request = SetupRequest.CheckTakeover;
                break;
            case SetupStepKind.Takeover:
                Set(x => x with { IsBusy = true, IsTakingOver = true, BusyText = SetupText.TakeoverApplying, TakeoverProblem = null });
                request = SetupRequest.TakeOver;
                break;
            case SetupStepKind.SignIn when s.CanSignIn:
                Set(x => x with { IsBusy = true, BusyText = SetupText.SigningIn, Error = null });
                request = SetupRequest.SignIn;
                break;
            case SetupStepKind.Code when s.CanSubmitCode:
                Set(x => x with { IsBusy = true, BusyText = SetupText.Checking, Error = null });
                request = SetupRequest.SubmitCode;
                break;
            case SetupStepKind.RecoveryKey when s.CanContinueRecovery:
                if (s.Purpose == SetupPurpose.NewRecoveryKey) request = SetupRequest.Close;
                else Set(x => x with { Step = SetupStepKind.Folders });
                break;
            case SetupStepKind.Folders when s.Folders.Count > 0:
                Set(x => x with { Step = SetupStepKind.Finishing, IsBusy = true, BusyText = SetupText.Finishing, Error = null });
                request = SetupRequest.StartBackup;
                break;
            case SetupStepKind.NewKeyIntro:
                Set(x => x with { IsBusy = true, BusyText = SetupText.CreatingKey, Error = null });
                request = SetupRequest.CreateNewKey;
                break;
            case SetupStepKind.KeepInView:
                request = SetupRequest.Close;
                break;
        }
        return request;
    }

    /// <summary>Signing in again makes Backblaze text a new code.</summary>
    public SetupRequest ResendCode()
    {
        if (State.Step != SetupStepKind.Code || State.IsBusy || State.CodeType != "sms") return SetupRequest.None;
        Set(x => x with { Answer = "", CodeResent = true, Error = null });
        return SetupRequest.SignIn;
    }

    // MARK: Results of what the app ran

    public void CompleteTakeoverCheck(TakeoverFindings? findings, TakeoverProblem? problem) => Set(s => s with
    {
        IsBusy = false, Findings = problem is null ? findings : null, TakeoverProblem = problem,
        // Windows gave permission unless the person declined it.
        ElevatedSessionOpen = problem?.PermissionDeclined != true || s.ElevatedSessionOpen,
    });

    public void CompleteTakeover(TakeoverProblem? problem) => Set(s => problem is null
        ? s with { IsBusy = false, IsTakingOver = false, TookOver = true, Choice = DestinationChoice.Backblaze, Step = SetupStepKind.Folders }
        : s with { IsBusy = false, IsTakingOver = false, TakeoverProblem = problem });

    public void CompleteSignInNeedsCode(string type) => Set(s => s with
        { IsBusy = false, Step = SetupStepKind.Code, CodeType = type, ElevatedSessionOpen = true, Error = null });

    public void CompleteSignInFailed(string message) => Set(s => s with
    {
        IsBusy = false, Error = message, ElevatedSessionOpen = true,
        Step = s.Step == SetupStepKind.Code ? SetupStepKind.Code : SetupStepKind.SignIn,
    });

    /// <summary>The backup is registered. <paramref name="recoveryKey"/> is shown first, before the folders.</summary>
    public void CompleteRegistered(string? recoveryKey, string? warning = null) => Set(s => s with
    {
        IsBusy = false, ElevatedSessionOpen = true, Error = null, Password = "", Answer = "",
        RecoveryKey = recoveryKey, RecoveryWarning = warning, RecoveryConfirmed = false,
        Step = recoveryKey is null ? SetupStepKind.Folders : SetupStepKind.RecoveryKey,
    });

    /// <summary>Setup goes on to "Keep Glaze in view"; adding a backup just closes (the tray icon is already there).</summary>
    public SetupRequest CompleteBackupStarted()
    {
        Set(s => s with { IsBusy = false, ElevatedSessionOpen = true, Step = s.IsAdd ? s.Step : SetupStepKind.KeepInView });
        return State.IsAdd ? SetupRequest.Close : SetupRequest.None;
    }

    public void CompleteNewKey(string key, string? warning = null) => Set(s => s with
    {
        IsBusy = false, ElevatedSessionOpen = true, RecoveryKey = key, RecoveryWarning = warning,
        RecoveryConfirmed = false, Step = SetupStepKind.RecoveryKey,
    });

    public void CompleteFailed(string message) => Set(s => s with
    {
        IsBusy = false, IsTakingOver = false, Error = message,
        Step = s.Step == SetupStepKind.Finishing ? SetupStepKind.Folders : s.Step,
    });
}
