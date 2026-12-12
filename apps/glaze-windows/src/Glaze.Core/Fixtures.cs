using System.Text.Json;

namespace Glaze.Core;

/// <summary>
/// Named status scenarios, the same ones the macOS snapshots use, on Windows paths (C:\Users\alex,
/// E:\ for an external drive) and the computer name ALEX-LAPTOP. They are the files in
/// <c>conformance/app-status</c>, embedded in this assembly: one source of truth, shared with the tests.
/// The app uses them for <c>--fixture &lt;name&gt;</c> and for screenshots.
/// </summary>
public static class Fixtures
{
    private const string Prefix = "app-status/";

    /// <summary>The fixed "now" of every fixture, so output is deterministic: 2025-12-08 15:20:00 UTC.</summary>
    public static DateTimeOffset Now { get; } = new(2025, 12, 8, 15, 20, 0, TimeSpan.Zero);

    /// <summary>
    /// The one fixture whose status is the healthy one but where the app holds an unsaved recovery key,
    /// so it adds "Show recovery key…" itself: that state is not part of the status report.
    /// </summary>
    public const string UnsavedRecoveryKey = "recovery-key-unsaved";

    private static readonly Lazy<IReadOnlyList<(string Name, StatusReport? Report, string? FetchError)>> All_ = new(Load);

    public static IReadOnlyList<(string Name, StatusReport? Report, string? FetchError)> All => All_.Value;

    public static IReadOnlyList<string> Names => [.. All.Select(f => f.Name)];

    /// <summary>The fixture called <paramref name="name"/>; throws <see cref="ArgumentException"/> when there is none.</summary>
    public static (string Name, StatusReport? Report, string? FetchError) Get(string name) =>
        TryGet(name, out var f) ? f : throw new ArgumentException($"No fixture called \"{name}\". Known: {string.Join(", ", Names)}.", nameof(name));

    public static bool TryGet(string name, out (string Name, StatusReport? Report, string? FetchError) fixture)
    {
        foreach (var f in All)
        {
            if (string.Equals(f.Name, name, StringComparison.OrdinalIgnoreCase)) { fixture = f; return true; }
        }
        fixture = default;
        return false;
    }

    /// <summary>The menu status of a fixture at <see cref="Now"/>.</summary>
    public static MenuStatus Menu(string name)
    {
        var (_, report, error) = Get(name);
        return MenuStatus.From(report, error, Now);
    }

    private static IReadOnlyList<(string Name, StatusReport? Report, string? FetchError)> Load()
    {
        var assembly = typeof(Fixtures).Assembly;
        var list = new List<(string, StatusReport?, string?)>();
        foreach (var resource in assembly.GetManifestResourceNames().Where(n => n.StartsWith(Prefix, StringComparison.Ordinal)).Order(StringComparer.Ordinal))
        {
            var name = Path.GetFileNameWithoutExtension(resource);
            using var stream = assembly.GetManifestResourceStream(resource)!;
            using var doc = JsonDocument.Parse(stream);
            var root = doc.RootElement;
            StatusReport? report = null;
            if (root.TryGetProperty("status", out var status) && status.ValueKind == JsonValueKind.Object)
            {
                report = StatusReport.Parse(status.GetRawText());
            }
            string? error = root.TryGetProperty("fetchError", out var e) && e.ValueKind == JsonValueKind.String ? e.GetString() : null;
            list.Add((name, report, error));
        }
        return list;
    }
}
