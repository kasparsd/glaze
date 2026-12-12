using System.Globalization;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Glaze.Core;

// Output of `bzclient status --all --json` (docs/approach/macos-app.md). Port of Models.swift.
// Lenient on purpose: unknown fields are ignored and optional fields may be missing or null.

/// <summary>Reads a number that may be missing (the property keeps its default) or null (0).</summary>
internal sealed class LenientInt32Converter : JsonConverter<int>
{
    public override bool HandleNull => true;

    public override int Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
    {
        if (reader.TokenType == JsonTokenType.Null) return 0;
        if (reader.TokenType != JsonTokenType.Number) throw new JsonException("Expected a number.");
        return reader.TryGetInt32(out var i) ? i : (int)Math.Clamp(reader.GetDouble(), int.MinValue, int.MaxValue);
    }

    public override void Write(Utf8JsonWriter writer, int value, JsonSerializerOptions options) =>
        writer.WriteNumberValue(value);
}

public sealed record StatusReport
{
    /// <summary>The highest <c>v</c> this build understands.</summary>
    public const int SupportedVersion = 1;

    public int? V { get; init; }

    /// <summary>The version of the bzclient that wrote this report. Null from older engines.</summary>
    public string? EngineVersion { get; init; }

    public DaemonStatus? Daemon { get; init; }

    private IReadOnlyList<BackupStatus> _backups = [];
    public IReadOnlyList<BackupStatus> Backups { get => _backups; init => _backups = value ?? []; }

    /// <summary>Parses the JSON of <c>status --all --json</c>. Throws <see cref="JsonException"/> on bad output.</summary>
    public static StatusReport Parse(string json) =>
        JsonSerializer.Deserialize(json, StatusJsonContext.Default.StatusReport)
        ?? throw new JsonException("The status report is null.");

    public static StatusReport Parse(ReadOnlySpan<byte> utf8Json) =>
        JsonSerializer.Deserialize(utf8Json, StatusJsonContext.Default.StatusReport)
        ?? throw new JsonException("The status report is null.");

    /// <summary>A larger <c>v</c> still parses (unknown fields are ignored), but the app tells the user to update.</summary>
    [JsonIgnore] public bool IsNewerThanSupported => (V ?? 1) > SupportedVersion;

    /// <summary>A running daemon whose engine differs from the bundled one. Unknown versions never count.</summary>
    [JsonIgnore]
    public bool DaemonRunsOtherVersion =>
        Daemon is { IsStopped: false, Version: { } running } && EngineVersion is { } bundled && running != bundled;

    /// <summary>Whether the daemon is scanning or uploading right now.</summary>
    [JsonIgnore] public bool DaemonIsWorking => Daemon?.IsWorking == true;

    /// <summary>The backups the menu and the flyout show: registered ones, in the order bzclient lists them.</summary>
    [JsonIgnore] public IReadOnlyList<BackupStatus> RegisteredBackups => [.. Backups.Where(b => b.IsRegistered)];
}

public sealed record DaemonStatus
{
    public bool? Running { get; init; }
    public int? Pid { get; init; }

    /// <summary><c>stopped</c> | <c>idle</c> | <c>scanning</c> | <c>uploading</c> | <c>paused</c> (other values are kept as-is).</summary>
    public string? State { get; init; }

    public bool? Paused { get; init; }
    public double? StartedAt { get; init; }
    public string? LastError { get; init; }

    /// <summary>The engine version the daemon runs. Null from older daemons.</summary>
    public string? Version { get; init; }

    [JsonIgnore] public bool IsPaused => Paused == true || State == "paused";
    [JsonIgnore] public bool IsStopped => Running == false || State == "stopped";
    [JsonIgnore] public bool IsWorking => State is "scanning" or "uploading";
}

/// <summary>What to do with a health entry.</summary>
public enum ConditionKind
{
    /// <summary>Files are waiting: progress, not a problem.</summary>
    Progress,
    /// <summary>True but not actionable (<c>unverified</c>).</summary>
    Informational,
    /// <summary>The backup isn't registered yet.</summary>
    NotSetUp,
    /// <summary>Needs the user's attention.</summary>
    Problem,
}

