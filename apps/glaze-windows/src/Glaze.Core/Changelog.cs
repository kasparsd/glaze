using System.Globalization;

namespace Glaze.Core;

public enum ChangelogBlockKind { Paragraph, Bullet, Heading }

/// <summary>One piece of a release's notes, in the order written. <see cref="Text"/> is inline Markdown.</summary>
public sealed record ChangelogBlock(ChangelogBlockKind Kind, string Text);

public sealed record ChangelogRelease(string Version, string? Date, IReadOnlyList<ChangelogBlock> Blocks)
{
    public bool IsEmpty => Blocks.Count == 0;
}

/// <summary>
/// The release notes people read: <c>CHANGELOG.md</c> at the repository root, and each release's section embedded
/// in the update feed (docs/approach/app-updates.md, "The changelog"). Port of <c>Changelog.swift</c>: each release is
/// <c>## 0.2.0 — 2026-12-20</c> followed by free Markdown: paragraphs, <c>-</c> bullets and <c>###</c> subheadings in
/// any order. <c>## Unreleased</c> is skipped; text before the first <c>##</c> is the file's own introduction.
/// </summary>
public sealed class Changelog
{
    public IReadOnlyList<ChangelogRelease> Releases { get; }

    public Changelog(IReadOnlyList<ChangelogRelease> releases) => Releases = releases;

    public ChangelogRelease? Release(string version) => Releases.FirstOrDefault(r => r.Version == version);

    /// <summary>
    /// Parses <c>CHANGELOG.md</c>, or one release's notes without a heading (from the update feed), which come back
    /// as a single release named <paramref name="version"/>.
    /// </summary>
    public static Changelog Parse(string markdown, string version = "")
    {
        var releases = new List<ChangelogRelease>();
        var hasHeadings = markdown.Contains("\n## ", StringComparison.Ordinal) || markdown.StartsWith("## ", StringComparison.Ordinal);
        string? curVersion = hasHeadings ? null : version;
        string? curDate = null;
        var blocks = new List<ChangelogBlock>();
        var skipping = false;
        var open = false; // the next plain line continues the last block (no blank line in between)

        void Finish()
        {
            if (curVersion is not null && !skipping && (blocks.Count > 0 || curVersion.Length > 0))
                releases.Add(new ChangelogRelease(curVersion, curDate, blocks.ToArray()));
            curVersion = null; curDate = null; blocks = new List<ChangelogBlock>();
        }

        foreach (var raw in markdown.Split(["\r\n", "\n", "\r"], StringSplitOptions.None))
        {
            var line = raw.Trim();
            if (raw.StartsWith("## ", StringComparison.Ordinal))
            {
                Finish();
                var (v, d) = Heading(raw[3..]);
                skipping = string.Equals(v, "unreleased", StringComparison.OrdinalIgnoreCase);
                curVersion = v; curDate = d; open = false;
                continue;
            }
            if (curVersion is null) continue;
            if (line.Length == 0) { open = false; continue; }
            if (line.StartsWith('#'))
            {
                var text = line.TrimStart('#').Trim();
                if (text.Length > 0) blocks.Add(new ChangelogBlock(ChangelogBlockKind.Heading, text));
                open = false;
                continue;
            }
            if (line.StartsWith("- ", StringComparison.Ordinal) || line.StartsWith("* ", StringComparison.Ordinal) || line.StartsWith("+ ", StringComparison.Ordinal))
            {
                blocks.Add(new ChangelogBlock(ChangelogBlockKind.Bullet, line[2..]));
                open = true;
                continue;
            }
            if (open && blocks.Count > 0)
            {
                var last = blocks[^1];
                blocks[^1] = last.Kind == ChangelogBlockKind.Heading
                    ? last
                    : last with { Text = last.Text + " " + line };
                if (last.Kind == ChangelogBlockKind.Heading) blocks.Add(new ChangelogBlock(ChangelogBlockKind.Paragraph, line));
            }
            else
            {
                blocks.Add(new ChangelogBlock(ChangelogBlockKind.Paragraph, line));
            }
            open = true;
        }
        Finish();
        return new Changelog(releases.Where(r => !r.IsEmpty || r.Version.Length > 0).ToArray());
    }

