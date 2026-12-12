using Glaze.Core;

namespace Glaze.App;

/// <summary>One backup block in the flyout.</summary>
public sealed record RowModel(string Id, string Name, string? Destination, string Line, IReadOnlyList<string> Problems, IReadOnlyList<string> Absent,
    string? Account, string? Server, IReadOnlyList<string> Sources)
{
    /// <summary>What a screen reader says for the whole block.</summary>
    public string Description => string.Join(". ", new[] { Name, Destination, Line }.Where(s => !string.IsNullOrEmpty(s))
        .Concat(Problems.Select(p => "Warning: " + p)).Concat(Absent));
}

/// <summary>
/// What the flyout, the tooltip and the menu show. The only file that adapts Glaze.Core types to the
/// app's own: when Core changes, this is the single place to follow it.
/// </summary>
public sealed class AppStatus
{
    public required string Headline { get; init; }
    public string? Detail { get; init; }
    public required Tone Tone { get; init; }
    public required PrimaryAction Primary { get; init; }
    public required bool ShowsPause { get; init; }
    public required bool IsPaused { get; init; }
    public required bool CanRestore { get; init; }
    public required bool IsWorking { get; init; }
    public required IReadOnlyList<RowModel> Rows { get; init; }

    public string PrimaryLabel => Strings.PrimaryLabel(Primary, IsWorking);

    /// <summary>Segoe Fluent Icons code point of the primary command.</summary>
    public string PrimaryGlyph => Primary switch
    {
        PrimaryAction.Start or PrimaryAction.Resume => "",   // Play
        PrimaryAction.BackUpNow => "",                       // Upload
        PrimaryAction.TakeOver => "",                        // Sync
        _ => "",                                             // Contact (set up)
    };

    public string PauseLabel => IsPaused ? Strings.Resume : Strings.Pause;
    public string PauseGlyph => IsPaused ? "" : "";    // Play / Pause

    /// <summary>Segoe Fluent Icons code point of the status header.</summary>
    public string ToneGlyph => Tone switch
    {
        Tone.Ok => "",        // Completed
        Tone.Working => "",   // Sync
        Tone.Warning => "",   // Warning
        Tone.Error => "",     // ErrorBadge
        _ => "",              // Info
    };

    public static AppStatus ForFixture(string name)
    {
        Strings.DisplayCulture = System.Globalization.CultureInfo.GetCultureInfo("en-US"); // fixtures read the same on every PC
        var (_, report, _) = Fixtures.Get(name);
        var backups = (report?.RegisteredBackups ?? []).ToDictionary(b => b.Name);
        var s = Fixtures.Menu(name);
        return new AppStatus
        {
            Headline = s.Headline,
            Detail = s.Detail,
            Tone = s.Tone,
            Primary = s.IsPaused ? PrimaryAction.Resume : s.Primary,
            ShowsPause = s.ShowsPause && !s.IsPaused,
            IsPaused = s.IsPaused,
            CanRestore = s.CanRestore,
            IsWorking = s.IsWorking,
            Rows = [.. s.Rows.Select(r => Convert(r, backups.GetValueOrDefault(r.Id)))],
        };
    }

    // Core's MenuRow.Title is "Name · line"; the flyout shows the name apart from the line.
    static RowModel Convert(MenuRow r, BackupStatus? b)
    {
        var parts = r.Title.Split(" · ", 2);
        return new RowModel(r.Id, parts[0], b?.IsBackblaze == true ? "Backblaze" : null,
            parts.Length > 1 ? parts[1] : "", r.Problems, r.AbsentDrives, b?.Account, b?.Server, b?.Sources ?? []);
    }
}