public sealed record HealthProblem
{
    public string Condition { get; init; } = "";
    public string? Detail { get; init; }

    /// <summary>The engine's own verdict: <c>problem</c> | <c>progress</c> | <c>info</c>. Null from older engines.</summary>
    [JsonPropertyName("kind")] public string? ReportedKind { get; init; }

    /// <summary>
    /// What to do with this entry. <c>unregistered</c> always means "not set up". Otherwise the engine's
    /// <c>kind</c> wins when it sends one; for an older engine, a table of bzengine's HEALTH_CONDITIONS.
    /// Anything unknown is a problem: a new condition is never hidden.
    /// </summary>
    [JsonIgnore]
    public ConditionKind Kind
    {
        get
        {
            if (Condition == "unregistered") return ConditionKind.NotSetUp;
            switch (ReportedKind)
            {
                case "problem": return ConditionKind.Problem;
                case "progress": return ConditionKind.Progress;
                case "info": return ConditionKind.Informational;
            }
            // Missing, or a kind from the future: classify by name.
            return Condition switch
            {
                "pending" => ConditionKind.Progress,
                "unverified" or "drive_absent" => ConditionKind.Informational,
                _ => ConditionKind.Problem,
            };
        }
    }

    [JsonIgnore] public bool IsProblem => Kind == ConditionKind.Problem;

    /// <summary>The backup was registered by another computer (<c>bzclient takeover</c> moves it here).</summary>
    [JsonIgnore] public bool IsMoved => Condition == "moved";

    /// <summary><c>stale</c> because nothing has ever completed: expected during the first backup.</summary>
    [JsonIgnore]
    public bool IsNoCompletedBackup =>
        Condition == "stale" && (Detail ?? "").Contains("no completed backup recorded", StringComparison.OrdinalIgnoreCase);

    /// <summary>The words to show. <paramref name="backblaze"/>: an upload there is never called a backup.</summary>
    public string TextFor(bool backblaze)
    {
        if (Condition == "stale")
        {
            var noun = backblaze ? "upload" : "backup";
            if (IsNoCompletedBackup) return $"No completed {noun} yet";
            if (AgeInHours(Detail) is not { } hours) return $"No recent {noun}";
            var age = hours < 48 ? Strings.Plural(hours, "hour", "hours") : Strings.Plural(hours / 24, "day", "days");
            return $"No {noun} for {age}";
        }
        if (Condition == "rejected")
        {
            return LeadingCount(Detail) is { } n
                ? $"{Strings.Plural(n, "file", "files")} couldn’t be uploaded"
                : "Some files couldn’t be uploaded";
        }
        return Text;
    }

    /// <summary>The engine's age ("2d0h" or "27h05") in "last complete backup 2d0h ago >24h", as whole hours.</summary>
    internal static int? AgeInHours(string? detail)
    {
        foreach (var word in (detail ?? "").Split(' ', StringSplitOptions.RemoveEmptyEntries))
        {
            var parts = word.Split('d');
            if (parts.Length == 2 && ParseInt(parts[0]) is { } days && parts[1].EndsWith('h')
                && ParseInt(parts[1][..^1]) is { } h)
            {
                return days * 24 + h;
            }
            var hm = word.Split('h');
            if (hm.Length == 2 && ParseInt(hm[0]) is { } hours && hm[1].Length == 2 && ParseInt(hm[1]) is not null)
            {
                return hours;
            }
        }
        return null;
    }

    private static int? ParseInt(string s) =>
        int.TryParse(s, NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out var v) ? v : null;

    [JsonIgnore]
    public string Text
    {
        get
        {
            if (Condition is "stale" or "rejected") return TextFor(backblaze: false);
            if (Condition == "recovery") return "Recovery key not set up";
            if (Condition == "catalog" && string.IsNullOrEmpty(Detail)) return "Recovery catalog not published";
            if (IsMoved) return "This backup belongs to another computer";
            if (Condition == "unreadable")
            {
                return LeadingCount(Detail) is { } n
                    ? $"{Strings.Plural(n, "file", "files")} couldn't be read"
                    : "Some files couldn't be read";
            }
            if (!string.IsNullOrEmpty(Detail)) return Detail;
            return Condition.Replace('_', ' ');
        }
    }