    /// <summary>"0.2.0 — 2026-12-20", "0.2.0 - 2026-12-20", "[0.2.0] (2026-12-20)".</summary>
    internal static (string Version, string? Date) Heading(string text)
    {
        var t = text.Trim();
        foreach (var sep in new[] { " — ", " – ", " - ", " (" })
        {
            var at = t.IndexOf(sep, StringComparison.Ordinal);
            if (at < 0) continue;
            var date = t[(at + sep.Length)..].Trim(' ', '(', ')');
            return (t[..at].Trim('[', ']', ' '), date.Length == 0 ? null : date);
        }
        return (t.Trim('[', ']', ' '), null);
    }

    /// <summary>The releases after <paramref name="previous"/> up to and including <paramref name="current"/>, in file order (newest first).</summary>
    public IReadOnlyList<ChangelogRelease> ReleasesAfter(string previous, string current) =>
        Releases.Where(r => Compare(r.Version, previous) > 0 && Compare(r.Version, current) <= 0).ToArray();

    /// <summary>Releases up to and including <paramref name="current"/>: what this version contains.</summary>
    public IReadOnlyList<ChangelogRelease> ReleasesThrough(string current) =>
        Releases.Where(r => Compare(r.Version, current) <= 0).ToArray();

    /// <summary>Dotted numeric comparison: "0.10.0" &gt; "0.9.1"; "1.0" == "1.0.0". Negative, zero or positive.</summary>
    public static int Compare(string a, string b)
    {
        static int[] Parts(string s) => s.Split('.').Select(p => int.TryParse(new string(p.TakeWhile(char.IsDigit).ToArray()), out var n) ? n : 0).ToArray();
        var pa = Parts(a); var pb = Parts(b);
        for (var i = 0; i < Math.Max(pa.Length, pb.Length); i++)
        {
            var x = i < pa.Length ? pa[i] : 0; var y = i < pb.Length ? pb[i] : 0;
            if (x != y) return x < y ? -1 : 1;
        }
        return 0;
    }

    /// <summary>A heading date "2026-12-20" as "20 Dec 2026"; anything else as written.</summary>
    public static string DisplayDate(string? date) =>
        date is not null && DateOnly.TryParseExact(date, "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out var d)
            ? d.ToString("d MMM yyyy", CultureInfo.InvariantCulture)
            : date ?? "";
}

public enum InlineStyle { Plain, Bold, Italic, Code, Link }

public sealed record InlineSpan(string Text, InlineStyle Style, string? Url = null);

/// <summary>Bold, italics, code and links in a release note; anything else as typed. No nesting.</summary>
public static class InlineMarkdown
{
    public static IReadOnlyList<InlineSpan> Parse(string text)
    {
        var spans = new List<InlineSpan>();
        var plain = new System.Text.StringBuilder();
        void Flush() { if (plain.Length > 0) { spans.Add(new InlineSpan(plain.ToString(), InlineStyle.Plain)); plain.Clear(); } }

        var i = 0;
        while (i < text.Length)
        {
            var c = text[i];
            if (c == '*' && i + 1 < text.Length && text[i + 1] == '*')
            {
                var end = text.IndexOf("**", i + 2, StringComparison.Ordinal);
                if (end > i + 2) { Flush(); spans.Add(new InlineSpan(text[(i + 2)..end], InlineStyle.Bold)); i = end + 2; continue; }
            }
            else if (c == '`')
            {
                var end = text.IndexOf('`', i + 1);
                if (end > i + 1) { Flush(); spans.Add(new InlineSpan(text[(i + 1)..end], InlineStyle.Code)); i = end + 1; continue; }
            }
            else if (c == '[')
            {
                var mid = text.IndexOf("](", i + 1, StringComparison.Ordinal);
                var end = mid < 0 ? -1 : text.IndexOf(')', mid + 2);
                if (mid > i + 1 && end > mid + 2)
                {
                    Flush();
                    spans.Add(new InlineSpan(text[(i + 1)..mid], InlineStyle.Link, text[(mid + 2)..end]));
                    i = end + 1;
                    continue;
                }
            }
            else if ((c == '*' || c == '_') && (c == '*' || i == 0 || !char.IsLetterOrDigit(text[i - 1])))
            {
                var end = text.IndexOf(c, i + 1);
                if (end > i + 1 && !char.IsWhiteSpace(text[i + 1]) && !char.IsWhiteSpace(text[end - 1]))
                {
                    Flush(); spans.Add(new InlineSpan(text[(i + 1)..end], InlineStyle.Italic)); i = end + 1; continue;
                }
            }
            plain.Append(c);
            i++;
        }
        Flush();
        return spans;
    }
}
