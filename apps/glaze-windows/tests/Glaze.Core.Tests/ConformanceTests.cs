using System.Text.Json;
using Glaze.Core;

namespace Glaze.Core.Tests;

/// <summary>
/// Every file in conformance/app-status: a status document, a "now", and the expected overall state,
/// headline, rows and primary action, in the Windows wording (conformance/app-status/README.md).
/// </summary>
[TestClass]
public sealed class ConformanceTests
{
    internal static string Folder
    {
        get
        {
            for (var dir = new DirectoryInfo(AppContext.BaseDirectory); dir is not null; dir = dir.Parent)
            {
                var candidate = Path.Combine(dir.FullName, "conformance", "app-status");
                if (Directory.Exists(candidate)) return candidate;
            }
            throw new DirectoryNotFoundException("conformance/app-status not found above " + AppContext.BaseDirectory);
        }
    }

    public static IEnumerable<string> Files => Directory.GetFiles(Folder, "*.json").Order(StringComparer.Ordinal).Select(Path.GetFileName)!;

    [TestMethod]
    public void TheFolderHoldsTheScenarios()
    {
        Assert.IsGreaterThanOrEqualTo(14, Files.Count());
    }

    [TestMethod]
    [DynamicData(nameof(Files))]
    public void FileMatchesTheExpectedOutput(string file)
    {
        using var doc = JsonDocument.Parse(File.ReadAllText(Path.Combine(Folder, file)));
        var root = doc.RootElement;
        var now = root.GetProperty("now").GetDateTimeOffset();
        var expected = root.GetProperty("expected");

        StatusReport? report = root.TryGetProperty("status", out var s) && s.ValueKind == JsonValueKind.Object
            ? StatusReport.Parse(s.GetRawText()) : null;
        string? fetchError = root.TryGetProperty("fetchError", out var e) ? e.GetString() : null;

        var menu = MenuStatus.From(report, fetchError, now);

        Assert.AreEqual(expected.GetProperty("kind").GetString(), menu.Overall.Id, "kind");
        Assert.AreEqual(expected.GetProperty("headline").GetString(), menu.Headline, "headline");
        Assert.AreEqual(Nullable(expected, "detail"), menu.Detail, "detail");
        Assert.AreEqual(expected.GetProperty("primary").GetString(), PrimaryId(menu.Primary), "primary");
        Assert.AreEqual(expected.GetProperty("primaryLabel").GetString(), Strings.PrimaryLabel(menu.Primary), "primaryLabel");
        Assert.AreEqual(expected.GetProperty("tone").GetString(), menu.Tone.ToString().ToLowerInvariant(), "tone");
        Assert.AreEqual(expected.GetProperty("showsPause").GetBoolean(), menu.ShowsPause, "showsPause");
        Assert.AreEqual(expected.GetProperty("canRestore").GetBoolean(), menu.CanRestore, "canRestore");
        if (expected.TryGetProperty("updateNeeded", out var u))
        {
            Assert.AreEqual(u.GetBoolean(), report?.IsNewerThanSupported, "updateNeeded");
        }
        else
        {
            Assert.IsFalse(report?.IsNewerThanSupported ?? false, "updateNeeded");
        }

        var rows = expected.GetProperty("rows").EnumerateArray().ToList();
        Assert.HasCount(rows.Count, menu.Rows, "row count");
        for (var i = 0; i < rows.Count; i++)
        {
            Assert.AreEqual(rows[i].GetProperty("id").GetString(), menu.Rows[i].Id, $"rows[{i}].id");
            Assert.AreEqual(rows[i].GetProperty("title").GetString(), menu.Rows[i].Title, $"rows[{i}].title");
            CollectionAssert.AreEqual(Strings_(rows[i], "problems"), menu.Rows[i].Problems.ToArray(), $"rows[{i}].problems");
            CollectionAssert.AreEqual(Strings_(rows[i], "absentDrives"), menu.Rows[i].AbsentDrives.ToArray(), $"rows[{i}].absentDrives");
        }
    }

    [TestMethod]
    public void FixturesAreTheConformanceFiles()
    {
        var names = Files.Select(f => Path.GetFileNameWithoutExtension(f)).ToArray();
        CollectionAssert.AreEqual(names, Fixtures.Names.ToArray());
        foreach (var file in Files)
        {
            using var doc = JsonDocument.Parse(File.ReadAllText(Path.Combine(Folder, file)));
            Assert.AreEqual(Fixtures.Now, doc.RootElement.GetProperty("now").GetDateTimeOffset(), file + ": now");
        }
    }

    [TestMethod]
    public void EveryStateTheAppHasIsCoveredByAFixture()
    {
        var kinds = Fixtures.All.Select(f => OverallState.Derive(f.Report, f.FetchError).Kind).ToHashSet();
        foreach (var k in Enum.GetValues<HealthKind>())
        {
            CollectionAssert.Contains(kinds.ToList(), k, $"no fixture for {k}");
        }
    }

    [TestMethod]
    public void GetFindsByNameAndRejectsUnknownNames()
    {
        Assert.AreEqual("backed-up", Fixtures.Get("backed-up").Name);
        Assert.AreEqual("backed-up", Fixtures.Get("Backed-Up").Name);
        Assert.IsNull(Fixtures.Get("not-set-up").Report);
        Assert.IsNotNull(Fixtures.Get("fetch-error").FetchError);
        Assert.IsFalse(Fixtures.TryGet("nope", out _));
        Assert.Throws<ArgumentException>(() => Fixtures.Get("nope"));
        Assert.AreEqual("Your files are backed up", Fixtures.Menu("backed-up").Headline);
    }

    private static string? Nullable(JsonElement e, string name) =>
        e.TryGetProperty(name, out var p) && p.ValueKind == JsonValueKind.String ? p.GetString() : null;

    private static string[] Strings_(JsonElement e, string name) =>
        e.TryGetProperty(name, out var p) ? [.. p.EnumerateArray().Select(x => x.GetString()!)] : [];

    private static string PrimaryId(PrimaryAction a) => a switch
    {
        PrimaryAction.SetUp => "set-up",
        PrimaryAction.FinishSetup => "finish-setup",
        PrimaryAction.TakeOver => "take-over",
        PrimaryAction.Start => "start",
        PrimaryAction.Resume => "resume",
        PrimaryAction.BackUpNow => "back-up-now",
        _ => "none",
    };
}