    /// <summary>"1,204 files can't be read" -> 1204.</summary>
    internal static int? LeadingCount(string? detail)
    {
        var d = detail?.Trim();
        if (string.IsNullOrEmpty(d)) return null;
        var prefix = new string([.. d.TakeWhile(c => char.IsDigit(c) || c == ',' || c == '.')]);
        var digits = new string([.. prefix.Where(char.IsDigit)]);
        return int.TryParse(digits, NumberStyles.None, CultureInfo.InvariantCulture, out var v) ? v : null;
    }
}

/// <summary>A recorded folder that isn't there now, usually a drive that's unplugged.</summary>
public sealed record AbsentSource
{
    public string Path { get; init; } = "";

    /// <summary>A friendly volume name ("Photos SSD"); can be the path when the engine has nothing better.</summary>
    public string? Label { get; init; }

    public double? Since { get; init; }

    /// <summary>What to call it: the label, else the last part of the path.</summary>
    [JsonIgnore]
    public string DisplayName
    {
        get
        {
            if (!string.IsNullOrEmpty(Label) && !LooksLikePath(Label)) return Label;
            var trimmed = Path.TrimEnd('\\', '/');
            var last = trimmed[(trimmed.LastIndexOfAny(['\\', '/']) + 1)..];
            return last.Length == 0 ? Path : last;
        }
    }

    /// <summary>A label the engine filled in with a path ("/Volumes/Archive", "E:\", "\\nas\share").</summary>
    private static bool LooksLikePath(string s) =>
        s.StartsWith('/') || s.StartsWith('\\') || (s.Length >= 2 && char.IsAsciiLetter(s[0]) && s[1] == ':');
}

public sealed record BackupStatus
{
    private string _name = "default";
    /// <summary>The id <c>bzclient --profile</c> takes.</summary>
    public string Name { get => _name; init => _name = value ?? "default"; }

    public bool? Registered { get; init; }
    public string? Server { get; init; }

    /// <summary><c>glaze</c> | <c>backblaze</c>.</summary>
    public string? Destination { get; init; }

    /// <summary><c>ready</c> | <c>not_set_up</c> | <c>unsupported</c> | <c>unregistered</c>.</summary>
    public string? Recovery { get; init; }

    private IReadOnlyList<string> _sources = [];
    public IReadOnlyList<string> Sources { get => _sources; init => _sources = value ?? []; }

    [JsonConverter(typeof(LenientInt32Converter))] public int Files { get; init; }
    [JsonConverter(typeof(LenientInt32Converter))] public int Uploaded { get; init; }
    [JsonConverter(typeof(LenientInt32Converter))] public int Pending { get; init; }
    [JsonConverter(typeof(LenientInt32Converter))] public int Rejected { get; init; }

    public double? LastBackupAt { get; init; }

    /// <summary>Epoch seconds of the last pass that finished with nothing left to do; absent from older engines.</summary>
    public double? LastCompletePassAt { get; init; }

    private IReadOnlyList<AbsentSource> _absent = [];
    /// <summary>Recorded folders that aren't there right now (an unplugged drive).</summary>
    public IReadOnlyList<AbsentSource> AbsentSources { get => _absent; init => _absent = value ?? []; }

    private IReadOnlyList<HealthProblem> _health = [];
    public IReadOnlyList<HealthProblem> Health { get => _health; init => _health = value ?? []; }

    /// <summary>What the user calls this backup; null when they never named it.</summary>
    public string? Label { get; init; }

    /// <summary>The email address signed in with; null from older engines.</summary>
    public string? Account { get; init; }

    /// <summary>The name to show.</summary>
    [JsonIgnore] public string DisplayName => string.IsNullOrEmpty(Label) ? Name : Label;

    /// <summary>Where it goes: the server's host, or "Backblaze".</summary>
    [JsonIgnore]
    public string DestinationName
    {
        get
        {
            if (IsBackblaze) return "Backblaze";
            if (string.IsNullOrEmpty(Server)) return "Glaze server";
            return Uri.TryCreate(Server, UriKind.Absolute, out var u) && !string.IsNullOrEmpty(u.Host) ? u.Host : Server;
        }
    }

    [JsonIgnore] public bool IsRegistered => Registered != false && !Health.Any(h => h.Kind == ConditionKind.NotSetUp);
    [JsonIgnore] public bool IsBackblaze => Destination == "backblaze";

    /// <summary>
    /// When the computer was last known to be fully backed up: the engine's last complete pass when it
    /// reports one, else the last upload (older engines).
    /// </summary>
    [JsonIgnore] public double? LastProtectedAt => LastCompletePassAt ?? LastBackupAt;

    [JsonIgnore] public DateTimeOffset? LastBackupDate => LastProtectedAt is { } t ? Strings.FromEpoch(t) : null;

    /// <summary>Registered but never told which folders to back up (setup was interrupted).</summary>
    [JsonIgnore] public bool HasNoSources => Sources.Count == 0;

    [JsonIgnore] public bool IsMoved => Health.Any(h => h.IsMoved);

    /// <summary>"No completed backup recorded" is progress, not a fault, while files wait or a backup runs.</summary>
    public bool IsFirstBackupInProgress(bool daemonWorking) =>
        LastProtectedAt is null && (Pending > 0 || daemonWorking) && Health.Any(h => h.IsNoCompletedBackup);

    /// <summary>Problems to show. <paramref name="daemonWorking"/>: whether the daemon is scanning or uploading right now.</summary>
    public IReadOnlyList<HealthProblem> ActiveProblems(bool daemonWorking)
    {
        var firstBackup = Pending > 0 || daemonWorking;
        return [.. Health.Where(h => h.IsProblem && !(h.IsNoCompletedBackup && firstBackup && LastProtectedAt is null))];
    }

    [JsonIgnore] public IReadOnlyList<HealthProblem> Problems => ActiveProblems(daemonWorking: false);

    // MARK: wording (BackupStatus extension in Strings.swift)

    public string LastBackupText(DateTimeOffset now) => Strings.LastBackup(LastBackupDate, now);

    /// <summary>When it last finished, without the verb (the row label says whether that is a backup or an upload).</summary>
    public string LastActivityText(DateTimeOffset now)
    {
        if (LastProtectedAt is null) return "Not finished yet";
        var text = LastBackupText(now).Replace("Backed up ", "", StringComparison.Ordinal);
        return char.ToUpperInvariant(text[0]) + text[1..];
    }

    /// <summary>"45 files waiting" or null.</summary>
    [JsonIgnore] public string? PendingText => Pending > 0 ? Strings.Plural(Pending, "file", "files") + " waiting" : null;

    /// <summary>
    /// Unplugged drives that are still within the engine's grace period, as calm info lines. A drive
    /// that has been gone too long is a <c>drives</c> problem instead and isn't repeated here.
    /// </summary>
    [JsonIgnore]
    public IReadOnlyList<string> AbsentDriveTexts
    {
        get
        {
            var overdue = string.Join(' ', Health.Where(h => h.Condition == "drives").Select(h => h.Detail).OfType<string>());
            return [.. AbsentSources.Select(a => a.DisplayName)
                .Where(n => !overdue.Contains(n, StringComparison.Ordinal))
                .Select(Strings.DriveNotConnected)];
        }
    }

    public IReadOnlyList<string> ProblemTexts(bool daemonWorking = false) =>
        [.. ActiveProblems(daemonWorking).Select(p => p.TextFor(IsBackblaze))];
}

[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower,
    AllowTrailingCommas = true,
    ReadCommentHandling = JsonCommentHandling.Skip)]
[JsonSerializable(typeof(StatusReport))]
internal sealed partial class StatusJsonContext : JsonSerializerContext;
